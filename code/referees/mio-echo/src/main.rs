//! The referee for chapter 8: an echo server on mio 1.2.6, the library
//! under Tokio. Each line is registered once, for reading and writing;
//! mio puts it on kqueue's or epoll's list edge-triggered, as mela's loop
//! does. Every byte read is sent back, so a framed message comes back
//! whole: the desk without the register.
//!
//!   mio-echo [PORT]     (127.0.0.1, 2300 if no port is given)

use mio::net::{TcpListener, TcpStream};
use mio::{Events, Interest, Poll, Token};
use std::collections::HashMap;
use std::io::{self, ErrorKind, Read, Write};

const LISTENER: Token = Token(0);

/// One phone: its socket, and the bytes not yet sent back.
struct Phone {
    line: TcpStream,
    out: Vec<u8>,
}

fn main() -> io::Result<()> {
    let port: u16 = std::env::args()
        .nth(1)
        .map(|p| p.parse().expect("a port number"))
        .unwrap_or(2300);
    let mut poll = Poll::new()?;
    let mut events = Events::with_capacity(1024);
    let mut listener = TcpListener::bind(([127, 0, 0, 1], port).into())?;
    poll.registry()
        .register(&mut listener, LISTENER, Interest::READABLE)?;
    println!("mio echo: listening on 127.0.0.1:{port}, mio 1.2.6");
    let mut phones: HashMap<Token, Phone> = HashMap::new();
    let mut next = 1;
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        poll.poll(&mut events, None)?;
        for ev in events.iter() {
            if ev.token() == LISTENER {
                loop {
                    match listener.accept() {
                        Ok((mut line, _)) => {
                            let t = Token(next);
                            next += 1;
                            let both = Interest::READABLE | Interest::WRITABLE;
                            poll.registry().register(&mut line, t, both)?;
                            phones.insert(t, Phone { line, out: Vec::new() });
                        }
                        Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                        Err(e) => return Err(e),
                    }
                }
                continue;
            }
            let t = ev.token();
            let Some(p) = phones.get_mut(&t) else { continue };
            if serve(p, &mut buf).is_err() {
                phones.remove(&t); // the socket closes; mio forgets it
            }
        }
    }
}

/// Reads until "not now", sending back what it can as it goes. An error,
/// or a hang-up, ends the phone.
fn serve(p: &mut Phone, buf: &mut [u8]) -> io::Result<()> {
    loop {
        flush(p)?;
        match p.line.read(buf) {
            Ok(0) => return Err(ErrorKind::UnexpectedEof.into()),
            Ok(n) => p.out.extend_from_slice(&buf[..n]),
            Err(e) if e.kind() == ErrorKind::WouldBlock => return flush(p),
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
}

/// Writes what is waiting until it is all gone or the kernel says "not
/// now"; the rest waits for the next event.
fn flush(p: &mut Phone) -> io::Result<()> {
    while !p.out.is_empty() {
        match p.line.write(&p.out) {
            Ok(n) => {
                p.out.drain(..n);
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock => return Ok(()),
            Err(e) if e.kind() == ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}
