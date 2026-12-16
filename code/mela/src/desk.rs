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
use crate::cores::{self, Here, Plan, Server};
use crate::echo::say;
use crate::executor::{self, Executor, Line, Listener, Shared, Spawner};
use crate::pool::{Outcome, fingerprint, register_line};
use crate::runtime::{AfterJob, Loop, READ_BYTES};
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
    /// Chapter 15: work done in the loop for every message before its
    /// receipt: the message's fingerprint, this many rounds (`--work`).
    pub work: u32,
    /// Chapter 15 (`--short-reads`): a read that returned less than the
    /// loop's buffer emptied the line, so after a receipt wait for the
    /// lamp instead of reading again to hear "not now".
    pub short_reads: bool,
}

impl Default for Options {
    fn default() -> Options {
        Options {
            register: None,
            sync: true,
            workers: 4,
            show: false,
            work: 0,
            short_reads: false,
        }
    }
}

/// What every phone shares: the register, and the desk's counts.
struct Desk {
    register: Option<Arc<File>>,
    sync: bool,
    show: bool,
    work: u32,
    short_reads: bool,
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
            work: o.work,
            short_reads: o.short_reads,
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
    /// The last read returned less than the loop's buffer: the line was
    /// empty then, and the lamp will light for anything that comes after.
    empty: bool,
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
    let empty = false;
    let p = Rc::new(RefCell::new(Phone {
        line,
        fd,
        inb,
        out,
        empty,
    }));
    on_readable(lp, Rc::clone(desk), p);
    Ok(())
}

/// 1. Something to read: read until "not now" or a whole message.
fn on_readable(lp: &mut Loop, desk: Rc<Desk>, p: Carried) {
    let fd = p.borrow().fd;
    let got = read_message(lp, &mut p.borrow_mut(), desk.short_reads);
    match got {
        Ok(Some(msg)) => to_the_back_room(lp, desk, p, msg),
        Ok(None) => {
            desk.step(lp, "read: not now; callback 1 waits for a lamp");
            let short = desk.short_reads;
            let again = move |lp: &mut Loop| {
                p.borrow_mut().empty = false; // the lamp: something new
                on_readable(lp, desk, p)
            };
            if short {
                lp.when_new_bytes(fd, Box::new(again));
            } else {
                lp.when_readable(fd, Box::new(again));
            }
        }
        Err(_) => hang_up(lp, &desk, &p),
    }
}

fn to_the_back_room(lp: &mut Loop, desk: Rc<Desk>, p: Carried, msg: Vec<u8>) {
    desk.step(lp, &format!("a whole message, {} bytes", msg.len() + 4));
    let Some(file) = desk.register.clone() else {
        let receipt = frame(&msg);
        if desk.work > 0 {
            // Chapter 15: the work stays in the loop, on its core.
            std::hint::black_box(fingerprint(&receipt, desk.work));
        }
        return after_register(lp, desk, p, Ok(receipt));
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
/// With `short`, a short read counts as "not now" without asking again.
fn read_message(
    lp: &mut Loop,
    ph: &mut Phone,
    short: bool,
) -> io::Result<Option<Vec<u8>>> {
    loop {
        if let Some(m) = ph.inb.take_message().map_err(io::Error::other)? {
            return Ok(Some(m));
        }
        if short && ph.empty {
            return Ok(None);
        }
        match lp.read(&mut ph.line, &mut ph.inb) {
            Ok(0) => return Err(ErrorKind::UnexpectedEof.into()),
            Ok(n) => ph.empty = n < READ_BYTES,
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

// --- Chapter 15: the callback desk on every core ---

/// Karan's desk, with callbacks, on `plan.loops` loops: each loop a desk
/// of its own, with its share of the phones (`cores.rs`). It serves until
/// the program stops.
pub fn serve_on_loops(plan: Plan, o: Options) -> io::Result<()> {
    cores::run(plan, move |_lp: &mut Loop, _here: &Here<()>| {
        let desk = Rc::new(Desk::new(&o)?);
        let (d1, d2) = (Rc::clone(&desk), Rc::clone(&desk));
        Ok(Server {
            welcome: Rc::new(move |lp: &mut Loop, line: TcpStream| {
                if welcome(lp, &d1, line).is_err() {
                    d1.phones.set(d1.phones.get() - 1);
                }
            }),
            note: Rc::new(|_: &mut Loop, ()| {}),
            counts: Rc::new(move || {
                (d2.phones.get() as u64, d2.receipts.get())
            }),
        })
    })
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
    fn short_reads_miss_no_message() {
        use std::io::{Read, Write};
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let a = l.local_addr().unwrap();
        let o = Options {
            short_reads: true,
            ..Options::default()
        };
        thread::spawn(move || serve_with_callbacks(vec![l], o));
        let mut line = std::net::TcpStream::connect(a).unwrap();
        let wait = Some(std::time::Duration::from_secs(5)); // a lost lamp
        line.set_read_timeout(wait).unwrap();
        let msg = frame(GUDIYA.as_bytes());
        let mut back = vec![0; msg.len()];
        // One at a time, then two at once: each comes back, none waits.
        for _ in 0..200 {
            line.write_all(&msg).unwrap();
            line.read_exact(&mut back).unwrap();
            assert_eq!(back, msg);
        }
        line.write_all(&[msg.clone(), msg.clone()].concat())
            .unwrap();
        for _ in 0..2 {
            line.read_exact(&mut back).unwrap();
            assert_eq!(back, msg);
        }
    }

    #[test]
    fn a_phone_task_is_small() {
        let n = phone_future_bytes();
        assert!(n > 0 && n < 1024, "{n}");
    }
}
