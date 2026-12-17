//! Chapter 11: PostgreSQL's wire protocol, version 3.0, the part `psql`
//! needs to open a session and send plain SQL text: the PostgreSQL
//! documentation's chapter "Frontend/Backend Protocol", sections "Message
//! Flow" (Start-up, Simple Query, Termination, SSL Session Encryption) and
//! "Message Formats". Every integer is big-endian (the network's order).
//!
//! Every message after the first has a type byte, then a length of 4
//! bytes that counts itself and the body but not the type byte. The first
//! message a client sends has no type byte: a length, then a code (the
//! protocol's version, 3.0, or a request such as "may we use SSL?"), then
//! the body.

use crate::buffer::InBuf;
use std::fmt;

/// The code in an SSLRequest: 1234 in the high 16 bits, 5679 in the low.
pub const SSL_REQUEST: u32 = 80_877_103;
/// The code in a GSSENCRequest: 1234 and 5680.
pub const GSS_REQUEST: u32 = 80_877_104;
/// The code in a CancelRequest: 1234 and 5678.
pub const CANCEL_REQUEST: u32 = 80_877_102;
/// Protocol 3.0: 3 in the high 16 bits, 0 in the low: 196,608.
pub const PROTOCOL_3_0: u32 = 3 << 16;
/// The longest first message PostgreSQL itself reads (its
/// `MAX_STARTUP_PACKET_LENGTH`, 10,000 bytes).
pub const MAX_STARTUP: usize = 10_000;
/// The longest message mela reads after it: 1 MiB, as for HTTP's bodies.
pub const MAX_MESSAGE: usize = 1 << 20;

/// What a client sent.
#[derive(Debug, PartialEq)]
pub enum Front {
    /// "May we talk over SSL?" mela answers one byte, `N`: no.
    SslRequest,
    /// "May we talk over GSSAPI encryption?" The same answer.
    GssRequest,
    /// A request to cancel a query on another line; mela hangs up.
    CancelRequest,
    /// The startup message: the version, and name and value pairs.
    Startup {
        major: u16,
        minor: u16,
        params: Vec<(String, String)>,
    },
    /// `Q`: one string of SQL, which may hold several statements.
    Query(String),
    /// `X`: the client is leaving.
    Terminate,
    /// Any other type byte (the extended query protocol's `P`, `B`, ...).
    Other(u8),
}

/// A message mela could not read: what was wrong and at which byte of the
/// line, with the SQLSTATE code the error message will carry (08P01 is
/// "protocol violation").
#[derive(Debug, PartialEq)]
pub struct PgError {
    pub code: &'static str,
    pub why: String,
    pub at: u64,
}

impl fmt::Display for PgError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{} at byte {} of the line", self.why, self.at)
    }
}

fn bad(at: u64, why: impl Into<String>) -> PgError {
    PgError {
        code: "08P01",
        why: why.into(),
        at,
    }
}

fn be32(b: &[u8]) -> u32 {
    u32::from_be_bytes([b[0], b[1], b[2], b[3]])
}

/// Reads client messages from a line's input buffer, as they arrive in
/// pieces. The first message has no type byte; every later one has.
#[derive(Default)]
pub struct Reader {
    started: bool,
    /// Bytes taken so far, to say where an error was.
    at: u64,
}

impl Reader {
    /// The next whole message, `None` if its bytes are not all here yet,
    /// or an error that says what was wrong. Never panics.
    pub fn next(&mut self, inb: &mut InBuf) -> Result<Option<Front>, PgError> {
        let have = inb.waiting();
        let (head, max) = if self.started {
            (5, MAX_MESSAGE)
        } else {
            (4, MAX_STARTUP)
        };
        if have.len() < head {
            return Ok(None);
        }
        let len = be32(&have[head - 4..head]) as usize;
        if len < 4 || len > max {
            return Err(bad(self.at, format!("a message length of {len}")));
        }
        let whole = head - 4 + len;
        if have.len() < whole {
            return Ok(None);
        }
        let msg = inb.take(whole);
        let at = self.at;
        self.at += whole as u64;
        if self.started {
            return Ok(Some(after_startup(msg[0], &msg[5..], at)?));
        }
        self.first(&msg[4..], at).map(Some)
    }

