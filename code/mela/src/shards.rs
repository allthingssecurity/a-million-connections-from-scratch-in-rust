//! Chapter 15: chapter 11's database split ScyllaDB's way, one shard on
//! each loop. Shard k owns every id whose remainder after dividing by the
//! number of shards is k (`owner`): its rows, in its own store (`store/`:
//! its own commit log with its own group commit, its own memtable, its own
//! SSTables), in a folder of its own. No other loop ever touches them.
//!
//! A phone may call any shard. A query about an id another shard owns is
//! sent to the owner as a message through their lane (`mailbox.rs`), and
//! the owner's answer comes back the same way; the phone's own shard then
//! answers the phone. A query about every row (a range, `count(*)`) is
//! asked of every shard, and the answers are put together. No shard ever
//! takes a lock to read or write another shard's rows.

use crate::cores::{Here, Note};
use crate::runtime::Loop;
use crate::shed;
use crate::store::log::Value;
use crate::store::{Store, Then};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::io;
use std::ops::RangeInclusive;
use std::rc::Rc;

/// The shard that owns `id`: the remainder of `id` divided by `shards`,
/// counted from 0 (so -1 belongs to the last shard, as in a clock).
pub fn owner(id: i64, shards: usize) -> usize {
    id.rem_euclid(shards.max(1) as i64) as usize
}

/// What one shard asks of another.
pub enum Ask {
    Put(i64, Value),
    Get(i64),
    Scan(RangeInclusive<i64>),
}

/// The owner's answer. An error crosses as its text.
pub enum Answer {
    Done(Result<(), String>),
    Row(Result<Option<String>, String>),
    Rows(Result<Vec<(i64, String)>, String>),
}

/// What goes through the lanes between shards.
pub enum Msg {
    /// Chapter 17: `by`, the asking phone's deadline, travels with it.
    Ask {
        from: usize,
        token: u64,
        ask: Ask,
        by: Option<u64>,
    },
    Answer {
        token: u64,
        answer: Answer,
    },
}

/// A query this shard sent away, waiting for its answer.
enum Waiting {
    Put(Then<()>),
    Get(Then<Option<String>>),
    Scan(Rc<Gather>),
}

/// Rows, in id order.
type Rows = Vec<(i64, String)>;

/// A query asked of every shard: the rows so far, and how many answers
/// are still to come.
struct Gather {
    left: Cell<usize>,
    rows: RefCell<Vec<(i64, String)>>,
    failed: RefCell<Option<String>>,
    then: RefCell<Option<Then<Rows>>>,
}

/// What a shard counts: queries for ids it does not own that it sent
/// away, and queries it answered for other shards.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Counts {
    pub sent_away: u64,
    pub answered_for_others: u64,
    /// Chapter 17: questions from other shards found past their deadline
    /// when taken from the inbox, and questions not sent because the
    /// owner's inbox from this shard was full.
    pub late_for_others: u64,
    pub inbox_full: u64,
}

/// One shard: its number, its store, and the lanes to the others.
pub struct Shard {
    pub me: usize,
    pub shards: usize,
    pub store: Rc<Store>,
    here: Here<Msg>,
    waiting: RefCell<HashMap<u64, Waiting>>,
    next: Cell<u64>,
    counts: Cell<Counts>,
    /// Chapter 17: the deadline of the question the loop is running now
    /// (set by the server just before it asks the shard), and the most
    /// questions one lane may hold.
    pub by: Cell<Option<u64>>,
    pub max_inbox: Cell<Option<usize>>,
}

fn text(e: io::Error) -> String {
    e.to_string()
}

fn error(s: String) -> io::Error {
    if s == shed::LATE {
        return shed::late();
    }
    io::Error::other(s)
}

impl Shard {
    pub fn new(here: Here<Msg>, shards: usize, store: Rc<Store>) -> Rc<Shard> {
        Rc::new(Shard {
            me: here.me,
            shards,
            store,
            here,
            waiting: RefCell::new(HashMap::new()),
            next: Cell::new(0),
            counts: Cell::new(Counts::default()),
            by: Cell::new(None),
            max_inbox: Cell::new(None),
        })
    }

