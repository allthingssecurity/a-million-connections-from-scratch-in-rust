//! Chapter 11: the table store, built the way ScyllaDB and Cassandra build
//! theirs (and Bigtable before them, 2006, §5.3), on mela's one loop:
//!
//! - every write is appended to the **commit log** (`log.rs`) and synced
//!   to the disk in the back room, many writes to one sync (group commit);
//! - then it goes into the **memtable**, a sorted map in memory;
//! - a full memtable is written out, in the back room, as an **SSTable**
//!   (`table.rs`), a sorted file that never changes, and its commit log
//!   segments are deleted;
//! - a read looks in the memtable first, then in the SSTables, newest
//!   first; a delete is a row too, a **tombstone**, that hides older rows;
//! - when four SSTables have piled up, a **compaction** merges them into
//!   one, in the back room.
//!
//! The loop's thread does every step but the file work: it never opens,
//! writes, syncs or reads a file while it serves.

pub mod log;
pub mod table;

use crate::echo::say;
use crate::runtime::Loop;
use crate::timer::Ms;
use log::{Files, Sync, Value};
use std::cell::RefCell;
use std::collections::{BTreeMap, VecDeque};
use std::fs;
use std::io;
use std::ops::RangeInclusive;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use table::Table;

/// When a write is answered.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Commit {
    /// One write, one sync, then the answer; the next write waits.
    Each,
    /// Every write that arrived while the last sync ran: one write to the
    /// log, one sync, then all their answers (group commit).
    Group,
    /// The answer at once; the log is written as soon as it can be, and
    /// synced every so many ms (ScyllaDB's and Cassandra's default,
    /// `commitlog_sync: periodic`, every 10,000 ms).
    Periodic(Ms),
}

#[derive(Clone, Debug)]
pub struct Options {
    pub dir: PathBuf,
    pub commit: Commit,
    /// A memtable is full when its rows took this many bytes in the log.
    pub memtable_bytes: usize,
    /// Compact when this many SSTables have piled up.
    pub compact_at: usize,
    pub sync: Sync,
    /// Keep the crash test's note of what was synced (`log.rs`).
    pub witness: bool,
    pub show: bool,
}

/// What the store has done, for the server's report.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Counts {
    pub writes: u64,
    /// Log jobs that ended in a sync, and the writes they carried.
    pub syncs: u64,
    pub synced_writes: u64,
    pub flushes: u64,
    pub compactions: u64,
    pub reads_in_memory: u64,
    pub reads_from_tables: u64,
    pub rows_in_memory: usize,
    pub tables: usize,
}

/// What `open` found on the disk.
#[derive(Debug, Default)]
pub struct Opened {
    pub tables: usize,
    pub table_rows: u64,
    pub replaced: usize,
    pub segments_skipped: usize,
    pub segments_replayed: usize,
    pub rows_replayed: usize,
    pub torn_bytes: usize,
}

/// A callback for a store operation's result, on the loop's thread.
pub type Then<T> = Box<dyn FnOnce(&mut Loop, io::Result<T>)>;

/// A write on its way to the log.
struct Pending {
    segment: u64,
    id: i64,
    value: Value,
    bytes: Vec<u8>,
    /// None once answered (periodic mode answers at once).
    then: Option<Then<()>>,
}

struct Memtable {
    rows: BTreeMap<i64, Value>,
    bytes: usize,
    segment: u64,
}

impl Memtable {
    fn new(segment: u64) -> Memtable {
        Memtable {
            rows: BTreeMap::new(),
            bytes: 0,
            segment,
        }
    }
}

/// A full memtable, read-only, waiting to become an SSTable.
struct Frozen {
    rows: BTreeMap<i64, Value>,
    segment: u64,
}