    /// The first message's body: a code, then the rest.
    fn first(&mut self, body: &[u8], at: u64) -> Result<Front, PgError> {
        if body.len() < 4 {
            return Err(bad(at, "a first message with no code"));
        }
        let code = be32(body);
        match code {
            SSL_REQUEST => return Ok(Front::SslRequest),
            GSS_REQUEST => return Ok(Front::GssRequest),
            CANCEL_REQUEST => return Ok(Front::CancelRequest),
            _ => {}
        }
        let (major, minor) = ((code >> 16) as u16, (code & 0xffff) as u16);
        if major != 3 {
            return Err(PgError {
                code: "0A000",
                why: format!("protocol version {major}.{minor}; mela speaks 3"),
                at,
            });
        }
        // Name and value pairs, each a string ended by a zero byte, and
        // one more zero byte after the last pair.
        let mut words = Vec::new();
        let mut rest = &body[4..];
        loop {
            let Some(end) = rest.iter().position(|b| *b == 0) else {
                return Err(bad(at, "a startup message without its last 0"));
            };
            if end == 0 {
                break;
            }
            words.push(text(&rest[..end], at)?);
            rest = &rest[end + 1..];
        }
        if words.len() % 2 == 1 {
            return Err(bad(at, "a parameter name with no value"));
        }
        let params = words
            .as_chunks::<2>()
            .0
            .iter()
            .map(|[k, v]| (k.clone(), v.clone()))
            .collect();
        self.started = true;
        Ok(Front::Startup {
            major,
            minor,
            params,
        })
    }
}

fn text(b: &[u8], at: u64) -> Result<String, PgError> {
    String::from_utf8(b.to_vec()).map_err(|_| bad(at, "text that is not UTF-8"))
}

fn after_startup(kind: u8, body: &[u8], at: u64) -> Result<Front, PgError> {
    match kind {
        b'Q' => match body.split_last() {
            Some((0, sql)) if !sql.contains(&0) => {
                Ok(Front::Query(text(sql, at)?))
            }
            _ => Err(bad(at, "a query that does not end in one 0 byte")),
        },
        b'X' => Ok(Front::Terminate),
        k => Ok(Front::Other(k)),
    }
}

// --- what the server sends ---

/// A message: its type byte, its length (counting itself), its body.
pub fn message(kind: u8, body: &[u8]) -> Vec<u8> {
    let mut m = Vec::with_capacity(5 + body.len());
    m.push(kind);
    m.extend_from_slice(&(4 + body.len() as u32).to_be_bytes());
    m.extend_from_slice(body);
    m
}

fn cstr(into: &mut Vec<u8>, s: &str) {
    into.extend_from_slice(s.as_bytes());
    into.push(0);
}

/// `R` with 0: no password needed (the "trust" method).
pub fn authentication_ok() -> Vec<u8> {
    message(b'R', &0u32.to_be_bytes())
}

/// `S`: one of the server's settings the client keeps a copy of.
pub fn parameter_status(name: &str, value: &str) -> Vec<u8> {
    let mut b = Vec::new();
    cstr(&mut b, name);
    cstr(&mut b, value);
    message(b'S', &b)
}

/// `K`: a number for this session and a secret key, which a client would
/// send back in a CancelRequest.
pub fn backend_key_data(pid: u32, key: u32) -> Vec<u8> {
    let mut b = pid.to_be_bytes().to_vec();
    b.extend_from_slice(&key.to_be_bytes());
    message(b'K', &b)
}

/// `v`: the newest minor version mela speaks (3.0), and the protocol
/// options (names starting `_pq_.`) it did not recognise.
pub fn negotiate_protocol_version(unknown: &[String]) -> Vec<u8> {
    let mut b = PROTOCOL_3_0.to_be_bytes().to_vec();
    b.extend_from_slice(&(unknown.len() as u32).to_be_bytes());
    for u in unknown {
        cstr(&mut b, u);
    }
    message(b'v', &b)
}

/// `Z`: ready for the next query; `I` means "idle, not in a transaction".
pub fn ready_for_query() -> Vec<u8> {
    message(b'Z', b"I")
}

/// The type numbers (OIDs) PostgreSQL gives the two kinds of column mela
/// has: int8, a 64-bit integer, and text.
pub const INT8: u32 = 20;
pub const TEXT: u32 = 25;

/// `T`: the columns of the rows that follow, by name and type.
pub fn row_description(columns: &[(&str, u32)]) -> Vec<u8> {
    let mut b = (columns.len() as u16).to_be_bytes().to_vec();
    for (name, oid) in columns {
        cstr(&mut b, name);
        b.extend_from_slice(&0u32.to_be_bytes()); // not a table's column
        b.extend_from_slice(&0u16.to_be_bytes());
        b.extend_from_slice(&oid.to_be_bytes());
        let size: i16 = if *oid == INT8 { 8 } else { -1 };
        b.extend_from_slice(&size.to_be_bytes());
        b.extend_from_slice(&(-1i32).to_be_bytes()); // no type modifier
        b.extend_from_slice(&0u16.to_be_bytes()); // text format
    }
    message(b'T', &b)
}

