//! Chapter 11: a tiny database server on mela's loop. It speaks
//! PostgreSQL's wire protocol (`pgwire.rs`), so `psql` can connect to it,
//! reads the six SQL sentences of `sql.rs`, and keeps one table, notices,
//! in the store (`store/`): a commit log, a memtable, SSTables and
//! compaction, the way ScyllaDB and Cassandra keep theirs. One thread
//! serves every line; the back room does the file work.

use crate::buffer::{InBuf, WriteQueue};
use crate::cores::{self, Here, Plan, Server, Welcome};
use crate::echo::say;
use crate::locked::{self, Table};
use crate::pgwire::{self, Front, PgError, Reader};
use crate::runtime::Loop;
use crate::shards::{self, Msg, Shard};
use crate::sql::{self, Statement};
use crate::store::log::Value;
use crate::store::{self, Opened, Store, Then};
use crate::sys::cpu::thread_cpu;
use crate::sys::memory::resident_kib;
use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::io::{self, ErrorKind};
use std::net::{SocketAddr, SocketAddrV4, TcpListener, TcpStream};
use std::ops::RangeInclusive;
use std::os::fd::{AsRawFd, RawFd};
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::Ordering::Relaxed;
use std::time::{Duration, Instant};

#[derive(Clone, Debug)]
pub struct Options {
    pub store: store::Options,
    pub workers: usize,
    /// Every message in and out, for one phone in slow motion.
    pub show: bool,
}

/// The server's settings that psql keeps a copy of. psql reads
/// server_version to choose what it may send; mela reports the version
/// of the psql the book uses, and uses none of it itself.
pub const PARAMETERS: [(&str, &str); 6] = [
    ("server_version", "19.0 (mela)"),
    ("server_encoding", "UTF8"),
    ("client_encoding", "UTF8"),
    ("DateStyle", "ISO, MDY"),
    ("integer_datetimes", "on"),
    ("standard_conforming_strings", "on"),
];

/// What the server has done, for its report.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Counts {
    phones: usize,
    queries: u64,
    errors: u64,
    bad: u64,
}

/// Chapter 15: who keeps the rows for this loop's phones: chapter 11's
/// one store, a shard of the rows (`shards.rs`), or Karan's one table
/// behind a lock (`locked.rs`).
#[derive(Clone)]
pub enum Keeper {
    One(Rc<Store>),
    Shard(Rc<Shard>),
    Locked(Rc<Table>, Arc<locked::Shared>),
}

impl Keeper {
    fn put(&self, lp: &mut Loop, id: i64, v: Value, then: Then<()>) {
        match self {
            Keeper::One(s) => s.put(lp, id, v, then),
            Keeper::Shard(s) => s.put(lp, id, v, then),
            Keeper::Locked(t, _) => t.put(lp, id, v, then),
        }
    }

    fn get(&self, lp: &mut Loop, id: i64, then: Then<Option<String>>) {
        match self {
            Keeper::One(s) => s.get(lp, id, then),
            Keeper::Shard(s) => s.get(lp, id, then),
            Keeper::Locked(t, _) => t.get(lp, id, then),
        }
    }

    fn scan(
        &self,
        lp: &mut Loop,
        ids: RangeInclusive<i64>,
        then: Then<Vec<(i64, String)>>,
    ) {
        match self {
            Keeper::One(s) => s.scan(lp, ids, then),
            Keeper::Shard(s) => s.scan(lp, ids, then),
            Keeper::Locked(t, _) => t.scan(lp, ids, then),
        }
    }

    fn counts(&self) -> store::Counts {
        match self {
            Keeper::One(s) => s.counts(),
            Keeper::Shard(s) => s.store.counts(),
            Keeper::Locked(t, _) => store::Counts {
                rows_in_memory: t.rows(),
                ..t.counts()
            },
        }
    }

