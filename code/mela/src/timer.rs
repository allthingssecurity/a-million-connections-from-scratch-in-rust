//! Chapter 6: timers. A timer is a time and what to do then: "phone 7,
//! at 10,120 ms: hang up if it has said nothing". The loop keeps every
//! timer in one structure, asks it for the nearest one before each wait,
//! sleeps no longer than that, and fires the ones that are due when it
//! wakes. Times are milliseconds on the loop's own monotonic clock, counted
//! from when it started.
//!
//! Three structures, one way to use them (`Timers`):
//! - `SortedList`: Karan's, every timer in one list in time order;
//! - `Heap`: a binary heap, the nearest timer always on top;
//! - `Wheel`: a hierarchical timing wheel, a ring of slots per level.

use std::time::{Duration, Instant};

/// Milliseconds on the loop's clock.
pub type Ms = u64;

/// What `add` hands back: enough to find the timer again to cancel it.
/// A handle whose timer has fired or been cancelled cancels nothing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Handle {
    due: Ms,
    key: u64,
}

impl Handle {
    pub fn due(&self) -> Ms {
        self.due
    }
}

/// The three structures, used the same way.
pub trait Timers {
    /// Keeps a timer due at `due`; `what` comes back when it fires.
    fn add(&mut self, due: Ms, what: u64) -> Handle;
    /// Forgets a timer before it fires. False if it is already gone.
    fn cancel(&mut self, h: Handle) -> bool;
    /// When the loop should wake next, or None with no timers. The wheel
    /// may say earlier than the nearest timer (the start of its slot).
    fn next_due(&self) -> Option<Ms>;
    /// Takes every timer due at or before `now`, adding its `what` to
    /// `fired`. Returns how many timers it moved down a level (the wheel's
    /// cascade; 0 for the others).
    fn fire(&mut self, now: Ms, fired: &mut Vec<u64>) -> usize;
    /// How many timers it holds.
    fn len(&self) -> usize;
    fn is_empty(&self) -> bool {
        self.len() == 0
    }
    /// The bytes it holds in memory for them (its vectors' capacity).
    fn bytes(&self) -> usize;
}

/// Which structure, by name (`--timers list|heap|wheel`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    List,
    Heap,
    Wheel,
}

impl Kind {
    pub fn parse(s: &str) -> Option<Kind> {
        match s {
            "list" => Some(Kind::List),
            "heap" => Some(Kind::Heap),
            "wheel" => Some(Kind::Wheel),
            _ => None,
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            Kind::List => "list",
            Kind::Heap => "heap",
            Kind::Wheel => "wheel",
        }
    }

    pub fn make(&self) -> Box<dyn Timers> {
        match self {
            Kind::List => Box::new(SortedList::default()),
            Kind::Heap => Box::new(Heap::default()),
            Kind::Wheel => Box::new(Wheel::new(6, 6)),
        }
    }
}

/// The loop's clock: milliseconds since it started, from the monotonic
/// clock (`Instant`), which only goes forward. Never the time of day.
#[derive(Clone, Copy, Debug)]
pub struct Clock {
    start: Instant,
}

impl Clock {
    pub fn start() -> Clock {
        Clock {
            start: Instant::now(),
        }
    }

    /// Whole milliseconds since the start, rounded down.
    pub fn now(&self) -> Ms {
        self.start.elapsed().as_millis() as Ms
    }

    /// Milliseconds since the start, with the fraction.
    pub fn now_f(&self) -> f64 {
        self.start.elapsed().as_secs_f64() * 1000.0
    }

    /// The timeout for the kernel's wait: the milliseconds until `due`,
    /// rounded UP, so the loop never wakes before a timer is due (and
    /// then finds nothing to fire, and waits 0 ms, and again). -1: no
    /// timer, wait as long as it takes.
    pub fn timeout(&self, due: Option<Ms>) -> i32 {
        let Some(due) = due else { return -1 };
        let left =
            Duration::from_millis(due).saturating_sub(self.start.elapsed());
        left.as_nanos().div_ceil(1_000_000).min(i32::MAX as u128) as i32
    }
}

// --- Karan's sorted list ---

/// Every timer in one vector, in time order, the latest first and the
/// nearest last, so firing takes from the end. Adding and cancelling
/// find the place by halving (a binary search), then move every timer
/// after it one place along.
#[derive(Default)]
pub struct SortedList {
    /// (due, sequence number, what): the sequence number tells apart two
    /// timers due at the same millisecond.
    tickets: Vec<(Ms, u64, u64)>,
    next: u64,
}

