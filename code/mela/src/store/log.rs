//! Chapter 11: the commit log. Every write is appended to it, as an entry
//! that says what it is, how long it is, and a checksum of itself, before
//! the write is applied or answered. On a restart the entries are read
//! back in order, and the first one that is cut short or does not match
//! its checksum ends the log: a write that was being appended when the
//! machine stopped (Redis's `aof-load-truncated`, ScyllaDB's
//! `segment_truncation`, research/scylla-seastar.md §3 and §5.1).
//!
//! An entry on the disk, all numbers little-endian:
//!
//! ```text
//!   len u32 | crc u32 | kind u8 | id i64 | text (len - 9 bytes)
//! ```
//!
//! `len` counts the bytes after `crc`; `crc` is the CRC-32 of those bytes.
//! Gudiya's notice, 87 bytes of text, is 4 + 4 + 1 + 8 + 87 = 104 bytes.
//!
//! The log is kept in segments, one file per memtable (`000001.log`,
//! `000002.log`, ...). Once a memtable is safe in an SSTable, the segments
//! up to its own are deleted.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};

/// A row's value: the text, or `None` for a delete (a tombstone).
pub type Value = Option<String>;

const PUT: u8 = 1;
const DELETE: u8 = 2;
/// The bytes in front of every entry: `len` and `crc`.
pub const HEAD: usize = 8;
/// The most text one entry may carry (and one query may send).
pub const MAX_TEXT: usize = 1 << 20;

/// CRC-32 (the one zip and Ethernet use), one byte at a time with a table
/// of 256 values made when mela is compiled. CRC-32 of "123456789" is
/// 0xCBF43926, the standard's own check value.
pub fn crc32(bytes: &[u8]) -> u32 {
    const TABLE: [u32; 256] = {
        let mut t = [0u32; 256];
        let mut i = 0;
        while i < 256 {
            let mut c = i as u32;
            let mut k = 0;
            while k < 8 {
                c = if c & 1 == 1 {
                    0xEDB8_8320 ^ (c >> 1)
                } else {
                    c >> 1
                };
                k += 1;
            }
            t[i] = c;
            i += 1;
        }
        t
    };
    let mut c = !0u32;
    for &b in bytes {
        c = TABLE[((c ^ b as u32) & 0xff) as usize] ^ (c >> 8);
    }
    !c
}

/// One entry's bytes, as they go into the log.
pub fn entry(id: i64, value: &Value) -> Vec<u8> {
    let text = value.as_deref().unwrap_or("").as_bytes();
    let mut body = Vec::with_capacity(9 + text.len());
    body.push(if value.is_some() { PUT } else { DELETE });
    body.extend_from_slice(&id.to_le_bytes());
    body.extend_from_slice(text);
    let mut e = Vec::with_capacity(HEAD + body.len());
    e.extend_from_slice(&(body.len() as u32).to_le_bytes());
    e.extend_from_slice(&crc32(&body).to_le_bytes());
    e.extend_from_slice(&body);
    e
}

/// What reading a segment back found.
#[derive(Debug, Default, PartialEq)]
pub struct Replayed {
    pub rows: Vec<(i64, Value)>,
    /// The bytes of whole, checked entries: where the next one starts.
    pub good: usize,
    /// The bytes after them: a torn entry, ignored (and cut off).
    pub torn: usize,
}

/// Reads entries from the front of `bytes` until the end, or until one is
/// cut short or fails its checksum. Never panics on any input.
pub fn replay(bytes: &[u8]) -> Replayed {
    let mut r = Replayed::default();
    let mut at = 0;
    while bytes.len() - at >= HEAD {
        let len = u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap());
        let crc = u32::from_le_bytes(bytes[at + 4..at + 8].try_into().unwrap());
        let len = len as usize;
        if !(9..=9 + MAX_TEXT).contains(&len) || bytes.len() - at - HEAD < len {
            break;
        }
        let body = &bytes[at + HEAD..at + HEAD + len];
        if crc32(body) != crc {
            break;
        }
        let id = i64::from_le_bytes(body[1..9].try_into().unwrap());
        let value = match body[0] {
            PUT => match std::str::from_utf8(&body[9..]) {
                Ok(t) => Some(t.to_string()),
                Err(_) => break,
            },
            DELETE => None,
            _ => break,
        };
        r.rows.push((id, value));
        at += HEAD + len;
    }
    r.good = at;
    r.torn = bytes.len() - at;
    r
}

