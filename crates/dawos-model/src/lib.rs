//! The project of dawOS in memory (step P2.2b): what it is made of,
//! its time, and its bytes.
//!
//! - [`time`]: samples, ticks, the tempo map and the one function that
//!   converts between them (ADR 0030); the metre;
//! - [`project`]: tracks, buses, nodes, clips, resources, curves; a
//!   project is a value, and a change makes a new one that shares with
//!   the old what did not change;
//! - [`codec`]: a project as bytes, for the restore points of the
//!   journal;
//! - [`delta`]: what changed between two projects, found by comparing
//!   them; applied, inverted, written as bytes (P2.2d);
//! - [`sample`]: projects made by rule, for the tests and the measures.
//!
//! Nothing here opens a file, knows a command or talks to the engine:
//! the journal (P2.2c) and the commands (P2.2d) are built on this.

#![forbid(unsafe_code)]

pub mod codec;
pub mod delta;
pub mod project;
pub mod sample;
pub mod time;

#[cfg(test)]
mod tests;