    /// For the report: what the shard sent away and answered for others,
    /// or how often the shared table's lock was found taken.
    fn more(&self) -> String {
        match self {
            Keeper::One(_) => String::new(),
            Keeper::Shard(s) => {
                let c = s.counts();
                format!(
                    "; sent to other shards: {}, answered for other shards: {}",
                    c.sent_away, c.answered_for_others
                )
            }
            Keeper::Locked(_, sh) => format!(
                "; the table's lock (all loops): taken {}, found held by \
                 another loop {}",
                sh.takes.load(Relaxed),
                sh.waits.load(Relaxed)
            ),
        }
    }
}

struct Site {
    opts: Options,
    rows: Keeper,
    /// Chapter 15: "shard 2: " before the report, and what the startup
    /// answer tells a phone about the shards.
    label: String,
    extra: Vec<(String, String)>,
    counts: Cell<Counts>,
    next: Cell<u64>,
    /// The last report: when, the loop's CPU then, and the counts.
    last: RefCell<(Instant, Duration, Counts, store::Counts)>,
}

impl Site {
    fn count(&self, f: impl FnOnce(&mut Counts)) {
        let mut c = self.counts.get();
        f(&mut c);
        self.counts.set(c);
    }

    fn show(&self, what: &str) {
        if self.opts.show {
            say(what);
        }
    }

    /// Once a second, if anything moved: the phones, the queries and the
    /// writes a second, the writes each sync carried, the loop's own CPU
    /// and the server's memory.
    fn report(&self) {
        let (c, s) = (self.counts.get(), self.rows.counts());
        let now = Instant::now();
        let cpu = thread_cpu().unwrap_or_default();
        let mut last = self.last.borrow_mut();
        let (t0, cpu0, c0, s0) = *last;
        // Quiet and nobody on the line: nothing to say. With phones on the
        // line, a report every second, so that the quiet ones show too.
        if c == c0 && s == s0 && c.phones == 0 {
            return;
        }
        *last = (now, cpu, c, s);
        let secs = now.duration_since(t0).as_secs_f64().max(1e-9);
        let syncs = s.syncs - s0.syncs;
        let per_sync = if syncs == 0 {
            "no syncs".to_string()
        } else {
            let w = s.synced_writes - s0.synced_writes;
            format!("{:.1} writes a sync", w as f64 / syncs as f64)
        };
        say(&format!(
            "{}phones on the line: {}, queries: {} ({:.0} a second), writes: \
             {} ({:.0} a second), syncs: {} ({per_sync}); memtable rows: {}, \
             SSTables: {}, flushes: {}, compactions: {}; the loop's CPU: \
             {:.1}% of a core; resident {} KiB{}",
            self.label,
            c.phones,
            c.queries,
            (c.queries - c0.queries) as f64 / secs,
            s.writes,
            (s.writes - s0.writes) as f64 / secs,
            s.syncs,
            s.rows_in_memory,
            s.tables,
            s.flushes,
            s.compactions,
            100.0 * (cpu - cpu0).as_secs_f64() / secs,
            resident_kib().unwrap_or(0),
            self.rows.more()
        ));
    }
}

/// One phone's line.
struct Conn {
    n: u64,
    line: Option<TcpStream>,
    fd: RawFd,
    inb: InBuf,
    reader: Reader,
    out: WriteQueue,
    /// A query is with the store: no next message until it is answered.
    busy: bool,
    /// Hang up once the write queue is empty.
    closing: bool,
}

type Line = Rc<RefCell<Conn>>;

/// The bytes one line's state takes, before its buffers hold anything:
/// the `Conn` in its `RefCell`, and the `Rc`'s two counts.
pub fn line_bytes() -> usize {
    size_of::<RefCell<Conn>>() + 2 * size_of::<usize>()
}

/// Says what the store found on the disk, before the first phone.
pub fn say_opened(o: &Opened) {
    say(&format!(
        "store: {} SSTables ({} rows){}; commit log: {} segments replayed \
         ({} writes), {} skipped (already in an SSTable), torn tail: {} bytes \
         cut",
        o.tables,
        o.table_rows,
        if o.replaced > 0 {
            format!(", {} left over from a compaction deleted", o.replaced)
        } else {
            String::new()
        },
        o.segments_replayed,
        o.rows_replayed,
        o.segments_skipped,
        o.torn_bytes
    ));
    say(&format!(
        "resident {} KiB before the first phone",
        resident_kib().unwrap_or(0)
    ));
}