impl SortedList {
    /// Builds a list from many timers at once (sorting once is far
    /// quicker than adding one by one); for the measurements.
    pub fn from_many(dues: &[(Ms, u64)]) -> SortedList {
        let mut tickets: Vec<(Ms, u64, u64)> = dues
            .iter()
            .enumerate()
            .map(|(k, &(due, what))| (due, k as u64, what))
            .collect();
        tickets.sort_unstable_by_key(|t| std::cmp::Reverse((t.0, t.1)));
        let next = dues.len() as u64;
        SortedList { tickets, next }
    }

    /// Where a timer due at `due` with number `key` belongs: after every
    /// later one.
    fn place(&self, due: Ms, key: u64) -> usize {
        self.tickets.partition_point(|t| (t.0, t.1) > (due, key))
    }
}

impl Timers for SortedList {
    fn add(&mut self, due: Ms, what: u64) -> Handle {
        let key = self.next;
        self.next += 1;
        let at = self.place(due, key);
        // Every ticket from `at` on moves one place along to make room.
        self.tickets.insert(at, (due, key, what));
        Handle { due, key }
    }

    fn cancel(&mut self, h: Handle) -> bool {
        let at = self.place(h.due, h.key);
        match self.tickets.get(at) {
            Some(t) if (t.0, t.1) == (h.due, h.key) => {
                self.tickets.remove(at); // and they all move back
                true
            }
            _ => false,
        }
    }

    fn next_due(&self) -> Option<Ms> {
        self.tickets.last().map(|t| t.0)
    }

    fn fire(&mut self, now: Ms, fired: &mut Vec<u64>) -> usize {
        while let Some(&(due, _, what)) = self.tickets.last() {
            if due > now {
                break;
            }
            self.tickets.pop();
            fired.push(what);
        }
        0
    }

    fn len(&self) -> usize {
        self.tickets.len()
    }

    fn bytes(&self) -> usize {
        self.tickets.capacity() * size_of::<(Ms, u64, u64)>()
    }
}

// --- the binary heap ---

/// Marks a slot that holds no timer.
const FREE: u32 = u32::MAX;

/// A binary heap in a vector: the timer at place i is due no later than
/// the two at places 2i + 1 and 2i + 2, so the nearest is at place 0.
/// Each timer also has a slot that knows its place, so it can be found
/// to cancel it without a search.
#[derive(Default)]
pub struct Heap {
    heap: Vec<(Ms, u32)>, // (due, slot)
    slots: Vec<Slot>,
    free: Vec<u32>,
}

#[derive(Clone, Copy)]
struct Slot {
    at: u32,    // its place in `heap`, or FREE
    round: u32, // counts reuses, so an old handle cancels nothing
    what: u64,
}

fn key(slot: u32, round: u32) -> u64 {
    (round as u64) << 32 | slot as u64
}

fn unkey(k: u64) -> (u32, u32) {
    (k as u32, (k >> 32) as u32)
}

impl Heap {
    /// Moves the timer at `i` up while it is due before its parent.
    fn up(&mut self, mut i: usize) {
        while i > 0 {
            let parent = (i - 1) / 2;
            if self.heap[parent].0 <= self.heap[i].0 {
                break;
            }
            self.swap(i, parent);
            i = parent;
        }
    }

    /// Moves the timer at `i` down while a child is due before it.
    fn down(&mut self, mut i: usize) {
        loop {
            let (l, r) = (2 * i + 1, 2 * i + 2);
            let mut first = i;
            if l < self.heap.len() && self.heap[l].0 < self.heap[first].0 {
                first = l;
            }
            if r < self.heap.len() && self.heap[r].0 < self.heap[first].0 {
                first = r;
            }
            if first == i {
                break;
            }
            self.swap(i, first);
            i = first;
        }
    }

    fn swap(&mut self, i: usize, j: usize) {
        self.heap.swap(i, j);
        self.slots[self.heap[i].1 as usize].at = i as u32;
        self.slots[self.heap[j].1 as usize].at = j as u32;
    }

    /// Takes the timer at place `i` out: the last one fills the hole and
    /// moves up or down to where it belongs.
    fn take(&mut self, i: usize) -> u64 {
        let last = self.heap.len() - 1;
        self.swap(i, last);
        let (_, slot) = self.heap.pop().expect("not empty");
        if i < self.heap.len() {
            self.down(i);
            self.up(i);
        }
        let s = &mut self.slots[slot as usize];
        s.at = FREE;
        s.round = s.round.wrapping_add(1);
        self.free.push(slot);
        s.what
    }
}

