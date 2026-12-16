//! Chapter 9: HTTP/1.1, the language `curl` and every browser speak, on
//! mela's loop (chapter 8's callbacks).
//!
//! - `Parser` takes requests out of a phone's input buffer (chapter 5) as
//!   their bytes arrive, in however many pieces: a head (the request line
//!   and the headers, ending in a blank line), then a body whose end is
//!   given by `Content-Length` or by chunks (RFC 9112, sections 2 to 7).
//!   It never panics on what a phone sends: anything it cannot read is an
//!   `HttpError` with the status to answer, what was wrong and where.
//! - `encode` writes a reply: a status line, headers, a blank line, and a
//!   body with its length in front or in chunks.
//! - `serve` is the server: many requests on one line (keep-alive), the
//!   replies in the order the requests came (pipelining), files read in the
//!   back room (chapter 7), and two clocks (chapter 6): an idle timeout and
//!   a deadline for a request's head.
//! - `hammer` and `drip` are Chetan's phones: many that ask again as soon
//!   as each reply is whole, and some that send one byte at a time.
//!
//! Learning code: not audited, and not meant to carry real traffic.

use crate::buffer::{InBuf, WriteQueue};
use crate::echo::{GUDIYA, say};
use crate::pool::Outcome;
use crate::runtime::{AfterJob, Loop};
use crate::sys::memory::resident_kib;
use crate::sys::sockopt::{Room, set_room};
use crate::timer::Ms;
use std::cell::{Cell, RefCell};
use std::fmt;
use std::io::{self, ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::os::fd::{AsRawFd, RawFd};
use std::path::PathBuf;
use std::rc::Rc;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The most a request's head may take, request line to blank line: 8 KiB,
/// the size of one of nginx's buffers for a large header.
pub const MAX_HEAD: usize = 8 * 1024;

/// The most a request's body may take: 1 MiB, chapter 5's `MAX_MESSAGE`
/// (and nginx's `client_max_body_size`).
pub const MAX_BODY: usize = 1 << 20;

/// The longest line a chunk's size may come on.
const MAX_CHUNK_LINE: usize = 1024;

// --- the request, and what can be wrong with one ---

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Version {
    Http10,
    Http11,
}

/// One request, whole: its head and its body.
#[derive(Debug, PartialEq)]
pub struct Request {
    pub method: String,
    pub target: String,
    pub version: Version,
    /// Each header as it came: its name and its value, spaces trimmed.
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// The head's size on the wire, request line to blank line.
    pub head_bytes: usize,
    /// The body came in chunks.
    pub chunked: bool,
}

impl Request {
    /// The values of every header called `name` (any case).
    pub fn all<'a, 'n>(
        &'a self,
        name: &'n str,
    ) -> impl Iterator<Item = &'a str> + use<'a, 'n> {
        self.headers
            .iter()
            .filter(move |(n, _)| n.eq_ignore_ascii_case(name))
            .map(|(_, v)| v.as_str())
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        self.all(name).next()
    }

    /// RFC 9112 9.3: "close" ends the line after the reply; HTTP/1.1 keeps
    /// it by default; HTTP/1.0 only with "keep-alive".
    pub fn keep_alive(&self) -> bool {
        let says = |option: &str| {
            self.all("connection")
                .flat_map(|v| v.split(','))
                .any(|o| o.trim().eq_ignore_ascii_case(option))
        };
        if says("close") {
            return false;
        }
        self.version == Version::Http11 || says("keep-alive")
    }
}

/// What was wrong with a request: the status to answer, why, and where (a
/// byte of the line, counted from its first).
#[derive(Debug, PartialEq)]
pub struct HttpError {
    pub status: u16,
    pub why: String,
    pub at: u64,
}

impl fmt::Display for HttpError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{} at byte {} of the line", self.why, self.at)
    }
}

impl std::error::Error for HttpError {}

fn bad(status: u16, at: u64, why: &str) -> HttpError {
    HttpError {
        status,
        why: why.to_string(),
        at,
    }
}

// --- the parser: requests out of the input buffer, piece by piece ---

/// Where the parser is in the request it is reading.
#[derive(Clone, Copy, Debug, PartialEq)]
enum State {
    /// Waiting for the blank line that ends the head; the first `scanned`
    /// bytes have been looked at already.
    Head { scanned: usize },
    /// `left` bytes of a body still to come (`Content-Length`).
    Body { left: usize },
    /// The line with the next chunk's size, in hexadecimal.
    ChunkSize { scanned: usize },
    /// `left` bytes of a chunk still to come.
    ChunkData { left: usize },
    /// The CRLF after a chunk.
    ChunkEnd,
    /// Lines after the last chunk (trailers), until a blank line.
    Trailers { bytes: usize },
}

/// What one step of the parser did.
enum Step {
    /// It needs more bytes.
    More,
    /// It moved on to another state: go round again.
    Again,
    /// A whole request.
    Done(Request),
}

/// Takes whole requests out of one line's input buffer, one at a time.
pub struct Parser {
    state: State,
    /// The request whose head is in and whose body is coming.
    req: Option<Request>,
    /// Bytes taken from the line so far, to say where an error was.
    at: u64,
}

impl Default for Parser {
    fn default() -> Parser {
        Parser {
            state: State::Head { scanned: 0 },
            req: None,
            at: 0,
        }
    }
}

/// Where `needle` first starts in `hay`.
fn find(hay: &[u8], needle: &[u8]) -> Option<usize> {
    hay.windows(needle.len()).position(|w| w == needle)
}

impl Parser {
    /// True while it waits for a head (none of it, or part of it).
    pub fn in_head(&self) -> bool {
        matches!(self.state, State::Head { .. })
    }

    /// The next whole request, if all of it is in `inb`; `Ok(None)`: not
    /// yet, read more. An error means: answer its status and hang up.
    pub fn next(
        &mut self,
        inb: &mut InBuf,
    ) -> Result<Option<Request>, HttpError> {
        loop {
            let step = match self.state {
                State::Head { scanned } => self.head(inb, scanned)?,
                State::Body { left } => self.body(inb, left),
                State::ChunkSize { scanned } => {
                    self.chunk_size(inb, scanned)?
                }
                State::ChunkData { left } => self.chunk_data(inb, left),
                State::ChunkEnd => self.chunk_end(inb)?,
                State::Trailers { bytes } => self.trailers(inb, bytes)?,
            };
            match step {
                Step::More => return Ok(None),
                Step::Again => {}
                Step::Done(req) => {
                    self.state = State::Head { scanned: 0 };
                    return Ok(Some(req));
                }
            }
        }
    }