/// The server, on every listener, until the program stops.
pub fn serve(listeners: Vec<TcpListener>, opts: Options) -> io::Result<()> {
    let (store, opened) = Store::open(opts.store.clone())?;
    say_opened(&opened);
    let mut lp = Loop::new(opts.workers, opts.show)?;
    store.start(&mut lp);
    let site = site(opts, Keeper::One(store), String::new(), Vec::new());
    for l in listeners {
        l.set_nonblocking(true)?;
        lp.add_listener(l.as_raw_fd())?;
        on_call(&mut lp, &site, Rc::new(l));
    }
    every_second(&mut lp, Rc::clone(&site));
    lp.run()
}

fn site(
    opts: Options,
    rows: Keeper,
    label: String,
    extra: Vec<(String, String)>,
) -> Rc<Site> {
    let c0 = Counts::default();
    Rc::new(Site {
        opts,
        rows,
        label,
        extra,
        counts: Cell::new(c0),
        next: Cell::new(0),
        last: RefCell::new((
            Instant::now(),
            thread_cpu().unwrap_or_default(),
            Counts {
                phones: usize::MAX,
                ..c0
            },
            store::Counts::default(),
        )),
    })
}

// --- Chapter 15: the database on every core ---

/// How `serve_shards` shares the rows.
#[derive(Clone, Debug)]
pub struct Sharding {
    /// Shard-aware phones call shard k on `port + k`, its own listener.
    pub shard_port: Option<u16>,
}

/// One shard on each of `plan.loops` loops (`shards.rs`). Shard k keeps
/// its rows in `opts.store.dir`/shard-k. Each says what its store found
/// on the disk, and whether any replayed row belongs to another shard.
pub fn serve_shards(plan: Plan, opts: Options, sh: Sharding) -> io::Result<()> {
    let n = plan.loops;
    let on_ports: Vec<SocketAddrV4> = plan.ports.clone();
    cores::run(plan, move |lp: &mut Loop, here: &Here<Msg>| {
        let k = here.me;
        let mut o = opts.clone();
        o.store.dir = opts.store.dir.join(format!("shard-{k}"));
        let (store, opened) = Store::open(o.store.clone())?;
        let label = format!("shard {k}: ");
        let strays = store.in_memory_not(|id| shards::owner(id, n) == k);
        say(&format!(
            "{label}store in {}; {} SSTables ({} rows); commit log: {} \
             segments replayed ({} writes), torn tail: {} bytes cut; rows in \
             memory that belong to another shard: {strays}",
            o.store.dir.display(),
            opened.tables,
            opened.table_rows,
            opened.segments_replayed,
            opened.rows_replayed,
            opened.torn_bytes
        ));
        store.start(lp);
        let shard = Shard::new(here.clone(), n, store);
        let mut extra = vec![("mela_shards".to_string(), n.to_string())];
        if let Some(p) = sh.shard_port {
            extra.push(("mela_shard_port".to_string(), p.to_string()));
        }
        let site = site(o, Keeper::Shard(Rc::clone(&shard)), label, extra);
        every_second(lp, Rc::clone(&site));
        let s1 = Rc::clone(&site);
        let welcome: Welcome =
            Rc::new(move |lp: &mut Loop, line: TcpStream| take(lp, &s1, line));
        if let Some(p) = sh.shard_port {
            let ip =
                on_ports.first().map_or([127, 0, 0, 1].into(), |a| *a.ip());
            let port =
                p.checked_add(k as u16).ok_or(ErrorKind::InvalidInput)?;
            let l = TcpListener::bind(SocketAddrV4::new(ip, port))?;
            cores::listen_here(lp, here, l, Rc::clone(&welcome))?;
        }
        let s2 = Rc::clone(&site);
        Ok(Server {
            welcome,
            note: Rc::new(move |lp: &mut Loop, m: Msg| shard.note(lp, m)),
            counts: Rc::new(move || {
                let c = s2.counts.get();
                (c.phones as u64, c.queries)
            }),
        })
    })
}