impl Timers for Heap {
    fn add(&mut self, due: Ms, what: u64) -> Handle {
        let slot = self.free.pop().unwrap_or_else(|| {
            self.slots.push(Slot {
                at: FREE,
                round: 0,
                what: 0,
            });
            (self.slots.len() - 1) as u32
        });
        let at = self.heap.len();
        let s = &mut self.slots[slot as usize];
        (s.at, s.what) = (at as u32, what);
        let round = s.round;
        // At the bottom, then up past every parent due later.
        self.heap.push((due, slot));
        self.up(at);
        Handle {
            due,
            key: key(slot, round),
        }
    }

    fn cancel(&mut self, h: Handle) -> bool {
        let (slot, round) = unkey(h.key);
        match self.slots.get(slot as usize) {
            Some(s) if s.round == round && s.at != FREE => {
                self.take(s.at as usize);
                true
            }
            _ => false,
        }
    }

    fn next_due(&self) -> Option<Ms> {
        self.heap.first().map(|t| t.0)
    }

    fn fire(&mut self, now: Ms, fired: &mut Vec<u64>) -> usize {
        while self.heap.first().is_some_and(|t| t.0 <= now) {
            fired.push(self.take(0));
        }
        0
    }

    fn len(&self) -> usize {
        self.heap.len()
    }

    fn bytes(&self) -> usize {
        self.heap.capacity() * size_of::<(Ms, u32)>()
            + self.slots.capacity() * size_of::<Slot>()
            + self.free.capacity() * size_of::<u32>()
    }
}

// --- the hierarchical timing wheel ---

/// Marks the end of a slot's chain.
const NONE: u32 = u32::MAX;

/// A hierarchical timing wheel. Level 0 has a slot per millisecond, level
/// 1 a slot per `slots` milliseconds, level 2 per `slots` × `slots`, and
/// so on. A timer goes into the level whose slots are just fine enough to
/// tell it apart from now; when its slot comes round it moves down to a
/// finer level (the cascade), until level 0, where it fires.
pub struct Wheel {
    bits: u32, // slots per level = 2^bits (6: 64 slots)
    levels: usize,
    now: Ms, // every slot that starts at or before `now` has been emptied
    heads: Vec<u32>, // first timer in each slot, levels × slots
    occupied: Vec<u64>, // per level, bit s set: slot s has a timer
    nodes: Vec<Node>,
    free: Vec<u32>,
    count: usize,
}

#[derive(Clone, Copy)]
struct Node {
    due: Ms,
    what: u64,
    prev: u32,
    next: u32,
    round: u32,
    level: u8,
    slot: u8, // NONE as u8 never happens: at most 64 slots
}

impl Wheel {
    /// A wheel of `levels` levels of 2^`bits` slots (at most 64).
    pub fn new(bits: u32, levels: usize) -> Wheel {
        assert!((1..=6).contains(&bits) && levels >= 1);
        assert!(bits as usize * levels < 64);
        let slots = 1usize << bits;
        Wheel {
            bits,
            levels,
            now: 0,
            heads: vec![NONE; levels * slots],
            occupied: vec![0; levels],
            nodes: Vec::new(),
            free: Vec::new(),
            count: 0,
        }
    }

    fn mask(&self) -> u64 {
        (1u64 << self.bits) - 1
    }

    /// The level and slot for a timer due at `due`, seen from `self.now`:
    /// the level is set by the highest bit in which `due` and `now`
    /// differ, the slot by `due`'s digits at that level.
    pub fn level_and_slot(&self, due: Ms) -> (usize, usize) {
        let top = self.bits as usize * self.levels;
        // Past the last level's reach: park it at the far end for now; it
        // is placed again when that slot comes round.
        let due = due.max(self.now).min(self.now + (1 << top) - 1);
        let differ = (due ^ self.now) | self.mask();
        let highest = 63 - differ.leading_zeros();
        let level = (highest / self.bits) as usize;
        let level = level.min(self.levels - 1);
        let slot = (due >> (self.bits as usize * level)) & self.mask();
        (level, slot as usize)
    }

    fn link(&mut self, n: u32) {
        let due = self.nodes[n as usize].due;
        let (level, slot) = self.level_and_slot(due);
        let head = level * (1 << self.bits) + slot;
        let old = self.heads[head];
        let node = &mut self.nodes[n as usize];
        (node.level, node.slot) = (level as u8, slot as u8);
        (node.prev, node.next) = (NONE, old);
        if old != NONE {
            self.nodes[old as usize].prev = n;
        }
        self.heads[head] = n;
        self.occupied[level] |= 1 << slot;
    }

