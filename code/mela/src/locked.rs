//! Chapter 15: Karan's way to use every core for the database: one table
//! for every loop, behind one lock. Each loop takes its phones as the
//! shards do, and keeps a commit log of its own with group commit (the
//! same log entries as `store/log.rs`, synced in its own back room), but
//! every row goes into one sorted map that all the loops share, a
//! `BTreeMap` inside a `Mutex`. Every read and every write takes the lock.
//!
//! It is a measurement, not a store: the map stays in memory (no
//! SSTables, no compaction), which spares it work the shards do. On a
//! restart it reads every loop's log back, one loop after another; the
//! logs do not say which of two writes to the same id, from two loops,
//! came last.

use crate::runtime::Loop;
use crate::store::log::{self, Files, Sync, Value};
use crate::store::{self, Then, job};
use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::io;
use std::ops::RangeInclusive;
use std::path::Path;
use std::rc::Rc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard};

/// The one table, and how often a loop found its lock taken.
pub struct Shared {
    rows: Mutex<BTreeMap<i64, Value>>,
    /// Times the lock was taken, and of those, the times it was held by
    /// another loop at that moment (the loop had to wait).
    pub takes: AtomicU64,
    pub waits: AtomicU64,
}

impl Shared {
    /// The table, with every loop's commit log in `dir` (`loop-0`,
    /// `loop-1`, ...) read back into it.
    pub fn open(dir: &Path, loops: usize) -> io::Result<(Arc<Shared>, usize)> {
        let mut rows = BTreeMap::new();
        let mut replayed = 0;
        for k in 0..loops {
            let d = dir.join(format!("loop-{k}"));
            std::fs::create_dir_all(&d)?;
            for s in log::segments(&d)? {
                let r = log::replay_segment(&d, s)?;
                replayed += r.rows.len();
                rows.extend(r.rows);
            }
        }
        let shared = Shared {
            rows: Mutex::new(rows),
            takes: AtomicU64::new(0),
            waits: AtomicU64::new(0),
        };
        Ok((Arc::new(shared), replayed))
    }

    /// Takes the lock, counting a wait when another loop holds it.
    fn lock(&self) -> MutexGuard<'_, BTreeMap<i64, Value>> {
        self.takes.fetch_add(1, Relaxed);
        match self.rows.try_lock() {
            Ok(g) => g,
            Err(_) => {
                self.waits.fetch_add(1, Relaxed);
                self.rows.lock().unwrap_or_else(|e| e.into_inner())
            }
        }
    }
}

/// A write waiting for its loop's next sync.
struct Pending {
    id: i64,
    value: Value,
    bytes: Vec<u8>,
    then: Then<()>,
}

/// One loop's door to the shared table: its own log, its own group.
pub struct Table {
    shared: Arc<Shared>,
    files: Arc<Mutex<Files>>,
    waiting: RefCell<Vec<Pending>>,
    logging: Cell<bool>,
    counts: Cell<store::Counts>,
}

impl Table {
    pub fn new(shared: Arc<Shared>, dir: &Path, sync: Sync) -> Rc<Table> {
        Rc::new(Table {
            shared,
            files: Arc::new(Mutex::new(Files::new(dir, sync, false))),
            waiting: RefCell::new(Vec::new()),
            logging: Cell::new(false),
            counts: Cell::new(store::Counts::default()),
        })
    }

    pub fn counts(&self) -> store::Counts {
        self.counts.get()
    }

    /// The write goes to this loop's log; after the sync, into the shared
    /// table, under the lock; then the answer.
    pub fn put(
        self: &Rc<Table>,
        lp: &mut Loop,
        id: i64,
        value: Value,
        then: Then<()>,
    ) {
        let bytes = log::entry(id, &value);
        self.waiting.borrow_mut().push(Pending {
            id,
            value,
            bytes,
            then,
        });
        self.log_work(lp);
    }