/// Karan's version: `plan.loops` loops and one table behind one lock
/// (`locked.rs`); each loop's commit log in `opts.store.dir`/loop-k.
pub fn serve_locked(plan: Plan, opts: Options) -> io::Result<()> {
    let (shared, replayed) = locked::Shared::open(&opts.store.dir, plan.loops)?;
    say(&format!(
        "one table behind one lock for {} loops; {replayed} writes read \
         back from their commit logs",
        plan.loops
    ));
    cores::run(plan, move |lp: &mut Loop, here: &Here<()>| {
        let k = here.me;
        let dir = opts.store.dir.join(format!("loop-{k}"));
        let t = Table::new(Arc::clone(&shared), &dir, opts.store.sync);
        let keeper = Keeper::Locked(t, Arc::clone(&shared));
        let site =
            site(opts.clone(), keeper, format!("loop {k}: "), Vec::new());
        every_second(lp, Rc::clone(&site));
        let (s1, s2) = (Rc::clone(&site), Rc::clone(&site));
        Ok(Server {
            welcome: Rc::new(move |lp: &mut Loop, line: TcpStream| {
                take(lp, &s1, line)
            }),
            note: Rc::new(|_: &mut Loop, ()| {}),
            counts: Rc::new(move || {
                let c = s2.counts.get();
                (c.phones as u64, c.queries)
            }),
        })
    })
}

/// A phone given to this loop: its line, served like any other.
fn take(lp: &mut Loop, site: &Rc<Site>, line: TcpStream) {
    let from = line.peer_addr();
    let r = from.and_then(|from| welcome(lp, site, line, from));
    if let Err(e) = r {
        say(&format!("{}a phone: {e}", site.label));
    }
}

fn every_second(lp: &mut Loop, site: Rc<Site>) {
    lp.after(
        1000,
        Box::new(move |lp| {
            site.report();
            every_second(lp, site);
        }),
    );
}

