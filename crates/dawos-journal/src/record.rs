//! The bytes of a segment of the journal: its header and its records
//! (specification 2.6, ADR 0029). Nothing here touches a file.
//!
//! ```text
//! Header of a segment, 64 bytes
//!  0   4  "DWJ1"
//!  4   2  major version of the form
//!  6   2  minor version
//!  8  16  identifier of the project
//! 24   8  number of the segment, from 1
//! 32   8  revision of its first record
//! 40  16  fingerprint of the last record of the segment before
//! 56   4  zero
//! 60   4  CRC32C of bytes 0..60
//!
//! Record, 40 bytes and its body
//!  0   4  length of the body
//!  4   4  CRC32C of bytes 8..end, the filling included
//!  8   1  kind: 1 COMMIT, 2 CHECKPOINT, 3 SESSION, 4 MARK, 5 TAKE
//!  9   1  flags, zero
//! 10   6  zero
//! 16   8  revision of the project after the record
//! 24  16  fingerprint: BLAKE3, cut to 16 bytes, of the fingerprint of
//!         the record before, bytes 8..24 of this one, and its body
//! 40   .  the body, filled with zeros to a multiple of 8 bytes
//! ```
//!
//! Numbers are written with the least significant byte first.
//!
//! The CRC says a record was written whole. The fingerprint says it is
//! the one that comes after the one before: in a file that is written
//! over what an earlier use left, a record of that earlier use is a
//! perfect record, with a good CRC, and only its fingerprint tells that
//! it does not belong here.
//!
//! [`scan`] reads records until one does not fit, and says why it
//! stopped. Whatever the bytes are, it reads what is good at the start
//! and never does worse than stop.

use std::fmt;

use dawos_codec::chain::{link_of_parts, Link, LINK_BYTES};
use dawos_codec::crc::crc32c;
use dawos_codec::id::Id;

/// The first four bytes of a segment.
pub const MAGIC: [u8; 4] = *b"DWJ1";

/// The form of the segment this program writes: major and minor.
pub const VERSION: (u16, u16) = (1, 0);

/// Bytes of the header of a segment.
pub const SEGMENT_HEADER_BYTES: usize = 64;

/// Bytes of a record before its body.
pub const RECORD_HEADER_BYTES: usize = 40;

/// The longest body, in bytes: 16 MiB.
pub const BODY_BYTES_MAX: usize = 16 << 20;

/// What a record is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// A command or a transaction, with the changes it made.
    Commit = 1,
    /// A restore point: the whole project was written to a file.
    Checkpoint = 2,
    /// The project was opened or closed.
    Session = 3,
    /// A mark set by the user.
    Mark = 4,
    /// A take began, grew to a length, or ended.
    Take = 5,
}

impl Kind {
    const fn of(byte: u8) -> Option<Self> {
        Some(match byte {
            1 => Self::Commit,
            2 => Self::Checkpoint,
            3 => Self::Session,
            4 => Self::Mark,
            5 => Self::Take,
            _ => return None,
        })
    }
}

/// The header of a segment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SegmentHeader {
    /// The project the segment belongs to.
    pub project: Id,
    /// Its number, from 1.
    pub sequence: u64,
    /// The revision of its first record.
    pub first_revision: u64,
    /// The fingerprint of the last record of the segment before.
    pub previous: Link,
}

/// Why 64 bytes are not the header of a segment.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HeaderError {
    /// Not a segment of a journal, or one spoiled.
    NotASegment,
    /// A segment of a form this program does not know.
    Version(u16),
}

impl fmt::Display for HeaderError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotASegment => write!(f, "not a segment of a journal"),
            Self::Version(major) => write!(
                f,
                "a segment of form {major}: this program knows form {}",
                VERSION.0
            ),
        }
    }
}

impl std::error::Error for HeaderError {}

fn u64_at(bytes: &[u8], at: usize) -> u64 {
    let mut eight = [0; 8];
    eight.copy_from_slice(&bytes[at..at + 8]);
    u64::from_le_bytes(eight)
}

fn u32_at(bytes: &[u8], at: usize) -> u32 {
    let mut four = [0; 4];
    four.copy_from_slice(&bytes[at..at + 4]);
    u32::from_le_bytes(four)
}

fn link_at(bytes: &[u8], at: usize) -> Link {
    let mut link = [0; LINK_BYTES];
    link.copy_from_slice(&bytes[at..at + LINK_BYTES]);
    link
}

