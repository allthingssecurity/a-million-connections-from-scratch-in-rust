//! Chapter 10: RESP, the protocol Redis's clients speak (RESP2, Redis's
//! "Redis serialization protocol specification"). Five kinds of value,
//! each known by its first byte and each ended by CRLF:
//!
//!   +OK\r\n                      a simple string
//!   -ERR what went wrong\r\n     an error
//!   :3\r\n                       an integer
//!   $5\r\nhello\r\n              a bulk string: its length, then the bytes
//!   *2\r\n$4\r\nPING\r\n...      an array: how many values, then each
//!
//! A command comes to the server as an array of bulk strings (that is how
//! `redis-cli` sends it), or as an inline command: one line of words, for
//! a person typing into `nc`. `Parser` takes commands out of chapter 5's
//! input buffer as their bytes arrive, in any pieces; `value` reads one
//! whole value, for Chetan's phones.

use crate::buffer::{InBuf, MAX_MESSAGE};
use std::fmt;

/// The biggest bulk string mela takes: chapter 5's 1 MiB. (Redis takes up
/// to 512 MB, its `proto-max-bulk-len`.)
pub const MAX_BULK: usize = MAX_MESSAGE;
/// The most strings one command may have.
pub const MAX_ARGS: usize = 1024;
/// The longest inline command: 64 KiB, as in Redis.
pub const MAX_INLINE: usize = 64 * 1024;
/// The longest line with a length on it (`*1024`, `$1048576`): far less.
const MAX_LENGTH_LINE: usize = 32;

/// One RESP value.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Simple(String),
    Error(String),
    Integer(i64),
    /// `$-1`, the null bulk string, is `Bulk(None)`.
    Bulk(Option<Vec<u8>>),
    /// `*-1`, the null array, is `Array(None)`.
    Array(Option<Vec<Value>>),
}

/// Writes `v` on the end of `out`, as it goes on the wire.
pub fn encode(v: &Value, out: &mut Vec<u8>) {
    match v {
        Value::Simple(s) => line(out, b'+', s.as_bytes()),
        Value::Error(s) => line(out, b'-', s.as_bytes()),
        Value::Integer(n) => line(out, b':', n.to_string().as_bytes()),
        Value::Bulk(None) => out.extend_from_slice(b"$-1\r\n"),
        Value::Bulk(Some(b)) => bulk(out, b),
        Value::Array(None) => out.extend_from_slice(b"*-1\r\n"),
        Value::Array(Some(items)) => {
            line(out, b'*', items.len().to_string().as_bytes());
            for item in items {
                encode(item, out);
            }
        }
    }
}

fn line(out: &mut Vec<u8>, first: u8, text: &[u8]) {
    out.push(first);
    out.extend_from_slice(text);
    out.extend_from_slice(b"\r\n");
}

fn bulk(out: &mut Vec<u8>, b: &[u8]) {
    line(out, b'$', b.len().to_string().as_bytes());
    out.extend_from_slice(b);
    out.extend_from_slice(b"\r\n");
}

/// A command as `redis-cli` sends it: an array of bulk strings.
pub fn command(args: &[&[u8]]) -> Vec<u8> {
    let mut out = Vec::new();
    line(&mut out, b'*', args.len().to_string().as_bytes());
    for a in args {
        bulk(&mut out, a);
    }
    out
}

/// What a subscriber receives for each message published to its channel:
/// `*3`, then "message", the channel and the message itself.
pub fn message(channel: &[u8], payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(payload.len() + channel.len() + 40);
    out.extend_from_slice(b"*3\r\n$7\r\nmessage\r\n");
    bulk(&mut out, channel);
    bulk(&mut out, payload);
    out
}

/// The answer to SUBSCRIBE and UNSUBSCRIBE, one per channel: "subscribe"
/// or "unsubscribe", the channel, and how many channels the phone is
/// subscribed to now.
pub fn subscribed(kind: &str, channel: Option<&[u8]>, count: usize) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"*3\r\n");
    bulk(&mut out, kind.as_bytes());
    match channel {
        Some(c) => bulk(&mut out, c),
        None => out.extend_from_slice(b"$-1\r\n"),
    }
    line(&mut out, b':', count.to_string().as_bytes());
    out
}

/// What was wrong with the bytes, and where: a byte of the line, counted
/// from its first.
#[derive(Debug, PartialEq)]
pub struct RespError {
    pub why: String,
    pub at: u64,
}

