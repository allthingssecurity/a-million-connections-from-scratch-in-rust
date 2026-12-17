//! Chapter 17: saying no early. When the phones ask faster than the
//! loops can answer, the questions wait somewhere, and every second of
//! overload adds to the wait. These are the rules mela can apply instead
//! of letting the line grow:
//!
//! - a bound on each phone's questions waiting (`--max-queue`), and which
//!   one to refuse when it is full: the newest, or the oldest (`--shed`);
//! - a deadline that travels with each question (`--deadlines`): a
//!   question whose asker has given up is answered "too late" at once,
//!   without being run, here or on the shard it was sent to;
//! - a bound on each shard's inbox, the lanes from the other shards
//!   (`--max-inbox`);
//! - the door (`--max-phones`): a phone past the limit is told "too many"
//!   and its line is closed.
//!
//! Every refusal is an ErrorResponse with PostgreSQL's code for it, so a
//! phone (and `psql`) can tell "not now" from a broken server.

use std::collections::VecDeque;
use std::io;
use std::time::{SystemTime, UNIX_EPOCH};

/// The text of a refusal for a full queue (SQLSTATE 53000,
/// insufficient_resources).
pub const BUSY: &str = "mela is too busy: too many questions waiting, ask \
                        again later";
/// PostgreSQL's own text for a statement past its time (57014,
/// query_canceled).
pub const LATE: &str = "canceling statement due to statement timeout";
/// PostgreSQL's own text when its connections are all taken (53300,
/// too_many_connections), sent with severity FATAL.
pub const FULL: &str = "sorry, too many clients already";

/// Which question to refuse when a phone's queue is full.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Drop {
    /// The one that just arrived: the line keeps its order.
    Newest,
    /// The one that has waited longest: its asker is the likeliest to
    /// have given up.
    #[default]
    Oldest,
}

impl Drop {
    pub fn parse(s: &str) -> Option<Drop> {
        match s {
            "newest" => Some(Drop::Newest),
            "oldest" => Some(Drop::Oldest),
            _ => None,
        }
    }
}

/// The rules a server is started with. All off: mela 0.16's behaviour,
/// one question at a time from each phone, the rest left in the kernel.
#[derive(Clone, Debug, Default)]
pub struct Rules {
    /// The most questions one phone may have waiting, read but not yet
    /// started; None: no bound.
    pub max_queue: Option<usize>,
    pub drop: Drop,
    /// Honour the deadline each question carries.
    pub deadlines: bool,
    /// The deadline for a question that carries none, from when it was
    /// read, in ms.
    pub deadline_ms: Option<u64>,
    /// The most phones on the line at once.
    pub max_phones: Option<usize>,
    /// The most questions waiting in one lane between two shards.
    pub max_inbox: Option<usize>,
}

impl Rules {
    /// Any rule that needs the questions read as soon as they arrive.
    pub fn reads_ahead(&self) -> bool {
        self.max_queue.is_some() || self.deadlines || self.deadline_ms.is_some()
    }

    /// The deadline of a question read now: the one it carries, or the
    /// server's own, or none.
    pub fn deadline(&self, carried: Option<u64>, now: u64) -> Option<u64> {
        let carried = carried.filter(|_| self.deadlines);
        carried.or(self.deadline_ms.map(|ms| now.saturating_add(ms)))
    }
}

/// Milliseconds since 1970 on the wall clock: the one clock a phone and
/// the server can both read. (In the lab both ends are in one machine;
/// between machines, clocks kept by NTP differ by a few ms.)
pub fn wall_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as u64)
}

/// The deadline a phone wrote at the end of its question, as a SQL
/// comment in sqlcommenter's form, `/*deadline='1734400000123'*/`, and
/// the question without it. PostgreSQL would skip the comment; mela reads
/// it. A comment that does not parse is left in the text.
pub fn carried(sql: &str) -> (Option<u64>, &str) {
    let t = sql.trim_end();
    let Some(body) = t.strip_suffix("*/") else {
        return (None, sql);
    };
    let Some(at) = body.rfind("/*deadline='") else {
        return (None, sql);
    };
    let digits = body[at + "/*deadline='".len()..].strip_suffix('\'');
    match digits.and_then(|d| d.parse::<u64>().ok()) {
        Some(ms) => (Some(ms), t[..at].trim_end()),
        None => (None, sql),
    }
}