impl SegmentHeader {
    /// Its 64 bytes.
    #[must_use]
    pub fn to_bytes(&self) -> [u8; SEGMENT_HEADER_BYTES] {
        let mut bytes = [0; SEGMENT_HEADER_BYTES];
        bytes[0..4].copy_from_slice(&MAGIC);
        bytes[4..6].copy_from_slice(&VERSION.0.to_le_bytes());
        bytes[6..8].copy_from_slice(&VERSION.1.to_le_bytes());
        bytes[8..24].copy_from_slice(&self.project.to_bytes());
        bytes[24..32].copy_from_slice(&self.sequence.to_le_bytes());
        bytes[32..40].copy_from_slice(&self.first_revision.to_le_bytes());
        bytes[40..56].copy_from_slice(&self.previous);
        let crc = crc32c(&bytes[..60]);
        bytes[60..64].copy_from_slice(&crc.to_le_bytes());
        bytes
    }

    /// The header at the start of `bytes`.
    ///
    /// # Errors
    ///
    /// A [`HeaderError`].
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, HeaderError> {
        if bytes.len() < SEGMENT_HEADER_BYTES
            || bytes[0..4] != MAGIC
            || u32_at(bytes, 60) != crc32c(&bytes[..60])
        {
            return Err(HeaderError::NotASegment);
        }
        let major = u16::from_le_bytes([bytes[4], bytes[5]]);
        if major != VERSION.0 {
            return Err(HeaderError::Version(major));
        }
        let mut id = [0; 16];
        id.copy_from_slice(&bytes[8..24]);
        Ok(Self {
            project: Id::from_bytes(id).map_err(|_| HeaderError::NotASegment)?,
            sequence: u64_at(bytes, 24),
            first_revision: u64_at(bytes, 32),
            previous: link_at(bytes, 40),
        })
    }
}

/// How many bytes a record with a body of `body` bytes takes.
#[must_use]
pub const fn record_bytes(body: usize) -> usize {
    RECORD_HEADER_BYTES + body.next_multiple_of(8)
}

/// Add to `out` the bytes of a record that comes after the one whose
/// fingerprint is `previous`, and give its own fingerprint.
///
/// # Panics
///
/// When the body is longer than [`BODY_BYTES_MAX`]: the caller checks.
pub fn encode(kind: Kind, revision: u64, previous: &Link, body: &[u8], out: &mut Vec<u8>) -> Link {
    let length = u32::try_from(body.len())
        .ok()
        .filter(|_| body.len() <= BODY_BYTES_MAX)
        .expect("a body within its limit");
    let start = out.len();
    out.extend_from_slice(&length.to_le_bytes());
    out.extend_from_slice(&[0; 4]);
    out.push(kind as u8);
    out.extend_from_slice(&[0; 7]);
    out.extend_from_slice(&revision.to_le_bytes());
    let link = link_of_parts(previous, &[&out[start + 8..start + 24], body]);
    out.extend_from_slice(&link);
    out.extend_from_slice(body);
    out.resize(start + record_bytes(body.len()), 0);
    let crc = crc32c(&out[start + 8..]);
    out[start + 4..start + 8].copy_from_slice(&crc.to_le_bytes());
    link
}

/// A record read from a segment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Record {
    /// What it is.
    pub kind: Kind,
    /// The revision of the project after it.
    pub revision: u64,
    /// Its fingerprint.
    pub link: Link,
    /// Its body.
    pub body: Vec<u8>,
}

/// Why the reading of a segment stopped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum End {
    /// Nothing more was ever written: zeros, or the end of the bytes.
    Clean,
    /// A length no record has, or one that goes beyond the bytes.
    Length,
    /// A record not written whole: its CRC does not agree.
    Crc,
    /// A whole record that does not come after the one before: what an
    /// earlier use of the file left.
    Chain,
    /// A whole record of this chain that is not one this program can
    /// have written: a kind it does not know, or a revision that goes
    /// back.
    Strange,
}

/// The records at the start of `bytes` (what follows the header of a
/// segment), the first of which comes after the record with the
/// fingerprint `previous` and a revision not before `revision`.
///
/// Gives the records, how many bytes they take, and why it stopped.
#[must_use]
pub fn scan(bytes: &[u8], previous: &Link, revision: u64) -> (Vec<Record>, usize, End) {
    let mut records = Vec::new();
    let mut at = 0;
    let mut previous = *previous;
    let mut revision = revision;
    let end = loop {
        let Some(header) = bytes.get(at..at + RECORD_HEADER_BYTES) else {
            break End::Clean;
        };
        if header.iter().all(|byte| *byte == 0) {
            break End::Clean;
        }
        let length = u32_at(header, 0) as usize;
        let Some(record) = (length <= BODY_BYTES_MAX)
            .then(|| bytes.get(at..at + record_bytes(length)))
            .flatten()
        else {
            break End::Length;
        };
        if u32_at(record, 4) != crc32c(&record[8..]) {
            break End::Crc;
        }
        let body = &record[RECORD_HEADER_BYTES..RECORD_HEADER_BYTES + length];
        let link = link_at(record, 24);
        if link != link_of_parts(&previous, &[&record[8..24], body]) {
            break End::Chain;
        }
        let after = u64_at(record, 16);
        let Some(kind) = Kind::of(record[8]).filter(|_| after >= revision) else {
            break End::Strange;
        };
        records.push(Record {
            kind,
            revision: after,
            link,
            body: body.to_vec(),
        });
        previous = link;
        revision = after;
        at += record.len();
    };
    (records, at, end)
}

