//! Chapter 8: the desk, written once for both kernels, on mela's loop as a
//! library (`runtime.rs`). Each phone sends whole messages (chapter 5); the
//! desk writes each one in the register in the back room (chapter 7) and
//! then sends it back as the receipt. Written twice, in two styles:
//!
//! - Karan's, with callbacks: one function for each thing the desk waits
//!   for, and the phone's state carried from one to the next by hand;
//! - Aditi's, with `async`/`await` (`executor.rs`): one task per phone,
//!   read, register, reply, in that order, in one function.
//!
//! Not one line of this file names a kernel.

use crate::buffer::{InBuf, WriteQueue, frame};
use crate::echo::say;
use crate::executor::{self, Executor, Line, Listener, Shared, Spawner};
use crate::pool::{Outcome, register_line};
use crate::runtime::{AfterJob, Loop};
use crate::sys::memory::resident_kib;
use std::cell::{Cell, RefCell};
use std::fs::{File, OpenOptions};
use std::io::{self, ErrorKind, Write};
use std::net::{TcpListener, TcpStream};
use std::os::fd::{AsRawFd, RawFd};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

/// How the desk runs.
#[derive(Clone, Debug)]
pub struct Options {
    /// The register on disk; None: send the receipt at once.
    pub register: Option<PathBuf>,
    /// `sync_all` after every line (chapter 7's register); `--no-sync`
    /// leaves it to the kernel, to measure the loop and not the disk.
    pub sync: bool,
    pub workers: usize,
    /// Every wake-up, callback and poll, for one phone in slow motion.
    pub show: bool,
}

impl Default for Options {
    fn default() -> Options {
        Options {
            register: None,
            sync: true,
            workers: 4,
            show: false,
        }
    }
}

/// What every phone shares: the register, and the desk's counts.
struct Desk {
    register: Option<Arc<File>>,
    sync: bool,
    show: bool,
    phones: Cell<usize>,
    receipts: Cell<u64>,
    said: Cell<(usize, u64)>,
}

impl Desk {
    fn new(o: &Options) -> io::Result<Desk> {
        let register = match &o.register {
            Some(path) => {
                let f = OpenOptions::new().create(true).append(true).open(path);
                Some(Arc::new(f?))
            }
            None => None,
        };
        Ok(Desk {
            register,
            sync: o.sync,
            show: o.show,
            phones: Cell::new(0),
            receipts: Cell::new(0),
            said: Cell::new((usize::MAX, 0)), // the first report always
        })
    }

    fn step(&self, lp: &Loop, what: &str) {
        if self.show {
            say(&format!("desk: {:.3} ms: {what}", lp.now()));
        }
    }

    /// Once a second, the first time and then if anything changed:
    /// phones, receipts, memory.
    fn report(&self) {
        let now = (self.phones.get(), self.receipts.get());
        if now != self.said.get() {
            self.said.set(now);
            say(&format!(
                "desk: phones on the line: {}, receipts: {}; resident {} KiB",
                now.0,
                now.1,
                resident_kib().unwrap_or(0)
            ));
        }
    }
}

/// The back room's job: one line in the register, then the receipt.
fn register(file: &File, body: &[u8], sync: bool) -> Outcome {
    if sync {
        register_line(file, body)?;
    } else {
        let mut line = body.to_vec();
        if line.last() != Some(&b'\n') {
            line.push(b'\n');
        }
        let mut f = file;
        f.write_all(&line)?;
    }
    Ok(frame(body))
}

// --- Karan's desk: callbacks ---

/// One phone, as Karan's callbacks carry it from one to the next.
struct Phone {
    line: TcpStream,
    fd: RawFd,
    inb: InBuf,
    out: WriteQueue,
}

type Carried = Rc<RefCell<Phone>>;

/// The bytes the callback desk keeps for one phone (with the two counts
/// `Rc` keeps and `RefCell`'s flag).
pub fn phone_bytes() -> usize {
    size_of::<RefCell<Phone>>() + 2 * size_of::<usize>()
}

/// Karan's desk: callbacks, on every listener, until the program stops.
pub fn serve_with_callbacks(
    listeners: Vec<TcpListener>,
    o: Options,
) -> io::Result<()> {
    let mut lp = Loop::new(o.workers, o.show)?;
    let desk = Rc::new(Desk::new(&o)?);
    for l in listeners {
        l.set_nonblocking(true)?;
        lp.add_listener(l.as_raw_fd())?;
        on_call(&mut lp, &desk, Rc::new(l));
    }
    every_second(&mut lp, Rc::clone(&desk));
    lp.run()
}

fn every_second(lp: &mut Loop, desk: Rc<Desk>) {
    lp.after(
        1000,
        Box::new(move |lp| {
            desk.report();
            every_second(lp, desk);
        }),
    );
}

