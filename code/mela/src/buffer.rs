//! Chapter 5: the two buffers every connection needs once a read can return
//! part of a message and a write can send part of a reply.
//!
//! `InBuf` keeps the bytes that have come in and not yet made a whole
//! message, and finds where each message ends (framing): a length in front
//! of every message, or a newline at the end of a line. `WriteQueue` keeps
//! the bytes of the replies that the kernel has not taken yet. Chapter 10
//! lets a queue hold a reply it shares with other queues (`push_shared`):
//! one announcement, made once, in the queue of every phone that waits
//! for it.

use std::collections::VecDeque;
use std::fmt;
use std::io::{self, ErrorKind, Write};
use std::rc::Rc;

/// The length in front of every message: 4 bytes, the biggest byte first.
pub const PREFIX: usize = 4;

/// The biggest message mela takes: 1 MiB. A bigger length in front is a
/// mistake or a lie, and the phone is hung up on, not believed.
pub const MAX_MESSAGE: usize = 1 << 20;

/// A message as it goes on the wire: its length in 4 bytes, then itself.
pub fn frame(body: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(PREFIX + body.len());
    out.extend_from_slice(&(body.len() as u32).to_be_bytes());
    out.extend_from_slice(body);
    out
}

/// What can be wrong with the bytes a phone sent.
#[derive(Debug, PartialEq)]
pub enum FrameError {
    /// The length in front says more than `MAX_MESSAGE`.
    TooLong { said: usize, at: u64 },
}

impl fmt::Display for FrameError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            FrameError::TooLong { said, at } => write!(
                f,
                "a message of {said} bytes at byte {at} of the line; \
                 at most {MAX_MESSAGE}"
            ),
        }
    }
}

/// Chapter 8: so that a bad length can travel as an `io::Error`.
impl std::error::Error for FrameError {}

/// The input buffer: bytes that have come in, waiting to make a message.
#[derive(Default)]
pub struct InBuf {
    bytes: Vec<u8>,
    /// How many bytes at the front have already been taken as messages.
    start: usize,
    /// Bytes taken since the line opened (to say where an error was).
    taken: u64,
}

impl InBuf {
    /// Bytes waiting that are not yet a whole message.
    pub fn len(&self) -> usize {
        self.bytes.len() - self.start
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Keeps the bytes one read brought, behind the ones already here.
    pub fn push(&mut self, read: &[u8]) {
        if self.start > 0 && self.start == self.bytes.len() {
            self.bytes.clear(); // everything was taken: start again at 0
            self.start = 0;
        }
        self.bytes.extend_from_slice(read);
    }

    /// The next message, if all of it is here: the 4-byte length, then
    /// that many bytes. `Ok(None)`: not yet, keep reading.
    pub fn take_message(&mut self) -> Result<Option<Vec<u8>>, FrameError> {
        let have = &self.bytes[self.start..];
        if have.len() < PREFIX {
            return Ok(None); // not even the length yet
        }
        let said = u32::from_be_bytes([have[0], have[1], have[2], have[3]]);
        let said = said as usize;
        if said > MAX_MESSAGE {
            return Err(FrameError::TooLong {
                said,
                at: self.taken,
            });
        }
        if have.len() < PREFIX + said {
            return Ok(None); // the length is here, the message is not
        }
        let body = have[PREFIX..PREFIX + said].to_vec();
        self.start += PREFIX + said;
        self.taken += (PREFIX + said) as u64;
        self.compact();
        Ok(Some(body))
    }

    /// How long the next message is on the wire, length included, once
    /// its 4-byte length has come in.
    pub fn next_size(&self) -> Option<usize> {
        let have = &self.bytes[self.start..];
        let said = u32::from_be_bytes(have.get(..PREFIX)?.try_into().ok()?);
        Some(PREFIX + said as usize)
    }

    /// The other way to find an end: everything up to a newline, byte 10.
    /// Fine for a line of text; a photo has byte 10 in it too.
    pub fn take_line(&mut self) -> Option<Vec<u8>> {
        let have = &self.bytes[self.start..];
        let end = have.iter().position(|&b| b == b'\n')?;
        let line = have[..=end].to_vec();
        self.start += end + 1;
        self.taken += (end + 1) as u64;
        self.compact();
        Some(line)
    }

    /// The bytes still waiting at the front (the start of a message).
    pub fn waiting(&self) -> &[u8] {
        &self.bytes[self.start..]
    }

    /// Chapter 9: takes the first `n` waiting bytes (all of them, if fewer
    /// are waiting), for a reader that finds its own ends (HTTP).
    pub fn take(&mut self, n: usize) -> Vec<u8> {
        let n = n.min(self.len());
        let out = self.bytes[self.start..self.start + n].to_vec();
        self.start += n;
        self.taken += n as u64;
        self.compact();
        out
    }

    /// Moves the waiting bytes to the front once the taken ones are more
    /// than half, so the vector does not grow with every message.
    fn compact(&mut self) {
        if self.start > self.bytes.len() / 2 {
            self.bytes.drain(..self.start);
            self.start = 0;
        }
    }

    /// The memory this buffer holds, waiting bytes or not.
    pub fn capacity(&self) -> usize {
        self.bytes.capacity()
    }
}

/// One reply in a write queue: its own bytes, or (chapter 10) bytes it
/// shares with the queues of other lines.
enum Reply {
    Own(Vec<u8>),
    Shared(Rc<[u8]>),
}

impl Reply {
    fn bytes(&self) -> &[u8] {
        match self {
            Reply::Own(v) => v,
            Reply::Shared(r) => r,
        }
    }
}

/// The write queue: replies the kernel has not taken yet, oldest first.
#[derive(Default)]
pub struct WriteQueue {
    replies: VecDeque<Reply>,
    /// How much of the oldest reply the kernel has taken already.
    sent: usize,
    /// Bytes waiting, in all the replies together.
    len: usize,
}

/// What one `write_to` did.
#[derive(Debug, Default, PartialEq)]
pub struct Wrote {
    /// Each write the kernel took, in bytes, in order.
    pub writes: Vec<usize>,
    /// The kernel said "not now": its room for this line is full.
    pub not_now: bool,
}

impl WriteQueue {
    /// Bytes waiting to be sent.
    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Puts a reply at the back of the queue.
    pub fn push(&mut self, reply: Vec<u8>) {
        self.len += reply.len();
        self.replies.push_back(Reply::Own(reply));
    }