    /// The head: everything up to the first blank line, CRLF CRLF.
    fn head(
        &mut self,
        inb: &mut InBuf,
        mut scanned: usize,
    ) -> Result<Step, HttpError> {
        // RFC 9112 2.2: empty lines before a request line are skipped.
        while inb.waiting().starts_with(b"\r\n") {
            inb.take(2);
            self.at += 2;
            scanned = 0;
        }
        let have = inb.waiting();
        // Look again only at the new bytes, and the 3 before them: the
        // blank line may have been split between two reads.
        let from = scanned.saturating_sub(3);
        let Some(i) = find(&have[from..], b"\r\n\r\n") else {
            if have.len() > MAX_HEAD {
                return Err(bad(431, self.at, "a head longer than 8192 bytes"));
            }
            self.state = State::Head {
                scanned: have.len(),
            };
            return Ok(Step::More);
        };
        let end = from + i + 4;
        if end > MAX_HEAD {
            return Err(bad(431, self.at, "a head longer than 8192 bytes"));
        }
        let head = inb.take(end);
        let mut req = parse_head(&head[..end - 4], self.at)?;
        req.head_bytes = end;
        let start = self.at;
        self.at += end as u64;
        self.after_head(req, start)
    }

    /// RFC 9112 6.1 to 6.3: where the body ends, from the head alone.
    fn after_head(
        &mut self,
        mut req: Request,
        at: u64,
    ) -> Result<Step, HttpError> {
        if req.version == Version::Http11 && req.all("host").count() != 1 {
            return Err(bad(400, at, "an HTTP/1.1 request needs one Host"));
        }
        let coding: Vec<&str> = req.all("transfer-encoding").collect();
        let lengths: Vec<&str> = req.all("content-length").collect();
        if !coding.is_empty() {
            if req.version == Version::Http10 || !lengths.is_empty() {
                return Err(bad(
                    400,
                    at,
                    "Transfer-Encoding with Content-Length, or in HTTP/1.0",
                ));
            }
            if coding.len() != 1 || !coding[0].eq_ignore_ascii_case("chunked") {
                return Err(bad(
                    501,
                    at,
                    "a transfer coding other than chunked",
                ));
            }
            req.chunked = true;
            self.req = Some(req);
            self.state = State::ChunkSize { scanned: 0 };
            return Ok(Step::Again);
        }
        let mut length = None;
        for v in lengths {
            let ok = !v.is_empty() && v.len() <= 10;
            let n = match v.parse::<u64>() {
                Ok(n) if ok && v.bytes().all(|b| b.is_ascii_digit()) => n,
                _ => {
                    return Err(bad(
                        400,
                        at,
                        "a Content-Length that is not a number",
                    ));
                }
            };
            if length.is_some_and(|l| l != n) {
                return Err(bad(400, at, "two different Content-Lengths"));
            }
            length = Some(n);
        }
        match length {
            Some(n) if n > MAX_BODY as u64 => {
                Err(bad(413, at, "a body longer than 1048576 bytes"))
            }
            Some(n) if n > 0 => {
                self.req = Some(req);
                self.state = State::Body { left: n as usize };
                Ok(Step::Again)
            }
            // RFC 9112 6.3: neither header, in a request: no body at all.
            _ => Ok(Step::Done(req)),
        }
    }

    /// The bytes that are here, up to `left`, go into the body.
    fn body(&mut self, inb: &mut InBuf, left: usize) -> Step {
        let got = inb.take(left);
        self.at += got.len() as u64;
        let left = left - got.len();
        let Some(req) = self.req.as_mut() else {
            return Step::More; // never: a body follows its head
        };
        req.body.extend_from_slice(&got);
        if left > 0 {
            self.state = State::Body { left };
            return Step::More;
        }
        match self.req.take() {
            Some(req) => Step::Done(req),
            None => Step::More,
        }
    }

    /// RFC 9112 7.1: a chunk is its size in hexadecimal, CRLF, that many
    /// bytes, CRLF. A size of 0 is the last chunk.
    fn chunk_size(
        &mut self,
        inb: &mut InBuf,
        scanned: usize,
    ) -> Result<Step, HttpError> {
        let have = inb.waiting();
        let from = scanned.saturating_sub(1);
        let Some(i) = find(&have[from..], b"\r\n") else {
            if have.len() > MAX_CHUNK_LINE {
                return Err(bad(400, self.at, "a chunk-size line too long"));
            }
            self.state = State::ChunkSize {
                scanned: have.len(),
            };
            return Ok(Step::More);
        };
        let line = inb.take(from + i + 2);
        let at = self.at;
        self.at += line.len() as u64;
        // A chunk may carry extensions after a ';': mela ignores them.
        let text = &line[..line.len() - 2];
        let digits = text.split(|&b| b == b';').next().unwrap_or(&[]);
        let digits = digits.trim_ascii();
        let hex = digits.iter().all(u8::is_ascii_hexdigit);
        if digits.is_empty() || digits.len() > 8 || !hex {
            return Err(bad(400, at, "a chunk size that is not hexadecimal"));
        }
        let mut size = 0usize;
        for d in digits {
            let v = (*d as char).to_digit(16).unwrap_or(0) as usize;
            size = size * 16 + v;
        }
        let so_far = self.req.as_ref().map_or(0, |r| r.body.len());
        if so_far + size > MAX_BODY {
            return Err(bad(413, at, "a body longer than 1048576 bytes"));
        }
        self.state = if size == 0 {
            State::Trailers { bytes: 0 }
        } else {
            State::ChunkData { left: size }
        };
        Ok(Step::Again)
    }

    fn chunk_data(&mut self, inb: &mut InBuf, left: usize) -> Step {
        let got = inb.take(left);
        self.at += got.len() as u64;
        if let Some(req) = self.req.as_mut() {
            req.body.extend_from_slice(&got);
        }
        let left = left - got.len();
        if left > 0 {
            self.state = State::ChunkData { left };
            return Step::More;
        }
        self.state = State::ChunkEnd;
        Step::Again
    }

    fn chunk_end(&mut self, inb: &mut InBuf) -> Result<Step, HttpError> {
        if inb.len() < 2 {
            return Ok(Step::More);
        }
        if inb.take(2) != b"\r\n" {
            return Err(bad(400, self.at, "a chunk longer than its size"));
        }
        self.at += 2;
        self.state = State::ChunkSize { scanned: 0 };
        Ok(Step::Again)
    }

    /// After the last chunk: trailer lines (read and dropped), then a
    /// blank line.
    fn trailers(
        &mut self,
        inb: &mut InBuf,
        bytes: usize,
    ) -> Result<Step, HttpError> {
        let have = inb.waiting();
        let Some(i) = find(have, b"\r\n") else {
            if bytes + have.len() > MAX_HEAD {
                return Err(bad(431, self.at, "trailers longer than 8192"));
            }
            return Ok(Step::More);
        };
        inb.take(i + 2);
        self.at += (i + 2) as u64;
        if i > 0 {
            self.state = State::Trailers {
                bytes: bytes + i + 2,
            };
            return Ok(Step::Again);
        }
        match self.req.take() {
            Some(req) => Ok(Step::Done(req)),
            None => Ok(Step::More),
        }
    }
}

