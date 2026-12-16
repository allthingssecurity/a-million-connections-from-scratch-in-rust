//! Chapter 7: the back room. A fixed number of worker threads take jobs
//! from one queue, in the order they came, do them (a write to the disk
//! and its fsync, a name lookup, a hash: work that holds a thread), and
//! put each result on a second list, the done list. The first result on
//! an empty done list wakes the loop (`waker.rs`); the loop takes them all.
//!
//! Karan's way is here too, for the chapter to measure: a new thread for
//! every job (`Workers::PerJob`), the same queue-free path to the done list.

use crate::poller::Poller;
use crate::sys::memory::resident_kib;
use crate::waker::{How, WakeUp};
use std::collections::VecDeque;
use std::fs::File;
use std::io::{self, Write};
use std::net::ToSocketAddrs;
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

/// What a job hands back: a reply's bytes, or why there is none.
pub type Outcome = io::Result<Vec<u8>>;

/// One job: what to do, and a label the loop uses to find who it was for.
pub struct Job {
    pub tag: Tag,
    pub work: Box<dyn FnOnce() -> Outcome + Send>,
}

/// Who a job is for: the phone's number and file descriptor (packed as
/// chapter 6 packed a timer's), and which of its messages.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tag {
    pub phone: u64,
    pub seq: u64,
}

/// A finished job, on the done list.
pub struct Done {
    pub tag: Tag,
    pub outcome: Outcome,
    /// Which worker did it (0 for a thread of its own).
    pub worker: usize,
    /// How long it waited in the queue, and how long it took.
    pub waited: Duration,
    pub took: Duration,
}

/// How many threads (`--workers N`, or Karan's `--thread-per-job`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Workers {
    Fixed(usize),
    PerJob,
}

struct State {
    jobs: VecDeque<(Job, Instant)>,
    done: Vec<Done>,
    running: usize,
    /// Threads alive now, and the most there have been.
    threads: usize,
    threads_most: usize,
    stop: bool,
}

struct Shared {
    state: Mutex<State>,
    /// Where idle workers sleep until a job comes (Rust's `Condvar`).
    has_jobs: Condvar,
    wake: Arc<WakeUp>,
    show: bool,
}

pub struct Pool {
    shared: Arc<Shared>,
    workers: Workers,
    threads: Vec<JoinHandle<()>>,
}

impl Pool {
    /// Starts the workers now, all of them, as libuv does.
    pub fn new(workers: Workers, wake: Arc<WakeUp>, show: bool) -> Pool {
        let shared = Arc::new(Shared {
            state: Mutex::new(State {
                jobs: VecDeque::new(),
                done: Vec::new(),
                running: 0,
                threads: 0,
                threads_most: 0,
                stop: false,
            }),
            has_jobs: Condvar::new(),
            wake,
            show,
        });
        let mut threads = Vec::new();
        if let Workers::Fixed(n) = workers {
            for k in 1..=n {
                let s = Arc::clone(&shared);
                s.lock().threads += 1;
                threads.push(thread::spawn(move || worker(&s, k)));
            }
            let mut st = shared.lock();
            st.threads_most = st.threads;
        }
        Pool {
            shared,
            workers,
            threads,
        }
    }

    pub fn workers(&self) -> Workers {
        self.workers
    }

    /// Hands a job to the back room. With a fixed pool it joins the queue
    /// and one sleeping worker is woken; Karan's way starts a thread for it,
    /// which can fail (the error is the kernel's: no more threads).
    pub fn submit(&self, job: Job) -> io::Result<()> {
        let at = Instant::now();
        if self.workers == Workers::PerJob {
            let s = Arc::clone(&self.shared);
            {
                let mut st = s.lock();
                st.threads += 1;
                st.running += 1;
                st.threads_most = st.threads_most.max(st.threads);
            }
            let started = thread::Builder::new()
                .spawn(move || {
                    run(&s, job, at, 0);
                    s.lock().threads -= 1;
                })
                .map(|_| ());
            if started.is_err() {
                let mut st = self.shared.lock();
                (st.threads, st.running) = (st.threads - 1, st.running - 1);
            }
            return started;
        }
        let mut st = self.shared.lock();
        st.jobs.push_back((job, at));
        self.shared.has_jobs.notify_one();
        Ok(())
    }

    /// The loop, after a wake-up: every finished job, in the order they
    /// finished.
    pub fn take_done(&self, into: &mut Vec<Done>) {
        into.append(&mut self.shared.lock().done);
    }