struct Inner {
    opts: Options,
    memtable: Memtable,
    /// Full memtables, oldest first, until their SSTables are written.
    frozen: VecDeque<Arc<Frozen>>,
    /// The SSTables, newest first.
    tables: Vec<Arc<Table>>,
    next_generation: u64,
    files: Arc<Mutex<Files>>,
    waiting: Vec<Pending>,
    /// The oldest segment the log job in the back room is writing, if one
    /// is: one log job at a time keeps the log in order.
    log_job: Option<u64>,
    want_sync: bool,
    /// A flush or a compaction is in the back room (one at a time).
    table_job: bool,
    /// After a failed sync nothing more is written (the kernel may have
    /// dropped the bytes it could not write).
    broken: Option<String>,
    counts: Counts,
}

/// The store, shared by every line's callbacks on the loop's thread.
pub struct Store {
    inner: RefCell<Inner>,
}

/// Hands `work` to the back room and calls `then` with its result on the
/// loop's thread. The pool carries bytes; a result of any other kind waits
/// in a one-place mailbox that the worker fills and the callback empties.
pub(crate) fn job<T: Send + 'static>(
    lp: &mut Loop,
    work: impl FnOnce() -> io::Result<T> + Send + 'static,
    then: impl FnOnce(&mut Loop, io::Result<T>) + 'static,
) {
    let mailbox = Arc::new(Mutex::new(None));
    let put = Arc::clone(&mailbox);
    let submitted = lp.back_room(
        Box::new(move || {
            let r = work();
            *put.lock().unwrap_or_else(|e| e.into_inner()) = Some(r);
            Ok(Vec::new())
        }),
        Box::new(move |lp, _| {
            let r = mailbox.lock().unwrap_or_else(|e| e.into_inner()).take();
            then(lp, r.unwrap_or_else(|| Err(io::Error::other("lost job"))));
        }),
    );
    if let Err(e) = submitted {
        say(&format!("store: the back room refused a job: {e}"));
    }
}

impl Store {
    /// Opens the store in `opts.dir`: the SSTables, then the commit log
    /// segments they do not hold yet, replayed into the memtable. This
    /// runs before the server takes its first phone, so it reads the
    /// files itself.
    pub fn open(opts: Options) -> io::Result<(Rc<Store>, Opened)> {
        let dir = opts.dir.clone();
        fs::create_dir_all(&dir)?;
        let mut found = Opened::default();
        for e in fs::read_dir(&dir)? {
            let p = e?.path();
            if p.extension().is_some_and(|x| x == "tmp") {
                fs::remove_file(p)?; // a table or a note cut off mid-write
            }
        }
        let mut tables = Vec::new();
        for g in table::generations(&dir)? {
            tables.push(table::open(&dir, g)?);
        }
        // A compaction's inputs that its output says it replaces.
        let replaced: Vec<u64> =
            tables.iter().flat_map(|t| t.replaces.clone()).collect();
        tables.retain(|t| {
            let gone = replaced.contains(&t.generation);
            if gone {
                let _ = fs::remove_file(table::path(&dir, t.generation));
                found.replaced += 1;
            }
            !gone
        });
        tables.reverse(); // newest first
        found.tables = tables.len();
        found.table_rows = tables.iter().map(|t| t.rows).sum();
        let upto = tables.iter().map(|t| t.log_upto).max().unwrap_or(0);
        let mut last = upto;
        let mut rows = BTreeMap::new();
        let mut bytes = 0;
        for s in log::segments(&dir)? {
            last = last.max(s);
            if s <= upto {
                fs::remove_file(log::segment_path(&dir, s))?;
                found.segments_skipped += 1;
                continue;
            }
            let r = log::replay_segment(&dir, s)?;
            found.segments_replayed += 1;
            found.rows_replayed += r.rows.len();
            found.torn_bytes += r.torn;
            bytes += r.good;
            rows.extend(r.rows);
        }
        let next_generation = tables.first().map_or(0, |t| t.generation) + 1;
        let files = Files::new(&dir, opts.sync, opts.witness);
        let store = Store {
            inner: RefCell::new(Inner {
                memtable: Memtable {
                    rows,
                    bytes,
                    segment: last + 1,
                },
                frozen: VecDeque::new(),
                tables: tables.into_iter().map(Arc::new).collect(),
                next_generation,
                files: Arc::new(Mutex::new(files)),
                waiting: Vec::new(),
                log_job: None,
                want_sync: false,
                table_job: false,
                broken: None,
                counts: Counts::default(),
                opts,
            }),
        };
        Ok((Rc::new(store), found))
    }

