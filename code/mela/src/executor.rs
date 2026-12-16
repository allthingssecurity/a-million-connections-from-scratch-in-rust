//! Chapter 8: `async`/`await` on top of the loop's callbacks. A future is
//! a computation that can stop at a wait and be resumed: asked "are you
//! done?" (`poll`), it answers "here is the result" or "not yet". When it
//! says "not yet", it has left a waker with whatever it waits for. The
//! executor keeps the futures (one task each), polls those whose waker was
//! called, and between rounds lets the loop wait for the kernel.
//!
//! The bridge from callbacks to futures is one small pair: `called()`
//! makes a future and the `Answer` that finishes it; the callback handed
//! to the loop gives the answer, and the answer calls the waker. Rust
//! itself gives only the shapes (`Future`, `Waker`, `Context`), from its
//! standard library; the executor, the task queue and every wait are here.

use crate::buffer::InBuf;
use crate::echo::say;
use crate::pool::Outcome;
use crate::runtime::{AfterJob, Loop};
use crate::timer::Ms;
use crate::waker::WakeUp;
use std::cell::RefCell;
use std::collections::VecDeque;
use std::future::Future;
use std::io::{self, ErrorKind, Write};
use std::net::{TcpListener, TcpStream};
use std::os::fd::{AsRawFd, RawFd};
use std::pin::Pin;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering::SeqCst};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, ThreadId};

/// The loop, shared by every task on this thread.
pub type Shared = Rc<RefCell<Loop>>;

// --- the bridge: a future the loop's callback finishes ---

struct Slot<T> {
    value: Option<T>,
    waker: Option<Waker>,
}

/// A future that is done when its `Answer` is given.
pub struct Called<T> {
    slot: Rc<RefCell<Slot<T>>>,
}

/// What finishes a `Called`: give it to a callback.
pub struct Answer<T> {
    slot: Rc<RefCell<Slot<T>>>,
}

/// A future, and the answer that will finish it.
pub fn called<T>() -> (Called<T>, Answer<T>) {
    let slot = Rc::new(RefCell::new(Slot {
        value: None,
        waker: None,
    }));
    let answer = Answer {
        slot: Rc::clone(&slot),
    };
    (Called { slot }, answer)
}

impl<T> Future for Called<T> {
    type Output = T;

    /// "Are you done?" Yes, with the value; or not yet, and the waker is
    /// kept, for the answer to call.
    fn poll(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<T> {
        let mut slot = self.slot.borrow_mut();
        match slot.value.take() {
            Some(v) => Poll::Ready(v),
            None => {
                slot.waker = Some(cx.waker().clone());
                Poll::Pending
            }
        }
    }
}

impl<T> Answer<T> {
    /// Keeps the value and calls the waker the future left, if any.
    pub fn give(self, v: T) {
        let waker = {
            let mut slot = self.slot.borrow_mut();
            slot.value = Some(v);
            slot.waker.take()
        };
        if let Some(w) = waker {
            w.wake();
        }
    }
}

// --- the waits: each one a callback that gives an answer ---

/// Done the next time `fd` has something to read.
pub async fn readable(lp: &Shared, fd: RawFd) {
    let (wait, answer) = called();
    lp.borrow_mut()
        .when_readable(fd, Box::new(move |_| answer.give(())));
    wait.await
}

/// Done the next time the kernel has room on `fd`.
pub async fn writable(lp: &Shared, fd: RawFd) {
    let (wait, answer) = called();
    lp.borrow_mut()
        .when_writable(fd, Box::new(move |_| answer.give(())));
    wait.await
}

/// Done `ms` milliseconds from now.
pub async fn sleep(lp: &Shared, ms: Ms) {
    let (wait, answer) = called();
    lp.borrow_mut()
        .after(ms, Box::new(move |_| answer.give(())));
    wait.await
}

/// `work`, done in the back room; its outcome, once a worker is done.
pub async fn back_room<F>(lp: &Shared, work: F) -> Outcome
where
    F: FnOnce() -> Outcome + Send + 'static,
{
    let (wait, answer) = called();
    let then: AfterJob = Box::new(move |_, outcome| answer.give(outcome));
    lp.borrow_mut().back_room(Box::new(work), then)?;
    wait.await
}

// --- a line, and a listening socket, that wait with futures ---

/// A phone's line: its socket, its input buffer, and the shared loop.
pub struct Line {
    lp: Shared,
    stream: TcpStream,
    inb: InBuf,
}

impl Line {
    pub fn new(lp: &Shared, stream: TcpStream) -> io::Result<Line> {
        stream.set_nonblocking(true)?;
        lp.borrow_mut().add(stream.as_raw_fd())?;
        Ok(Line {
            lp: Rc::clone(lp),
            stream,
            inb: InBuf::default(),
        })
    }