    fn unlink(&mut self, n: u32) {
        let Node {
            prev,
            next,
            level,
            slot,
            ..
        } = self.nodes[n as usize];
        let head = level as usize * (1 << self.bits) + slot as usize;
        if prev == NONE {
            self.heads[head] = next;
        } else {
            self.nodes[prev as usize].next = next;
        }
        if next != NONE {
            self.nodes[next as usize].prev = prev;
        }
        if self.heads[head] == NONE {
            self.occupied[level as usize] &= !(1 << slot);
        }
    }

    /// The next slot to come round, at any level: (when it starts, level,
    /// slot). Each level's occupied slots are bits in one number, so
    /// finding the next one is a rotation and a count of zeros.
    fn next_slot(&self) -> Option<(Ms, usize, usize)> {
        let slots = 1u64 << self.bits;
        let mut best: Option<(Ms, usize, usize)> = None;
        for level in 0..self.levels {
            let busy = self.occupied[level];
            if busy == 0 {
                continue;
            }
            let shift = self.bits as u64 * level as u64;
            let now_slot = (self.now >> shift) & self.mask();
            // Level 0 from now's slot on; a coarser level from the slot
            // after now's (now's own has been emptied). Bits past the end
            // wrap round to the next turn of that level.
            let from = if level == 0 { now_slot } else { now_slot + 1 };
            let ahead = if from < slots { busy >> from } else { 0 };
            let d = if ahead != 0 {
                ahead.trailing_zeros() as u64
            } else {
                slots - from + busy.trailing_zeros() as u64
            };
            let level_start = self.now & !((slots << shift) - 1);
            let when = level_start + ((from + d) << shift);
            let slot = ((from + d) & self.mask()) as usize;
            if best.is_none_or(|b| when < b.0) {
                best = Some((when, level, slot));
            }
        }
        best
    }
}

impl Timers for Wheel {
    fn add(&mut self, due: Ms, what: u64) -> Handle {
        let n = self.free.pop().unwrap_or_else(|| {
            self.nodes.push(Node {
                due: 0,
                what: 0,
                prev: NONE,
                next: NONE,
                round: 0,
                level: 0,
                slot: 0,
            });
            (self.nodes.len() - 1) as u32
        });
        let node = &mut self.nodes[n as usize];
        (node.due, node.what) = (due, what);
        let round = node.round;
        self.link(n); // one slot, at the front of its chain
        self.count += 1;
        Handle {
            due,
            key: key(n, round),
        }
    }

    fn cancel(&mut self, h: Handle) -> bool {
        let (n, round) = unkey(h.key);
        match self.nodes.get(n as usize) {
            Some(node) if node.round == round && node.next != n => {
                self.unlink(n);
                let node = &mut self.nodes[n as usize];
                node.round = node.round.wrapping_add(1);
                node.next = n; // marks it free
                self.free.push(n);
                self.count -= 1;
                true
            }
            _ => false,
        }
    }

    fn next_due(&self) -> Option<Ms> {
        self.next_slot().map(|(when, _, _)| when)
    }

    fn fire(&mut self, now: Ms, fired: &mut Vec<u64>) -> usize {
        let mut moved = 0;
        while let Some((when, level, slot)) = self.next_slot() {
            if when > now {
                break;
            }
            // The wheel's time reaches this slot: take its whole chain.
            self.now = self.now.max(when);
            let head = level * (1 << self.bits) + slot;
            let mut n = std::mem::replace(&mut self.heads[head], NONE);
            self.occupied[level] &= !(1 << slot);
            while n != NONE {
                let next = self.nodes[n as usize].next;
                if self.nodes[n as usize].due <= now {
                    let node = &mut self.nodes[n as usize];
                    fired.push(node.what);
                    node.round = node.round.wrapping_add(1);
                    node.next = n; // marks it free
                    self.free.push(n);
                    self.count -= 1;
                } else {
                    self.link(n); // down to a finer level
                    moved += 1;
                }
                n = next;
            }
        }
        self.now = self.now.max(now);
        moved
    }

    fn len(&self) -> usize {
        self.count
    }

    fn bytes(&self) -> usize {
        self.nodes.capacity() * size_of::<Node>()
            + self.heads.capacity() * size_of::<u32>()
            + self.occupied.capacity() * size_of::<u64>()
            + self.free.capacity() * size_of::<u32>()
    }
}