    /// Starts the store's own work on the loop: the periodic sync's alarm,
    /// and a flush if the replayed memtable is already full.
    pub fn start(self: &Rc<Store>, lp: &mut Loop) {
        if let Commit::Periodic(ms) = self.inner.borrow().opts.commit {
            self.every(lp, ms);
        }
        self.freeze_if_full();
        self.tables_work(lp);
    }

    fn every(self: &Rc<Store>, lp: &mut Loop, ms: Ms) {
        let me = Rc::clone(self);
        lp.after(
            ms,
            Box::new(move |lp| {
                me.inner.borrow_mut().want_sync = true;
                me.log_work(lp);
                me.every(lp, ms);
            }),
        );
    }

    pub fn counts(&self) -> Counts {
        let i = self.inner.borrow();
        let mut c = i.counts;
        c.rows_in_memory = i.memtable.rows.len()
            + i.frozen.iter().map(|f| f.rows.len()).sum::<usize>();
        c.tables = i.tables.len();
        c
    }

    /// Chapter 15: how many rows in memory (the memtable and the frozen
    /// ones) have an id for which `mine` says no: after a shard replays
    /// its commit log, rows that belong to another shard.
    pub fn in_memory_not(&self, mine: impl Fn(i64) -> bool) -> usize {
        let i = self.inner.borrow();
        let all = i.frozen.iter().map(|f| &f.rows).chain([&i.memtable.rows]);
        all.flat_map(|rows| rows.keys())
            .filter(|id| !mine(**id))
            .count()
    }

    fn show(&self, what: &str) {
        if self.inner.borrow().opts.show {
            say(&format!("store: {what}"));
        }
    }

    // --- writes ---

    /// Stores `value` under `id` (`None`: deletes it), and calls `then`
    /// when the write is as safe as the commit mode makes it.
    pub fn put(
        self: &Rc<Store>,
        lp: &mut Loop,
        id: i64,
        value: Value,
        then: Then<()>,
    ) {
        let broken = self.inner.borrow().broken.clone();
        if let Some(why) = broken {
            return then(lp, Err(io::Error::other(why)));
        }
        let bytes = log::entry(id, &value);
        let answer_now = {
            let mut i = self.inner.borrow_mut();
            let segment = i.memtable.segment;
            if let Commit::Periodic(_) = i.opts.commit {
                // Into the memtable now, answered now, logged soon.
                i.apply(id, value.clone(), bytes.len());
                i.waiting.push(Pending {
                    segment,
                    id,
                    value,
                    bytes,
                    then: None,
                });
                Some(then)
            } else {
                i.waiting.push(Pending {
                    segment,
                    id,
                    value,
                    bytes,
                    then: Some(then),
                });
                None
            }
        };
        if let Some(then) = answer_now {
            self.freeze_if_full();
            self.tables_work(lp);
            self.log_work(lp);
            return then(lp, Ok(()));
        }
        self.log_work(lp);
    }