#[cfg(test)]
mod tests {
    use super::*;
    use dawos_codec::chain::FIRST;

    fn id() -> Id {
        Id::from_parts(1_796_000_000_000, 1, 42)
    }

    /// Records with bodies of many lengths, one after the other.
    fn some(count: u64, previous: &Link, revision: u64) -> (Vec<u8>, Vec<Record>) {
        let mut bytes = Vec::new();
        let mut records = Vec::new();
        let mut previous = *previous;
        for index in 0..count {
            let body: Vec<u8> = (0..index * 5 % 23)
                .map(|byte| (byte + index) as u8)
                .collect();
            let kind = [Kind::Commit, Kind::Take, Kind::Mark, Kind::Session][(index % 4) as usize];
            let link = encode(kind, revision + index, &previous, &body, &mut bytes);
            records.push(Record {
                kind,
                revision: revision + index,
                link,
                body,
            });
            previous = link;
        }
        (bytes, records)
    }

    #[test]
    fn the_bytes_are_those_of_the_specification() {
        let header = SegmentHeader {
            project: id(),
            sequence: 3,
            first_revision: 2000,
            previous: [7; 16],
        };
        let bytes = header.to_bytes();
        assert_eq!(&bytes[0..8], b"DWJ1\x01\x00\x00\x00");
        assert_eq!(bytes[8..24], id().to_bytes());
        assert_eq!(bytes[24..32], [3, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(bytes[32..40], 2000_u64.to_le_bytes());
        assert_eq!(bytes[40..56], [7; 16]);
        assert_eq!(bytes[56..60], [0; 4]);
        assert_eq!(SegmentHeader::from_bytes(&bytes), Ok(header));

        let mut record = Vec::new();
        let link = encode(Kind::Commit, 0x0102, &FIRST, b"abc", &mut record);
        assert_eq!(record.len(), 48);
        assert_eq!(record[0..4], [3, 0, 0, 0]);
        assert_eq!(record[8..16], [1, 0, 0, 0, 0, 0, 0, 0]);
        assert_eq!(record[16..24], [2, 1, 0, 0, 0, 0, 0, 0]);
        assert_eq!(record[24..40], link);
        assert_eq!(&record[40..48], b"abc\0\0\0\0\0");
        assert_eq!(record[4..8], crc32c(&record[8..]).to_le_bytes());
        assert_eq!(link, link_of_parts(&FIRST, &[&record[8..24], b"abc"]));
        assert_eq!(record_bytes(0), 40);
        assert_eq!(record_bytes(8), 48);
        assert_eq!(record_bytes(9), 56);
    }

    #[test]
    fn a_header_that_is_not_one_is_refused() {
        let header = SegmentHeader {
            project: id(),
            sequence: 1,
            first_revision: 0,
            previous: FIRST,
        };
        let bytes = header.to_bytes();
        assert_eq!(
            SegmentHeader::from_bytes(&bytes[..63]),
            Err(HeaderError::NotASegment)
        );
        assert_eq!(
            SegmentHeader::from_bytes(&[0; 64]),
            Err(HeaderError::NotASegment)
        );
        for index in 0..64 {
            let mut spoiled = bytes;
            spoiled[index] ^= 0x10;
            assert_eq!(
                SegmentHeader::from_bytes(&spoiled),
                Err(HeaderError::NotASegment),
                "{index}"
            );
        }
        // A later form, written whole: said for what it is.
        let mut later = bytes;
        later[4] = 2;
        let crc = crc32c(&later[..60]);
        later[60..64].copy_from_slice(&crc.to_le_bytes());
        assert_eq!(
            SegmentHeader::from_bytes(&later),
            Err(HeaderError::Version(2))
        );
    }

    #[test]
    fn what_was_written_is_read_and_the_end_is_clean() {
        let (mut bytes, records) = some(50, &[9; 16], 100);
        let used = bytes.len();
        assert_eq!(
            scan(&bytes, &[9; 16], 100),
            (records.clone(), used, End::Clean)
        );
        // With the zeros of a file made ahead after them, the same.
        bytes.resize(used + 4096, 0);
        assert_eq!(
            scan(&bytes, &[9; 16], 100),
            (records.clone(), used, End::Clean)
        );
        assert_eq!(scan(&[], &FIRST, 0), (Vec::new(), 0, End::Clean));
        // Read as coming after another record, the first does not fit.
        assert_eq!(scan(&bytes, &[8; 16], 100), (Vec::new(), 0, End::Chain));
        // Read with a revision already beyond its own, neither.
        assert_eq!(scan(&bytes, &[9; 16], 101), (Vec::new(), 0, End::Strange));
    }

    #[test]
    fn cut_anywhere_the_records_before_the_cut_are_read() {
        let (bytes, records) = some(12, &FIRST, 0);
        let mut ends = Vec::new();
        let mut whole = 0;
        let mut at = 0;
        for length in 0..=bytes.len() {
            if whole < records.len() && length == at + record_bytes(records[whole].body.len()) {
                at = length;
                whole += 1;
            }
            let (read, used, end) = scan(&bytes[..length], &FIRST, 0);
            assert_eq!(read, records[..whole], "cut at {length}");
            assert_eq!(used, at);
            ends.push(end);
            // The same cut with what a crash may leave after it: bytes
            // of anything.
            let mut torn = bytes[..length].to_vec();
            torn.extend_from_slice(&[0xA5; 64]);
            let (read, used, end) = scan(&torn, &FIRST, 0);
            assert_eq!((read.as_slice(), used), (&records[..whole], at));
            assert_ne!(end, End::Chain);
        }
        assert!(ends.contains(&End::Clean) && ends.contains(&End::Length));
    }

    #[test]
    fn a_byte_changed_anywhere_stops_the_reading_there() {
        let (bytes, records) = some(8, &FIRST, 0);
        let mut starts = vec![0];
        for record in &records {
            starts.push(starts[starts.len() - 1] + record_bytes(record.body.len()));
        }
        for index in 0..bytes.len() {
            let whole = starts.iter().filter(|start| **start <= index).count() - 1;
            for bit in 0..8 {
                let mut spoiled = bytes.clone();
                spoiled[index] ^= 1 << bit;
                let (read, used, end) = scan(&spoiled, &FIRST, 0);
                // Every record before the one that was touched, and not
                // one more: nothing spoiled is ever taken for good.
                assert_eq!(read, records[..whole], "byte {index} bit {bit}");
                assert_eq!(used, starts[whole]);
                assert_ne!(end, End::Clean);
            }
        }
    }

    #[test]
    fn what_an_earlier_use_left_is_known_by_its_fingerprint() {
        // A first use writes ten records. The machine stops; the
        // journal is read up to the third, and from there a second use
        // writes records of its own, which end exactly where an old
        // record began.
        let (old, old_records) = some(10, &FIRST, 0);
        let keep: usize = old_records[..3]
            .iter()
            .map(|record| record_bytes(record.body.len()))
            .sum();
        let mut bytes = old.clone();
        let mut new = Vec::new();
        let link = encode(Kind::Mark, 3, &old_records[2].link, &[1; 15], &mut new);
        bytes[keep..keep + new.len()].copy_from_slice(&new);
        let follows = keep + new.len();
        // What follows is a whole old record: its CRC is good.
        let (stray, _, _) = scan(&old[follows..], &old_records[3].link, 0);
        assert!(
            !stray.is_empty(),
            "the new record must end where an old one begins"
        );

        let (read, used, end) = scan(&bytes, &FIRST, 0);
        assert_eq!(read.len(), 4);
        assert_eq!(read[3].link, link);
        assert_eq!(used, follows);
        assert_eq!(end, End::Chain);
    }

    #[test]
    fn a_record_this_program_cannot_have_written_stops_the_reading() {
        // A kind from a later program, with CRC and fingerprint good.
        let mut bytes = Vec::new();
        let first = encode(Kind::Commit, 5, &FIRST, b"one", &mut bytes);
        let start = bytes.len();
        encode(Kind::Commit, 6, &first, b"two", &mut bytes);
        bytes[start + 8] = 9;
        let link = link_of_parts(&first, &[&bytes[start + 8..start + 24], b"two"]);
        bytes[start + 24..start + 40].copy_from_slice(&link);
        let crc = crc32c(&bytes[start + 8..]);
        bytes[start + 4..start + 8].copy_from_slice(&crc.to_le_bytes());
        let (read, used, end) = scan(&bytes, &FIRST, 0);
        assert_eq!((read.len(), used, end), (1, start, End::Strange));
        // A length beyond the limit, or beyond the bytes.
        let mut long = vec![0; 64];
        long[0..4].copy_from_slice(&(BODY_BYTES_MAX as u32 + 1).to_le_bytes());
        assert_eq!(scan(&long, &FIRST, 0).2, End::Length);
        long[0..4].copy_from_slice(&1000_u32.to_le_bytes());
        assert_eq!(scan(&long, &FIRST, 0).2, End::Length);
    }
}