/// RFC 9110 5.6.2: the characters a method or a header's name is made of.
fn is_tchar(b: u8) -> bool {
    b.is_ascii_alphanumeric() || b"!#$%&'*+-.^_`|~".contains(&b)
}

/// The request line and the headers, without the blank line. `at` is
/// where the head starts on the line.
fn parse_head(head: &[u8], at: u64) -> Result<Request, HttpError> {
    let text = std::str::from_utf8(head).map_err(|e| {
        bad(400, at + e.valid_up_to() as u64, "a byte that is not text")
    })?;
    let mut lines = text.split("\r\n");
    let first = lines.next().unwrap_or("");
    if let Some(k) = text.find(['\r', '\n']).filter(|&k| k < first.len()) {
        return Err(bad(400, at + k as u64, "a CR or LF alone"));
    }
    // RFC 9112 3: method SP request-target SP HTTP-version.
    let mut parts = first.split(' ');
    let (Some(method), Some(target), Some(version), None) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        return Err(bad(400, at, "a request line that is not 3 words"));
    };
    if method.is_empty() || !method.bytes().all(is_tchar) {
        return Err(bad(400, at, "a method that is not a word"));
    }
    if !target.starts_with('/') {
        return Err(bad(400, at, "a target that does not start with /"));
    }
    let version = match version {
        "HTTP/1.1" => Version::Http11,
        "HTTP/1.0" => Version::Http10,
        v if v.len() == 8 && v.starts_with("HTTP/") => {
            return Err(bad(505, at, "an HTTP version other than 1.0, 1.1"));
        }
        _ => return Err(bad(400, at, "a request line without HTTP/1.x")),
    };
    let mut headers = Vec::new();
    let mut pos = at + first.len() as u64 + 2;
    for line in lines {
        let here = pos;
        pos += line.len() as u64 + 2;
        if line.contains(['\r', '\n']) {
            return Err(bad(400, here, "a CR or LF alone"));
        }
        // RFC 9112 5.2: a line that starts with a space continues the
        // one before ("folding"); a server may refuse it with 400.
        if line.starts_with([' ', '\t']) {
            return Err(bad(400, here, "a folded header line"));
        }
        let Some((name, value)) = line.split_once(':') else {
            return Err(bad(400, here, "a header line without a colon"));
        };
        // RFC 9112 5.1: no space between a header's name and its colon.
        if name.is_empty() || !name.bytes().all(is_tchar) {
            return Err(bad(400, here, "a header name that is not a word"));
        }
        let value = value.trim_matches([' ', '\t']);
        headers.push((name.to_string(), value.to_string()));
    }
    Ok(Request {
        method: method.to_string(),
        target: target.to_string(),
        version,
        headers,
        body: Vec::new(),
        head_bytes: 0,
        chunked: false,
    })
}

// --- the reply ---

/// A reply's body: its bytes, with their length in front, or in chunks.
pub enum Body {
    Bytes(Vec<u8>),
    Chunks(Vec<Vec<u8>>),
}

/// One reply, before it is written out.
pub struct Reply {
    pub status: u16,
    pub kind: &'static str,
    pub body: Body,
    /// RFC 9110 15.5.6: a 405 says which methods are allowed.
    pub allow: Option<&'static str>,
}

impl Reply {
    pub fn new(status: u16, kind: &'static str, body: Vec<u8>) -> Reply {
        Reply {
            status,
            kind,
            body: Body::Bytes(body),
            allow: None,
        }
    }

    /// A short reply in plain text: the status and why.
    pub fn error(status: u16, why: &str) -> Reply {
        let text = format!("{status} {}: {why}\n", reason(status));
        Reply::new(status, "text/plain; charset=utf-8", text.into_bytes())
    }
}

/// The words after each status number (RFC 9110 15; RFC 6585 5 for 431).
pub fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        400 => "Bad Request",
        404 => "Not Found",
        405 => "Method Not Allowed",
        408 => "Request Timeout",
        413 => "Content Too Large",
        431 => "Request Header Fields Too Large",
        501 => "Not Implemented",
        505 => "HTTP Version Not Supported",
        _ => "Internal Server Error",
    }
}

/// How the line goes on after a reply.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum After {
    /// HTTP/1.1's default: the line stays open, nothing to say.
    Stay,
    /// An HTTP/1.0 phone asked to keep the line: say that it is kept.
    StaySaid,
    /// The line closes after this reply: `Connection: close`.
    Close,
}

/// The reply's bytes on the wire (RFC 9112 4 and 6): the status line, the
/// headers, a blank line, then the body (none for a HEAD request).
pub fn encode(r: &Reply, head_only: bool, after: After, date: &str) -> Vec<u8> {
    let mut out = Vec::with_capacity(256);
    let _ = write!(out, "HTTP/1.1 {} {}\r\n", r.status, reason(r.status));
    let _ = write!(out, "Date: {date}\r\n");
    let _ = write!(out, "Server: mela/{}\r\n", env!("CARGO_PKG_VERSION"));
    let _ = write!(out, "Content-Type: {}\r\n", r.kind);
    if let Some(allow) = r.allow {
        let _ = write!(out, "Allow: {allow}\r\n");
    }
    match &r.body {
        Body::Bytes(b) => {
            let _ = write!(out, "Content-Length: {}\r\n", b.len());
        }
        Body::Chunks(_) => {
            out.extend_from_slice(b"Transfer-Encoding: chunked\r\n")
        }
    }
    match after {
        After::Stay => {}
        After::StaySaid => out.extend_from_slice(b"Connection: keep-alive\r\n"),
        After::Close => out.extend_from_slice(b"Connection: close\r\n"),
    }
    out.extend_from_slice(b"\r\n");
    if head_only {
        return out;
    }
    match &r.body {
        Body::Bytes(b) => out.extend_from_slice(b),
        Body::Chunks(chunks) => {
            for c in chunks.iter().filter(|c| !c.is_empty()) {
                let _ = write!(out, "{:x}\r\n", c.len());
                out.extend_from_slice(c);
                out.extend_from_slice(b"\r\n");
            }
            out.extend_from_slice(b"0\r\n\r\n");
        }
    }
    out
}

/// RFC 9110 5.6.7: the time as `Date` gives it, "Sun, 06 Nov 1994
/// 08:49:37 GMT", from seconds since 1970 (a Thursday).
pub fn http_date(secs: u64) -> String {
    const DAYS: [&str; 7] = ["Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"];
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct",
        "Nov", "Dec",
    ];
    let (days, s) = (secs / 86_400, secs % 86_400);
    // Days to a date in the Gregorian calendar, counted from 1 March so
    // that the leap day falls last (Howard Hinnant's civil_from_days).
    let z = days as i64 + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!(
        "{}, {day:02} {} {year} {:02}:{:02}:{:02} GMT",
        DAYS[(days % 7) as usize],
        MONTHS[(month - 1) as usize],
        s / 3600,
        s / 60 % 60,
        s % 60
    )
}

