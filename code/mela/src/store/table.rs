//! Chapter 11: the SSTable, a sorted file that is written once and never
//! changed (a "sorted string table", from Bigtable, 2006). A full memtable
//! is written out as one; a compaction merges several into one.
//!
//! One file, `000007.sst`, all numbers little-endian:
//!
//! ```text
//!   rows, sorted by id:   id i64 | kind u8 | len u32 | text
//!   the index:            id i64 | offset u64     (every 16th row)
//!   replaces:             count u32 | generation u64 ...
//!   the footer, 48 bytes: index_at u64 | index_rows u64 | replaces_at u64
//!                         | rows u64 | log_upto u64 | b"melasst1"
//! ```
//!
//! The index is small enough to keep in memory: one entry for every 16
//! rows, so a lookup reads at most 16 rows from the disk. `log_upto` is
//! the last commit log segment whose rows this table holds (ScyllaDB keeps
//! the same "replay position" in each SSTable's Statistics file); a
//! restart does not replay those segments again. `replaces` names the
//! tables a compaction merged into this one, so that a restart deletes
//! any of them still left.

use super::log::{MAX_TEXT, Value, sync_folder};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, Write};
use std::ops::RangeInclusive;
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};

/// Rows per index entry.
pub const EVERY: usize = 16;
const FOOTER: usize = 48;
const MAGIC: &[u8; 8] = b"melasst1";
/// One row's bytes before its text: id, kind and length.
pub const ROW_HEAD: usize = 13;

/// An SSTable on the disk, open, with its index in memory. A worker reads
/// it with `read_at`, which needs no lock: the file never changes.
pub struct Table {
    pub generation: u64,
    file: File,
    index: Vec<(i64, u64)>,
    /// Where the rows end and the index starts.
    rows_end: u64,
    pub rows: u64,
    pub log_upto: u64,
    pub replaces: Vec<u64>,
    pub bytes: u64,
}

pub fn path(dir: &Path, generation: u64) -> PathBuf {
    dir.join(format!("{generation:06}.sst"))
}

/// The SSTable generations in `dir`, oldest first.
pub fn generations(dir: &Path) -> io::Result<Vec<u64>> {
    let mut all = Vec::new();
    for e in fs::read_dir(dir)? {
        let name = e?.file_name();
        let name = name.to_string_lossy();
        if let Some(n) = name.strip_suffix(".sst")
            && let Ok(n) = n.parse()
        {
            all.push(n);
        }
    }
    all.sort();
    Ok(all)
}

fn u64_at(b: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(b[at..at + 8].try_into().unwrap())
}

fn bad(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what.to_string())
}

/// Writes `rows` (sorted, as a BTreeMap gives them) as SSTable
/// `generation`: to a temporary name, synced, then renamed, and the folder
/// synced, so that the file is either all there or not there at all.
pub fn write(
    dir: &Path,
    generation: u64,
    rows: &BTreeMap<i64, Value>,
    log_upto: u64,
    replaces: &[u64],
) -> io::Result<Table> {
    let mut out = Vec::new();
    let mut index = Vec::new();
    for (k, (id, value)) in rows.iter().enumerate() {
        if k % EVERY == 0 {
            index.push((*id, out.len() as u64));
        }
        let text = value.as_deref().unwrap_or("").as_bytes();
        out.extend_from_slice(&id.to_le_bytes());
        out.push(u8::from(value.is_some()));
        out.extend_from_slice(&(text.len() as u32).to_le_bytes());
        out.extend_from_slice(text);
    }
    let rows_end = out.len() as u64;
    for (id, at) in &index {
        out.extend_from_slice(&id.to_le_bytes());
        out.extend_from_slice(&at.to_le_bytes());
    }
    let replaces_at = out.len() as u64;
    out.extend_from_slice(&(replaces.len() as u32).to_le_bytes());
    for g in replaces {
        out.extend_from_slice(&g.to_le_bytes());
    }
    for n in [
        rows_end,
        index.len() as u64,
        replaces_at,
        rows.len() as u64,
        log_upto,
    ] {
        out.extend_from_slice(&n.to_le_bytes());
    }
    out.extend_from_slice(MAGIC);
    let tmp = dir.join(format!("{generation:06}.tmp"));
    let mut f = File::create(&tmp)?;
    f.write_all(&out)?;
    f.sync_data()?;
    drop(f);
    let at = path(dir, generation);
    fs::rename(&tmp, &at)?;
    sync_folder(dir)?;
    open(dir, generation)
}