    pub fn counts(&self) -> Counts {
        self.counts.get()
    }

    /// Chapter 17: questions and answers waiting in the lanes to this
    /// shard.
    pub fn inbox(&self) -> usize {
        self.here.mail.waiting(self.me)
    }

    fn count(&self, f: impl FnOnce(&mut Counts)) {
        let mut c = self.counts.get();
        f(&mut c);
        self.counts.set(c);
    }

    /// Sends `ask` to shard `to`, keeping `w` for its answer. If the lane
    /// cannot wake the owner, the query fails here.
    fn send(&self, lp: &mut Loop, to: usize, ask: Ask, w: Waiting) {
        // Chapter 17: a full inbox at the owner refuses here, at once.
        let full = self
            .max_inbox
            .get()
            .is_some_and(|max| self.here.mail.in_lane(self.me, to) >= max);
        if full {
            self.count(|c| c.inbox_full += 1);
            return fail(lp, w, shed::BUSY.to_string());
        }
        let token = self.next.get();
        self.next.set(token + 1);
        self.waiting.borrow_mut().insert(token, w);
        self.count(|c| c.sent_away += 1);
        let msg = Msg::Ask {
            from: self.me,
            token,
            ask,
            by: self.by.get(),
        };
        if let Err(e) = self.here.mail.send(self.me, to, Note::Other(msg)) {
            let w = self.waiting.borrow_mut().remove(&token);
            let why = format!("shard {to} cannot be reached: {e}");
            if let Some(w) = w {
                answer(lp, w, Answer::Done(Err(why)));
            }
        }
    }

    /// Stores `value` under `id`: here if this shard owns it, else by the
    /// owner, through the lanes.
    pub fn put(&self, lp: &mut Loop, id: i64, value: Value, then: Then<()>) {
        let o = owner(id, self.shards);
        if o == self.me {
            return self.store.put(lp, id, value, then);
        }
        self.send(lp, o, Ask::Put(id, value), Waiting::Put(then));
    }

    /// The row `id`, from the shard that owns it.
    pub fn get(&self, lp: &mut Loop, id: i64, then: Then<Option<String>>) {
        let o = owner(id, self.shards);
        if o == self.me {
            return self.store.get(lp, id, then);
        }
        self.send(lp, o, Ask::Get(id), Waiting::Get(then));
    }

    /// The rows with ids in `range`, from every shard, in id order.
    pub fn scan(
        self: &Rc<Shard>,
        lp: &mut Loop,
        range: RangeInclusive<i64>,
        then: Then<Vec<(i64, String)>>,
    ) {
        let g = Rc::new(Gather {
            left: Cell::new(self.shards),
            rows: RefCell::new(Vec::new()),
            failed: RefCell::new(None),
            then: RefCell::new(Some(then)),
        });
        for k in 0..self.shards {
            if k != self.me {
                let w = Waiting::Scan(Rc::clone(&g));
                self.send(lp, k, Ask::Scan(range.clone()), w);
            }
        }
        let g2 = Rc::clone(&g);
        self.store.scan(
            lp,
            range,
            Box::new(move |lp, r| {
                gathered(lp, &g2, r.map_err(text));
            }),
        );
    }

    /// A message from another shard: a query to run on this shard's
    /// store, or the answer to one this shard sent.
    pub fn note(self: &Rc<Shard>, lp: &mut Loop, msg: Msg) {
        match msg {
            Msg::Ask {
                from,
                token,
                ask,
                by,
            } => {
                // Chapter 17: its asker has given up; do not run it.
                if by.is_some_and(|by| shed::wall_ms() > by) {
                    self.count(|c| c.late_for_others += 1);
                    let a = match ask {
                        Ask::Put(..) => Answer::Done(Err(shed::LATE.into())),
                        Ask::Get(_) => Answer::Row(Err(shed::LATE.into())),
                        Ask::Scan(_) => Answer::Rows(Err(shed::LATE.into())),
                    };
                    let msg = Msg::Answer { token, answer: a };
                    let _ =
                        self.here.mail.send(self.me, from, Note::Other(msg));
                    return;
                }
                self.run_for(lp, from, token, ask)
            }
            Msg::Answer { token, answer: a } => {
                let w = self.waiting.borrow_mut().remove(&token);
                if let Some(w) = w {
                    answer(lp, w, a);
                }
            }
        }
    }

