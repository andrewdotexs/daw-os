//! The fingerprint that ties each record of the journal to the one
//! before it (decision D-34, ADR 0029).
//!
//! A record carries 16 bytes: the BLAKE3 hash, cut short, of the
//! fingerprint of the record before followed by its own body. A record
//! changed after the fact no longer agrees with the one that follows;
//! and in a segment of the journal that is being used a second time, a
//! record left from the first time does not continue the chain of the
//! new ones, and is known for what it is.

/// Bytes of a fingerprint.
pub const LINK_BYTES: usize = 16;

/// A fingerprint.
pub type Link = [u8; LINK_BYTES];

/// The fingerprint before the first record of a project: all zeros.
pub const FIRST: Link = [0; LINK_BYTES];

/// The fingerprint of a record with this `body`, coming after the
/// record whose fingerprint is `previous`.
#[must_use]
pub fn link(previous: &Link, body: &[u8]) -> Link {
    link_of_parts(previous, &[body])
}

/// As [`link`], the body given in pieces: the fingerprint is the one of
/// the pieces one after the other.
#[must_use]
pub fn link_of_parts(previous: &Link, parts: &[&[u8]]) -> Link {
    let mut hasher = blake3::Hasher::new();
    hasher.update(previous);
    for part in parts {
        hasher.update(part);
    }
    let hash = hasher.finalize();
    let mut link = [0; LINK_BYTES];
    link.copy_from_slice(&hash.as_bytes()[..LINK_BYTES]);
    link
}

/// The whole BLAKE3 hash of `bytes`, 32 bytes: the fingerprint of a
/// file.
#[must_use]
pub fn hash(bytes: &[u8]) -> [u8; 32] {
    *blake3::hash(bytes).as_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hash_is_the_one_everybody_computes() {
        // BLAKE3 of the empty input, from its specification: a chain
        // that began from another function would not be readable by
        // anything but this code.
        let hash = blake3::hash(b"");
        assert_eq!(
            hash.to_hex().as_str(),
            "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262"
        );
    }

    #[test]
    fn a_link_depends_on_the_body_and_on_what_came_before() {
        let first = link(&FIRST, b"one");
        assert_eq!(first, link(&FIRST, b"one"));
        assert_ne!(first, link(&FIRST, b"two"));
        let second = link(&first, b"two");
        assert_ne!(second, link(&FIRST, b"two"));
    }

    #[test]
    fn where_the_body_ends_matters() {
        // The previous link has a fixed length: moving a byte from it
        // to the body cannot give the same input.
        let mut previous = FIRST;
        previous[15] = b'a';
        assert_ne!(link(&previous, b"b"), link(&FIRST, b"ab"));
    }

    #[test]
    fn a_record_left_from_another_time_does_not_continue_the_chain() {
        let old = [
            link(&FIRST, b"old 1"),
            link(&link(&FIRST, b"old 1"), b"old 2"),
        ];
        let new_first = link(&FIRST, b"new 1");
        // The second place of the segment still holds "old 2": its link
        // is not what follows "new 1".
        assert_ne!(old[1], link(&new_first, b"old 2"));
    }
}