impl fmt::Display for RespError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "{} at byte {} of the line", self.why, self.at)
    }
}

impl std::error::Error for RespError {}

/// Where the parser is in the command it is reading.
#[derive(Clone, Copy, Debug, PartialEq)]
enum State {
    /// Between commands.
    Start,
    /// `*N\r\n`: how many strings; `scanned` bytes looked at already.
    Count { scanned: usize },
    /// `$N\r\n`: the next string's length.
    Length { scanned: usize },
    /// `len` bytes of a string, then CRLF, still to come.
    Data { len: usize },
    /// An inline command: a line of words, up to a newline.
    Inline { scanned: usize },
}

/// Takes whole commands out of one line's input buffer, one at a time.
pub struct Parser {
    state: State,
    /// How many strings this command has, and the ones in so far.
    want: usize,
    args: Vec<Vec<u8>>,
    /// Bytes taken from the line so far, to say where an error was.
    at: u64,
}

impl Default for Parser {
    fn default() -> Parser {
        Parser {
            state: State::Start,
            want: 0,
            args: Vec::new(),
            at: 0,
        }
    }
}

/// Where the first CRLF in `have` ends, looking only from byte `from`.
fn crlf(have: &[u8], from: usize) -> Option<usize> {
    have[from..]
        .windows(2)
        .position(|w| w == b"\r\n")
        .map(|i| from + i + 2)
}

/// A length as RESP writes it: an optional minus and at most 18 digits.
fn number(text: &[u8]) -> Option<i64> {
    let (minus, digits) = match text.split_first() {
        Some((b'-', rest)) => (true, rest),
        _ => (false, text),
    };
    if digits.is_empty()
        || digits.len() > 18
        || !digits.iter().all(u8::is_ascii_digit)
    {
        return None;
    }
    let n = digits.iter().fold(0i64, |n, d| n * 10 + (d - b'0') as i64);
    Some(if minus { -n } else { n })
}

fn shown(b: &[u8]) -> String {
    String::from_utf8_lossy(&b[..b.len().min(20)])
        .escape_debug()
        .to_string()
}

impl Parser {
    fn bad(&self, at: u64, why: String) -> RespError {
        RespError { why, at }
    }

    /// The next whole command, if all of it is in `inb`; `Ok(None)`: not
    /// yet, read more. An error means: say so, and hang up on this line.
    pub fn next(
        &mut self,
        inb: &mut InBuf,
    ) -> Result<Option<Vec<Vec<u8>>>, RespError> {
        loop {
            match self.state {
                State::Start => {
                    let Some(&first) = inb.waiting().first() else {
                        return Ok(None);
                    };
                    self.state = if first == b'*' {
                        State::Count { scanned: 0 }
                    } else {
                        State::Inline { scanned: 0 }
                    };
                }
                State::Count { scanned } | State::Length { scanned } => {
                    let have = inb.waiting();
                    // Only the new bytes, and the one before them: the
                    // CRLF may have been split between two reads.
                    let Some(end) = crlf(have, scanned.saturating_sub(1))
                    else {
                        if have.len() > MAX_LENGTH_LINE {
                            let why = format!(
                                "no CRLF in the first {MAX_LENGTH_LINE} \
                                 bytes of a length line"
                            );
                            return Err(self.bad(self.at, why));
                        }
                        self.state = match self.state {
                            State::Count { .. } => State::Count {
                                scanned: have.len(),
                            },
                            _ => State::Length {
                                scanned: have.len(),
                            },
                        };
                        return Ok(None);
                    };
                    let text = inb.take(end);
                    let at = self.at;
                    self.at += end as u64;
                    if matches!(self.state, State::Count { .. }) {
                        self.count(&text, at)?;
                    } else {
                        self.length(&text, at)?;
                    }
                }
                State::Data { len } => {
                    if inb.len() < len + 2 {
                        return Ok(None); // the bytes are counted, not searched
                    }
                    let mut data = inb.take(len + 2);
                    let at = self.at;
                    self.at += (len + 2) as u64;
                    if !data.ends_with(b"\r\n") {
                        let why = format!(
                            "a bulk string of {len} bytes not followed by CRLF"
                        );
                        return Err(self.bad(at, why));
                    }
                    data.truncate(len);
                    self.args.push(data);
                    if self.args.len() == self.want {
                        self.state = State::Start;
                        return Ok(Some(std::mem::take(&mut self.args)));
                    }
                    self.state = State::Length { scanned: 0 };
                }
                State::Inline { scanned } => {
                    let have = inb.waiting();
                    let Some(i) =
                        have[scanned..].iter().position(|&b| b == b'\n')
                    else {
                        if have.len() > MAX_INLINE {
                            let why = format!(
                                "an inline command over {MAX_INLINE} bytes"
                            );
                            return Err(self.bad(self.at, why));
                        }
                        self.state = State::Inline {
                            scanned: have.len(),
                        };
                        return Ok(None);
                    };
                    let text = inb.take(scanned + i + 1);
                    self.at += text.len() as u64;
                    self.state = State::Start;
                    let words: Vec<Vec<u8>> = text
                        .split(|b| b" \t\r\n".contains(b))
                        .filter(|w| !w.is_empty())
                        .map(<[u8]>::to_vec)
                        .collect();
                    if !words.is_empty() {
                        return Ok(Some(words));
                    } // an empty line: nothing to do
                }
            }
        }
    }

