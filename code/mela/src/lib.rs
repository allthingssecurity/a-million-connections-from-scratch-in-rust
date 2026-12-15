//! mela: a fair, a crowd of a million in one place.
//!
//! The library the book "A Million Connections: Scalable Servers from
//! Scratch in Rust" builds, one chapter at a time. Chapter 1 adds `echo`:
//! an echo server that takes one phone at a time, then a thread per phone,
//! and the small client that calls it. Chapter 2 adds `nonblocking`: one
//! thread that asks every phone in turn. It is learning code: not audited,
//! and not meant to carry real traffic.
#![deny(unsafe_code)]

pub mod echo;
pub mod nonblocking;
