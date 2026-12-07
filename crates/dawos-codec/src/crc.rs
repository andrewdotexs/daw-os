//! CRC32C (the Castagnoli polynomial), the checksum of the records of
//! the journal.
//!
//! Computed from a table, one byte at a time: a few hundred megabytes a
//! second, for a journal that grows by kilobytes a second. The processor
//! has an instruction for it; using it would take `unsafe`, which this
//! crate does not allow itself, and would save nothing that matters.

/// The polynomial, bits reversed.
const POLYNOMIAL: u32 = 0x82F6_3B78;

/// What each value of a byte does to the checksum.
const TABLE: [u32; 256] = table();

const fn table() -> [u32; 256] {
    let mut table = [0_u32; 256];
    let mut byte = 0;
    while byte < 256 {
        let mut value = byte as u32;
        let mut bit = 0;
        while bit < 8 {
            value = if value & 1 == 1 {
                (value >> 1) ^ POLYNOMIAL
            } else {
                value >> 1
            };
            bit += 1;
        }
        table[byte] = value;
        byte += 1;
    }
    table
}

/// A checksum being computed over several runs of bytes.
#[derive(Clone, Copy, Debug)]
pub struct Crc32c(u32);

impl Default for Crc32c {
    fn default() -> Self {
        Self::new()
    }
}

impl Crc32c {
    /// A checksum over nothing yet.
    #[must_use]
    pub const fn new() -> Self {
        Self(!0)
    }

    /// Take `bytes` in.
    pub fn update(&mut self, bytes: &[u8]) {
        let mut value = self.0;
        for byte in bytes {
            value = TABLE[usize::from((value as u8) ^ byte)] ^ (value >> 8);
        }
        self.0 = value;
    }

    /// The checksum of everything taken in.
    #[must_use]
    pub const fn finish(self) -> u32 {
        !self.0
    }
}

/// The CRC32C of `bytes`.
#[must_use]
pub fn crc32c(bytes: &[u8]) -> u32 {
    let mut crc = Crc32c::new();
    crc.update(bytes);
    crc.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_known_values_come_out() {
        // The check value of the standard, and those of RFC 3720.
        assert_eq!(crc32c(b"123456789"), 0xE306_9283);
        assert_eq!(crc32c(&[0_u8; 32]), 0x8A91_36AA);
        assert_eq!(crc32c(&[0xFF_u8; 32]), 0x62A8_AB43);
        let rising: Vec<u8> = (0..32).collect();
        assert_eq!(crc32c(&rising), 0x46DD_794E);
        assert_eq!(crc32c(b""), 0);
    }

    #[test]
    fn pieces_give_what_the_whole_gives() {
        let bytes: Vec<u8> = (0..=255).cycle().take(5000).collect();
        let mut crc = Crc32c::new();
        for piece in bytes.chunks(77) {
            crc.update(piece);
        }
        assert_eq!(crc.finish(), crc32c(&bytes));
    }

    #[test]
    fn one_bit_changed_changes_the_checksum() {
        let mut bytes = vec![0x5A_u8; 300];
        let before = crc32c(&bytes);
        bytes[150] ^= 0x04;
        assert_ne!(crc32c(&bytes), before);
    }
}