    /// Starts the next log job, if none is in the back room and there is
    /// something to write or a sync is due.
    fn log_work(self: &Rc<Store>, lp: &mut Loop) {
        let (batch, sync, files, chunks) = {
            let mut i = self.inner.borrow_mut();
            if i.log_job.is_some() || i.broken.is_some() {
                return;
            }
            let periodic = matches!(i.opts.commit, Commit::Periodic(_));
            let (batch, sync) = match i.opts.commit {
                Commit::Each if !i.waiting.is_empty() => {
                    (vec![i.waiting.remove(0)], true)
                }
                Commit::Group if !i.waiting.is_empty() => {
                    (std::mem::take(&mut i.waiting), true)
                }
                Commit::Each | Commit::Group => return,
                Commit::Periodic(_) => {
                    let sync = std::mem::take(&mut i.want_sync);
                    if i.waiting.is_empty() && !sync {
                        return;
                    }
                    (std::mem::take(&mut i.waiting), sync)
                }
            };
            // In the sync modes a write is applied after its sync, so it
            // goes to the segment of the memtable it will be applied to,
            // today's. In periodic mode it was applied already, to the
            // memtable of its own segment.
            let today = i.memtable.segment;
            let mut chunks: Vec<(u64, Vec<u8>)> = Vec::new();
            for p in &batch {
                let s = if periodic { p.segment } else { today };
                match chunks.last_mut() {
                    Some((k, b)) if *k == s => b.extend_from_slice(&p.bytes),
                    _ => chunks.push((s, p.bytes.clone())),
                }
            }
            i.log_job = Some(chunks.first().map_or(today, |c| c.0));
            (batch, sync, Arc::clone(&i.files), chunks)
        };
        let n = batch.len();
        let size: usize = chunks.iter().map(|c| c.1.len()).sum();
        let me = Rc::clone(self);
        job(
            lp,
            move || {
                let mut f = files.lock().unwrap_or_else(|e| e.into_inner());
                for (s, bytes) in &chunks {
                    f.append(*s, bytes)?;
                }
                if sync { f.sync() } else { Ok(0) }
            },
            move |lp, r| me.logged(lp, batch, n, size, sync, r),
        );
    }

    fn periodic(&self) -> bool {
        matches!(self.inner.borrow().opts.commit, Commit::Periodic(_))
    }

    /// A log job is back: apply its writes (sync modes), freeze a full memtable
    /// so the next write goes to the new segment, answer, start the next job.
    fn logged(
        self: &Rc<Store>,
        lp: &mut Loop,
        batch: Vec<Pending>,
        n: usize,
        size: usize,
        sync: bool,
        r: io::Result<u32>,
    ) {
        let periodic = self.periodic();
        let mut answers = Vec::new();
        {
            let mut i = self.inner.borrow_mut();
            i.log_job = None;
            if let Err(e) = &r {
                i.broken = Some(format!("the commit log failed: {e}"));
            } else if sync {
                i.counts.syncs += 1;
                i.counts.synced_writes += n as u64;
            }
            for p in batch {
                if r.is_ok() && !periodic {
                    let len = p.bytes.len();
                    i.apply(p.id, p.value, len);
                }
                answers.extend(p.then);
            }
        }
        match &r {
            Ok(syncs) => self.show(&format!(
                "commit log: {n} writes, {size} bytes appended{}",
                if sync {
                    format!("; synced ({syncs} sync calls)")
                } else {
                    String::new()
                }
            )),
            Err(e) => say(&format!("store: the commit log failed: {e}")),
        }
        self.freeze_if_full();
        for then in answers {
            let a = match &r {
                Ok(_) => Ok(()),
                Err(e) => Err(io::Error::other(e.to_string())),
            };
            then(lp, a);
        }
        self.tables_work(lp);
        self.log_work(lp);
    }

    // --- the memtable, flushes and compactions ---

    /// A full memtable is frozen and a new one, with the next segment,
    /// takes the writes.
    fn freeze_if_full(&self) {
        let mut i = self.inner.borrow_mut();
        if i.memtable.bytes < i.opts.memtable_bytes {
            return;
        }
        let next = Memtable::new(i.memtable.segment + 1);
        let full = std::mem::replace(&mut i.memtable, next);
        let (rows, segment) = (full.rows.len(), full.segment);
        i.frozen.push_back(Arc::new(Frozen {
            rows: full.rows,
            segment,
        }));
        drop(i);
        self.show(&format!(
            "memtable full: {rows} rows, {} bytes in the log; frozen, and \
             a new one takes the writes (segment {})",
            full.bytes,
            segment + 1
        ));
    }