// --- the server ---

/// How the server runs.
#[derive(Clone, Debug)]
pub struct Options {
    /// The folder the files are read from.
    pub root: PathBuf,
    /// Hang up on a line where nothing has moved for this long (chapter 6).
    pub idle: Option<Ms>,
    /// A request's head must be whole this long after its first byte.
    pub header_time: Option<Ms>,
    pub workers: usize,
    /// Chapter 5's `--sndbuf`: the kernel's room for each line's replies.
    pub sndbuf: Option<usize>,
    /// Every read, request, job and write, for one phone in slow motion.
    pub show: bool,
}

/// What the server has done, for its report.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Counts {
    phones: usize,
    requests: u64,
    bad: u64,
    late: u64,
    idle: u64,
}

/// What every line shares: the options, the notices, the counts.
struct Site {
    opts: Options,
    notices: RefCell<Vec<String>>,
    counts: Cell<Counts>,
    said: Cell<Counts>,
    next: Cell<u64>,
    /// The `Date` for this second, made once a second.
    date: RefCell<(u64, String)>,
}

impl Site {
    fn count(&self, f: impl FnOnce(&mut Counts)) {
        let mut c = self.counts.get();
        f(&mut c);
        self.counts.set(c);
    }

    fn date(&self) -> String {
        let now = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| d.as_secs());
        let mut d = self.date.borrow_mut();
        if d.0 != now || d.1.is_empty() {
            *d = (now, http_date(now));
        }
        d.1.clone()
    }

    fn show(&self, what: &str) {
        if self.opts.show {
            say(what);
        }
    }

    /// Once a second, the first time and then if anything changed.
    fn report(&self) {
        let c = self.counts.get();
        if c != self.said.get() {
            self.said.set(c);
            say(&format!(
                "phones on the line: {}, requests: {}, bad requests: {}, \
                 heads too slow: {}, idle lines closed: {}; resident {} KiB",
                c.phones,
                c.requests,
                c.bad,
                c.late,
                c.idle,
                resident_kib().unwrap_or(0)
            ));
        }
    }
}

/// One phone's line, as the callbacks carry it.
struct Conn {
    n: u64,
    /// The socket; None once the server has hung up.
    line: Option<TcpStream>,
    fd: RawFd,
    inb: InBuf,
    parser: Parser,
    out: WriteQueue,
    /// A file read is in the back room: no next request until it is back.
    busy: bool,
    /// Hang up once the write queue is empty.
    closing: bool,
    /// When bytes last moved, in or out (the loop's clock, ms).
    moved: f64,
    /// When the head being read began, if one has.
    head_from: Option<f64>,
    /// When the next alarm for this line rings.
    alarm: Option<f64>,
    requests: u64,
}

type Line = Rc<RefCell<Conn>>;

/// The server, on every listener, until the program stops.
pub fn serve(listeners: Vec<TcpListener>, opts: Options) -> io::Result<()> {
    let mut lp = Loop::new(opts.workers, opts.show)?;
    let gudiya = notice_json(1, GUDIYA.trim_end());
    let site = Rc::new(Site {
        opts,
        notices: RefCell::new(vec![gudiya]),
        counts: Cell::new(Counts::default()),
        said: Cell::new(Counts {
            phones: usize::MAX,
            ..Counts::default()
        }),
        next: Cell::new(0),
        date: RefCell::new((0, String::new())),
    });
    for l in listeners {
        l.set_nonblocking(true)?;
        lp.add_listener(l.as_raw_fd())?;
        on_call(&mut lp, &site, Rc::new(l));
    }
    every_second(&mut lp, Rc::clone(&site));
    lp.run()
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

/// Calls coming in: take them all, then ask to be called again.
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
    if let Some(bytes) = site.opts.sndbuf {
        set_room(fd, Room::Out, bytes)?;
    }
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
        parser: Parser::default(),
        out: WriteQueue::default(),
        busy: false,
        closing: false,
        moved: lp.now(),
        head_from: None,
        alarm: None,
        requests: 0,
    }));
    drive(lp, site, &c);
    Ok(())
}

/// Calls `drive` again later, from a callback.
fn again(site: &Rc<Site>, c: &Line) -> Box<dyn FnOnce(&mut Loop)> {
    let (site, c) = (Rc::clone(site), Rc::clone(c));
    Box::new(move |lp| drive(lp, &site, &c))
}

/// Everything a line can do now: send what is queued, answer the next
/// whole request, read more. It stops at the first wait and leaves a
/// callback for it; one request a turn, so every other line gets its
/// turn too (chapter 8's `soon`).
fn drive(lp: &mut Loop, site: &Rc<Site>, c: &Line) {
    loop {
        if c.borrow().line.is_none() {
            return;
        }
        // 1. Send what is queued. While the kernel has no room, read
        // nothing more from this phone (chapter 5's backpressure).
        match flush(lp, site, c) {
            Err(_) => return hang_up(lp, site, c, "the phone hung up"),
            Ok(false) => {
                let fd = c.borrow().fd;
                lp.when_writable(fd, again(site, c));
                return;
            }
            Ok(true) => {}
        }
        if c.borrow().closing {
            return hang_up(lp, site, c, "Connection: close, reply sent");
        }
        if c.borrow().busy {
            return; // the back room's callback calls drive again
        }
        // 2. A whole request in the input buffer?
        let parsed = {
            let cn = &mut *c.borrow_mut();
            cn.parser.next(&mut cn.inb)
        };
        match parsed {
            Err(e) => {
                refuse(site, c, &e);
                continue; // send the refusal, then hang up
            }
            Ok(Some(req)) => {
                c.borrow_mut().head_from = None; // the next head's own clock
                answer(lp, site, c, req);
                if !c.borrow().busy {
                    lp.soon(again(site, c));
                }
                return;
            }
            Ok(None) => {}
        }
        // 3. Read what the kernel has.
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
                c.borrow_mut().moved = lp.now();
                let k = c.borrow().n;
                site.show(&format!("phone {k}: read {n} bytes"));
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => {
                clocks(lp, site, c);
                let fd = c.borrow().fd;
                lp.when_readable(fd, again(site, c));
                return;
            }
            Err(_) => return hang_up(lp, site, c, "a read failed"),
        }
    }
}

/// Writes from the write queue until it is empty (true) or the kernel
/// says "not now" (false).
fn flush(lp: &mut Loop, site: &Site, c: &Line) -> io::Result<bool> {
    let cn = &mut *c.borrow_mut();
    let Some(line) = cn.line.as_mut() else {
        return Ok(true);
    };
    if cn.out.is_empty() {
        return Ok(true);
    }
    let wrote = cn.out.write_to(line)?;
    if !wrote.writes.is_empty() {
        cn.moved = lp.now();
    }
    if site.opts.show {
        for w in &wrote.writes {
            say(&format!("phone {}: write -> {w} bytes", cn.n));
        }
        if wrote.not_now {
            say(&format!(
                "phone {}: write -> not now; {} bytes queued",
                cn.n,
                cn.out.len()
            ));
        }
    }
    Ok(!wrote.not_now && cn.out.is_empty())
}