    /// Jobs waiting for a worker (not yet started).
    pub fn queued(&self) -> usize {
        self.shared.lock().jobs.len()
    }

    /// Jobs a worker is doing now.
    pub fn running(&self) -> usize {
        self.shared.lock().running
    }

    /// Threads alive now, and the most there have been.
    pub fn threads(&self) -> (usize, usize) {
        let st = self.shared.lock();
        (st.threads, st.threads_most)
    }
}

impl Drop for Pool {
    fn drop(&mut self) {
        self.shared.lock().stop = true;
        self.shared.has_jobs.notify_all();
        for t in self.threads.drain(..) {
            let _ = t.join();
        }
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        // A worker that panicked mid-job leaves the lists as they were.
        self.state.lock().unwrap_or_else(|e| e.into_inner())
    }
}

/// One worker: sleep until there is a job, take the oldest, do it, put
/// the result on the done list, and wake the loop if the list was empty.
fn worker(s: &Shared, k: usize) {
    loop {
        let (job, at) = {
            let mut st = s.lock();
            loop {
                if let Some(next) = st.jobs.pop_front() {
                    st.running += 1;
                    break next;
                }
                if st.stop {
                    st.threads -= 1;
                    return;
                }
                st = s.has_jobs.wait(st).unwrap_or_else(|e| e.into_inner());
            }
        };
        run(s, job, at, k);
    }
}

/// Does one job and reports it. Only the first result on an empty done
/// list wakes the loop: the loop takes the whole list on one wake-up.
fn run(s: &Shared, job: Job, at: Instant, k: usize) {
    let started = Instant::now();
    let outcome = (job.work)();
    let took = started.elapsed();
    if s.show {
        let who = if k == 0 {
            "a thread of its own".to_string()
        } else {
            format!("worker {k}")
        };
        crate::echo::say(&format!(
            "  back room: {who} did the job for message {} of phone {} in \
             {:.3} ms",
            job.tag.seq + 1,
            job.tag.phone >> 32,
            took.as_secs_f64() * 1000.0
        ));
    }
    let first = {
        let mut st = s.lock();
        st.running -= 1;
        st.done.push(Done {
            tag: job.tag,
            outcome,
            worker: k,
            waited: started - at,
            took,
        });
        st.done.len() == 1
    };
    if first {
        let _ = s.wake.wake();
    }
}

// --- the jobs that block, and Chetan's measurement of them ---

/// How many times `--hash` runs over a message. Chosen so that Gudiya's
/// photo takes a few milliseconds of one core, about what one register
/// line took on the disk (chapter 6).
pub const HASH_ROUNDS: u32 = 160;

/// A fingerprint of `bytes`: FNV-1a, 64 bits, run `rounds` times over
/// them. It stands in for work that keeps a core busy (making a small
/// copy of a photo, checking a password); each byte costs a multiply
/// that waits for the one before, so the time grows with the bytes.
pub fn fingerprint(bytes: &[u8], rounds: u32) -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325; // FNV-1a's starting value
    for _ in 0..rounds {
        for &b in bytes {
            h ^= b as u64;
            h = h.wrapping_mul(0x0100_0000_01b3); // FNV's 64-bit prime
        }
    }
    h
}

/// One line in the register: the message and its newline in ONE write,
/// so that lines written by several workers never mix (the file is opened
/// to append), then `sync_all`, which returns when the bytes are on the
/// disk: fsync(2) on Linux, fcntl(F_FULLFSYNC) on the Mac.
pub fn register_line(file: &File, body: &[u8]) -> io::Result<()> {
    let mut line = body.to_vec();
    if line.last() != Some(&b'\n') {
        line.push(b'\n');
    }
    let mut f = file;
    f.write_all(&line)?;
    file.sync_all()
}

/// The kinds of blocking work `mela jobs` measures.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// One register line (Gudiya's announcement, 88 bytes) and its fsync.
    Fsync,
    /// Reading a file of 1 MiB, whole.
    Read,
    /// Looking up a name that does not exist, under `.example`.
    Lookup,
    /// The fingerprint of Gudiya's photo, `HASH_ROUNDS` times over.
    Hash,
}

impl Kind {
    pub fn parse(s: &str) -> Option<Kind> {
        match s {
            "fsync" => Some(Kind::Fsync),
            "read" => Some(Kind::Read),
            "lookup" => Some(Kind::Lookup),
            "hash" => Some(Kind::Hash),
            _ => None,
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            Kind::Fsync => "fsync",
            Kind::Read => "read",
            Kind::Lookup => "lookup",
            Kind::Hash => "hash",
        }
    }