fn on_call(lp: &mut Loop, site: &Rc<Site>, l: Rc<TcpListener>) {
    loop {
        match l.accept() {
            Ok((line, from)) => {
                if let Err(e) = welcome(lp, site, line, from) {
                    say(&format!("a phone from {from}: {e}"));
                }
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => break,
            Err(e) => {
                say(&format!("accept: {e}"));
                break;
            }
        }
    }
    let (fd, site) = (l.as_raw_fd(), Rc::clone(site));
    lp.when_readable(fd, Box::new(move |lp| on_call(lp, &site, l)));
}

fn welcome(
    lp: &mut Loop,
    site: &Rc<Site>,
    line: TcpStream,
    from: SocketAddr,
) -> io::Result<()> {
    line.set_nonblocking(true)?;
    let fd = line.as_raw_fd();
    lp.add(fd)?;
    let n = site.next.get() + 1;
    site.next.set(n);
    site.count(|c| c.phones += 1);
    site.show(&format!("phone {n}: accepted from {from}, fd {fd}"));
    let c = Rc::new(RefCell::new(Conn {
        n,
        line: Some(line),
        fd,
        inb: InBuf::default(),
        reader: Reader::default(),
        out: WriteQueue::default(),
        busy: false,
        closing: false,
    }));
    drive(lp, site, &c);
    Ok(())
}

fn again(site: &Rc<Site>, c: &Line) -> Box<dyn FnOnce(&mut Loop)> {
    let (site, c) = (Rc::clone(site), Rc::clone(c));
    Box::new(move |lp| drive(lp, &site, &c))
}

/// Everything a line can do now: send what is queued, answer the next
/// whole message, read more. The same order as chapter 9's `drive`.
fn drive(lp: &mut Loop, site: &Rc<Site>, c: &Line) {
    loop {
        if c.borrow().line.is_none() {
            return;
        }
        match flush(site, c) {
            Err(_) => return hang_up(lp, site, c, "the phone hung up"),
            Ok(false) => {
                let fd = c.borrow().fd;
                lp.when_writable(fd, again(site, c));
                return;
            }
            Ok(true) => {}
        }
        if c.borrow().closing {
            return hang_up(lp, site, c, "after its last reply");
        }
        if c.borrow().busy {
            return; // the store's callback calls drive again
        }
        let next = {
            let cn = &mut *c.borrow_mut();
            cn.reader.next(&mut cn.inb)
        };
        match next {
            Err(e) => {
                refuse(site, c, &e);
                continue;
            }
            Ok(Some(m)) => {
                answer(lp, site, c, m);
                if !c.borrow().busy {
                    lp.soon(again(site, c));
                }
                return;
            }
            Ok(None) => {}
        }
        let read = {
            let cn = &mut *c.borrow_mut();
            match cn.line.as_mut() {
                Some(line) => lp.read(line, &mut cn.inb),
                None => return,
            }
        };
        match read {
            Ok(0) => return hang_up(lp, site, c, "the phone hung up"),
            Ok(n) => {
                let k = c.borrow().n;
                site.show(&format!("phone {k}: read {n} bytes"));
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => {
                let fd = c.borrow().fd;
                lp.when_readable(fd, again(site, c));
                return;
            }
            Err(_) => return hang_up(lp, site, c, "a read failed"),
        }
    }
}

fn flush(site: &Site, c: &Line) -> io::Result<bool> {
    let cn = &mut *c.borrow_mut();
    let Some(line) = cn.line.as_mut() else {
        return Ok(true);
    };
    if cn.out.is_empty() {
        return Ok(true);
    }
    let wrote = cn.out.write_to(line)?;
    if site.opts.show {
        for w in &wrote.writes {
            say(&format!("phone {}: write -> {w} bytes", cn.n));
        }
    }
    Ok(!wrote.not_now && cn.out.is_empty())
}

fn hang_up(lp: &mut Loop, site: &Site, c: &Line, why: &str) {
    let mut cn = c.borrow_mut();
    if let Some(line) = cn.line.take() {
        lp.forget(cn.fd);
        drop(line);
        site.count(|k| k.phones -= 1);
        site.show(&format!("phone {}: hung up: {why}", cn.n));
    }
}

/// Puts server messages in the line's write queue, as one piece, so that
/// a reply of several messages goes out in one write.
fn send(site: &Site, c: &Line, msgs: &[Vec<u8>]) {
    let mut cn = c.borrow_mut();
    if site.opts.show {
        for m in msgs {
            let what = if m.len() == 1 {
                format!("{} (1 byte: no SSL)", m[0] as char)
            } else {
                pgwire::describe(m[0], &m[5..])
            };
            say(&format!("phone {}: queued {what}", cn.n));
        }
    }
    cn.out.push(msgs.concat());
}

/// A message mela cannot read: an ErrorResponse, then the line is closed.
fn refuse(site: &Site, c: &Line, e: &PgError) {
    site.count(|k| k.bad += 1);
    let n = c.borrow().n;
    say(&format!("phone {n}: {e}; hanging up"));
    send(site, c, &[pgwire::error_response(e.code, &e.why)]);
    c.borrow_mut().closing = true;
}

fn answer(lp: &mut Loop, site: &Rc<Site>, c: &Line, m: Front) {
    let n = c.borrow().n;
    match m {
        Front::SslRequest | Front::GssRequest => {
            site.show(&format!("phone {n}: {m:?}, 8 bytes"));
            send(site, c, &[b"N".to_vec()]);
        }
        Front::CancelRequest => {
            hang_up(lp, site, c, "a CancelRequest (mela cancels nothing)")
        }
        Front::Startup {
            major,
            minor,
            params,
        } => {
            site.show(&format!(
                "phone {n}: startup message, protocol {major}.{minor}, {}",
                params
                    .iter()
                    .map(|(k, v)| format!("{k}={v}"))
                    .collect::<Vec<_>>()
                    .join(" ")
            ));
            let mut msgs = Vec::new();
            let unknown: Vec<String> = params
                .iter()
                .filter(|(k, _)| k.starts_with("_pq_."))
                .map(|(k, _)| k.clone())
                .collect();
            if minor > 0 || !unknown.is_empty() {
                msgs.push(pgwire::negotiate_protocol_version(&unknown));
            }
            msgs.push(pgwire::authentication_ok());
            for (k, v) in PARAMETERS {
                msgs.push(pgwire::parameter_status(k, v));
            }
            // Chapter 15: how many shards, and where each listens alone.
            for (k, v) in &site.extra {
                msgs.push(pgwire::parameter_status(k, v));
            }
            let key = (n as u32).wrapping_mul(2_654_435_761);
            msgs.push(pgwire::backend_key_data(n as u32, key));
            msgs.push(pgwire::ready_for_query());
            send(site, c, &msgs);
        }
        Front::Query(text) => {
            site.count(|k| k.queries += 1);
            site.show(&format!("phone {n}: query: {text}"));
            match sql::parse(&text) {
                Err(e) => {
                    site.count(|k| k.errors += 1);
                    send(
                        site,
                        c,
                        &[
                            pgwire::error_response(e.code, &e.why),
                            pgwire::ready_for_query(),
                        ],
                    );
                }
                Ok(s) if s.is_empty() => send(
                    site,
                    c,
                    &[
                        pgwire::empty_query_response(),
                        pgwire::ready_for_query(),
                    ],
                ),
                Ok(s) => {
                    c.borrow_mut().busy = true;
                    run(lp, site, c, s.into());
                }
            }
        }
        Front::Terminate => hang_up(lp, site, c, "Terminate, the phone left"),
        Front::Other(k) => {
            send(
                site,
                c,
                &[pgwire::error_response(
                    "0A000",
                    &format!(
                        "message type {} : mela speaks only the simple \
                         query protocol",
                        k as char
                    ),
                )],
            );
            c.borrow_mut().closing = true;
        }
    }
}

/// The columns every SELECT * returns.
fn columns() -> Vec<u8> {
    pgwire::row_description(&[("id", pgwire::INT8), ("notice", pgwire::TEXT)])
}

/// Runs the statements of one query in turn, each after the last one's
/// answer is queued; then ReadyForQuery. An error ends the query there,
/// as in PostgreSQL.
fn run(
    lp: &mut Loop,
    site: &Rc<Site>,
    c: &Line,
    mut todo: VecDeque<Statement>,
) {
    let Some(s) = todo.pop_front() else {
        send(site, c, &[pgwire::ready_for_query()]);
        c.borrow_mut().busy = false;
        return drive(lp, site, c);
    };
    let store = site.rows.clone();
    let (site2, c2) = (Rc::clone(site), Rc::clone(c));
    // After a statement: its messages, then the next statement; after a
    // failure: an ErrorResponse and no more statements.
    let next = move |lp: &mut Loop, r: io::Result<Vec<Vec<u8>>>| {
        let (site, c) = (site2, c2);
        match r {
            Ok(mut msgs) => {
                if todo.is_empty() {
                    // The last statement: its reply and ReadyForQuery go
                    // out together, in one write.
                    msgs.push(pgwire::ready_for_query());
                    send(&site, &c, &msgs);
                    c.borrow_mut().busy = false;
                    return drive(lp, &site, &c);
                }
                send(&site, &c, &msgs);
                run(lp, &site, &c, todo);
            }
            Err(e) => {
                site.count(|k| k.errors += 1);
                let msg = pgwire::error_response("58030", &e.to_string());
                send(&site, &c, &[msg]);
                run(lp, &site, &c, VecDeque::new());
            }
        }
    };
    match s {
        Statement::Insert { id, notice } => store.put(
            lp,
            id,
            Some(notice),
            Box::new(move |lp, r| {
                next(
                    lp,
                    r.map(|_| vec![pgwire::command_complete("INSERT 0 1")]),
                )
            }),
        ),
        Statement::Select { ids } if ids.start() == ids.end() => store.get(
            lp,
            *ids.start(),
            Box::new(move |lp, r| {
                let id = *ids.start();
                next(
                    lp,
                    r.map(|row| {
                        let mut m = vec![columns()];
                        let n = usize::from(row.is_some());
                        if let Some(t) = row {
                            m.push(pgwire::data_row(&[&id.to_string(), &t]));
                        }
                        m.push(pgwire::command_complete(&format!(
                            "SELECT {n}"
                        )));
                        m
                    }),
                )
            }),
        ),
        Statement::Select { ids } => store.scan(
            lp,
            ids,
            Box::new(move |lp, r| {
                next(
                    lp,
                    r.map(|rows| {
                        let mut m = vec![columns()];
                        for (id, t) in &rows {
                            m.push(pgwire::data_row(&[&id.to_string(), t]));
                        }
                        let tag = format!("SELECT {}", rows.len());
                        m.push(pgwire::command_complete(&tag));
                        m
                    }),
                )
            }),
        ),
        Statement::Count => store.scan(
            lp,
            i64::MIN..=i64::MAX,
            Box::new(move |lp, r| {
                next(
                    lp,
                    r.map(|rows| {
                        vec![
                            pgwire::row_description(&[("count", pgwire::INT8)]),
                            pgwire::data_row(&[&rows.len().to_string()]),
                            pgwire::command_complete("SELECT 1"),
                        ]
                    }),
                )
            }),
        ),
        // A delete reads first, to answer DELETE 1 or DELETE 0 as
        // PostgreSQL does; then it writes a tombstone.
        Statement::Delete { id } => {
            let store2 = store.clone();
            store.get(
                lp,
                id,
                Box::new(move |lp, r| match r {
                    Ok(None) => {
                        next(lp, Ok(vec![pgwire::command_complete("DELETE 0")]))
                    }
                    Ok(Some(_)) => store2.put(
                        lp,
                        id,
                        None,
                        Box::new(move |lp, r| {
                            next(
                                lp,
                                r.map(|_| {
                                    vec![pgwire::command_complete("DELETE 1")]
                                }),
                            )
                        }),
                    ),
                    Err(e) => next(lp, Err(e)),
                }),
            )
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::{Commit, log::Sync};
    use std::io::{Read, Write};

    /// A whole session against a server on its own thread: startup, an
    /// insert, a read, a delete, a read, a bad statement, and goodbye.
    #[test]
    fn a_session_from_startup_to_terminate() {
        let dir = std::env::temp_dir()
            .join(format!("mela-db-{}-session", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = l.local_addr().unwrap();
        let opts = Options {
            store: store::Options {
                dir: dir.clone(),
                commit: Commit::Group,
                memtable_bytes: 1 << 20,
                compact_at: 4,
                sync: Sync::Full,
                witness: false,
                show: false,
            },
            workers: 2,
            show: false,
        };
        std::thread::spawn(move || serve(vec![l], opts));
        let mut p = TcpStream::connect(at).unwrap();
        p.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        let mut inb = InBuf::default();
        let mut until_ready = |p: &mut TcpStream, sent: &[u8]| {
            p.write_all(sent).unwrap();
            let mut got = Vec::new();
            loop {
                while let Some((k, body)) =
                    pgwire::next_from_server(&mut inb).unwrap()
                {
                    got.push(pgwire::describe(k, &body));
                    if k == b'D' {
                        got.push(String::from_utf8_lossy(&body).to_string());
                    }
                    if k == b'Z' {
                        return got;
                    }
                }
                let mut b = [0u8; 4096];
                let n = p.read(&mut b).unwrap();
                assert!(n > 0, "the server hung up");
                inb.push(&b[..n]);
            }
        };
        let hello = until_ready(&mut p, &pgwire::startup("khoya", "desk"));
        assert_eq!(hello[0], "R AuthenticationOk (9 bytes)");
        assert_eq!(hello.len(), 1 + PARAMETERS.len() + 2);
        let q = |s: &str| pgwire::query(s);
        let r =
            until_ready(&mut p, &q("INSERT INTO notices VALUES (1, 'Gudiya')"));
        assert!(r[0].contains("INSERT 0 1"));
        let r = until_ready(&mut p, &q("SELECT * FROM notices WHERE id = 1"));
        assert!(r[2].ends_with("Gudiya"), "{r:?}");
        assert!(r[3].contains("SELECT 1"));
        let r = until_ready(&mut p, &q("DELETE FROM notices WHERE id = 1"));
        assert!(r[0].contains("DELETE 1"));
        let r = until_ready(&mut p, &q("SELECT count(*) FROM notices"));
        assert!(r[2].ends_with('0'), "{r:?}");
        let r = until_ready(&mut p, &q("SELECT * FROM pg_class"));
        assert!(r[0].starts_with("E ErrorResponse"));
        p.write_all(&pgwire::message(b'X', &[])).unwrap();
        let mut b = [0u8; 16];
        assert_eq!(p.read(&mut b).unwrap(), 0); // the server hung up
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Chapter 15: three shards, one phone on shard 0's port. Every id is
    /// asked of the shard that owns it, through the lanes; a range and
    /// count(*) are asked of all three and put together in id order.
    #[test]
    fn three_shards_answer_one_phone() {
        let dir = std::env::temp_dir()
            .join(format!("mela-db-{}-shards", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        // A free port, for the shards to listen on.
        let at = TcpListener::bind("127.0.0.1:0").unwrap().local_addr();
        let Ok(SocketAddr::V4(at)) = at else {
            panic!("no port")
        };
        let opts = Options {
            store: store::Options {
                dir: dir.clone(),
                commit: Commit::Group,
                memtable_bytes: 1 << 20,
                compact_at: 4,
                sync: Sync::Plain,
                witness: false,
                show: false,
            },
            workers: 1,
            show: false,
        };
        let plan = Plan {
            loops: 3,
            accept: cores::Accept::Hand,
            ports: vec![at],
            workers: 1,
            report: false,
        };
        let sh = Sharding { shard_port: None };
        std::thread::spawn(move || serve_shards(plan, opts, sh));
        let mut p = loop {
            if let Ok(p) = TcpStream::connect(at) {
                break p;
            }
            std::thread::sleep(Duration::from_millis(20));
        };
        p.set_read_timeout(Some(Duration::from_secs(10))).unwrap();
        let mut inb = InBuf::default();
        let mut ask = |sent: Vec<u8>| -> Vec<(u8, String)> {
            p.write_all(&sent).unwrap();
            let mut got = Vec::new();
            loop {
                while let Some((k, body)) =
                    pgwire::next_from_server(&mut inb).unwrap()
                {
                    got.push((k, String::from_utf8_lossy(&body).to_string()));
                    if k == b'Z' {
                        return got;
                    }
                }
                let mut b = [0u8; 4096];
                let n = p.read(&mut b).unwrap();
                assert!(n > 0, "the server hung up");
                inb.push(&b[..n]);
            }
        };
        let hello = ask(pgwire::startup("khoya", "desk"));
        let said: Vec<&String> = hello
            .iter()
            .filter(|(k, _)| *k == b'S')
            .map(|(_, t)| t)
            .collect();
        assert!(said.iter().any(|t| t.starts_with("mela_shards\x003")));
        for id in 1..=9 {
            let q = format!("INSERT INTO notices VALUES ({id}, 'n{id}')");
            let r = ask(pgwire::query(&q));
            assert!(r[0].1.contains("INSERT 0 1"), "{r:?}");
        }
        for id in 1..=9 {
            let q = format!("SELECT * FROM notices WHERE id = {id}");
            let r = ask(pgwire::query(&q));
            assert!(r[1].1.ends_with(&format!("n{id}")), "{id}: {r:?}");
        }
        let r = ask(pgwire::query("DELETE FROM notices WHERE id = 4"));
        assert!(r[0].1.contains("DELETE 1"));
        let q = "SELECT * FROM notices WHERE id BETWEEN 2 AND 6";
        let rows: Vec<String> = ask(pgwire::query(q))
            .into_iter()
            .filter(|(k, _)| *k == b'D')
            .map(|(_, t)| t)
            .collect();
        assert_eq!(rows.len(), 4);
        for (row, id) in rows.iter().zip([2, 3, 5, 6]) {
            assert!(row.ends_with(&format!("n{id}")), "{rows:?}");
        }
        let r = ask(pgwire::query("SELECT count(*) FROM notices"));
        assert!(r[1].1.ends_with('8'), "{r:?}");
        // Each shard's folder holds its own commit log.
        for k in 0..3 {
            assert!(dir.join(format!("shard-{k}")).is_dir());
        }
        let _ = std::fs::remove_dir_all(dir);
    }
}