/// `D`: one row, each value as text with its length in front.
pub fn data_row(values: &[&str]) -> Vec<u8> {
    let mut b = (values.len() as u16).to_be_bytes().to_vec();
    for v in values {
        b.extend_from_slice(&(v.len() as u32).to_be_bytes());
        b.extend_from_slice(v.as_bytes());
    }
    message(b'D', &b)
}

/// `C`: one statement done, with its tag (`INSERT 0 1`, `SELECT 3`).
pub fn command_complete(tag: &str) -> Vec<u8> {
    let mut b = Vec::new();
    cstr(&mut b, tag);
    message(b'C', &b)
}

/// `I`: the query string held no statement at all.
pub fn empty_query_response() -> Vec<u8> {
    message(b'I', &[])
}

/// `E`: an error, as fields: a letter, then a string. S and V the
/// severity, C the SQLSTATE code, M the message; a 0 after the last.
pub fn error_response(code: &str, why: &str) -> Vec<u8> {
    error_with("ERROR", code, why)
}

/// Chapter 17: an error that ends the session (severity FATAL), as
/// PostgreSQL sends when its connections are all taken.
pub fn fatal_response(code: &str, why: &str) -> Vec<u8> {
    error_with("FATAL", code, why)
}

fn error_with(severity: &str, code: &str, why: &str) -> Vec<u8> {
    let mut b = Vec::new();
    for (field, value) in [(b'S', severity), (b'V', severity), (b'C', code)] {
        b.push(field);
        cstr(&mut b, value);
    }
    b.push(b'M');
    cstr(&mut b, why);
    b.push(0);
    message(b'E', &b)
}

// --- what a client sends, for Chetan's phones and the tests ---

/// The startup message for `user` and `database`, as psql sends it.
pub fn startup(user: &str, database: &str) -> Vec<u8> {
    let mut b = PROTOCOL_3_0.to_be_bytes().to_vec();
    for (k, v) in [("user", user), ("database", database)] {
        cstr(&mut b, k);
        cstr(&mut b, v);
    }
    b.push(0);
    let mut m = (4 + b.len() as u32).to_be_bytes().to_vec();
    m.extend_from_slice(&b);
    m
}

/// A `Q` message.
pub fn query(sql: &str) -> Vec<u8> {
    let mut b = Vec::new();
    cstr(&mut b, sql);
    message(b'Q', &b)
}

/// The next whole server message in `inb`, as (type byte, body).
pub fn next_from_server(
    inb: &mut InBuf,
) -> Result<Option<(u8, Vec<u8>)>, PgError> {
    let have = inb.waiting();
    if have.len() < 5 {
        return Ok(None);
    }
    let len = be32(&have[1..5]) as usize;
    if !(4..=MAX_MESSAGE).contains(&len) {
        return Err(bad(0, format!("a server message length of {len}")));
    }
    if have.len() < 1 + len {
        return Ok(None);
    }
    let m = inb.take(1 + len);
    Ok(Some((m[0], m[5..].to_vec())))
}