    pub fn fd(&self) -> RawFd {
        self.stream.as_raw_fd()
    }

    /// The next whole message; None when the phone hangs up.
    pub async fn message(&mut self) -> io::Result<Option<Vec<u8>>> {
        loop {
            if let Some(m) =
                self.inb.take_message().map_err(io::Error::other)?
            {
                return Ok(Some(m));
            }
            let read =
                self.lp.borrow_mut().read(&mut self.stream, &mut self.inb);
            match read {
                Ok(0) => return Ok(None),
                Ok(_) => continue,
                Err(e) if e.kind() == ErrorKind::WouldBlock => {
                    readable(&self.lp, self.fd()).await
                }
                Err(e) => return Err(e),
            }
        }
    }

    /// Writes all of `bytes`, waiting for room as often as it takes.
    pub async fn write_all(&mut self, mut bytes: &[u8]) -> io::Result<()> {
        while !bytes.is_empty() {
            match self.stream.write(bytes) {
                Ok(0) => return Err(ErrorKind::WriteZero.into()),
                Ok(n) => bytes = &bytes[n..],
                Err(e) if e.kind() == ErrorKind::WouldBlock => {
                    writable(&self.lp, self.fd()).await
                }
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }
}

impl Drop for Line {
    /// The loop forgets the line's callbacks before the socket is closed.
    fn drop(&mut self) {
        if let Ok(mut lp) = self.lp.try_borrow_mut() {
            lp.forget(self.stream.as_raw_fd());
        }
    }
}

/// A listening socket whose `accept` waits with a future.
pub struct Listener {
    lp: Shared,
    inner: TcpListener,
}

impl Listener {
    pub fn new(lp: &Shared, inner: TcpListener) -> io::Result<Listener> {
        inner.set_nonblocking(true)?;
        lp.borrow_mut().add_listener(inner.as_raw_fd())?;
        Ok(Listener {
            lp: Rc::clone(lp),
            inner,
        })
    }

    /// The next phone that calls.
    pub async fn accept(&self) -> io::Result<Line> {
        loop {
            match self.inner.accept() {
                Ok((stream, _)) => return Line::new(&self.lp, stream),
                Err(e) if e.kind() == ErrorKind::WouldBlock => {
                    readable(&self.lp, self.inner.as_raw_fd()).await
                }
                Err(e) => return Err(e),
            }
        }
    }
}

// --- the executor: tasks, the queue of tasks to poll, and the waker ---

/// The queue of tasks whose waker was called, shared with every waker.
struct Ready {
    queue: Mutex<VecDeque<usize>>,
    /// The loop's thread; a waker called from any other thread also
    /// wakes the loop, with chapter 7's line.
    home: ThreadId,
    line: Arc<WakeUp>,
}

/// One task's waker: its number, and whether it is on the queue already.
struct TaskWaker {
    task: usize,
    queued: AtomicBool,
    ready: Arc<Ready>,
}

impl Wake for TaskWaker {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    /// Puts the task on the queue, once.
    fn wake_by_ref(self: &Arc<Self>) {
        if self.queued.swap(true, SeqCst) {
            return; // on the queue already
        }
        let ready = &self.ready;
        ready.queue.lock().expect("queue").push_back(self.task);
        if thread::current().id() != ready.home {
            let _ = ready.line.wake();
        }
    }
}

/// A future in a box of its own, pinned: it never moves again.
type Boxed = Pin<Box<dyn Future<Output = ()>>>;

/// One task: a future that runs until it is done.
struct Task {
    future: Boxed,
    waker: Arc<TaskWaker>,
}

/// Where new tasks wait until the executor takes them in.
#[derive(Clone, Default)]
pub struct Spawner {
    new: Rc<RefCell<Vec<Boxed>>>,
}

impl Spawner {
    /// Starts `f` as a task of its own.
    pub fn spawn(&self, f: impl Future<Output = ()> + 'static) {
        self.new.borrow_mut().push(Box::pin(f));
    }
}

/// The executor: the tasks, the queue of the ones to poll, and the loop.
pub struct Executor {
    lp: Shared,
    tasks: Vec<Option<Task>>,
    free: Vec<usize>,
    live: usize,
    ready: Arc<Ready>,
    spawner: Spawner,
    show: bool,
}

impl Executor {
    pub fn new(lp: Loop, show: bool) -> Executor {
        let ready = Arc::new(Ready {
            queue: Mutex::new(VecDeque::new()),
            home: thread::current().id(),
            line: lp.wake_up(),
        });
        Executor {
            lp: Rc::new(RefCell::new(lp)),
            tasks: Vec::new(),
            free: Vec::new(),
            live: 0,
            ready,
            spawner: Spawner::default(),
            show,
        }
    }

    /// The loop, for the futures' waits.
    pub fn handle(&self) -> Shared {
        Rc::clone(&self.lp)
    }

    pub fn spawner(&self) -> Spawner {
        self.spawner.clone()
    }

    /// Polls every task on the queue, then lets the loop wait (or only
    /// look, if a task is on the queue again), until no task is left.
    pub fn run(&mut self) -> io::Result<()> {
        loop {
            self.take_in();
            while let Some(k) = self.next() {
                self.poll(k);
                self.take_in();
            }
            if self.live == 0 {
                return Ok(());
            }
            let sleep = self.ready.queue.lock().expect("queue").is_empty();
            self.lp.borrow_mut().turn(sleep)?;
        }
    }

    fn next(&self) -> Option<usize> {
        self.ready.queue.lock().expect("queue").pop_front()
    }

    /// New tasks get a number and go on the queue, to be polled a first
    /// time.
    fn take_in(&mut self) {
        let new = std::mem::take(&mut *self.spawner.new.borrow_mut());
        for future in new {
            let k = self.free.pop().unwrap_or(self.tasks.len());
            let waker = Arc::new(TaskWaker {
                task: k,
                queued: AtomicBool::new(false),
                ready: Arc::clone(&self.ready),
            });
            waker.wake_by_ref();
            let task = Some(Task { future, waker });
            match self.tasks.get_mut(k) {
                Some(place) => *place = task,
                None => self.tasks.push(task),
            }
            self.live += 1;
        }
    }

    /// Asks task `k` "are you done?". A task that is done is dropped.
    fn poll(&mut self, k: usize) {
        let Some(mut task) = self.tasks[k].take() else {
            return; // a waker from a task that is gone
        };
        task.waker.queued.store(false, SeqCst);
        let waker = Waker::from(Arc::clone(&task.waker));
        let mut cx = Context::from_waker(&waker);
        if self.show {
            say(&format!("executor: task {k}: are you done?"));
        }
        match task.future.as_mut().poll(&mut cx) {
            Poll::Pending => {
                if self.show {
                    say(&format!("executor: task {k}: not yet"));
                }
                self.tasks[k] = Some(task);
            }
            Poll::Ready(()) => {
                if self.show {
                    say(&format!("executor: task {k}: done"));
                }
                drop(task);
                self.free.push(k);
                self.live -= 1;
            }
        }
    }
}

/// The bytes one task costs the executor besides its future: its place
/// in the list, and its waker (with the two counts every `Arc` keeps).
pub fn task_bytes() -> usize {
    size_of::<Option<Task>>() + size_of::<TaskWaker>() + 2 * size_of::<usize>()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;
    use std::time::Instant;

    #[test]
    fn a_task_sleeps_and_wakes() {
        let mut ex = Executor::new(Loop::new(1, false).unwrap(), false);
        let (lp, done) = (ex.handle(), Rc::new(Cell::new(false)));
        let d = Rc::clone(&done);
        let t = Instant::now();
        ex.spawner().spawn(async move {
            sleep(&lp, 20).await;
            sleep(&lp, 20).await;
            d.set(true);
        });
        ex.run().unwrap();
        assert!(done.get());
        assert!(t.elapsed().as_millis() >= 40);
    }

    #[test]
    fn a_back_room_job_wakes_its_task() {
        let mut ex = Executor::new(Loop::new(2, false).unwrap(), false);
        let (lp, got) = (ex.handle(), Rc::new(Cell::new(0)));
        let g = Rc::clone(&got);
        ex.spawner().spawn(async move {
            let out = back_room(&lp, || Ok(vec![1u8; 5])).await;
            g.set(out.unwrap().len());
        });
        ex.run().unwrap();
        assert_eq!(got.get(), 5);
    }

    #[test]
    fn a_waker_from_another_thread_wakes_the_loop() {
        let mut ex = Executor::new(Loop::new(1, false).unwrap(), false);
        let done = Rc::new(Cell::new(false));
        let d = Rc::clone(&done);
        let (wait, answer) = called::<()>();
        let slot = Rc::clone(&wait.slot);
        ex.spawner().spawn(async move {
            wait.await;
            d.set(true);
        });
        // A first round: the task leaves its waker in the slot.
        ex.take_in();
        while let Some(k) = ex.next() {
            ex.poll(k);
        }
        let waker = slot.borrow_mut().waker.take().unwrap();
        slot.borrow_mut().value = Some(());
        drop(answer);
        // The loop sleeps in the kernel with nothing to wait for but this.
        let other = thread::spawn(move || {
            thread::sleep(std::time::Duration::from_millis(50));
            waker.wake();
        });
        ex.run().unwrap();
        other.join().unwrap();
        assert!(done.get());
    }
}