    /// Starts a flush or a compaction, if neither is in the back room.
    fn tables_work(self: &Rc<Store>, lp: &mut Loop) {
        let i = self.inner.borrow();
        if i.table_job {
            return;
        }
        if let Some(f) = i.frozen.front() {
            // Its segment must be all in the log before it is deleted.
            let logging = i.log_job.is_some_and(|s| s <= f.segment)
                || i.waiting.iter().any(|p| p.segment <= f.segment);
            if !logging {
                let f = Arc::clone(f);
                drop(i);
                return self.flush(lp, f);
            }
            return;
        }
        if i.tables.len() >= i.opts.compact_at {
            drop(i);
            self.compact(lp);
        }
    }

    fn flush(self: &Rc<Store>, lp: &mut Loop, f: Arc<Frozen>) {
        let (dir, files, generation) = {
            let mut i = self.inner.borrow_mut();
            i.table_job = true;
            let g = i.next_generation;
            i.next_generation += 1;
            (i.opts.dir.clone(), Arc::clone(&i.files), g)
        };
        self.show(&format!(
            "flush: {} rows to SSTable {generation}, in the back room",
            f.rows.len()
        ));
        let me = Rc::clone(self);
        let rows = Arc::clone(&f);
        job(
            lp,
            move || {
                let t = table::write(
                    &dir,
                    generation,
                    &rows.rows,
                    rows.segment,
                    &[],
                )?;
                let mut files = files.lock().unwrap_or_else(|e| e.into_inner());
                files.drop_upto(rows.segment)?;
                Ok(t)
            },
            move |lp, r| {
                match r {
                    Ok(t) => {
                        me.show(&format!(
                            "flushed: SSTable {} ({} rows, {} bytes); \
                             commit log up to segment {} deleted",
                            t.generation, t.rows, t.bytes, t.log_upto
                        ));
                        let mut i = me.inner.borrow_mut();
                        i.tables.insert(0, Arc::new(t));
                        i.frozen.pop_front();
                        i.counts.flushes += 1;
                    }
                    Err(e) => say(&format!("store: a flush failed: {e}")),
                }
                me.inner.borrow_mut().table_job = false;
                me.tables_work(lp);
            },
        );
    }

    fn compact(self: &Rc<Store>, lp: &mut Loop) {
        let (dir, inputs, generation) = {
            let mut i = self.inner.borrow_mut();
            i.table_job = true;
            let g = i.next_generation;
            i.next_generation += 1;
            (i.opts.dir.clone(), i.tables.clone(), g)
        };
        let gens: Vec<u64> = inputs.iter().map(|t| t.generation).collect();
        self.show(&format!(
            "compaction: SSTables {gens:?} into {generation}, in the back room"
        ));
        let me = Rc::clone(self);
        job(
            lp,
            move || {
                let refs: Vec<&Table> = inputs.iter().map(|t| &**t).collect();
                // Every table is an input, so no older row is left for a
                // tombstone to hide: deletes can go.
                let rows = table::merge(&refs, true)?;
                let upto = inputs.iter().map(|t| t.log_upto).max();
                let t = table::write(
                    &dir,
                    generation,
                    &rows,
                    upto.unwrap_or(0),
                    &gens,
                )?;
                for g in &gens {
                    fs::remove_file(table::path(&dir, *g))?;
                }
                log::sync_folder(&dir)?;
                Ok(t)
            },
            move |lp, r| {
                match r {
                    Ok(t) => {
                        me.show(&format!(
                            "compacted: SSTable {} ({} rows, {} bytes)",
                            t.generation, t.rows, t.bytes
                        ));
                        let mut i = me.inner.borrow_mut();
                        i.tables = vec![Arc::new(t)];
                        i.counts.compactions += 1;
                    }
                    Err(e) => say(&format!("store: a compaction failed: {e}")),
                }
                me.inner.borrow_mut().table_job = false;
                me.tables_work(lp);
            },
        );
    }