    /// Chapter 10: puts a reply that other queues hold too at the back.
    /// Only a pointer and a count are stored here; the bytes stay where
    /// they are, once, until the last queue has sent them.
    pub fn push_shared(&mut self, reply: Rc<[u8]>) {
        self.len += reply.len();
        self.replies.push_back(Reply::Shared(reply));
    }

    /// Writes from the front of the queue until it is empty or the kernel
    /// says "not now". A write may take only part of what it is given
    /// (write(2): "may write fewer bytes than requested"); the rest stays.
    pub fn write_to(&mut self, line: &mut impl Write) -> io::Result<Wrote> {
        let mut did = Wrote::default();
        while let Some(front) = self.replies.front().map(Reply::bytes) {
            match line.write(&front[self.sent..]) {
                Ok(0) => return Err(ErrorKind::WriteZero.into()),
                Ok(n) => {
                    did.writes.push(n);
                    self.sent += n;
                    self.len -= n;
                    if self.sent == front.len() {
                        self.replies.pop_front();
                        self.sent = 0;
                    }
                }
                Err(e) if e.kind() == ErrorKind::WouldBlock => {
                    did.not_now = true;
                    break;
                }
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) => return Err(e),
            }
        }
        Ok(did)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::echo::{GUDIYA, PHOTO, photo};

    #[test]
    fn a_message_split_across_three_reads() {
        // Gudiya's 88 bytes, framed: 4 + 88 = 92 bytes on the wire, which
        // arrive as 3, 40 and 49 bytes.
        let wire = frame(GUDIYA.as_bytes());
        assert_eq!(wire.len(), 92);
        assert_eq!(&wire[..4], &[0, 0, 0, 88]);
        let mut inb = InBuf::default();
        inb.push(&wire[..3]); // not even the whole length
        assert_eq!(inb.take_message(), Ok(None));
        inb.push(&wire[3..43]); // the length, and 39 of the 88
        assert_eq!(inb.take_message(), Ok(None));
        assert_eq!(inb.len(), 43);
        inb.push(&wire[43..]); // the last 49
        assert_eq!(inb.take_message(), Ok(Some(GUDIYA.as_bytes().to_vec())));
        assert!(inb.is_empty());
    }

    #[test]
    fn a_line_split_across_three_reads() {
        let mut inb = InBuf::default();
        inb.push(b"Gudiya, 5 ye");
        assert_eq!(inb.take_line(), None);
        inb.push(b"ars, red frock, lost near ghat 3. Her mother waits");
        assert_eq!(inb.take_line(), None);
        inb.push(b" at the khoya-paaya tent.\n");
        assert_eq!(inb.take_line(), Some(GUDIYA.as_bytes().to_vec()));
    }