    /// `*N`: how many strings the command has.
    fn count(&mut self, text: &[u8], at: u64) -> Result<(), RespError> {
        let body = &text[1..text.len() - 2];
        let Some(n) = number(body) else {
            let why = format!("not a count: \"{}\"", shown(text));
            return Err(self.bad(at, why));
        };
        if n > MAX_ARGS as i64 {
            let why = format!("a command of {n} strings; at most {MAX_ARGS}");
            return Err(self.bad(at, why));
        }
        if n <= 0 {
            self.state = State::Start; // *0 and *-1: nothing to do
        } else {
            self.want = n as usize;
            self.args = Vec::with_capacity(self.want);
            self.state = State::Length { scanned: 0 };
        }
        Ok(())
    }

    /// `$N`: the next string's length.
    fn length(&mut self, text: &[u8], at: u64) -> Result<(), RespError> {
        if text[0] != b'$' {
            let why = format!("expected '$', got \"{}\"", shown(text));
            return Err(self.bad(at, why));
        }
        let n = number(&text[1..text.len() - 2]);
        match n {
            Some(n) if n > MAX_BULK as i64 => {
                let why =
                    format!("a bulk string of {n} bytes; at most {MAX_BULK}");
                Err(self.bad(at, why))
            }
            Some(n) if n >= 0 => {
                self.state = State::Data { len: n as usize };
                Ok(())
            }
            _ => {
                let why = format!("not a length: \"{}\"", shown(text));
                Err(self.bad(at, why))
            }
        }
    }
}

/// Reads one whole value from the front of `have`: the value and how many
/// bytes it took, or `Ok(None)` if not all of it is here yet. For Chetan's
/// phones, which read what the server sends.
pub fn value(have: &[u8]) -> Result<Option<(Value, usize)>, RespError> {
    value_at(have, 0, 0)
}

fn value_at(
    have: &[u8],
    from: usize,
    depth: usize,
) -> Result<Option<(Value, usize)>, RespError> {
    let bad = |why: String| RespError {
        why,
        at: from as u64,
    };
    if depth > 8 {
        return Err(bad("arrays nested deeper than 8".into()));
    }
    let Some(end) = crlf(have, from) else {
        return Ok(None);
    };
    if end == from + 2 {
        return Err(bad("an empty line where a value should start".into()));
    }
    let (first, text) = (have[from], &have[from + 1..end - 2]);
    let words = || String::from_utf8_lossy(text).to_string();
    let n = || {
        number(text).ok_or_else(|| bad(format!("not a number: {}", words())))
    };
    Ok(Some(match first {
        b'+' => (Value::Simple(words()), end),
        b'-' => (Value::Error(words()), end),
        b':' => (Value::Integer(n()?), end),
        b'$' => match n()? {
            -1 => (Value::Bulk(None), end),
            len if (0..=MAX_BULK as i64).contains(&len) => {
                let stop = end + len as usize;
                if have.len() < stop + 2 {
                    return Ok(None);
                }
                if &have[stop..stop + 2] != b"\r\n" {
                    return Err(bad(
                        "a bulk string not followed by CRLF".into()
                    ));
                }
                (Value::Bulk(Some(have[end..stop].to_vec())), stop + 2)
            }
            len => return Err(bad(format!("a bulk string of {len} bytes"))),
        },
        b'*' => match n()? {
            -1 => (Value::Array(None), end),
            k if (0..=MAX_ARGS as i64).contains(&k) => {
                let mut items = Vec::with_capacity(k as usize);
                let mut at = end;
                for _ in 0..k {
                    match value_at(have, at, depth + 1)? {
                        Some((v, next)) => {
                            items.push(v);
                            at = next;
                        }
                        None => return Ok(None),
                    }
                }
                (Value::Array(Some(items)), at)
            }
            k => return Err(bad(format!("an array of {k} values"))),
        },
        b => return Err(bad(format!("a value that starts with byte {b}"))),
    }))
}

