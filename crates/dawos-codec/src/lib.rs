//! What the project files and the control plane of dawOS are written
//! with (step P2.2a): identifiers, checksums, and two encodings.
//!
//! Nothing here knows what a project is. The crates above (the model,
//! the journal, the session) use these pieces:
//!
//! - [`id`]: identifiers of 128 bits that sort by the time they were
//!   made (UUID version 7), and their text form with a prefix that says
//!   what they name (`trk_…`, `clp_…`);
//! - [`crc`]: the CRC32C of a run of bytes, for the records of the
//!   journal;
//! - [`chain`]: the fingerprint that ties each record of the journal to
//!   the one before it (decision D-34);
//! - [`json`]: the little JSON the manifest of a project and the
//!   command line client need;
//! - [`cbor`]: what is asked of CBOR, the encoding of the journal and of
//!   the sockets (decision D-12): maps whose keys are numbers, read by
//!   skipping the keys one does not know;
//! - [`frame`]: the frame a packet of a socket of the control plane
//!   holds (specification 2.3).
//!
//! None of this runs on a live thread: it allocates and reads files as
//! it needs.

#![forbid(unsafe_code)]

pub mod cbor;
pub mod chain;
pub mod crc;
pub mod frame;
pub mod id;
pub mod json;