/// The comment a phone adds to its question.
pub fn comment(deadline_ms: u64) -> String {
    format!(" /*deadline='{deadline_ms}'*/")
}

/// What becomes of a question when its turn comes.
#[derive(Debug, PartialEq)]
pub enum Turn<T> {
    Run(T),
    /// Refused while it waited: the queue was full.
    Busy(T),
    /// Its deadline passed before its turn.
    Late(T),
}

struct Asked<T> {
    what: T,
    question: bool,
    refused: bool,
    by: Option<u64>,
}

/// One phone's messages, read but not yet started, in the order they
/// came. A refused question keeps its place, so that every answer still
/// goes out in the order asked, as the protocol requires.
pub struct Waiting<T> {
    q: VecDeque<Asked<T>>,
    /// Questions in `q` not refused: the ones the bound counts.
    live: usize,
}

impl<T> Default for Waiting<T> {
    fn default() -> Waiting<T> {
        Waiting {
            q: VecDeque::new(),
            live: 0,
        }
    }
}

impl<T> Waiting<T> {
    /// Everything waiting, refused or not.
    pub fn len(&self) -> usize {
        self.q.len()
    }

    pub fn is_empty(&self) -> bool {
        self.q.is_empty()
    }

    /// A message arrives. Only questions count against the bound; with
    /// the queue full, one question is marked refused: this one (newest)
    /// or the oldest not yet refused (oldest). Returns true if one was.
    pub fn arrive(
        &mut self,
        what: T,
        question: bool,
        by: Option<u64>,
        rules: &Rules,
    ) -> bool {
        self.q.push_back(Asked {
            what,
            question,
            refused: false,
            by,
        });
        if !question {
            return false; // a startup or a goodbye is never refused
        }
        self.live += 1;
        let Some(max) = rules.max_queue else {
            return false;
        };
        if self.live <= max {
            return false;
        }
        let victim = match rules.drop {
            Drop::Newest => self.q.back_mut(),
            Drop::Oldest => {
                self.q.iter_mut().find(|a| a.question && !a.refused)
            }
        };
        if let Some(a) = victim {
            a.refused = true;
            self.live -= 1;
        }
        true
    }

    /// The front message's turn, at wall time `now`.
    pub fn next(&mut self, now: u64) -> Option<Turn<T>> {
        let a = self.q.pop_front()?;
        if a.refused {
            return Some(Turn::Busy(a.what));
        }
        if a.question {
            self.live -= 1;
        }
        match a.by {
            Some(by) if a.question && now > by => Some(Turn::Late(a.what)),
            _ => Some(Turn::Run(a.what)),
        }
    }

    /// The deadline of the front message, for a question sent on to
    /// another shard.
    pub fn front_deadline(&self) -> Option<u64> {
        self.q.front().and_then(|a| a.by)
    }
}

/// Whether one more phone fits through the door.
pub fn room(on_line: usize, max: Option<usize>) -> bool {
    max.is_none_or(|m| on_line < m)
}

/// Errors that cross a lane as text, and come back as what they were.
pub fn late() -> io::Error {
    io::Error::new(io::ErrorKind::TimedOut, LATE)
}

pub fn busy() -> io::Error {
    io::Error::other(BUSY)
}