/// The server hangs up: the loop forgets the line, the socket closes now
/// (an alarm or a job that still holds the `Conn` finds `line` empty).
fn hang_up(lp: &mut Loop, site: &Site, c: &Line, why: &str) {
    let mut cn = c.borrow_mut();
    if let Some(line) = cn.line.take() {
        lp.forget(cn.fd);
        drop(line);
        site.count(|k| k.phones -= 1);
        site.show(&format!("phone {}: hung up: {why}", cn.n));
    }
}

/// A request mela cannot read: answer its status, then hang up (the bytes
/// after it cannot be trusted to start a request). Never a panic.
fn refuse(site: &Site, c: &Line, e: &HttpError) {
    site.count(|k| k.bad += 1);
    let n = c.borrow().n;
    say(&format!(
        "phone {n}: {} {}: {e}; hanging up",
        e.status,
        reason(e.status)
    ));
    queue(
        site,
        c,
        &Reply::error(e.status, &e.why),
        false,
        After::Close,
    );
}

/// Puts a reply in the line's write queue.
fn queue(site: &Site, c: &Line, r: &Reply, head: bool, after: After) {
    let bytes = encode(r, head, after, &site.date());
    let mut cn = c.borrow_mut();
    site.show(&format!(
        "phone {}: reply {} {}, {} bytes queued{}",
        cn.n,
        r.status,
        reason(r.status),
        bytes.len(),
        if after == After::Close {
            "; then hang up"
        } else {
            ""
        }
    ));
    cn.out.push(bytes);
    cn.closing |= after == After::Close;
}

/// One whole request: a reply now, or a file read in the back room.
fn answer(lp: &mut Loop, site: &Rc<Site>, c: &Line, req: Request) {
    site.count(|k| k.requests += 1);
    let k = {
        let mut cn = c.borrow_mut();
        cn.requests += 1;
        cn.requests
    };
    if site.opts.show {
        let n = c.borrow().n;
        let body = match (req.body.len(), req.chunked) {
            (0, _) => String::new(),
            (b, true) => format!(", a body of {b} bytes in chunks"),
            (b, false) => format!(", a body of {b} bytes"),
        };
        say(&format!(
            "phone {n}: request {k}: {} {} {}, {} headers, head {} \
             bytes{body}",
            req.method,
            req.target,
            if req.version == Version::Http11 {
                "HTTP/1.1"
            } else {
                "HTTP/1.0"
            },
            req.headers.len(),
            req.head_bytes
        ));
    }
    let after = match (req.keep_alive(), req.version) {
        (false, _) => After::Close,
        (true, Version::Http10) => After::StaySaid,
        (true, Version::Http11) => After::Stay,
    };
    let head = req.method == "HEAD";
    let path = req.target.split('?').next().unwrap_or("/");
    let reply = match (req.method.as_str(), path) {
        ("GET" | "HEAD", "/notices") => notices(site),
        ("POST", "/notices") => post_notice(site, &req.body),
        (_, "/notices") => Reply {
            allow: Some("GET, HEAD, POST"),
            ..Reply::error(405, "this page takes GET, HEAD and POST")
        },
        ("GET" | "HEAD", p) => match file_in(&site.opts.root, p) {
            Some(file) => return read_file(lp, site, c, file, head, after),
            None => Reply::error(404, "no such page"),
        },
        ("POST", _) => Reply {
            allow: Some("GET, HEAD"),
            ..Reply::error(405, "a file takes GET and HEAD")
        },
        _ => Reply::error(501, "mela knows GET, HEAD and POST"),
    };
    queue(site, c, &reply, head, after);
}

/// A file's place under the root, for a target like `/gudiya.photo`: one
/// name of letters, digits, '.', '_' and '-', not starting with '.', so
/// that no target can climb out of the root ("/../...").
fn file_in(root: &std::path::Path, path: &str) -> Option<PathBuf> {
    let name = path.strip_prefix('/')?;
    let name = if name.is_empty() { "index.html" } else { name };
    let ok = |b: u8| b.is_ascii_alphanumeric() || b"._-".contains(&b);
    if name.starts_with('.') || !name.bytes().all(ok) {
        return None;
    }
    Some(root.join(name))
}

fn kind_of(file: &std::path::Path) -> &'static str {
    match file.extension().and_then(|e| e.to_str()) {
        Some("html") => "text/html; charset=utf-8",
        Some("json") => "application/json",
        Some("txt") => "text/plain; charset=utf-8",
        _ => "application/octet-stream",
    }
}

/// A file read waits for the disk, so it goes to the back room (chapter
/// 7); the reply is queued when a worker hands the bytes back.
fn read_file(
    lp: &mut Loop,
    site: &Rc<Site>,
    c: &Line,
    file: PathBuf,
    head: bool,
    after: After,
) {
    let n = c.borrow().n;
    site.show(&format!(
        "phone {n}: to the back room: read {}",
        file.display()
    ));
    c.borrow_mut().busy = true;
    let kind = kind_of(&file);
    let work = Box::new(move || -> Outcome { std::fs::read(&file) });
    let (s, k) = (Rc::clone(site), Rc::clone(c));
    let then: AfterJob = Box::new(move |lp, out| {
        k.borrow_mut().busy = false;
        k.borrow_mut().moved = lp.now();
        let reply = match out {
            Ok(bytes) => {
                s.show(&format!(
                    "phone {n}: back from the back room: {} bytes",
                    bytes.len()
                ));
                Reply::new(200, kind, bytes)
            }
            Err(e) if e.kind() == ErrorKind::NotFound => {
                Reply::error(404, "no such page")
            }
            Err(e) => Reply::error(500, &e.to_string()),
        };
        queue(&s, &k, &reply, head, after);
        drive(lp, &s, &k);
    });
    if lp.back_room(work, then).is_err() {
        c.borrow_mut().busy = false;
        hang_up(lp, site, c, "the back room is gone");
    }
}

/// One notice as JSON: `{"id":1,"notice":"..."}`.
fn notice_json(id: usize, text: &str) -> String {
    let mut out = format!("{{\"id\":{id},\"notice\":\"");
    for ch in text.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            c if (c as u32) < 0x20 => {
                out.push_str(&format!("\\u{:04x}", c as u32))
            }
            c => out.push(c),
        }
    }
    out.push_str("\"}");
    out
}

