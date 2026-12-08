//! The commands of dawOS (step P2.2d): what can be asked of a project,
//! how it is written down, and how it is undone.
//!
//! - [`spec`]: the list of the commands, each with its arguments: the
//!   one place they are described, for the checks, the two encodings
//!   and the documentation;
//! - [`args`]: the arguments of one command, checked against its
//!   description, as JSON (names) and as CBOR (numbers);
//! - [`envelope`]: a command with who asks, from where, and in which
//!   transaction; the answer;
//! - [`run`]: what each command does to a project;
//! - [`commit`]: the body of a record of the journal: the commands and
//!   the changes they made;
//! - [`book`]: the project at its last revision, the open transaction,
//!   and what can be undone and redone (ADR 0031).
//!
//! Nothing here opens a file or a socket: a [`book::Book`] is given
//! commands and gives back answers and the bytes to add to the journal.
//! Who writes them, and when they are made safe, is the session
//! (P2.2e).

#![forbid(unsafe_code)]

pub mod args;
pub mod book;
pub mod commit;
pub mod envelope;
pub mod run;
pub mod spec;

#[cfg(test)]
mod tests;