    pub fn what(&self) -> String {
        match self {
            Kind::Fsync => "write one register line (88 bytes) and wait until \
                            it is on the disk (sync_all)"
                .into(),
            Kind::Read => "read a file of 1 MiB, whole".into(),
            Kind::Lookup => "look up a name that does not exist, \
                             phone-N.sangampur.example (getaddrinfo)"
                .into(),
            Kind::Hash => format!(
                "hash Gudiya's photo (30,720 bytes) {HASH_ROUNDS} times over"
            ),
        }
    }
}

/// What one run of `mela jobs` saw.
pub struct JobsRun {
    /// How long each job took (in a worker, or in the loop's thread).
    pub took: Vec<Duration>,
    /// How long each waited in the queue for a worker.
    pub waited: Vec<Duration>,
    /// From handed over to its result in the loop's hands.
    pub back: Vec<Duration>,
    /// All of them, from the first handed over to the last result.
    pub total: Duration,
    /// Wake-ups of the loop with results.
    pub wakeups: u64,
    /// Threads at the most, the loop's own included.
    pub threads_most: usize,
    /// Resident memory before, and the most seen while it ran (KiB).
    pub resident: (u64, u64),
    /// Jobs that could not be started (Karan's way: no more threads).
    pub refused: usize,
    pub first_error: Option<String>,
}