// --- Chetan's measurement: `mela timers` ---

/// What one measurement found, per timer, in nanoseconds.
#[derive(Debug, Default)]
pub struct Measured {
    pub build_ms: f64,
    pub add_ns: f64,
    pub cancel_ns: f64,
    pub fire_ns: f64,
    /// The loop's clock when the last of the `ops` timers fired.
    pub fired_by: Ms,
    /// Timers the wheel moved down a level while those fired.
    pub moved: usize,
    pub bytes: usize,
    /// `memory()` just before the structure was built, and just after.
    pub memory: (u64, u64),
}

/// A small, fixed sequence of numbers that look random (xorshift), so
/// every structure and every run gets the same timers.
pub struct Dice(u64);

impl Dice {
    pub fn new(seed: u64) -> Dice {
        Dice(seed.max(1))
    }

    pub fn roll(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

/// The longest timer in the measurements: 60 s, a phone's idle timeout.
pub const SPAN: Ms = 60_000;

/// `held` timers due at random over the next 60 s; then the cost, per
/// timer, of adding `ops` more, of cancelling those `ops` (in random
/// order), and of firing the first `ops` to come due, the loop's clock
/// moving 1 ms at a time. `memory` is read just before the structure is
/// built and just after (the process's resident memory, for example).
pub fn measure(
    kind: Kind,
    held: usize,
    ops: usize,
    memory: &dyn Fn() -> u64,
) -> Measured {
    let mut dice = Dice::new(2026);
    let dues: Vec<(Ms, u64)> = (0..held as u64)
        .map(|k| (1 + dice.roll() % SPAN, k))
        .collect();
    let more: Vec<Ms> = (0..ops).map(|_| 1 + dice.roll() % SPAN).collect();
    let mut order: Vec<usize> = (0..ops).collect();
    for i in (1..ops).rev() {
        order.swap(i, dice.roll() as usize % (i + 1));
    }
    let mut m = Measured::default();
    let before = memory();
    let t = Instant::now();
    let mut timers: Box<dyn Timers> = match kind {
        Kind::List => Box::new(SortedList::from_many(&dues)),
        _ => {
            let mut timers = kind.make();
            for &(due, what) in &dues {
                timers.add(due, what);
            }
            timers
        }
    };
    m.build_ms = t.elapsed().as_secs_f64() * 1000.0;
    m.memory = (before, memory());
    m.bytes = timers.bytes();
    let per = |t: Instant, n: usize| t.elapsed().as_nanos() as f64 / n as f64;
    let t = Instant::now();
    let handles: Vec<Handle> = more
        .iter()
        .enumerate()
        .map(|(k, &due)| timers.add(due, (held + k) as u64))
        .collect();
    m.add_ns = per(t, ops);
    let t = Instant::now();
    for &k in &order {
        timers.cancel(handles[k]);
    }
    m.cancel_ns = per(t, ops);
    let mut fired = Vec::with_capacity(ops + 1024);
    let (t, mut now) = (Instant::now(), 0);
    while fired.len() < ops.min(held) {
        now += 1;
        m.moved += timers.fire(now, &mut fired);
    }
    m.fire_ns = per(t, fired.len().max(1));
    m.fired_by = now;
    m
}

#[cfg(test)]
mod tests {
    use super::*;

    fn all() -> Vec<Box<dyn Timers>> {
        vec![
            Box::new(SortedList::default()),
            Box::new(Heap::default()),
            Box::new(Wheel::new(6, 6)),
            Box::new(Wheel::new(3, 2)), // 8 slots, two levels: 64 ms
        ]
    }

    #[test]
    fn three_phones_fire_in_time_order() {
        for mut t in all() {
            t.add(130, 7);
            t.add(40, 5);
            t.add(75, 6);
            let mut fired = Vec::new();
            t.fire(39, &mut fired);
            assert!(fired.is_empty());
            t.fire(80, &mut fired);
            assert_eq!(fired, vec![5, 6]);
            t.fire(130, &mut fired);
            assert_eq!(fired, vec![5, 6, 7]);
            assert!(t.is_empty() && t.next_due().is_none());
        }
    }

    #[test]
    fn a_cancelled_timer_never_fires() {
        for mut t in all() {
            let a = t.add(50, 1);
            let b = t.add(60, 2);
            assert!(t.cancel(a));
            assert!(!t.cancel(a)); // twice: nothing left to cancel
            let mut fired = Vec::new();
            t.fire(100, &mut fired);
            assert_eq!(fired, vec![2]);
            assert!(!t.cancel(b)); // it fired: the handle is stale
        }
    }

    #[test]
    fn a_reset_moves_the_timer() {
        // An idle timeout, reset when the phone speaks at 30 ms.
        for mut t in all() {
            let h = t.add(50, 9);
            t.fire(30, &mut Vec::new());
            assert!(t.cancel(h));
            t.add(30 + 50, 9);
            let mut fired = Vec::new();
            t.fire(79, &mut fired);
            assert!(fired.is_empty());
            t.fire(80, &mut fired);
            assert_eq!(fired, vec![9]);
        }
    }

    #[test]
    fn the_heap_keeps_its_order() {
        let mut h = Heap::default();
        for (k, due) in [5, 3, 8, 1, 9, 2, 7].into_iter().enumerate() {
            h.add(due, k as u64);
        }
        // The nearest on top, and every parent no later than its children.
        assert_eq!(h.next_due(), Some(1));
        for i in 1..h.heap.len() {
            assert!(h.heap[(i - 1) / 2].0 <= h.heap[i].0);
        }
    }

    #[test]
    fn a_wheel_of_8_slots() {
        // Two levels of 8: level 0 a slot per ms (0 to 7 ms ahead), level 1
        // a slot per 8 ms (up to 63 ms ahead).
        let mut w = Wheel::new(3, 2);
        assert_eq!(w.level_and_slot(5), (0, 5));
        assert_eq!(w.level_and_slot(13), (1, 1)); // 13 = 1 × 8 + 5
        assert_eq!(w.level_and_slot(42), (1, 5)); // 42 = 5 × 8 + 2
        w.add(13, 1);
        w.add(42, 2);
        // The nearest slot is level 1's slot 1, which starts at 8 ms.
        assert_eq!(w.next_due(), Some(8));
        let mut fired = Vec::new();
        assert_eq!(w.fire(8, &mut fired), 1); // 13 moves to level 0
        assert!(fired.is_empty());
        assert_eq!(w.level_and_slot(13), (0, 5));
        assert_eq!(w.next_due(), Some(13));
        w.fire(13, &mut fired);
        assert_eq!(fired, vec![1]);
        assert_eq!(w.next_due(), Some(40)); // 42's slot starts at 5 × 8
    }

    #[test]
    fn the_wheel_cascades_one_timer_10_seconds_out() {
        // The chapter's slow motion: a phone at 120 ms, idle for 10 s.
        let mut w = Wheel::new(6, 6);
        w.fire(120, &mut Vec::new());
        w.add(10_120, 1);
        assert_eq!(w.level_and_slot(10_120), (2, 2));
        let mut wakes = Vec::new();
        let mut fired = Vec::new();
        while let Some(t) = w.next_due() {
            wakes.push(t);
            w.fire(t, &mut fired);
        }
        assert_eq!(wakes, vec![8192, 10_112, 10_120]);
        assert_eq!(fired, vec![1]);
    }

    #[test]
    fn the_three_agree() {
        // Many timers, cancels and firings, the same answers from each.
        let mut seed = 7u64;
        let mut rand = move || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let mut ts = all();
        let mut handles: Vec<Vec<Handle>> = vec![Vec::new(); ts.len()];
        let mut fired: Vec<Vec<u64>> = vec![Vec::new(); ts.len()];
        let mut now = 0;
        for step in 0..5_000u64 {
            let due = now + rand() % 200;
            let cancel = rand() % 3 == 0;
            let pick = rand() as usize;
            for (k, t) in ts.iter_mut().enumerate() {
                handles[k].push(t.add(due, step));
                if cancel {
                    let h = handles[k][pick % handles[k].len()];
                    t.cancel(h);
                }
            }
            now += rand() % 3;
            for (k, t) in ts.iter_mut().enumerate() {
                let mut f = Vec::new();
                t.fire(now, &mut f);
                f.sort();
                fired[k].extend(f);
            }
        }
        for k in 1..ts.len() {
            assert_eq!(fired[0], fired[k]);
            assert_eq!(ts[0].len(), ts[k].len());
        }
    }

    #[test]
    fn rounding_up_never_wakes_early() {
        let c = Clock::start();
        assert_eq!(c.timeout(None), -1);
        assert!(c.timeout(Some(c.now() + 5)) >= 5);
        assert_eq!(c.timeout(Some(0)), 0); // already due
    }
}