/// One line about a server message, for `--show` and the tests.
pub fn describe(kind: u8, body: &[u8]) -> String {
    let words = |b: &[u8]| -> Vec<String> {
        b.split(|c| *c == 0)
            .filter(|w| !w.is_empty())
            .map(|w| String::from_utf8_lossy(w).to_string())
            .collect()
    };
    let size = 5 + body.len();
    match kind {
        b'R' => format!("R AuthenticationOk ({size} bytes)"),
        b'S' => format!(
            "S ParameterStatus {} ({size} bytes)",
            words(body).join("=")
        ),
        b'K' => format!("K BackendKeyData ({size} bytes)"),
        b'Z' => format!("Z ReadyForQuery ({size} bytes)"),
        b'T' => format!("T RowDescription ({size} bytes)"),
        b'D' => format!("D DataRow ({size} bytes)"),
        b'C' => {
            format!("C CommandComplete {} ({size} bytes)", words(body).join(""))
        }
        b'E' => format!("E ErrorResponse ({size} bytes)"),
        b'I' => format!("I EmptyQueryResponse ({size} bytes)"),
        b'v' => format!("v NegotiateProtocolVersion ({size} bytes)"),
        k => format!("{} ({size} bytes)", k as char),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// What psql 19.0 sent mela on the author's Mac, after its SSLRequest
    /// was answered `N` (results/raw/ch11-wire.txt).
    const PSQL: &[u8] = b"\x00\x00\x00\x38\x00\x03\x00\x00user\0khoya\0\
database\0desk\0application_name\0psql\0\0";

    fn feed(pieces: &[&[u8]]) -> Vec<Result<Option<Front>, PgError>> {
        let (mut r, mut inb) = (Reader::default(), InBuf::default());
        pieces
            .iter()
            .map(|p| {
                inb.push(p);
                r.next(&mut inb)
            })
            .collect()
    }

    /// Every message in `wire`, until one is not whole or is refused.
    fn drain(wire: &[u8]) -> Vec<Result<Option<Front>, PgError>> {
        let (mut r, mut inb) = (Reader::default(), InBuf::default());
        inb.push(wire);
        let mut out = Vec::new();
        loop {
            let got = r.next(&mut inb);
            let more = matches!(got, Ok(Some(_)));
            out.push(got);
            if !more {
                return out;
            }
        }
    }

    #[test]
    fn psqls_startup_message_is_56_bytes() {
        assert_eq!(PSQL.len(), 56);
        let got = feed(&[PSQL]);
        let Ok(Some(Front::Startup {
            major,
            minor,
            params,
        })) = &got[0]
        else {
            panic!("{got:?}")
        };
        assert_eq!((*major, *minor), (3, 0));
        assert_eq!(params[0], ("user".to_string(), "khoya".to_string()));
        assert_eq!(params.len(), 3);
        // Chetan's, without application_name: 4 + 4 + 11 + 14 + 1 bytes.
        assert_eq!(startup("khoya", "desk").len(), 34);
    }

    #[test]
    fn the_ssl_request_is_8_bytes() {
        let ssl = [0, 0, 0, 8, 0x04, 0xd2, 0x16, 0x2f];
        assert_eq!(feed(&[&ssl])[0], Ok(Some(Front::SslRequest)));
        assert_eq!(SSL_REQUEST, (1234 << 16) | 5679);
    }

    #[test]
    fn a_startup_and_a_query_split_across_three_reads() {
        let q = query("SELECT * FROM notices WHERE id = 1");
        assert_eq!(q.len(), 1 + 4 + 34 + 1);
        let mut wire = PSQL.to_vec();
        wire.extend_from_slice(&q);
        let got = feed(&[&wire[..3], &wire[3..60], &wire[60..]]);
        assert_eq!(got[0], Ok(None));
        assert!(matches!(got[1], Ok(Some(Front::Startup { .. }))));
        assert_eq!(
            got[2],
            Ok(Some(Front::Query(
                "SELECT * FROM notices WHERE id = 1".into()
            )))
        );
    }

    #[test]
    fn the_server_messages_and_their_sizes() {
        assert_eq!(authentication_ok(), b"R\0\0\0\x08\0\0\0\0");
        assert_eq!(ready_for_query(), b"Z\0\0\0\x05I");
        assert_eq!(backend_key_data(7, 9).len(), 13);
        // "INSERT 0 1": 10 letters and a 0, after the 5-byte head.
        assert_eq!(command_complete("INSERT 0 1").len(), 16);
        // Two columns: 2 for the count, then each name and 18 bytes.
        let t = row_description(&[("id", INT8), ("notice", TEXT)]);
        assert_eq!(t.len(), 5 + 2 + (3 + 18) + (7 + 18));
        assert_eq!(data_row(&["1", "ghat 3"]).len(), 5 + 2 + 5 + 10);
    }

    #[test]
    fn bad_messages_are_refused_where_they_are() {
        // A first message that says it is 3 bytes long, less than its
        // own length field.
        let e = feed(&[&[0, 0, 0, 3, 0, 0]])[0].as_ref().unwrap_err().code;
        assert_eq!(e, "08P01");
        // Version 2.0, which PostgreSQL itself stopped speaking in 14.
        let v2 = [0, 0, 0, 8, 0, 2, 0, 0];
        let e = feed(&[&v2])[0].as_ref().unwrap_err().code;
        assert_eq!(e, "0A000");
        // A query message of 2 MiB is refused from its length alone.
        let mut wire = PSQL.to_vec();
        wire.extend_from_slice(&[b'Q', 0, 0x20, 0, 0]);
        let got = drain(&wire);
        assert_eq!(got[1].as_ref().unwrap_err().at, 56);
        // A query without its 0 at the end.
        let mut wire = PSQL.to_vec();
        wire.extend_from_slice(&message(b'Q', b"SELECT 1"));
        assert!(drain(&wire)[1].is_err());
    }

    #[test]
    fn random_bytes_never_panic() {
        let mut dice = crate::timer::Dice::new(5);
        for round in 0..3000 {
            let n = (dice.roll() % 64) as usize;
            let mut wire: Vec<u8> = if round % 2 == 0 {
                PSQL.to_vec()
            } else {
                Vec::new()
            };
            wire.extend((0..n).map(|_| dice.roll() as u8));
            let (mut r, mut inb) = (Reader::default(), InBuf::default());
            inb.push(&wire);
            while let Ok(Some(_)) = r.next(&mut inb) {}
        }
    }
}