/// Chetan's measurement: `jobs` jobs of one kind, all handed over at
/// once, done by the loop's own thread (`who` None), by a pool, or by a
/// thread each; the loop waits for the results as mela's server does.
pub fn measure_jobs(
    kind: Kind,
    who: Option<Workers>,
    jobs: usize,
    file: &Path,
    how: How,
) -> io::Result<JobsRun> {
    let photo = Arc::new(crate::echo::photo());
    let line = crate::echo::GUDIYA.as_bytes();
    let reg = match kind {
        Kind::Read => {
            std::fs::write(file, vec![7u8; 1 << 20])?;
            None
        }
        Kind::Fsync => Some(Arc::new(
            File::options()
                .create(true)
                .truncate(true)
                .write(true)
                .open(file)?,
        )),
        _ => None,
    };
    let path = file.to_path_buf();
    let stamp = std::process::id();
    let make = |k: usize| -> Box<dyn FnOnce() -> Outcome + Send> {
        let (reg, photo, path) =
            (reg.clone(), Arc::clone(&photo), path.clone());
        match kind {
            Kind::Fsync => Box::new(move || {
                register_line(reg.as_ref().expect("opened"), line)?;
                Ok(Vec::new())
            }),
            Kind::Read => {
                Box::new(move || std::fs::read(&path).map(|b| vec![b[0]]))
            }
            Kind::Lookup => Box::new(move || {
                let name = format!("phone-{k}-{stamp}.sangampur.example");
                // A name under .example never exists (RFC 2606): the answer
                // is "no such name", after however long the asking takes.
                match (name.as_str(), 80).to_socket_addrs() {
                    Ok(_) => Ok(vec![1]),
                    Err(_) => Ok(vec![0]),
                }
            }),
            Kind::Hash => Box::new(move || {
                Ok(fingerprint(&photo, HASH_ROUNDS).to_be_bytes().to_vec())
            }),
        }
    };
    let before = resident_kib().unwrap_or(0);
    let mut run = JobsRun {
        took: Vec::with_capacity(jobs),
        waited: Vec::with_capacity(jobs),
        back: Vec::with_capacity(jobs),
        total: Duration::ZERO,
        wakeups: 0,
        threads_most: 1,
        resident: (before, before),
        refused: 0,
        first_error: None,
    };
    let start = Instant::now();
    let Some(who) = who else {
        // The loop's own thread, one job after another: chapter 6's way.
        for k in 0..jobs {
            let t = Instant::now();
            make(k)()?;
            run.took.push(t.elapsed());
            run.back.push(t.elapsed());
        }
        run.total = start.elapsed();
        run.resident.1 = run.resident.1.max(resident_kib().unwrap_or(0));
        return Ok(run);
    };
    let mut poller = Poller::new(16)?;
    let wake = Arc::new(WakeUp::new(&mut poller, how)?);
    let pool = Pool::new(who, Arc::clone(&wake), false);
    let mut handed = Vec::with_capacity(jobs);
    for k in 0..jobs {
        let job = Job {
            tag: Tag {
                phone: 0,
                seq: k as u64,
            },
            work: make(k),
        };
        handed.push(Instant::now());
        if let Err(e) = pool.submit(job) {
            run.refused += 1;
            run.first_error.get_or_insert(e.to_string());
        }
    }
    let mut done = Vec::new();
    let mut got = 0;
    while got + run.refused < jobs {
        poller.wait(-1)?;
        wake.clear()?;
        run.wakeups += 1;
        pool.take_done(&mut done);
        let now = Instant::now();
        for d in done.drain(..) {
            d.outcome?;
            run.took.push(d.took);
            run.waited.push(d.waited);
            run.back.push(now - handed[d.tag.seq as usize]);
            got += 1;
        }
        run.resident.1 = run.resident.1.max(resident_kib().unwrap_or(0));
    }
    run.total = start.elapsed();
    run.threads_most = 1 + pool.threads().1;
    drop(pool);
    Ok(run)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::poller::Poller;
    use crate::waker::How;

    fn job(seq: u64, ms: u64) -> Job {
        Job {
            tag: Tag { phone: 1, seq },
            work: Box::new(move || {
                thread::sleep(Duration::from_millis(ms));
                Ok(seq.to_be_bytes().to_vec())
            }),
        }
    }

    /// Waits on the poller until `n` results are in, as the loop does.
    fn collect(
        poller: &mut Poller,
        w: &WakeUp,
        pool: &Pool,
        n: usize,
    ) -> Vec<Done> {
        let mut done = Vec::new();
        while done.len() < n {
            assert!(poller.wait(5000).unwrap() >= 1, "no wake-up in 5 s");
            w.clear().unwrap();
            pool.take_done(&mut done);
        }
        done
    }

    #[test]
    fn four_workers_twelve_jobs_of_20_ms() {
        let mut poller = Poller::new(8).unwrap();
        let w = Arc::new(WakeUp::new(&mut poller, How::Pipe).unwrap());
        let pool = Pool::new(Workers::Fixed(4), Arc::clone(&w), false);
        let t = Instant::now();
        for seq in 0..12 {
            pool.submit(job(seq, 20)).unwrap();
        }
        let done = collect(&mut poller, &w, &pool, 12);
        // 12 jobs, 4 at a time: 3 rounds of 20 ms, not 12.
        let ms = t.elapsed().as_millis();
        assert!((60..200).contains(&ms), "{ms} ms");
        assert_eq!(pool.threads(), (4, 4));
        assert!(done.iter().all(|d| d.outcome.is_ok()));
    }

    #[test]
    fn a_short_job_can_finish_before_a_long_one() {
        let mut poller = Poller::new(8).unwrap();
        let w = Arc::new(WakeUp::new(&mut poller, How::best()).unwrap());
        let pool = Pool::new(Workers::Fixed(2), Arc::clone(&w), false);
        pool.submit(job(1, 200)).unwrap();
        pool.submit(job(2, 1)).unwrap();
        let done = collect(&mut poller, &w, &pool, 2);
        let order: Vec<u64> = done.iter().map(|d| d.tag.seq).collect();
        assert_eq!(order, [2, 1]);
    }

    #[test]
    fn the_fingerprint_of_ghat_is_fnv_1a() {
        // FNV-1a of "ghat", one round, worked by hand in byhand.py too.
        assert_eq!(fingerprint(b"ghat", 1), 0xc84f_a572_273c_02df);
        assert_ne!(fingerprint(b"ghat", 2), fingerprint(b"ghat", 1));
    }

    #[test]
    fn register_lines_from_four_workers_never_mix() {
        let path = std::env::temp_dir()
            .join(format!("mela-pool-test-{}", std::process::id()));
        let run = measure_jobs(
            Kind::Fsync,
            Some(Workers::Fixed(4)),
            40,
            &path,
            How::Pipe,
        )
        .unwrap();
        assert_eq!(run.took.len(), 40);
        let text = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_file(&path).unwrap();
        assert_eq!(text.lines().count(), 40);
        assert!(
            text.lines()
                .all(|l| format!("{l}\n") == crate::echo::GUDIYA)
        );
    }

    #[test]
    fn karan_a_thread_per_job() {
        let mut poller = Poller::new(8).unwrap();
        let w = Arc::new(WakeUp::new(&mut poller, How::best()).unwrap());
        let pool = Pool::new(Workers::PerJob, Arc::clone(&w), false);
        for seq in 0..20 {
            pool.submit(job(seq, 100)).unwrap();
        }
        let done = collect(&mut poller, &w, &pool, 20);
        assert_eq!(done.len(), 20);
        assert_eq!(pool.threads().1, 20); // twenty at once, one per job
    }
}