/// The notice list, made now, sent in chunks: one chunk a notice.
fn notices(site: &Site) -> Reply {
    let list = site.notices.borrow();
    let mut chunks = Vec::new();
    for (k, n) in list.iter().enumerate() {
        let lead = if k == 0 { "[" } else { ",\n" };
        chunks.push(format!("{lead}{n}").into_bytes());
    }
    chunks.push(if list.is_empty() {
        b"[]\n".to_vec()
    } else {
        b"]\n".to_vec()
    });
    Reply {
        status: 200,
        kind: "application/json",
        body: Body::Chunks(chunks),
        allow: None,
    }
}

/// A volunteer's new notice: the body, as text, at most 500 bytes.
fn post_notice(site: &Site, body: &[u8]) -> Reply {
    let text = match std::str::from_utf8(body) {
        Ok(t) if !t.trim().is_empty() && t.len() <= 500 => t.trim(),
        _ => return Reply::error(400, "a notice is 1 to 500 bytes of text"),
    };
    let mut list = site.notices.borrow_mut();
    let json = notice_json(list.len() + 1, text);
    list.push(json.clone());
    Reply::new(200, "application/json", format!("{json}\n").into_bytes())
}

// --- the two clocks: an idle timeout, and a deadline for a head ---

/// Starts the head's clock when a head has begun, stops it when there is
/// none, and makes sure an alarm rings by the nearer of the two times.
fn clocks(lp: &mut Loop, site: &Rc<Site>, c: &Line) {
    let now = lp.now();
    let at = {
        let mut cn = c.borrow_mut();
        if cn.parser.in_head() && !cn.inb.is_empty() {
            cn.head_from.get_or_insert(now);
        } else {
            cn.head_from = None;
        }
        let idle = site.opts.idle.map(|ms| cn.moved + ms as f64);
        let head = match (site.opts.header_time, cn.head_from) {
            (Some(ms), Some(from)) => Some(from + ms as f64),
            _ => None,
        };
        let Some(at) = [idle, head].into_iter().flatten().reduce(f64::min)
        else {
            return;
        };
        // An alarm that rings by then already: nothing to do. (A later
        // one is left to ring and find nothing: there is no cancel.)
        if cn.alarm.is_some_and(|a| a <= at) {
            return;
        }
        cn.alarm = Some(at);
        at
    };
    let ms = (at - now).max(0.0).ceil() as Ms;
    let (s, k) = (Rc::clone(site), Rc::clone(c));
    lp.after(ms, Box::new(move |lp| ring(lp, &s, &k, at)));
}

/// An alarm rings: a head that is too slow gets 408 and a hang-up; a line
/// where nothing has moved for the idle time is closed; otherwise, set the
/// next alarm.
fn ring(lp: &mut Loop, site: &Rc<Site>, c: &Line, at: f64) {
    let now = lp.now();
    let (late, idle) = {
        let mut cn = c.borrow_mut();
        if cn.line.is_none() || cn.closing {
            return;
        }
        if cn.alarm == Some(at) {
            cn.alarm = None;
        }
        let late = match (site.opts.header_time, cn.head_from) {
            (Some(ms), Some(from)) => now >= from + ms as f64,
            _ => false,
        };
        let idle = site
            .opts
            .idle
            .is_some_and(|ms| !cn.busy && now >= cn.moved + ms as f64);
        (late, idle)
    };
    if late {
        site.count(|k| k.late += 1);
        let (n, from) = {
            let cn = c.borrow();
            (cn.n, cn.head_from.unwrap_or(now))
        };
        site.show(&format!(
            "phone {n}: the head is not whole {:.3} ms after its first byte",
            now - from
        ));
        let r = Reply::error(408, "the request's head took too long");
        queue(site, c, &r, false, After::Close);
        return drive(lp, site, c);
    }
    if idle {
        site.count(|k| k.idle += 1);
        return hang_up(lp, site, c, "idle");
    }
    clocks(lp, site, c);
}

// --- Chetan's phones ---