/// The file of segment `n`.
pub fn segment_path(dir: &Path, n: u64) -> PathBuf {
    dir.join(format!("{n:06}.log"))
}

/// The segment numbers in `dir`, oldest first.
pub fn segments(dir: &Path) -> io::Result<Vec<u64>> {
    let mut all = Vec::new();
    for e in fs::read_dir(dir)? {
        let name = e?.file_name();
        let name = name.to_string_lossy();
        if let Some(n) = name.strip_suffix(".log")
            && let Ok(n) = n.parse()
        {
            all.push(n);
        }
    }
    all.sort();
    Ok(all)
}

/// Reads one segment back, and cuts a torn tail off the file, so that the
/// next start finds the same good entries and nothing after them.
pub fn replay_segment(dir: &Path, n: u64) -> io::Result<Replayed> {
    let path = segment_path(dir, n);
    let mut bytes = Vec::new();
    File::open(&path)?.read_to_end(&mut bytes)?;
    let r = replay(&bytes);
    if r.torn > 0 {
        let f = OpenOptions::new().write(true).open(&path)?;
        f.set_len(r.good as u64)?;
        f.sync_all()?;
    }
    Ok(r)
}

/// How the commit log is made to reach the disk.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sync {
    /// Rust's `sync_data`: fdatasync(2) on Linux; on the Mac, `fcntl` with
    /// `F_FULLFSYNC`, which asks the drive to empty its own cache too.
    Full,
    /// The Mac's plain fsync(2): to the drive, which "may not physically
    /// write the data ... for quite some time" (Apple's fsync(2) page).
    /// For a measurement only.
    Plain,
}

/// The open segments, used only by the worker that holds the lock (one
/// log job at a time), so the loop never touches a file.
pub struct Files {
    dir: PathBuf,
    open: Vec<(u64, File)>,
    /// Segments written to since the last sync.
    dirty: Vec<u64>,
    /// A segment file was made since the last sync: its folder needs one.
    new_file: bool,
    /// What each segment held at its last sync (for the crash test).
    synced: Vec<(u64, u64)>,
    written: Vec<(u64, u64)>,
    how: Sync,
    witness: bool,
}

impl Files {
    pub fn new(dir: &Path, how: Sync, witness: bool) -> Files {
        Files {
            dir: dir.to_path_buf(),
            open: Vec::new(),
            dirty: Vec::new(),
            new_file: false,
            synced: Vec::new(),
            written: Vec::new(),
            how,
            witness,
        }
    }

    fn file(&mut self, n: u64) -> io::Result<&mut File> {
        if let Some(i) = self.open.iter().position(|(k, _)| *k == n) {
            return Ok(&mut self.open[i].1);
        }
        let f = OpenOptions::new()
            .create(true)
            .append(true)
            .open(segment_path(&self.dir, n))?;
        let len = f.metadata()?.len();
        self.new_file |= len == 0;
        self.written.retain(|(k, _)| *k != n);
        self.written.push((n, len));
        self.open.push((n, f));
        Ok(&mut self.open.last_mut().expect("just pushed").1)
    }

    /// Appends `bytes` to segment `n` (one write; the kernel keeps them).
    pub fn append(&mut self, n: u64, bytes: &[u8]) -> io::Result<()> {
        self.file(n)?.write_all(bytes)?;
        if let Some(w) = self.written.iter_mut().find(|(k, _)| *k == n) {
            w.1 += bytes.len() as u64;
        }
        if !self.dirty.contains(&n) {
            self.dirty.push(n);
        }
        Ok(())
    }

