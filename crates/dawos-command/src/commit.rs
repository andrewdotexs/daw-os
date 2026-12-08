//! The body of a record of the journal that changes the project
//! (`COMMIT`), and of one that leaves a mark (`MARK`).
//!
//! A `COMMIT` holds the commands that were asked and the changes they
//! made. To open a project the changes are applied; the commands are
//! not done again (ADR 0029, point 2): a program of tomorrow, whose
//! commands do something else, still reads the project of today.

use dawos_codec::cbor::{self, Decoder, Error, Map};
use dawos_model::delta::{read_changes, write_changes, Change};

use crate::envelope::Envelope;

/// What a `COMMIT` record holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Commit {
    /// The commands: one, or those of a transaction with the one that
    /// closed it last.
    pub envelopes: Vec<Envelope>,
    /// What they changed.
    pub changes: Vec<Change>,
    /// The revision this record undoes, when it is an undo.
    pub undoes: Option<u64>,
    /// The revision this record does again, when it is a redo.
    pub redoes: Option<u64>,
}

impl Commit {
    /// The body of the record.
    ///
    /// Commit: 1 the commands, 2 the changes, 3 the revision undone,
    /// 4 the revision done again.
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        let envelopes: Vec<Vec<u8>> = self.envelopes.iter().map(Envelope::write).collect();
        let mut map = Map::new();
        map.item(1, &cbor::array(&envelopes))
            .item(2, &write_changes(&self.changes));
        if let Some(revision) = self.undoes {
            map.u64(3, revision);
        }
        if let Some(revision) = self.redoes {
            map.u64(4, revision);
        }
        map.finish()
    }

    /// The record from its body.
    ///
    /// # Errors
    ///
    /// Bytes that are not the body of a `COMMIT` this program can read.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, Error> {
        cbor::read_whole(bytes, |decoder| {
            let mut commit = Self {
                envelopes: Vec::new(),
                changes: Vec::new(),
                undoes: None,
                redoes: None,
            };
            cbor::read_map(decoder, |key, decoder| {
                match key {
                    1 => commit.envelopes = read_envelopes(decoder)?,
                    2 => commit.changes = read_changes(decoder)?,
                    3 => commit.undoes = Some(decoder.u64()?),
                    4 => commit.redoes = Some(decoder.u64()?),
                    _ => return Ok(false),
                }
                Ok(true)
            })?;
            Ok(commit)
        })
    }
}

fn read_envelopes(decoder: &mut Decoder<'_>) -> Result<Vec<Envelope>, Error> {
    let mut envelopes = Vec::new();
    for _ in 0..cbor::read_array(decoder)? {
        envelopes.push(Envelope::read(decoder)?);
    }
    Ok(envelopes)
}

/// The body of a `MARK` record: the command that left the mark, whose
/// argument is its name.
///
/// Mark: 1 the command.
#[must_use]
pub fn mark_to_bytes(envelope: &Envelope) -> Vec<u8> {
    let mut map = Map::new();
    map.item(1, &envelope.write());
    map.finish()
}

/// The command that left a mark, from the body of its record.
///
/// # Errors
///
/// Bytes that are not the body of a `MARK`.
pub fn mark_from_bytes(bytes: &[u8]) -> Result<Envelope, Error> {
    cbor::read_whole(bytes, |decoder| {
        let mut envelope = None;
        cbor::read_map(decoder, |key, decoder| {
            if key != 1 {
                return Ok(false);
            }
            envelope = Some(Envelope::read(decoder)?);
            Ok(true)
        })?;
        envelope.ok_or_else(|| Error::message("a mark without its command"))
    })
}