/// Calls coming in: take them all, then ask to be called again.
fn on_call(lp: &mut Loop, desk: &Rc<Desk>, l: Rc<TcpListener>) {
    loop {
        match l.accept() {
            Ok((line, _)) => {
                if welcome(lp, desk, line).is_err() {
                    desk.phones.set(desk.phones.get() - 1);
                }
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => break,
            Err(e) => {
                say(&format!("desk: accept: {e}"));
                break;
            }
        }
    }
    let (fd, desk) = (l.as_raw_fd(), Rc::clone(desk));
    lp.when_readable(fd, Box::new(move |lp| on_call(lp, &desk, l)));
}

fn welcome(lp: &mut Loop, desk: &Rc<Desk>, line: TcpStream) -> io::Result<()> {
    desk.phones.set(desk.phones.get() + 1);
    line.set_nonblocking(true)?;
    let fd = line.as_raw_fd();
    lp.add(fd)?;
    let inb = InBuf::default();
    let out = WriteQueue::default();
    let p = Rc::new(RefCell::new(Phone { line, fd, inb, out }));
    on_readable(lp, Rc::clone(desk), p);
    Ok(())
}

/// 1. Something to read: read until "not now" or a whole message.
fn on_readable(lp: &mut Loop, desk: Rc<Desk>, p: Carried) {
    let fd = p.borrow().fd;
    let got = read_message(lp, &mut p.borrow_mut());
    match got {
        Ok(Some(msg)) => to_the_back_room(lp, desk, p, msg),
        Ok(None) => {
            desk.step(lp, "read: not now; callback 1 waits for a lamp");
            let again = move |lp: &mut Loop| on_readable(lp, desk, p);
            lp.when_readable(fd, Box::new(again));
        }
        Err(_) => hang_up(lp, &desk, &p),
    }
}

fn to_the_back_room(lp: &mut Loop, desk: Rc<Desk>, p: Carried, msg: Vec<u8>) {
    desk.step(lp, &format!("a whole message, {} bytes", msg.len() + 4));
    let Some(file) = desk.register.clone() else {
        let out = Ok(frame(&msg));
        return after_register(lp, desk, p, out);
    };
    let (sync, keep, d) = (desk.sync, Rc::clone(&p), Rc::clone(&desk));
    let work = Box::new(move || register(&file, &msg, sync));
    let then: AfterJob =
        Box::new(move |lp, out| after_register(lp, d, keep, out));
    if lp.back_room(work, then).is_err() {
        hang_up(lp, &desk, &p);
    }
}

/// 2. Back from the back room: queue the receipt and write it.
fn after_register(lp: &mut Loop, desk: Rc<Desk>, p: Carried, out: Outcome) {
    desk.step(lp, "back from the back room: callback 2");
    match out {
        Ok(receipt) => {
            p.borrow_mut().out.push(receipt);
            on_writable(lp, desk, p);
        }
        Err(_) => hang_up(lp, &desk, &p),
    }
}

/// 3. Room to write: write until the queue is empty or "not now".
fn on_writable(lp: &mut Loop, desk: Rc<Desk>, p: Carried) {
    let wrote = {
        let ph = &mut *p.borrow_mut();
        ph.out.write_to(&mut ph.line)
    };
    match wrote {
        Ok(w) if w.not_now => {
            let fd = p.borrow().fd;
            let again = move |lp: &mut Loop| on_writable(lp, desk, p);
            lp.when_writable(fd, Box::new(again));
        }
        Ok(_) => {
            desk.receipts.set(desk.receipts.get() + 1);
            desk.step(lp, "the receipt is written: callback 3");
            // The next message may be here already: back to 1, on the
            // next turn, so that every other lit line goes first.
            lp.soon(Box::new(move |lp| on_readable(lp, desk, p)));
        }
        Err(_) => hang_up(lp, &desk, &p),
    }
}

/// Reads until a whole message is in the buffer (Ok(Some)), or the kernel
/// says "not now" (Ok(None)). A hang-up, or a bad length, is an error.
fn read_message(lp: &mut Loop, ph: &mut Phone) -> io::Result<Option<Vec<u8>>> {
    loop {
        if let Some(m) = ph.inb.take_message().map_err(io::Error::other)? {
            return Ok(Some(m));
        }
        match lp.read(&mut ph.line, &mut ph.inb) {
            Ok(0) => return Err(ErrorKind::UnexpectedEof.into()),
            Ok(_) => {}
            Err(e) if e.kind() == ErrorKind::WouldBlock => return Ok(None),
            Err(e) => return Err(e),
        }
    }
}

/// The loop forgets the phone; its socket closes when the last callback
/// that carried it is gone.
fn hang_up(lp: &mut Loop, desk: &Desk, p: &Carried) {
    lp.forget(p.borrow().fd);
    desk.phones.set(desk.phones.get() - 1);
    desk.step(lp, "the phone hung up");
}

// --- Aditi's desk: async/await ---

/// Aditi's desk: a task per phone, on every listener, until the program
/// stops.
pub fn serve_with_tasks(
    listeners: Vec<TcpListener>,
    o: Options,
) -> io::Result<()> {
    let mut ex = Executor::new(Loop::new(o.workers, o.show)?, o.show);
    let (lp, spawner) = (ex.handle(), ex.spawner());
    let desk = Rc::new(Desk::new(&o)?);
    for l in listeners {
        let l = Listener::new(&lp, l)?;
        spawner.spawn(take_calls(lp.clone(), spawner.clone(), l, desk.clone()));
    }
    let (lp2, desk2) = (lp.clone(), desk.clone());
    spawner.spawn(async move {
        loop {
            executor::sleep(&lp2, 1000).await;
            desk2.report();
        }
    });
    ex.run()
}

async fn take_calls(lp: Shared, spawner: Spawner, l: Listener, desk: Rc<Desk>) {
    loop {
        match l.accept().await {
            Ok(line) => {
                desk.phones.set(desk.phones.get() + 1);
                let task = phone(lp.clone(), line, desk.clone());
                if desk.receipts.get() == 0 && desk.phones.get() == 1 {
                    say(&format!(
                        "desk: the first phone's task: its future is {} \
                         bytes, and {} more for the task",
                        size_of_val(&task),
                        executor::task_bytes()
                    ));
                }
                spawner.spawn(task);
            }
            Err(e) => {
                say(&format!("desk: accept: {e}"));
                executor::sleep(&lp, 100).await;
            }
        }
    }
}

/// One phone's whole life at the desk, as one function.
async fn phone(lp: Shared, mut line: Line, desk: Rc<Desk>) {
    while let Ok(Some(msg)) = line.message().await {
        desk.step(&lp.borrow(), "the task has a whole message");
        let receipt = match &desk.register {
            None => Ok(frame(&msg)),
            Some(file) => {
                let (file, sync) = (Arc::clone(file), desk.sync);
                executor::back_room(&lp, move || register(&file, &msg, sync))
                    .await
            }
        };
        let Ok(receipt) = receipt else { break };
        if line.write_all(&receipt).await.is_err() {
            break;
        }
        desk.receipts.set(desk.receipts.get() + 1);
        desk.step(&lp.borrow(), "the task wrote the receipt");
    }
    desk.phones.set(desk.phones.get() - 1);
    desk.step(&lp.borrow(), "the phone hung up; the task is done");
}

/// The size of one phone's future, before it is boxed as a task: what the
/// compiler keeps for every wait in `phone`, the largest at once. (The
/// desk says it when its first phone calls; the tests use this.)
pub fn phone_future_bytes() -> usize {
    let lp: Shared = Rc::new(RefCell::new(Loop::new(1, false).expect("loop")));
    let l = TcpListener::bind("127.0.0.1:0").expect("bind");
    let s = TcpStream::connect(l.local_addr().expect("addr")).expect("call");
    let line = Line::new(&lp, s).expect("line");
    let desk = Rc::new(Desk::new(&Options::default()).expect("desk"));
    size_of_val(&phone(Rc::clone(&lp), line, desk))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::echo::{GUDIYA, load_across};
    use std::net::SocketAddr;
    use std::thread;

    fn start(tasks: bool, register: Option<PathBuf>) -> SocketAddr {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let a = l.local_addr().unwrap();
        let o = Options {
            register,
            sync: false,
            ..Options::default()
        };
        thread::spawn(move || match tasks {
            true => serve_with_tasks(vec![l], o),
            false => serve_with_callbacks(vec![l], o),
        });
        a
    }

    fn register_file(name: &str) -> PathBuf {
        let pid = std::process::id();
        std::env::temp_dir().join(format!("mela-desk-{name}-{pid}"))
    }

    #[test]
    fn both_desks_give_every_receipt() {
        for tasks in [false, true] {
            let path = register_file(if tasks { "tasks" } else { "calls" });
            let a = start(tasks, Some(path.clone()));
            let line = frame(GUDIYA.as_bytes());
            let (count, held) = load_across(&[a], 40, &line);
            assert_eq!((count.connected, count.replied), (40, 40));
            drop(held);
            let reg = std::fs::read_to_string(&path).unwrap();
            assert_eq!(reg.lines().count(), 40);
            std::fs::remove_file(path).unwrap();
        }
    }

    #[test]
    fn two_messages_come_back_in_order() {
        for tasks in [false, true] {
            let path = register_file(if tasks { "otasks" } else { "ocalls" });
            let a = start(tasks, Some(path.clone()));
            crate::messages::photo_then_line(a).unwrap();
            std::fs::remove_file(path).unwrap();
        }
    }

    #[test]
    fn a_phone_task_is_small() {
        let n = phone_future_bytes();
        assert!(n > 0 && n < 1024, "{n}");
    }
}