    /// Runs another shard's query on this shard's store, and sends the
    /// answer back through the lane to `from`.
    fn run_for(
        self: &Rc<Shard>,
        lp: &mut Loop,
        from: usize,
        token: u64,
        a: Ask,
    ) {
        self.count(|c| c.answered_for_others += 1);
        let (me, here) = (self.me, self.here.clone());
        let back = move |a: Answer| {
            let msg = Msg::Answer { token, answer: a };
            // If the asker cannot be woken, it will not hear: it is gone.
            let _ = here.mail.send(me, from, Note::Other(msg));
        };
        match a {
            Ask::Put(id, v) => self.store.put(
                lp,
                id,
                v,
                Box::new(move |_, r| back(Answer::Done(r.map_err(text)))),
            ),
            Ask::Get(id) => self.store.get(
                lp,
                id,
                Box::new(move |_, r| back(Answer::Row(r.map_err(text)))),
            ),
            Ask::Scan(range) => self.store.scan(
                lp,
                range,
                Box::new(move |_, r| back(Answer::Rows(r.map_err(text)))),
            ),
        }
    }
}

/// An answer meets the query that waited for it.
fn answer(lp: &mut Loop, w: Waiting, a: Answer) {
    match (w, a) {
        (Waiting::Put(then), Answer::Done(r)) => then(lp, r.map_err(error)),
        (Waiting::Get(then), Answer::Row(r)) => then(lp, r.map_err(error)),
        (Waiting::Scan(g), Answer::Rows(r)) => gathered(lp, &g, r),
        (w, Answer::Done(Err(e))) => fail(lp, w, e),
        (w, _) => fail(lp, w, "a wrong answer".into()),
    }
}

/// A query that cannot be answered: its callback gets the reason.
fn fail(lp: &mut Loop, w: Waiting, why: String) {
    match w {
        Waiting::Put(then) => then(lp, Err(error(why))),
        Waiting::Get(then) => then(lp, Err(error(why))),
        Waiting::Scan(g) => gathered(lp, &g, Err(why)),
    }
}

/// One shard's part of a query asked of every shard. The last part calls
/// the query's callback with every row, in id order (each shard's rows
/// are its own, so no id comes twice).
fn gathered(
    lp: &mut Loop,
    g: &Rc<Gather>,
    r: Result<Vec<(i64, String)>, String>,
) {
    match r {
        Ok(rows) => g.rows.borrow_mut().extend(rows),
        Err(e) => {
            g.failed.borrow_mut().get_or_insert(e);
        }
    }
    g.left.set(g.left.get() - 1);
    if g.left.get() > 0 {
        return;
    }
    let Some(then) = g.then.borrow_mut().take() else {
        return;
    };
    if let Some(e) = g.failed.borrow_mut().take() {
        return then(lp, Err(error(e)));
    }
    let mut rows = std::mem::take(&mut *g.rows.borrow_mut());
    rows.sort_unstable_by_key(|r| r.0);
    then(lp, Ok(rows))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn four_shards_share_the_ids() {
        // Section 15.6's tiny example: 4,117 = 1,029 × 4 + 1.
        assert_eq!(owner(4117, 4), 1);
        assert_eq!(owner(4, 4), 0);
        assert_eq!(owner(-1, 4), 3);
        assert_eq!(owner(1_000_003, 6), 1);
        let mut each = [0; 6];
        for id in 1..=600 {
            each[owner(id, 6)] += 1;
        }
        assert_eq!(each, [100; 6]);
    }
}