    #[test]
    fn two_messages_and_a_half_in_one_read() {
        let mut wire = frame(b"one");
        wire.extend(frame(b"two"));
        wire.extend(frame(GUDIYA.as_bytes()));
        let mut inb = InBuf::default();
        inb.push(&wire[..20]); // 7 + 7 + 6 of the third
        assert_eq!(inb.take_message(), Ok(Some(b"one".to_vec())));
        assert_eq!(inb.take_message(), Ok(Some(b"two".to_vec())));
        assert_eq!(inb.take_message(), Ok(None));
        assert_eq!(inb.len(), 6);
    }

    #[test]
    fn the_photo_framed_is_30724_bytes() {
        let wire = frame(&photo());
        assert_eq!(wire.len(), PHOTO + PREFIX);
        assert_eq!(wire.len(), 30_724);
        assert_eq!(&wire[..4], &[0, 0, 0x78, 0]); // 0x7800 = 30,720
    }

    #[test]
    fn a_photo_is_not_a_line() {
        // Byte 10 appears 120 times in the stand-in photo: a reader that
        // looks for newlines cuts it into 120 "lines", and 245 bytes wait
        // for a newline that never comes.
        let mut inb = InBuf::default();
        inb.push(&photo());
        let mut lines = 0;
        while inb.take_line().is_some() {
            lines += 1;
        }
        assert_eq!((lines, inb.len()), (120, 245));
    }

    #[test]
    fn a_length_past_one_mib_is_refused() {
        let mut inb = InBuf::default();
        inb.push(b"Gudiya, 5 years");
        // "Gudi" read as a length: 0x47756469, about 1.2 billion bytes.
        assert_eq!(
            inb.take_message(),
            Err(FrameError::TooLong {
                said: 0x4775_6469,
                at: 0
            })
        );
    }

    /// A line that takes at most `room` bytes a write, then says "not now".
    struct Narrow {
        got: Vec<u8>,
        room: usize,
    }

    impl Write for Narrow {
        fn write(&mut self, b: &[u8]) -> io::Result<usize> {
            if self.room == 0 {
                return Err(ErrorKind::WouldBlock.into());
            }
            let n = b.len().min(self.room);
            self.got.extend_from_slice(&b[..n]);
            self.room -= n;
            Ok(n)
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[test]
    fn a_reply_that_does_not_fit_stays_queued() {
        let mut q = WriteQueue::default();
        q.push(frame(&photo())); // 30,724 bytes
        let mut line = Narrow {
            got: Vec::new(),
            room: 8192,
        };
        let did = q.write_to(&mut line).unwrap();
        assert_eq!(did.writes, vec![8192]);
        assert!(did.not_now);
        assert_eq!(q.len(), 30_724 - 8192);
        line.room = 100_000; // the phone read; the kernel has room again
        let did = q.write_to(&mut line).unwrap();
        assert_eq!(did.writes, vec![22_532]);
        assert!(!did.not_now && q.is_empty());
        assert_eq!(line.got, frame(&photo()));
    }

    #[test]
    fn a_shared_reply_is_sent_by_every_queue_and_kept_once() {
        let photo: Rc<[u8]> = photo().into();
        let mut queues: Vec<WriteQueue> =
            (0..3).map(|_| WriteQueue::default()).collect();
        for q in &mut queues {
            q.push_shared(Rc::clone(&photo));
        }
        // One copy of the bytes, held by four owners: us and three queues.
        assert_eq!(Rc::strong_count(&photo), 4);
        for (k, q) in queues.iter_mut().enumerate() {
            let mut line = Narrow {
                got: Vec::new(),
                room: 10_000 * (k + 1),
            };
            q.write_to(&mut line).unwrap();
            line.room = PHOTO;
            q.write_to(&mut line).unwrap();
            assert_eq!(line.got, &photo[..]);
            assert!(q.is_empty());
        }
        // Each queue let go of its share once the kernel had all of it.
        assert_eq!(Rc::strong_count(&photo), 1);
    }

    #[test]
    fn replies_go_out_in_order() {
        let mut q = WriteQueue::default();
        q.push(b"first ".to_vec());
        q.push(b"second".to_vec());
        let mut line = Narrow {
            got: Vec::new(),
            room: 4,
        };
        q.write_to(&mut line).unwrap();
        line.room = 3;
        q.write_to(&mut line).unwrap();
        line.room = 100;
        q.write_to(&mut line).unwrap();
        assert_eq!(line.got, b"first second");
        assert!(q.is_empty());
    }
}