/// Opens SSTable `generation` and reads its footer and index.
pub fn open(dir: &Path, generation: u64) -> io::Result<Table> {
    let file = File::open(path(dir, generation))?;
    let bytes = file.metadata()?.len();
    if bytes < FOOTER as u64 {
        return Err(bad("an SSTable shorter than its footer"));
    }
    let mut foot = [0u8; FOOTER];
    file.read_exact_at(&mut foot, bytes - FOOTER as u64)?;
    if &foot[40..] != MAGIC {
        return Err(bad("an SSTable without its footer"));
    }
    let rows_end = u64_at(&foot, 0);
    let index_rows = u64_at(&foot, 8);
    let replaces_at = u64_at(&foot, 16);
    let index_end = index_rows
        .checked_mul(16)
        .and_then(|n| n.checked_add(rows_end));
    if replaces_at > bytes - FOOTER as u64 || index_end != Some(replaces_at) {
        return Err(bad("an SSTable whose footer does not add up"));
    }
    let index_rows = index_rows as usize;
    let mut ix = vec![0u8; 16 * index_rows];
    file.read_exact_at(&mut ix, rows_end)?;
    let index = ix
        .as_chunks::<16>()
        .0
        .iter()
        .map(|c| (u64_at(c, 0) as i64, u64_at(c, 8)))
        .collect();
    let mut rep = vec![0u8; (bytes - FOOTER as u64 - replaces_at) as usize];
    file.read_exact_at(&mut rep, replaces_at)?;
    let replaces = rep.get(4..).unwrap_or(&[]);
    let replaces = replaces
        .as_chunks::<8>()
        .0
        .iter()
        .map(|c| u64_at(c, 0))
        .collect();
    Ok(Table {
        generation,
        file,
        index,
        rows_end,
        rows: u64_at(&foot, 24),
        log_upto: u64_at(&foot, 32),
        replaces,
        bytes,
    })
}

/// Rows from a stretch of the file, in order; stops past `last`.
fn parse(b: &[u8], last: i64, into: &mut Vec<(i64, Value)>) -> io::Result<()> {
    let mut at = 0;
    while at + ROW_HEAD <= b.len() {
        let id = u64_at(b, at) as i64;
        if id > last {
            break;
        }
        let len = u32::from_le_bytes(b[at + 9..at + 13].try_into().unwrap());
        let len = len as usize;
        if len > MAX_TEXT || at + ROW_HEAD + len > b.len() {
            return Err(bad("a row cut short in an SSTable"));
        }
        let text = &b[at + ROW_HEAD..at + ROW_HEAD + len];
        let value = match b[at + 8] {
            1 => Some(
                String::from_utf8(text.to_vec())
                    .map_err(|_| bad("a row that is not text"))?,
            ),
            _ => None,
        };
        into.push((id, value));
        at += ROW_HEAD + len;
    }
    Ok(())
}

impl Table {
    /// The rows with ids in `range`, tombstones included, in order. Reads
    /// from the index entry at or before the first id: a binary search in
    /// memory, then one read from the disk.
    pub fn range(
        &self,
        range: RangeInclusive<i64>,
    ) -> io::Result<Vec<(i64, Value)>> {
        let (first, last) = (*range.start(), *range.end());
        let mut out = Vec::new();
        let ix = &self.index;
        if ix.is_empty() || first > last {
            return Ok(out);
        }
        // The last index entry whose id is at or before `first`.
        let from = ix.partition_point(|(id, _)| *id <= first).max(1) - 1;
        // The first index entry past `last`: the read can stop there.
        let to = ix.partition_point(|(id, _)| *id <= last);
        let start = ix[from].1;
        let end = ix.get(to).map_or(self.rows_end, |e| e.1);
        if start >= end {
            return Ok(out);
        }
        let mut b = vec![0u8; (end - start) as usize];
        self.file.read_exact_at(&mut b, start)?;
        parse(&b, last, &mut out)?;
        out.retain(|(id, _)| *id >= first);
        Ok(out)
    }