/// A value printed the way `redis-cli` prints it for a person (with
/// `--no-raw`): `1) "message"`, `(integer) 1`, `PONG`.
pub fn show(v: &Value) -> String {
    match v {
        Value::Simple(s) => s.clone(),
        Value::Error(s) => format!("(error) {s}"),
        Value::Integer(n) => format!("(integer) {n}"),
        Value::Bulk(None) | Value::Array(None) => "(nil)".into(),
        Value::Bulk(Some(b)) if b.len() > 60 => format!("({} bytes)", b.len()),
        Value::Bulk(Some(b)) => format!("{:?}", String::from_utf8_lossy(b)),
        Value::Array(Some(items)) => items
            .iter()
            .enumerate()
            .map(|(i, v)| format!("{}) {}", i + 1, show(v)))
            .collect::<Vec<_>>()
            .join("\n"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::echo::{GUDIYA, photo};

    fn feed(pieces: &[&[u8]]) -> Vec<Result<Option<Vec<Vec<u8>>>, RespError>> {
        let (mut inb, mut p) = (InBuf::default(), Parser::default());
        pieces
            .iter()
            .map(|piece| {
                inb.push(piece);
                p.next(&mut inb)
            })
            .collect()
    }

    fn strs(args: &[&str]) -> Vec<Vec<u8>> {
        args.iter().map(|a| a.as_bytes().to_vec()).collect()
    }

    #[test]
    fn the_sizes_on_the_wire() {
        let sub = command(&[b"SUBSCRIBE", b"khoya-paaya"]);
        assert_eq!(sub, b"*2\r\n$9\r\nSUBSCRIBE\r\n$11\r\nkhoya-paaya\r\n");
        assert_eq!(sub.len(), 4 + 15 + 18);
        let ok = subscribed("subscribe", Some(b"khoya-paaya"), 1);
        assert_eq!(
            ok,
            b"*3\r\n$9\r\nsubscribe\r\n$11\r\nkhoya-paaya\r\n:1\r\n"
        );
        assert_eq!(ok.len(), 41);
        let text = message(b"khoya-paaya", GUDIYA.as_bytes());
        assert_eq!(text.len(), 4 + 13 + 18 + 5 + 88 + 2);
        let push = message(b"khoya-paaya", &photo());
        assert_eq!(push.len(), 4 + 13 + 18 + 8 + 30_720 + 2);
        assert_eq!(push.len(), 30_765);
        let publish = command(&[b"PUBLISH", b"khoya-paaya", &photo()]);
        assert_eq!(publish.len(), 30_765); // "PUBLISH" and "message": 7 each
        let mut pong = Vec::new();
        encode(&Value::Simple("PONG".into()), &mut pong);
        assert_eq!(pong, b"+PONG\r\n");
    }

    #[test]
    fn a_command_split_across_three_reads() {
        let wire = command(&[b"PUBLISH", b"khoya-paaya", GUDIYA.as_bytes()]);
        assert_eq!(wire.len(), 4 + 13 + 18 + 5 + 88 + 2);
        // Cut in the middle of "$7\r\n" (between CR and LF), then in the
        // middle of Gudiya's text.
        let got = feed(&[&wire[..7], &wire[7..60], &wire[60..]]);
        assert_eq!(got[0], Ok(None));
        assert_eq!(got[1], Ok(None));
        assert_eq!(
            got[2],
            Ok(Some(vec![
                b"PUBLISH".to_vec(),
                b"khoya-paaya".to_vec(),
                GUDIYA.as_bytes().to_vec()
            ]))
        );
    }

    #[test]
    fn a_photo_cut_mid_payload_waits_without_searching() {
        let wire = command(&[b"PUBLISH", b"khoya-paaya", &photo()]);
        let (mut inb, mut p) = (InBuf::default(), Parser::default());
        let mut done = None;
        for piece in wire.chunks(8192) {
            inb.push(piece);
            assert!(done.is_none());
            done = p.next(&mut inb).unwrap();
            if done.is_none() {
                // The photo's length is known: the parser only counts.
                assert_eq!(p.state, State::Data { len: 30_720 });
            }
        }
        let args = done.unwrap();
        assert_eq!(args[2], photo());
        assert!(inb.is_empty());
    }

    #[test]
    fn two_commands_and_a_half_in_one_read() {
        let mut wire = command(&[b"PING"]);
        wire.extend(b"PING\r\n"); // inline, as from nc
        wire.extend(command(&[b"SUBSCRIBE", b"khoya-paaya"]));
        let (mut inb, mut p) = (InBuf::default(), Parser::default());
        inb.push(&wire[..wire.len() - 5]);
        assert_eq!(p.next(&mut inb), Ok(Some(strs(&["PING"]))));
        assert_eq!(p.next(&mut inb), Ok(Some(strs(&["PING"]))));
        assert_eq!(p.next(&mut inb), Ok(None));
        inb.push(&wire[wire.len() - 5..]);
        assert_eq!(
            p.next(&mut inb),
            Ok(Some(strs(&["SUBSCRIBE", "khoya-paaya"])))
        );
    }

    #[test]
    fn inline_commands_from_a_person() {
        let got =
            feed(&[b"PUBLISH khoya-paaya  hello\r\n", b"\r\n", b"PING\n"]);
        assert_eq!(
            got[0],
            Ok(Some(strs(&["PUBLISH", "khoya-paaya", "hello"])))
        );
        assert_eq!(got[1], Ok(None)); // an empty line is no command
        assert_eq!(got[2], Ok(Some(strs(&["PING"]))));
    }

    #[test]
    fn an_oversized_length_is_refused() {
        let got = feed(&[
            b"*3\r\n$7\r\nPUBLISH\r\n$11\r\nkhoya-paaya\r\n$2000000\r\n",
        ]);
        assert_eq!(
            got[0],
            Err(RespError {
                why: "a bulk string of 2000000 bytes; at most 1048576".into(),
                at: 35,
            })
        );
        let got = feed(&[b"*5000\r\n"]);
        assert_eq!(got[0].as_ref().unwrap_err().at, 0);
    }

    #[test]
    fn garbage_is_an_error_not_a_panic() {
        for wire in [
            &b"*2\r\n+PING\r\n"[..],
            b"*x\r\n",
            b"*1\r\n$-5\r\n",
            b"*1\r\n$4\r\nPINGxx",
            b"*99999999999999999999\r\n",
            b"*1\r\n$4\r\n\xff\xfe\xfd\xfc\r\n",
        ] {
            let got = feed(&[wire]);
            // The last one is a command (four bytes, named nothing known);
            // the server, not the parser, says it is unknown.
            if wire.starts_with(b"*1\r\n$4\r\n\xff") {
                assert!(got[0].as_ref().unwrap().is_some());
            } else {
                assert!(got[0].is_err(), "{:?}", String::from_utf8_lossy(wire));
            }
        }
        // A length line that never ends.
        let got = feed(&[&[b'*'; 40]]);
        assert!(got[0].is_err());
    }

    #[test]
    fn values_read_back() {
        let push = message(b"khoya-paaya", GUDIYA.as_bytes());
        let (v, used) = value(&push).unwrap().unwrap();
        assert_eq!(used, push.len());
        assert_eq!(
            v,
            Value::Array(Some(vec![
                Value::Bulk(Some(b"message".to_vec())),
                Value::Bulk(Some(b"khoya-paaya".to_vec())),
                Value::Bulk(Some(GUDIYA.as_bytes().to_vec())),
            ]))
        );
        assert_eq!(value(&push[..push.len() - 1]), Ok(None));
        assert_eq!(
            value(b":100000\r\n"),
            Ok(Some((Value::Integer(100_000), 9)))
        );
        assert_eq!(
            show(&value(b"*2\r\n$4\r\npong\r\n$0\r\n\r\n").unwrap().unwrap().0),
            "1) \"pong\"\n2) \"\""
        );
        assert!(value(b"?what\r\n").is_err());
    }
}