    // --- reads ---

    /// The row `id`: memory first (the memtable, then the frozen ones,
    /// newest first); if memory has nothing, the SSTables, newest first,
    /// in the back room. A tombstone found first means "no such row".
    pub fn get(
        self: &Rc<Store>,
        lp: &mut Loop,
        id: i64,
        then: Then<Option<String>>,
    ) {
        let tables = {
            let mut i = self.inner.borrow_mut();
            let mem = i.memtable.rows.get(&id).cloned().or_else(|| {
                i.frozen.iter().rev().find_map(|f| f.rows.get(&id).cloned())
            });
            if let Some(v) = mem {
                i.counts.reads_in_memory += 1;
                drop(i);
                self.show(&format!("read {id}: in memory{}", gone(&v)));
                return then(lp, Ok(v));
            }
            i.counts.reads_from_tables += 1;
            i.tables.clone()
        };
        if tables.is_empty() {
            return then(lp, Ok(None));
        }
        let gens: Vec<u64> = tables.iter().map(|t| t.generation).collect();
        self.show(&format!(
            "read {id}: not in memory; SSTables {gens:?}, newest first, in \
             the back room"
        ));
        let me = Rc::clone(self);
        job(
            lp,
            move || {
                for t in &tables {
                    if let Some(v) = t.get(id)? {
                        return Ok(Some((t.generation, v)));
                    }
                }
                Ok(None)
            },
            move |lp, r| {
                if let Ok(found) = &r {
                    me.show(&match found {
                        Some((g, v)) => {
                            format!("read {id}: in SSTable {g}{}", gone(v))
                        }
                        None => format!("read {id}: in no SSTable"),
                    });
                }
                then(lp, r.map(|f| f.and_then(|(_, v)| v)))
            },
        );
    }

    /// The rows with ids in `range`, in order: the SSTables' rows (in the
    /// back room), with memory's rows, as they were when the read began,
    /// laid over them; tombstones hide the rows under them.
    pub fn scan(
        self: &Rc<Store>,
        lp: &mut Loop,
        range: RangeInclusive<i64>,
        then: Then<Vec<(i64, String)>>,
    ) {
        let (mem, tables) = {
            let i = self.inner.borrow();
            let mut mem = BTreeMap::new();
            for f in &i.frozen {
                mem.extend(f.rows.range(range.clone()).map(clone_row));
            }
            mem.extend(i.memtable.rows.range(range.clone()).map(clone_row));
            (mem, i.tables.clone())
        };
        let finish = move |mut rows: BTreeMap<i64, Value>| {
            rows.extend(mem);
            rows.into_iter()
                .filter_map(|(id, v)| v.map(|t| (id, t)))
                .collect::<Vec<_>>()
        };
        if tables.is_empty() {
            return then(lp, Ok(finish(BTreeMap::new())));
        }
        job(
            lp,
            move || {
                let mut rows = BTreeMap::new();
                for t in tables.iter().rev() {
                    rows.extend(t.range(range.clone())?);
                }
                Ok(rows)
            },
            move |lp, r| then(lp, r.map(finish)),
        );
    }
}

/// For `--show`: a tombstone says so.
fn gone(v: &Value) -> &'static str {
    if v.is_none() {
        " (a tombstone: deleted)"
    } else {
        ""
    }
}

fn clone_row((id, v): (&i64, &Value)) -> (i64, Value) {
    (*id, v.clone())
}

impl Inner {
    fn apply(&mut self, id: i64, value: Value, logged: usize) {
        self.memtable.rows.insert(id, value);
        self.memtable.bytes += logged;
        self.counts.writes += 1;
    }
}

