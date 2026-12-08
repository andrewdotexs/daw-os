//! The folder of a project of dawOS on disk (step P2.2c): its
//! journal, its restore points, its manifest.
//!
//! - [`record`], the bytes of a segment and of its records, and the
//!   reading that stops at the first record that does not fit;
//! - [`manifest`], the file `manifest.json`;
//! - [`journal`], the folder: to make it, to open it after whatever
//!   happened, to write records and make them safe, to make restore
//!   points.
//!
//! Nothing here knows what a project is made of: a restore point and
//! the body of a record are bytes. The model gives the first
//! (`dawos-model`), the commands will give the second (step P2.2d).

#![forbid(unsafe_code)]

pub mod journal;
pub mod manifest;
pub mod record;

#[cfg(test)]
mod tests;
