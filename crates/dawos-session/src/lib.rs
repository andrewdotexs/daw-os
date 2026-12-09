//! The session of dawOS (step P2.2e): the one process that holds the
//! open project, and what is needed to talk to it.
//!
//! - [`wire`]: what goes in the frames of the socket of the session
//!   (channel C1): who one is, the requests, the answers, the events;
//! - [`desk`]: the open project, its journal and its history together:
//!   a command comes in, the project changes, the record is written,
//!   and a little later it is safe on the disk;
//! - [`serve`]: the socket, and the one thread that serves every
//!   client in the order their packets arrive;
//! - [`client`]: the other end, as `dawos-ctl` and the tests use it.
//!
//! The session never trusts what a client says of itself: the author
//! of a command is the user the kernel names at the other end of the
//! socket (ADR 0031).

#![forbid(unsafe_code)]

pub mod client;
pub mod desk;
pub mod serve;
pub mod wire;

#[cfg(test)]
mod tests;