    /// One row: `Some(value)` if this table has the id (a tombstone is
    /// `Some(None)`), `None` if it does not.
    pub fn get(&self, id: i64) -> io::Result<Option<Value>> {
        Ok(self.range(id..=id)?.pop().map(|(_, v)| v))
    }

    /// Every row, in order: for a compaction.
    pub fn all(&self) -> io::Result<Vec<(i64, Value)>> {
        self.range(i64::MIN..=i64::MAX)
    }
}

/// Merges `tables` (newest first) into one map: for each id, the newest
/// table's row wins. With `drop_tombstones`, deletes are left out: right
/// only when every older table is among the inputs, as in mela, which
/// merges all its tables at once.
pub fn merge(
    tables: &[&Table],
    drop_tombstones: bool,
) -> io::Result<BTreeMap<i64, Value>> {
    let mut out = BTreeMap::new();
    for t in tables.iter().rev() {
        for (id, value) in t.all()? {
            out.insert(id, value);
        }
    }
    if drop_tombstones {
        out.retain(|_, v| v.is_some());
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pgload::notice;

    pub fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir()
            .join(format!("mela-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&d);
        fs::create_dir_all(&d).unwrap();
        d
    }

    fn rows(ids: impl Iterator<Item = i64>) -> BTreeMap<i64, Value> {
        ids.map(|i| (i, Some(format!("notice {i}")))).collect()
    }

    #[test]
    fn one_row_is_13_bytes_and_its_text() {
        let d = scratch("one");
        let mut r = BTreeMap::new();
        r.insert(1, Some(notice().to_string()));
        let t = write(&d, 1, &r, 1, &[]).unwrap();
        // 13 + 87 for the row, 16 for its index entry, 4 for "replaces
        // nothing", 48 for the footer.
        assert_eq!(t.bytes, 13 + 87 + 16 + 4 + 48);
        assert_eq!(t.get(1).unwrap(), Some(Some(notice().to_string())));
        assert_eq!(t.get(2).unwrap(), None);
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn a_hundred_rows_and_their_index_of_seven() {
        let d = scratch("hundred");
        let t = write(&d, 3, &rows(1..=100), 2, &[1, 2]).unwrap();
        // 100 rows, an index entry every 16: rows 1, 17, ..., 97: 7.
        assert_eq!(t.index.len(), 7);
        assert_eq!((t.rows, t.log_upto), (100, 2));
        assert_eq!(t.replaces, vec![1, 2]);
        for id in [1, 16, 17, 50, 100] {
            assert_eq!(t.get(id).unwrap(), Some(Some(format!("notice {id}"))));
        }
        assert_eq!(t.get(0).unwrap(), None);
        assert_eq!(t.get(101).unwrap(), None);
        let r = t.range(15..=18).unwrap();
        let ids: Vec<i64> = r.iter().map(|x| x.0).collect();
        assert_eq!(ids, vec![15, 16, 17, 18]);
        // Opened again, from the disk alone.
        let again = open(&d, 3).unwrap();
        assert_eq!(again.all().unwrap().len(), 100);
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn the_newest_table_wins_and_tombstones_go() {
        let d = scratch("merge");
        let old = write(&d, 1, &rows(1..=5), 1, &[]).unwrap();
        let mut newer = BTreeMap::new();
        newer.insert(2, Some("found, with her mother".to_string()));
        newer.insert(3, None);
        let new = write(&d, 2, &newer, 2, &[]).unwrap();
        let m = merge(&[&new, &old], true).unwrap();
        assert_eq!(m.len(), 4);
        assert_eq!(m[&2].as_deref(), Some("found, with her mother"));
        assert!(!m.contains_key(&3));
        fs::remove_dir_all(d).unwrap();
    }

    #[test]
    fn a_damaged_footer_is_an_error_not_a_panic() {
        let d = scratch("bad");
        write(&d, 1, &rows(1..=3), 1, &[]).unwrap();
        let p = path(&d, 1);
        let mut b = fs::read(&p).unwrap();
        let n = b.len();
        b[n - 48] = 0xff; // the index's offset, far past the end
        fs::write(&p, &b).unwrap();
        assert!(open(&d, 1).is_err());
        fs::write(&p, b"short").unwrap();
        assert!(open(&d, 1).is_err());
        fs::remove_dir_all(d).unwrap();
    }
}