    /// Waits until every segment written since the last sync is on the
    /// disk; the folder too, if a segment was made. Returns the syncs.
    pub fn sync(&mut self) -> io::Result<u32> {
        let mut syncs = 0;
        for n in std::mem::take(&mut self.dirty) {
            let how = self.how;
            let f = self.file(n)?;
            match how {
                Sync::Full => f.sync_data()?,
                Sync::Plain => crate::sys::disk::plain_fsync(f)?,
            }
            syncs += 1;
        }
        if std::mem::take(&mut self.new_file) {
            sync_folder(&self.dir)?;
            syncs += 1;
        }
        self.synced = self.written.clone();
        if self.witness {
            self.write_witness()?;
        }
        Ok(syncs)
    }

    /// For the crash test only: a note, beside the log, of how many bytes
    /// of each segment had been synced. A real database keeps no such
    /// note; `mela powercut` reads it to cut the log back as a power cut
    /// would, at worst. Written, never synced (a kill -9 keeps it).
    fn write_witness(&self) -> io::Result<()> {
        let mut s = String::new();
        for (n, len) in &self.synced {
            s.push_str(&format!("{n} {len}\n"));
        }
        let tmp = self.dir.join("synced.tmp");
        fs::write(&tmp, s)?;
        fs::rename(tmp, self.dir.join("synced"))
    }

    /// Closes and deletes the segments up to `n`: their rows are in an
    /// SSTable on the disk now.
    pub fn drop_upto(&mut self, n: u64) -> io::Result<()> {
        self.open.retain(|(k, _)| *k > n);
        self.dirty.retain(|k| *k > n);
        self.written.retain(|(k, _)| *k > n);
        self.synced.retain(|(k, _)| *k > n);
        for k in segments(&self.dir)? {
            if k <= n {
                fs::remove_file(segment_path(&self.dir, k))?;
            }
        }
        sync_folder(&self.dir)
    }
}

/// A new or renamed file is on the disk only once its folder is: open the
/// folder and sync it (fsync(2) on Linux, `F_FULLFSYNC` on the Mac).
pub fn sync_folder(dir: &Path) -> io::Result<()> {
    File::open(dir)?.sync_all()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pgload::notice;

    #[test]
    fn crc32_of_the_standard_check() {
        assert_eq!(crc32(b"123456789"), 0xCBF4_3926);
        assert_eq!(crc32(b""), 0);
    }

    #[test]
    fn gudiyas_notice_is_104_bytes_in_the_log() {
        let e = entry(1, &Some(notice().to_string()));
        assert_eq!(e.len(), 104);
        assert_eq!(&e[..4], &96u32.to_le_bytes());
        // A delete carries no text: 4 + 4 + 1 + 8 = 17 bytes.
        assert_eq!(entry(1, &None).len(), 17);
    }

    #[test]
    fn three_entries_come_back_in_order() {
        let mut log = entry(1, &Some(notice().to_string()));
        log.extend(entry(2, &Some("boy in blue".to_string())));
        log.extend(entry(1, &None));
        let r = replay(&log);
        assert_eq!(r.rows.len(), 3);
        assert_eq!(r.rows[2], (1, None));
        assert_eq!((r.good, r.torn), (log.len(), 0));
    }

    #[test]
    fn a_torn_tail_is_cut_at_the_last_whole_entry() {
        let mut log = entry(1, &Some(notice().to_string()));
        let second = entry(2, &Some(notice().to_string()));
        // The machine stopped 50 bytes into the second entry.
        log.extend_from_slice(&second[..50]);
        let r = replay(&log);
        assert_eq!(r.rows.len(), 1);
        assert_eq!((r.good, r.torn), (104, 50));
    }

    #[test]
    fn a_changed_byte_fails_the_checksum() {
        let mut log = entry(1, &Some(notice().to_string()));
        log.extend(entry(2, &Some(notice().to_string())));
        log[104 + 30] ^= 0x20; // one letter of the second notice
        let r = replay(&log);
        assert_eq!(r.rows.len(), 1);
        assert_eq!(r.torn, 104);
    }

    #[test]
    fn random_bytes_never_panic() {
        let mut dice = crate::timer::Dice::new(11);
        for _ in 0..2000 {
            let n = (dice.roll() % 300) as usize;
            let bytes: Vec<u8> = (0..n).map(|_| dice.roll() as u8).collect();
            let r = replay(&bytes);
            assert_eq!(r.good + r.torn, n);
        }
    }
}
