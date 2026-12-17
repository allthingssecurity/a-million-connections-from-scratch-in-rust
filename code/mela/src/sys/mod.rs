//! The calls mela makes to the kernel itself, through `libc`, where Rust's
//! standard library has no method for them. These files are the only ones
//! in mela allowed `unsafe` code, and every `unsafe` block says why it is
//! sound in a `// SAFETY:` comment.

pub mod connect;
pub mod cpu;
pub mod disk;
#[cfg(target_os = "linux")]
pub mod epoll;
#[cfg(target_os = "macos")]
pub mod kqueue;
pub mod limits;
pub mod memory;
pub mod poll;
pub mod select;
pub mod sockopt;
pub mod wake;