/// The SQLSTATE code for an error a statement ended with.
pub fn sqlstate(e: &io::Error) -> &'static str {
    let text = e.to_string();
    if e.kind() == io::ErrorKind::TimedOut || text == LATE {
        "57014"
    } else if text == BUSY {
        "53000"
    } else {
        "58030"
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rules(max: usize, drop: Drop) -> Rules {
        Rules {
            max_queue: Some(max),
            drop,
            ..Rules::default()
        }
    }

    /// Three questions arrive, one may wait: with "oldest", the first two
    /// are refused and the third runs; with "newest", the first runs.
    #[test]
    fn three_questions_room_for_one() {
        for (drop, runs) in [(Drop::Oldest, 'c'), (Drop::Newest, 'a')] {
            let mut w = Waiting::default();
            let r = rules(1, drop);
            assert!(!w.arrive('a', true, None, &r));
            assert!(w.arrive('b', true, None, &r));
            assert!(w.arrive('c', true, None, &r));
            let mut turns = Vec::new();
            while let Some(t) = w.next(0) {
                turns.push(t);
            }
            let run: Vec<char> = turns
                .iter()
                .filter_map(|t| match t {
                    Turn::Run(c) => Some(*c),
                    _ => None,
                })
                .collect();
            assert_eq!(run, vec![runs], "{drop:?}");
            assert_eq!(turns.len(), 3, "every question gets its answer");
            assert!(w.is_empty());
        }
    }

    /// The answers keep the order asked: with "newest", the refusals of
    /// b and c come after a's turn.
    #[test]
    fn refusals_keep_their_place() {
        let mut w = Waiting::default();
        let r = rules(1, Drop::Newest);
        for c in ['a', 'b', 'c'] {
            w.arrive(c, true, None, &r);
        }
        assert_eq!(w.next(0), Some(Turn::Run('a')));
        assert_eq!(w.next(0), Some(Turn::Busy('b')));
        assert_eq!(w.next(0), Some(Turn::Busy('c')));
    }

    /// A startup message never counts against the bound and is never
    /// refused.
    #[test]
    fn only_questions_count() {
        let mut w = Waiting::default();
        let r = rules(1, Drop::Oldest);
        w.arrive("startup", false, None, &r);
        w.arrive("q1", true, None, &r);
        assert_eq!(w.next(0), Some(Turn::Run("startup")));
        assert_eq!(w.next(0), Some(Turn::Run("q1")));
    }

    /// Deadlines at 1,000 and 3,000 ms; at 2,000 ms the first is late
    /// and the second runs.
    #[test]
    fn a_deadline_is_checked_at_its_turn() {
        let mut w = Waiting::default();
        let r = Rules::default();
        w.arrive(1, true, Some(1_000), &r);
        w.arrive(2, true, Some(3_000), &r);
        assert_eq!(w.next(2_000), Some(Turn::Late(1)));
        assert_eq!(w.next(2_000), Some(Turn::Run(2)));
    }

    #[test]
    fn the_carried_deadline_is_read_and_cut_off() {
        let q =
            "SELECT * FROM notices WHERE id = 7 /*deadline='1734400000123'*/";
        assert_eq!(
            carried(q),
            (
                Some(1_734_400_000_123),
                "SELECT * FROM notices WHERE id = 7"
            )
        );
        let plain = "SELECT 1";
        assert_eq!(carried(plain), (None, plain));
        for odd in ["x /*deadline='12a'*/", "x /*deadline=''*/", "x */", "*/"] {
            assert_eq!(carried(odd), (None, odd), "{odd}");
        }
        let c = comment(42);
        assert_eq!(carried(&format!("SELECT 1{c}")), (Some(42), "SELECT 1"));
    }

    #[test]
    fn the_server_deadline_counts_from_the_read() {
        let mut r = Rules {
            deadline_ms: Some(2_000),
            ..Rules::default()
        };
        assert_eq!(r.deadline(Some(5), 100), Some(2_100));
        r.deadlines = true;
        assert_eq!(r.deadline(Some(5), 100), Some(5));
        assert_eq!(r.deadline(None, 100), Some(2_100));
        assert!(r.reads_ahead());
        assert!(!Rules::default().reads_ahead());
    }

    #[test]
    fn the_door() {
        assert!(room(9, Some(10)));
        assert!(!room(10, Some(10)));
        assert!(room(1_000_000, None));
    }

    #[test]
    fn errors_keep_their_codes() {
        assert_eq!(sqlstate(&late()), "57014");
        assert_eq!(sqlstate(&io::Error::other(LATE)), "57014");
        assert_eq!(sqlstate(&busy()), "53000");
        assert_eq!(sqlstate(&io::Error::other("disk")), "58030");
    }
}