/// Reads one reply whose body has a `Content-Length`: its status, and the
/// body's length. `buf` keeps what came after it.
pub fn read_reply(
    line: &mut TcpStream,
    buf: &mut Vec<u8>,
) -> io::Result<(u16, usize)> {
    let mut chunk = [0u8; 16 * 1024];
    let end = loop {
        if let Some(i) = find(buf, b"\r\n\r\n") {
            break i + 4;
        }
        let n = line.read(&mut chunk)?;
        if n == 0 {
            return Err(ErrorKind::UnexpectedEof.into());
        }
        buf.extend_from_slice(&chunk[..n]);
    };
    let head = String::from_utf8_lossy(&buf[..end]).to_string();
    let status = head
        .get(9..12)
        .and_then(|s| s.parse().ok())
        .ok_or_else(|| io::Error::other("no status line"))?;
    let length = head
        .lines()
        .find_map(|l| {
            let (n, v) = l.split_once(':')?;
            n.eq_ignore_ascii_case("content-length").then(|| v.trim())
        })
        .and_then(|v| v.parse::<usize>().ok())
        .ok_or_else(|| io::Error::other("no Content-Length"))?;
    while buf.len() < end + length {
        let n = line.read(&mut chunk)?;
        if n == 0 {
            return Err(ErrorKind::UnexpectedEof.into());
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    buf.drain(..end + length);
    Ok((status, length))
}

/// What Chetan's HTTP phones counted.
#[derive(Debug, Default)]
pub struct Hammered {
    pub took: Vec<Duration>,
    pub not_ok: u64,
    pub failed: usize,
    pub first_error: Option<String>,
}

/// `phones` lines to `to`, each asking `GET path` again as soon as its
/// reply is whole, on the same line (keep-alive), for `secs` seconds.
pub fn hammer(
    to: SocketAddr,
    path: &str,
    phones: usize,
    secs: f64,
) -> Hammered {
    let ask = format!("GET {path} HTTP/1.1\r\nHost: {to}\r\n\r\n");
    let ask = std::sync::Arc::new(ask.into_bytes());
    let mut lines = Vec::with_capacity(phones);
    let mut all = Hammered::default();
    for _ in 0..phones {
        match TcpStream::connect(to) {
            Ok(l) => {
                let _ = l.set_read_timeout(Some(Duration::from_secs(30)));
                lines.push(l);
            }
            Err(e) => {
                all.failed += 1;
                all.first_error.get_or_insert(e.to_string());
            }
        }
    }
    // Every phone connects first; then they all start together.
    let start = Instant::now() + Duration::from_millis(200);
    let stop = start + Duration::from_secs_f64(secs);
    let mut talkers = Vec::new();
    for mut line in lines {
        let ask = std::sync::Arc::clone(&ask);
        talkers.push(thread::spawn(move || {
            let (mut took, mut not_ok) = (Vec::new(), 0);
            let mut buf = Vec::new();
            if let Some(rest) = start.checked_duration_since(Instant::now()) {
                thread::sleep(rest);
            }
            while Instant::now() < stop {
                let t = Instant::now();
                line.write_all(&ask)?;
                let (status, _) = read_reply(&mut line, &mut buf)?;
                took.push(t.elapsed());
                not_ok += u64::from(status != 200);
            }
            Ok::<_, io::Error>((took, not_ok))
        }));
    }
    for t in talkers {
        match t.join() {
            Ok(Ok((took, not_ok))) => {
                all.took.extend(took);
                all.not_ok += not_ok;
            }
            Ok(Err(e)) => {
                all.failed += 1;
                all.first_error.get_or_insert(e.to_string());
            }
            Err(_) => all.failed += 1,
        }
    }
    all
}

/// How one dripping phone's line ended.
#[derive(Debug, PartialEq)]
pub enum Dripped {
    /// The server hung up this long after the first byte, having sent
    /// this status first (if any), after this many bytes.
    HungUp {
        secs: f64,
        status: Option<u16>,
        sent: usize,
    },
    /// Still on the line at the end, after this many bytes.
    Held { sent: usize },
    /// Could not connect.
    Refused(String),
}

/// The request a dripping phone sends, one byte at a time: 30 bytes.
pub const DRIP: &[u8] = b"GET / HTTP/1.1\r\nHost: mela\r\n\r\n";

/// Chetan's weak phones at their worst: `phones` lines, each sending
/// `DRIP` one byte every `every`, for `secs` seconds; how each one ended.
pub fn drip(
    to: SocketAddr,
    phones: usize,
    every: Duration,
    secs: f64,
) -> Vec<Dripped> {
    let lines: Vec<_> = (0..phones).map(|_| TcpStream::connect(to)).collect();
    let mut threads = Vec::new();
    for line in lines {
        threads.push(thread::spawn(move || {
            let mut line = match line {
                Ok(l) => l,
                Err(e) => return Dripped::Refused(e.to_string()),
            };
            let first = Instant::now();
            let end = Duration::from_secs_f64(secs);
            let (mut sent, mut got) = (0, Vec::new());
            let gone = |got: &[u8], sent| Dripped::HungUp {
                secs: first.elapsed().as_secs_f64(),
                status: std::str::from_utf8(got.get(9..12).unwrap_or(&[]))
                    .ok()
                    .and_then(|s| s.parse().ok()),
                sent,
            };
            loop {
                if sent < DRIP.len() && got.is_empty() {
                    if line.write_all(&DRIP[sent..sent + 1]).is_err() {
                        return gone(&got, sent);
                    }
                    sent += 1;
                }
                let Some(left) = end.checked_sub(first.elapsed()) else {
                    return Dripped::Held { sent };
                };
                let wait = every.min(left).max(Duration::from_millis(1));
                let _ = line.set_read_timeout(Some(wait));
                let mut b = [0u8; 512];
                let wake = Instant::now();
                match line.read(&mut b) {
                    Ok(0) => return gone(&got, sent),
                    Ok(n) => got.extend_from_slice(&b[..n]),
                    Err(e)
                        if matches!(
                            e.kind(),
                            ErrorKind::WouldBlock | ErrorKind::TimedOut
                        ) => {}
                    Err(_) => return gone(&got, sent),
                }
                // Bytes came back: keep reading until the hang-up, and
                // send nothing more. A read cut short waits out its gap.
                if got.is_empty()
                    && let Some(rest) = wait.checked_sub(wake.elapsed())
                {
                    thread::sleep(rest);
                }
            }
        }));
    }
    threads
        .into_iter()
        .map(|t| t.join().unwrap_or(Dripped::Refused("a thread".into())))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::timer::Dice;

    /// Feeds `pieces` to a parser one read at a time; returns what each
    /// call to `next` gave.
    fn feed(pieces: &[&[u8]]) -> Vec<Result<Option<Request>, HttpError>> {
        let (mut p, mut inb) = (Parser::default(), InBuf::default());
        let mut out = Vec::new();
        for piece in pieces {
            inb.push(piece);
            out.push(p.next(&mut inb));
        }
        out
    }

    const GET: &[u8] = b"GET /notices HTTP/1.1\r\nHost: sangampur\r\n\r\n";

    #[test]
    fn a_request_split_across_three_reads() {
        // 42 bytes as 10 + 20 + 12, the way a weak signal might bring them.
        assert_eq!(GET.len(), 42);
        let got = feed(&[&GET[..10], &GET[10..30], &GET[30..]]);
        assert_eq!(got[0], Ok(None));
        assert_eq!(got[1], Ok(None));
        let req = got[2].as_ref().unwrap().as_ref().unwrap();
        assert_eq!(
            (req.method.as_str(), req.target.as_str()),
            ("GET", "/notices")
        );
        assert_eq!(req.header("host"), Some("sangampur"));
        assert_eq!(req.head_bytes, 42);
    }

    #[test]
    fn a_header_split_mid_word() {
        let wire = b"POST /notices HTTP/1.1\r\nHost: s\r\n\
                     Content-Length: 5\r\n\r\nghat3";
        let cut = find(wire, b"Le").unwrap() + 2; // "Content-Le" | "ngth"
        let got = feed(&[&wire[..cut], &wire[cut..]]);
        assert_eq!(got[0], Ok(None));
        let req = got[1].as_ref().unwrap().as_ref().unwrap();
        assert_eq!(req.body, b"ghat3");
    }

    #[test]
    fn the_blank_line_split_between_reads() {
        let n = GET.len();
        let got = feed(&[&GET[..n - 3], &GET[n - 3..]]);
        assert_eq!(got[0], Ok(None));
        assert!(matches!(got[1], Ok(Some(_))));
    }

    #[test]
    fn a_chunked_body_in_pieces() {
        let wire = b"POST /notices HTTP/1.1\r\nHost: s\r\n\
                     Transfer-Encoding: chunked\r\n\r\n\
                     5\r\nghat \r\n1b;x=y\r\n\
                     boy in blue near the bridge\r\n0\r\n\r\n";
        // One byte a read: the hardest way for the parser.
        let pieces: Vec<&[u8]> = wire.chunks(1).collect();
        let got = feed(&pieces);
        let last = got.last().unwrap().as_ref().unwrap().as_ref().unwrap();
        assert!(last.chunked);
        assert_eq!(last.body, b"ghat boy in blue near the bridge");
        assert_eq!(got.iter().filter(|g| matches!(g, Ok(Some(_)))).count(), 1);
    }

    #[test]
    fn pipelined_requests_come_out_in_order() {
        let mut wire = Vec::new();
        for t in ["/", "/notices", "/gudiya.photo"] {
            wire.extend(format!("GET {t} HTTP/1.1\r\nHost: s\r\n\r\n").bytes());
        }
        let (mut p, mut inb) = (Parser::default(), InBuf::default());
        inb.push(&wire);
        let mut targets = Vec::new();
        while let Ok(Some(r)) = p.next(&mut inb) {
            targets.push(r.target);
        }
        assert_eq!(targets, ["/", "/notices", "/gudiya.photo"]);
    }

    #[test]
    fn too_large_headers_are_431() {
        let mut wire = b"GET / HTTP/1.1\r\nHost: s\r\nCookie: ".to_vec();
        wire.resize(MAX_HEAD + 1, b'a');
        let got = feed(&[&wire]);
        assert_eq!(got[0].as_ref().unwrap_err().status, 431);
        // The same, arriving in pieces: refused once it passes 8 KiB, not
        // after the server has kept more.
        let pieces: Vec<&[u8]> = wire.chunks(1000).collect();
        let got = feed(&pieces);
        assert_eq!(got[7], Ok(None));
        assert_eq!(got[8].as_ref().unwrap_err().status, 431);
    }

    #[test]
    fn malformed_requests_say_what_and_where() {
        let cases: [(&[u8], u16, u64); 7] = [
            (b"GET /\r\n\r\n", 400, 0),
            (b"GET / HTTP/1.1\r\nHost s\r\n\r\n", 400, 16),
            (b"GET / HTTP/1.1\r\nHost : s\r\n\r\n", 400, 16),
            (b"GET / HTTP/1.1\r\n\r\n", 400, 0),
            (b"GET / HTTP/2.0\r\nHost: s\r\n\r\n", 505, 0),
            (
                b"POST / HTTP/1.1\r\nHost: s\r\nContent-Length: 2\r\n\
               Transfer-Encoding: chunked\r\n\r\n",
                400,
                0,
            ),
            (
                b"POST / HTTP/1.1\r\nHost: s\r\n\
                  Content-Length: 9999999\r\n\r\n",
                413,
                0,
            ),
        ];
        for (wire, status, at) in cases {
            let e = feed(&[wire]).remove(0).unwrap_err();
            assert_eq!((e.status, e.at), (status, at), "{e}");
        }
    }

    #[test]
    fn ten_thousand_random_inputs_never_panic() {
        // Bytes from a small alphabet that HTTP cares about, in random
        // pieces: the parser must say "more", give a request, or refuse.
        let alphabet =
            b"GET /HTP1.0\r\n:abc;0123456789Content-LngthTrasf-Ecodig";
        let mut dice = Dice::new(9);
        for _ in 0..10_000 {
            let n = (dice.roll() % 200) as usize;
            let wire: Vec<u8> = (0..n)
                .map(|_| {
                    alphabet[(dice.roll() % alphabet.len() as u64) as usize]
                })
                .collect();
            let (mut p, mut inb) = (Parser::default(), InBuf::default());
            let mut rest = &wire[..];
            while !rest.is_empty() {
                let k = 1 + (dice.roll() % 16) as usize;
                let (piece, more) = rest.split_at(k.min(rest.len()));
                inb.push(piece);
                rest = more;
                if p.next(&mut inb).is_err() {
                    break;
                }
            }
        }
    }

    #[test]
    fn keep_alive_by_version_and_connection() {
        let req = |wire: &[u8]| feed(&[wire]).remove(0).unwrap().unwrap();
        assert!(req(b"GET / HTTP/1.1\r\nHost: s\r\n\r\n").keep_alive());
        assert!(
            !req(b"GET / HTTP/1.1\r\nHost: s\r\nConnection: close\r\n\r\n")
                .keep_alive()
        );
        assert!(!req(b"GET / HTTP/1.0\r\n\r\n").keep_alive());
        assert!(
            req(b"GET / HTTP/1.0\r\nConnection: Keep-Alive\r\n\r\n")
                .keep_alive()
        );
    }

    #[test]
    fn a_reply_with_a_length_and_one_in_chunks() {
        let date = http_date(784_111_777);
        assert_eq!(date, "Sun, 06 Nov 1994 08:49:37 GMT"); // RFC 9110 5.6.7
        let r = Reply::new(200, "text/plain", b"ghat 3\n".to_vec());
        let wire =
            String::from_utf8(encode(&r, false, After::Stay, &date)).unwrap();
        assert!(wire.starts_with("HTTP/1.1 200 OK\r\n"));
        assert!(wire.contains("\r\nContent-Length: 7\r\n\r\nghat 3\n"));
        let r = Reply {
            body: Body::Chunks(vec![b"[".to_vec(), b"]\n".to_vec()]),
            ..Reply::new(200, "application/json", Vec::new())
        };
        let wire =
            String::from_utf8(encode(&r, false, After::Close, &date)).unwrap();
        assert!(
            wire.contains(
                "Transfer-Encoding: chunked\r\nConnection: close\r\n"
            )
        );
        assert!(wire.ends_with("\r\n\r\n1\r\n[\r\n2\r\n]\n\r\n0\r\n\r\n"));
    }

    #[test]
    fn a_bad_request_closes_only_its_own_line() {
        // A server on a port the kernel picks, in a thread of its own (it
        // runs until the tests end).
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let to = l.local_addr().unwrap();
        let opts = Options {
            root: "ch09-http/www".into(),
            idle: None,
            header_time: None,
            workers: 1,
            sndbuf: None,
            show: false,
        };
        thread::spawn(move || serve(vec![l], opts));
        let ask = b"GET /notices HTTP/1.1\r\nHost: s\r\n\r\n";
        let mut good = TcpStream::connect(to).unwrap();
        let mut buf = Vec::new();
        good.write_all(ask).unwrap();
        assert_eq!(read_reply_status(&mut good, &mut buf), 200);
        let mut bad = TcpStream::connect(to).unwrap();
        bad.write_all(b"GET / HTTP/1.1\r\nHost : s\r\n\r\n")
            .unwrap();
        let mut back = Vec::new();
        bad.read_to_end(&mut back).unwrap(); // ends: the server hung up
        assert!(back.starts_with(b"HTTP/1.1 400 Bad Request\r\n"));
        good.write_all(ask).unwrap();
        assert_eq!(read_reply_status(&mut good, &mut buf), 200);
    }

    /// The status of a reply in chunks or with a length, the body skipped.
    fn read_reply_status(line: &mut TcpStream, buf: &mut Vec<u8>) -> u16 {
        let mut chunk = [0u8; 4096];
        loop {
            let n = line.read(&mut chunk).unwrap();
            buf.extend_from_slice(&chunk[..n]);
            if buf.ends_with(b"0\r\n\r\n") {
                break;
            }
        }
        let status = std::str::from_utf8(&buf[9..12]).unwrap().parse().unwrap();
        buf.clear();
        status
    }

    #[test]
    fn no_target_climbs_out_of_the_root() {
        let root = std::path::Path::new("www");
        assert_eq!(file_in(root, "/"), Some(root.join("index.html")));
        assert_eq!(
            file_in(root, "/gudiya.photo"),
            Some(root.join("gudiya.photo"))
        );
        for bad in ["/../etc/passwd", "/.hidden", "/a/b", "/%2e%2e"] {
            assert_eq!(file_in(root, bad), None, "{bad}");
        }
    }
}
