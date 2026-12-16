//! The referee for chapter 13: the shortest Tokio echo server we could
//! write, one task per phone, on Tokio's default runtime (a worker thread
//! per core). Each phone's whole life is one `async fn`, as in chapter
//! 8's desk; Tokio's I/O driver waits for every phone in one kqueue or
//! epoll.
//!
//!   tokio-echo [PORT [PORTS]]   (127.0.0.1, port 2390, 1 port)
//!
//! Once a second it prints how many phones it holds; at the first phone,
//! how big that phone's future is.

use std::future::Future;
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};

static PHONES: AtomicUsize = AtomicUsize::new(0);

fn main() -> std::io::Result<()> {
    let arg = |k: usize, or: u16| -> u16 {
        std::env::args().nth(k).map_or(or, |a| a.parse().expect("a number"))
    };
    let (port, ports) = (arg(1, 2390), arg(2, 1));
    let rt = tokio::runtime::Runtime::new()?;
    rt.block_on(async move {
        for k in 0..ports {
            let listener = TcpListener::bind(("127.0.0.1", port + k)).await?;
            tokio::spawn(answer(listener));
        }
        println!(
            "tokio echo: listening on 127.0.0.1:{port}, {ports} port(s), \
             tokio 1.54.2"
        );
        loop {
            tokio::time::sleep(Duration::from_secs(1)).await;
            println!("tokio echo: phones {}", PHONES.load(Relaxed));
        }
    })
}

/// Takes every phone that calls one port and gives it a task.
async fn answer(listener: TcpListener) {
    let mut first = true;
    loop {
        match listener.accept().await {
            Ok((phone, _)) => {
                let task = echo(phone);
                if first {
                    first = false;
                    println!("tokio echo: a phone's future: {} bytes", size(&task));
                }
                tokio::spawn(task);
            }
            Err(e) => eprintln!("tokio echo: {e}"),
        }
    }
}

/// One phone's whole life: read, write back, until it hangs up.
async fn echo(mut phone: TcpStream) {
    PHONES.fetch_add(1, Relaxed);
    let mut buf = [0u8; 128];
    loop {
        match phone.read(&mut buf).await {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                if phone.write_all(&buf[..n]).await.is_err() {
                    break;
                }
            }
        }
    }
    PHONES.fetch_sub(1, Relaxed);
}

fn size<F: Future>(f: &F) -> usize {
    std::mem::size_of_val(f)
}