/// `mela powercut`: cuts each commit log segment back to the bytes the
/// crash test's note says were synced, and deletes segments made after
/// the last sync: what a power cut would leave at worst, if the drive
/// kept nothing it had not been told to sync. Returns (segment, bytes
/// before, bytes after) for each.
pub fn power_cut(dir: &std::path::Path) -> io::Result<Vec<(u64, u64, u64)>> {
    let note = fs::read_to_string(dir.join("synced")).unwrap_or_default();
    let synced: Vec<(u64, u64)> = note
        .lines()
        .filter_map(|l| {
            let (a, b) = l.split_once(' ')?;
            Some((a.parse().ok()?, b.parse().ok()?))
        })
        .collect();
    let mut cut = Vec::new();
    for s in log::segments(dir)? {
        let path = log::segment_path(dir, s);
        let had = fs::metadata(&path)?.len();
        match synced.iter().find(|(k, _)| *k == s) {
            Some((_, keep)) => {
                let f = fs::OpenOptions::new().write(true).open(&path)?;
                f.set_len(had.min(*keep))?;
                cut.push((s, had, had.min(*keep)));
            }
            None => {
                fs::remove_file(&path)?;
                cut.push((s, had, 0));
            }
        }
    }
    Ok(cut)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::Cell;

    fn opts(dir: &std::path::Path, commit: Commit, mem: usize) -> Options {
        Options {
            dir: dir.to_path_buf(),
            commit,
            memtable_bytes: mem,
            compact_at: 4,
            sync: Sync::Full,
            witness: false,
            show: false,
        }
    }

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir()
            .join(format!("mela-store-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        d
    }

    /// Turns the loop until `done` is set.
    fn until(lp: &mut Loop, done: &Rc<Cell<bool>>) {
        while !done.get() {
            lp.turn(true).unwrap();
        }
        done.set(false);
    }

    fn put(s: &Rc<Store>, lp: &mut Loop, id: i64, v: Option<&str>) {
        let done = Rc::new(Cell::new(false));
        let d = Rc::clone(&done);
        let v = v.map(str::to_string);
        s.put(lp, id, v, Box::new(move |_, r| d.set(r.is_ok())));
        until(lp, &done);
    }

    fn get(s: &Rc<Store>, lp: &mut Loop, id: i64) -> Option<String> {
        let got = Rc::new(RefCell::new(None));
        let done = Rc::new(Cell::new(false));
        let (g, d) = (Rc::clone(&got), Rc::clone(&done));
        s.get(
            lp,
            id,
            Box::new(move |_, r| {
                *g.borrow_mut() = r.unwrap();
                d.set(true);
            }),
        );
        until(lp, &done);
        got.take()
    }

    fn settle(s: &Rc<Store>, lp: &mut Loop) {
        for _ in 0..200 {
            let i = s.inner.borrow();
            if !i.table_job && i.frozen.is_empty() && i.log_job.is_none() {
                return;
            }
            drop(i);
            lp.turn(true).unwrap();
        }
    }

    #[test]
    fn writes_flushes_compaction_and_reads_back() {
        let d = scratch("all");
        let mut lp = Loop::new(2, false).unwrap();
        // A memtable of about ten 17-byte deletes or a few notices.
        let (s, _) = Store::open(opts(&d, Commit::Group, 200)).unwrap();
        s.start(&mut lp);
        for id in 1..=40 {
            put(&s, &mut lp, id, Some(&format!("notice {id}")));
            settle(&s, &mut lp);
        }
        put(&s, &mut lp, 7, None);
        put(&s, &mut lp, 8, Some("found"));
        settle(&s, &mut lp);
        let c = s.counts();
        assert!(c.flushes >= 4 && c.compactions >= 1, "{c:?}");
        assert_eq!(get(&s, &mut lp, 1).as_deref(), Some("notice 1"));
        assert_eq!(get(&s, &mut lp, 7), None);
        assert_eq!(get(&s, &mut lp, 8).as_deref(), Some("found"));
        assert_eq!(get(&s, &mut lp, 41), None);
        // And again after a restart, from the disk alone.
        drop(s);
        let (s, found) = Store::open(opts(&d, Commit::Group, 200)).unwrap();
        assert!(found.tables >= 1);
        assert_eq!(get(&s, &mut lp, 40).as_deref(), Some("notice 40"));
        assert_eq!(get(&s, &mut lp, 7), None);
        assert_eq!(get(&s, &mut lp, 8).as_deref(), Some("found"));
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn the_commit_log_brings_back_what_was_not_flushed() {
        let d = scratch("replay");
        let mut lp = Loop::new(1, false).unwrap();
        let (s, _) = Store::open(opts(&d, Commit::Each, 1 << 20)).unwrap();
        s.start(&mut lp);
        for id in 1..=3 {
            put(&s, &mut lp, id, Some("Gudiya"));
        }
        put(&s, &mut lp, 2, None);
        drop(s); // the process stops: nothing was flushed
        let (s, found) = Store::open(opts(&d, Commit::Each, 1 << 20)).unwrap();
        assert_eq!((found.segments_replayed, found.rows_replayed), (1, 4));
        assert_eq!(found.tables, 0);
        assert_eq!(get(&s, &mut lp, 1).as_deref(), Some("Gudiya"));
        assert_eq!(get(&s, &mut lp, 2), None);
        fs::remove_dir_all(d).unwrap();
    }

    /// Puts ids `id..=last`, each one from the answer to the one before,
    /// the way a psql -c with many INSERTs sends them.
    fn put_chain(
        s: &Rc<Store>,
        lp: &mut Loop,
        id: i64,
        last: i64,
        done: Rc<Cell<bool>>,
    ) {
        let me = Rc::clone(s);
        let then: Then<()> = Box::new(move |lp, r| {
            assert!(r.is_ok());
            if id == last {
                done.set(true);
            } else {
                put_chain(&me, lp, id + 1, last, done);
            }
        });
        s.put(lp, id, Some(format!("notice {id}")), then);
    }

    #[test]
    fn every_answered_write_outlives_the_flushes() {
        let d = scratch("chain");
        let mut lp = Loop::new(2, false).unwrap();
        // A memtable of about ten notices: the 100 writes freeze it often.
        let (s, _) = Store::open(opts(&d, Commit::Each, 300)).unwrap();
        s.start(&mut lp);
        let done = Rc::new(Cell::new(false));
        put_chain(&s, &mut lp, 1, 100, Rc::clone(&done));
        until(&mut lp, &done);
        settle(&s, &mut lp);
        assert!(s.counts().flushes >= 4);
        drop(s); // the process stops: only the disk is left
        let (s, _) = Store::open(opts(&d, Commit::Each, 300)).unwrap();
        for id in 1..=100 {
            let want = format!("notice {id}");
            assert_eq!(get(&s, &mut lp, id), Some(want), "id {id}");
        }
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn a_scan_lays_memory_over_the_tables() {
        let d = scratch("scan");
        let mut lp = Loop::new(1, false).unwrap();
        let (s, _) = Store::open(opts(&d, Commit::Group, 120)).unwrap();
        s.start(&mut lp);
        for id in 1..=10 {
            put(&s, &mut lp, id, Some("old"));
            settle(&s, &mut lp);
        }
        put(&s, &mut lp, 3, Some("new"));
        put(&s, &mut lp, 4, None);
        let rows = Rc::new(RefCell::new(Vec::new()));
        let done = Rc::new(Cell::new(false));
        let (r, dn) = (Rc::clone(&rows), Rc::clone(&done));
        s.scan(
            &mut lp,
            2..=5,
            Box::new(move |_, got| {
                *r.borrow_mut() = got.unwrap();
                dn.set(true);
            }),
        );
        until(&mut lp, &done);
        let got = rows.take();
        assert_eq!(
            got,
            vec![
                (2, "old".to_string()),
                (3, "new".to_string()),
                (5, "old".to_string())
            ]
        );
        fs::remove_dir_all(d).unwrap();
    }
}
