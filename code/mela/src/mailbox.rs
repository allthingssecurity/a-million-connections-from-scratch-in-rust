//! Chapter 15: messages between loops, one loop on each core. Every pair
//! of loops has its own lane, a queue that only one loop writes to and
//! only one loop reads from, so that no lock is ever shared by more than
//! two threads. A message is put in the lane and, if the lane was empty,
//! the receiving loop is woken through chapter 7's line (`waker.rs`), the
//! same line its back room uses. The receiver empties every lane it reads
//! on each wake-up, so one wake carries every message sent since.
//!
//! Each lane is a `Mutex<VecDeque>`, held for one push or for one swap of
//! the whole queue: a few dozen nanoseconds, and only ever between the two
//! loops of that pair. Seastar's lanes are rings of 128 places with no lock
//! at all (`smp_message_queue`, a single-producer single-consumer queue);
//! the chapter says why mela does not need one yet.

use crate::waker::WakeUp;
use std::collections::VecDeque;
use std::io;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

/// One lane: the messages from one loop to another, in the order sent.
struct Lane<T> {
    queue: Mutex<VecDeque<T>>,
}

/// The lanes between `n` loops: `n × n` of them (a loop's lane to itself
/// is never used), and each loop's wake-up line.
pub struct Mailbox<T> {
    n: usize,
    lanes: Vec<Lane<T>>,
    wakes: Vec<OnceLock<Arc<WakeUp>>>,
    sent: Vec<AtomicU64>,
    woken: Vec<AtomicU64>,
}

/// What one loop's lanes carried: messages sent to it, and the wake-ups
/// those messages cost.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Carried {
    pub messages: u64,
    pub wakes: u64,
}

impl<T: Send> Mailbox<T> {
    /// Lanes for `n` loops. Each loop gives its wake-up line with `join`
    /// before any message is sent to it.
    pub fn new(n: usize) -> Arc<Mailbox<T>> {
        Arc::new(Mailbox {
            n,
            lanes: (0..n * n)
                .map(|_| Lane {
                    queue: Mutex::new(VecDeque::new()),
                })
                .collect(),
            wakes: (0..n).map(|_| OnceLock::new()).collect(),
            sent: (0..n).map(|_| AtomicU64::new(0)).collect(),
            woken: (0..n).map(|_| AtomicU64::new(0)).collect(),
        })
    }

    pub fn loops(&self) -> usize {
        self.n
    }

    /// Loop `me` gives the line that wakes it (its loop's `wake_up`).
    pub fn join(&self, me: usize, wake: Arc<WakeUp>) {
        let _ = self.wakes[me].set(wake);
    }

    fn lane(&self, from: usize, to: usize) -> MutexGuard<'_, VecDeque<T>> {
        // A loop that panicked holding the lock left a whole queue.
        let lane = &self.lanes[from * self.n + to];
        lane.queue.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// From loop `from` to loop `to`: into their lane, and a wake-up only
    /// if the lane was empty (the receiver has not seen it yet otherwise,
    /// and will take this message with the others).
    pub fn send(&self, from: usize, to: usize, msg: T) -> io::Result<()> {
        let first = {
            let mut q = self.lane(from, to);
            q.push_back(msg);
            q.len() == 1
        };
        self.sent[to].fetch_add(1, Relaxed);
        if !first {
            return Ok(());
        }
        self.woken[to].fetch_add(1, Relaxed);
        match self.wakes[to].get() {
            Some(w) => w.wake(),
            None => Err(io::Error::other("a loop not joined yet")),
        }
    }

    /// Loop `me`, after a wake-up: every message in every lane to it,
    /// each lane emptied in one swap, oldest first within a lane.
    pub fn take(&self, me: usize, into: &mut Vec<T>) {
        for from in 0..self.n {
            if from == me {
                continue;
            }
            let got = std::mem::take(&mut *self.lane(from, me));
            into.extend(got);
        }
    }

    /// Chapter 17: messages waiting now in the lane from `from` to `to`.
    pub fn in_lane(&self, from: usize, to: usize) -> usize {
        self.lane(from, to).len()
    }

    /// Chapter 17: messages waiting now in every lane to loop `me`.
    pub fn waiting(&self, me: usize) -> usize {
        (0..self.n)
            .filter(|&from| from != me)
            .map(|from| self.in_lane(from, me))
            .sum()
    }

    /// What the lanes to loop `me` have carried so far.
    pub fn carried(&self, me: usize) -> Carried {
        Carried {
            messages: self.sent[me].load(Relaxed),
            wakes: self.woken[me].load(Relaxed),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::poller::Poller;
    use crate::waker::{How, WakeUp};
    use std::thread;

    #[test]
    fn three_messages_one_wake_up() {
        let mail = Mailbox::<u32>::new(2);
        let mut poller = Poller::new(4).unwrap();
        let w = Arc::new(WakeUp::new(&mut poller, How::best()).unwrap());
        mail.join(1, Arc::clone(&w));
        for m in [7, 8, 9] {
            mail.send(0, 1, m).unwrap();
        }
        // One lamp, lit once, for the three.
        assert_eq!(poller.wait(1000).unwrap(), 1);
        w.clear().unwrap();
        let mut got = Vec::new();
        mail.take(1, &mut got);
        assert_eq!(got, [7, 8, 9]);
        assert_eq!(
            mail.carried(1),
            Carried {
                messages: 3,
                wakes: 1
            }
        );
        // Taken: the next message wakes the loop again.
        mail.send(0, 1, 10).unwrap();
        assert_eq!(mail.carried(1).wakes, 2);
    }

    #[test]
    fn four_loops_send_to_one_and_nothing_is_lost() {
        let mail = Mailbox::<(usize, u32)>::new(4);
        let mut poller = Poller::new(4).unwrap();
        let w = Arc::new(WakeUp::new(&mut poller, How::best()).unwrap());
        mail.join(0, Arc::clone(&w));
        let senders: Vec<_> = (1..4)
            .map(|from| {
                let m = Arc::clone(&mail);
                thread::spawn(move || {
                    for k in 0..10_000 {
                        m.send(from, 0, (from, k)).unwrap();
                    }
                })
            })
            .collect();
        let mut got = Vec::new();
        while got.len() < 30_000 {
            poller.wait(1000).unwrap();
            w.clear().unwrap();
            mail.take(0, &mut got);
        }
        for s in senders {
            s.join().unwrap();
        }
        // Every message once, and in order within each lane.
        for from in 1..4 {
            let mine: Vec<u32> = got
                .iter()
                .filter(|(f, _)| *f == from)
                .map(|(_, k)| *k)
                .collect();
            assert_eq!(mine, (0..10_000).collect::<Vec<_>>());
        }
        let c = mail.carried(0);
        assert_eq!(c.messages, 30_000);
        assert!(c.wakes >= 1 && c.wakes <= 30_000);
    }
}