    /// Group commit, as chapter 11's store does it: every write waiting
    /// goes to the log in one job, with one sync.
    fn log_work(self: &Rc<Table>, lp: &mut Loop) {
        if self.logging.get() || self.waiting.borrow().is_empty() {
            return;
        }
        self.logging.set(true);
        let batch = std::mem::take(&mut *self.waiting.borrow_mut());
        let bytes: Vec<u8> =
            batch.iter().flat_map(|p| p.bytes.clone()).collect();
        let files = Arc::clone(&self.files);
        let me = Rc::clone(self);
        job(
            lp,
            move || {
                let mut f = files.lock().unwrap_or_else(|e| e.into_inner());
                f.append(1, &bytes)?;
                f.sync()
            },
            move |lp, r| me.logged(lp, batch, r),
        );
    }

    fn logged(
        self: &Rc<Table>,
        lp: &mut Loop,
        batch: Vec<Pending>,
        r: io::Result<u32>,
    ) {
        self.logging.set(false);
        let n = batch.len() as u64;
        let mut answers = Vec::with_capacity(batch.len());
        if r.is_ok() {
            let mut rows = self.shared.lock();
            for p in batch {
                rows.insert(p.id, p.value);
                answers.push(p.then);
            }
            drop(rows);
            let mut c = self.counts.get();
            c.writes += n;
            c.syncs += 1;
            c.synced_writes += n;
            self.counts.set(c);
        } else {
            answers.extend(batch.into_iter().map(|p| p.then));
        }
        let why = r.as_ref().err().map(|e| e.to_string());
        for then in answers {
            match &why {
                None => then(lp, Ok(())),
                Some(w) => then(lp, Err(io::Error::other(w.clone()))),
            }
        }
        self.log_work(lp);
    }

    /// The row `id`, read under the lock.
    pub fn get(&self, lp: &mut Loop, id: i64, then: Then<Option<String>>) {
        let v = self.shared.lock().get(&id).cloned().flatten();
        then(lp, Ok(v))
    }

    /// The rows with ids in `range`, copied out under the lock.
    pub fn scan(
        &self,
        lp: &mut Loop,
        range: RangeInclusive<i64>,
        then: Then<Vec<(i64, String)>>,
    ) {
        let rows: Vec<(i64, String)> = self
            .shared
            .lock()
            .range(range)
            .filter_map(|(id, v)| v.clone().map(|t| (*id, t)))
            .collect();
        then(lp, Ok(rows))
    }

    /// Rows in the shared table (for the report).
    pub fn rows(&self) -> usize {
        self.shared.lock().len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::thread;

    #[test]
    fn four_threads_one_table() {
        let dir = std::env::temp_dir()
            .join(format!("mela-locked-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let (shared, replayed) = Shared::open(&dir, 4).unwrap();
        assert_eq!(replayed, 0);
        let threads: Vec<_> = (0..4)
            .map(|k| {
                let (s, d) =
                    (Arc::clone(&shared), dir.join(format!("loop-{k}")));
                thread::spawn(move || {
                    let mut lp = Loop::new(1, false).unwrap();
                    let t = Table::new(s, &d, Sync::Plain);
                    let done = Rc::new(Cell::new(0));
                    for i in 0..100 {
                        let d2 = Rc::clone(&done);
                        let id = k * 1000 + i;
                        let v = Some(format!("notice {id}"));
                        t.put(
                            &mut lp,
                            id,
                            v,
                            Box::new(move |_, r| {
                                r.unwrap();
                                d2.set(d2.get() + 1)
                            }),
                        );
                    }
                    while done.get() < 100 {
                        lp.turn(true).unwrap();
                    }
                })
            })
            .collect();
        for t in threads {
            t.join().unwrap();
        }
        assert_eq!(shared.lock().len(), 400);
        // Read back from the four logs alone.
        let (again, replayed) = Shared::open(&dir, 4).unwrap();
        assert_eq!(replayed, 400);
        assert_eq!(
            again.lock().get(&3042).cloned().flatten().as_deref(),
            Some("notice 3042")
        );
        std::fs::remove_dir_all(dir).unwrap();
    }
}
