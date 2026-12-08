//! What is asked of CBOR (RFC 8949), the encoding of the journal and of
//! the sockets (decision D-12).
//!
//! Everything written here is a **map whose keys are small whole
//! numbers**. A key says what its value is; a key, once given a meaning,
//! keeps it for ever and is never used for another. A program reads the
//! keys it knows and skips the others: an old program reads what a new
//! one wrote, and a new one reads the old (a key that is not there has
//! the value it had before it existed).
//!
//! Three more rules make a record one run of bytes and no other, and
//! make it cheap to refuse what is not one:
//!
//! - the keys of a map are written in ascending order, each once; a map
//!   read with its keys in another order, or with one twice, is refused;
//! - every map and array says its length at the start (no "indefinite"
//!   ones, which end with a mark);
//! - no fractions: times are whole ticks or nanoseconds, gains whole
//!   thousandths of a decibel.
//!
//! The reading and writing of the bytes is `minicbor`'s; here is the
//! discipline. The codec of each type is written by hand on top of this,
//! without derive macros (see `docs/fasi/fase-2/dipendenze.md`).

pub use minicbor::data::Type;
pub use minicbor::decode::Error;
pub use minicbor::Decoder;

use minicbor::Encoder;

/// A map being written: its fields are given in ascending order of key.
#[derive(Debug, Default)]
pub struct Map {
    body: Vec<u8>,
    fields: u64,
    last: Option<u32>,
}

impl Map {
    /// An empty map.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            body: Vec::new(),
            fields: 0,
            last: None,
        }
    }

    /// The encoder for the value of the field `key`, its key written.
    ///
    /// # Panics
    ///
    /// When `key` is not greater than the key of the field before: a
    /// mistake of the program that writes, found by its first test.
    fn field(&mut self, key: u32) -> Encoder<&mut Vec<u8>> {
        assert!(
            self.last.is_none_or(|last| key > last),
            "the fields of a map are written in ascending order of key: {key} after {:?}",
            self.last
        );
        self.last = Some(key);
        self.fields += 1;
        let mut encoder = Encoder::new(&mut self.body);
        // Writing to a Vec does not fail: its error type has no values.
        let _ = encoder.u32(key);
        encoder
    }

    /// A field whose value is a whole number that is not negative.
    pub fn u64(&mut self, key: u32, value: u64) -> &mut Self {
        let _ = self.field(key).u64(value);
        self
    }

    /// A field whose value is a whole number.
    pub fn i64(&mut self, key: u32, value: i64) -> &mut Self {
        let _ = self.field(key).i64(value);
        self
    }

    /// A field whose value is true or false.
    pub fn bool(&mut self, key: u32, value: bool) -> &mut Self {
        let _ = self.field(key).bool(value);
        self
    }

    /// A field whose value is a text.
    pub fn text(&mut self, key: u32, value: &str) -> &mut Self {
        let _ = self.field(key).str(value);
        self
    }

    /// A field whose value is a run of bytes.
    pub fn bytes(&mut self, key: u32, value: &[u8]) -> &mut Self {
        let _ = self.field(key).bytes(value);
        self
    }

    /// A field whose value is `encoded`, one item already written: a
    /// map from [`Map::finish`] or an array from [`array`].
    pub fn item(&mut self, key: u32, encoded: &[u8]) -> &mut Self {
        self.field(key);
        self.body.extend_from_slice(encoded);
        self
    }

    /// The bytes of the map.
    #[must_use]
    pub fn finish(&self) -> Vec<u8> {
        let mut bytes = Vec::with_capacity(self.body.len() + 9);
        let _ = Encoder::new(&mut bytes).map(self.fields);
        bytes.extend_from_slice(&self.body);
        bytes
    }
}

/// The bytes of one whole number, as an item of an [`array`].
#[must_use]
pub fn int(value: i64) -> Vec<u8> {
    let mut bytes = Vec::new();
    let _ = Encoder::new(&mut bytes).i64(value);
    bytes
}

/// The bytes of one text, as an item of an [`array`].
#[must_use]
pub fn text(value: &str) -> Vec<u8> {
    let mut bytes = Vec::new();
    let _ = Encoder::new(&mut bytes).str(value);
    bytes
}

/// The bytes of an array of items already written.
#[must_use]
pub fn array<I: AsRef<[u8]>>(items: &[I]) -> Vec<u8> {
    let mut bytes = Vec::new();
    let _ = Encoder::new(&mut bytes).array(items.len() as u64);
    for item in items {
        bytes.extend_from_slice(item.as_ref());
    }
    bytes
}

/// Read a map. For each field `known` is called with the key and the
/// decoder standing on the value: it reads the value and answers `true`,
/// or touches nothing and answers `false` for a key it does not know,
/// and the value is skipped.
///
/// # Errors
///
/// The error of `known`, or the map is not one written by the rules of
/// this module: a length not said at the start, a key that is not a
/// whole number of 32 bits, keys not in ascending order.
pub fn read_map<'b>(
    decoder: &mut Decoder<'b>,
    mut known: impl FnMut(u32, &mut Decoder<'b>) -> Result<bool, Error>,
) -> Result<(), Error> {
    let at = decoder.position();
    let fields = decoder
        .map()?
        .ok_or_else(|| Error::message("a map says its length at the start").at(at))?;
    let mut last = None;
    for _ in 0..fields {
        let at = decoder.position();
        let key = decoder.u32()?;
        if last.is_some_and(|last| key <= last) {
            return Err(
                Error::message("the keys of a map are in ascending order, each once").at(at),
            );
        }
        last = Some(key);
        let value_at = decoder.position();
        if !known(key, decoder)? {
            decoder.set_position(value_at);
            decoder.skip()?;
        }
    }
    Ok(())
}

/// Read the start of an array: how many items follow.
///
/// # Errors
///
/// Not an array, or one that does not say its length at the start.
pub fn read_array(decoder: &mut Decoder<'_>) -> Result<u64, Error> {
    let at = decoder.position();
    decoder
        .array()?
        .ok_or_else(|| Error::message("an array says its length at the start").at(at))
}

/// Read `bytes` as one item and nothing else.
///
/// # Errors
///
/// The error of `read`, or bytes are left after the item.
pub fn read_whole<'b, T>(
    bytes: &'b [u8],
    read: impl FnOnce(&mut Decoder<'b>) -> Result<T, Error>,
) -> Result<T, Error> {
    let mut decoder = Decoder::new(bytes);
    let value = read(&mut decoder)?;
    if decoder.position() == bytes.len() {
        Ok(value)
    } else {
        Err(Error::message("bytes are left after the item").at(decoder.position()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A thing as a first version of a program knows it.
    #[derive(Debug, Default, PartialEq, Eq)]
    struct Old {
        name: String,
        gain: i64,
    }

    /// The same thing two versions later: one more field, with the value
    /// it has when it is not written, and a list.
    #[derive(Debug, PartialEq, Eq)]
    struct New {
        name: String,
        gain: i64,
        muted: bool,
        sends: Vec<u64>,
    }

    fn write_old(old: &Old) -> Vec<u8> {
        let mut map = Map::new();
        map.text(1, &old.name).i64(2, old.gain);
        map.finish()
    }

    fn write_new(new: &New) -> Vec<u8> {
        let sends: Vec<Vec<u8>> = new
            .sends
            .iter()
            .map(|send| {
                let mut map = Map::new();
                map.u64(1, *send);
                map.finish()
            })
            .collect();
        let mut map = Map::new();
        map.text(1, &new.name).i64(2, new.gain);
        // A field at the value it has when absent is not written: what
        // an old program wrote and what a new one writes for the same
        // thing are the same bytes.
        if new.muted {
            map.bool(3, true);
        }
        if !sends.is_empty() {
            map.item(7, &array(&sends));
        }
        map.finish()
    }

    fn read_old(bytes: &[u8]) -> Result<Old, Error> {
        read_whole(bytes, |decoder| {
            let mut old = Old::default();
            read_map(decoder, |key, decoder| {
                match key {
                    1 => decoder.str()?.clone_into(&mut old.name),
                    2 => old.gain = decoder.i64()?,
                    _ => return Ok(false),
                }
                Ok(true)
            })?;
            Ok(old)
        })
    }

    fn read_new(bytes: &[u8]) -> Result<New, Error> {
        read_whole(bytes, |decoder| {
            let mut new = New {
                name: String::new(),
                gain: 0,
                muted: false,
                sends: Vec::new(),
            };
            read_map(decoder, |key, decoder| {
                match key {
                    1 => decoder.str()?.clone_into(&mut new.name),
                    2 => new.gain = decoder.i64()?,
                    3 => new.muted = decoder.bool()?,
                    7 => {
                        for _ in 0..read_array(decoder)? {
                            read_map(decoder, |key, decoder| {
                                if key == 1 {
                                    new.sends.push(decoder.u64()?);
                                    Ok(true)
                                } else {
                                    Ok(false)
                                }
                            })?;
                        }
                    }
                    _ => return Ok(false),
                }
                Ok(true)
            })?;
            Ok(new)
        })
    }

    #[test]
    fn the_bytes_are_those_of_the_standard() {
        let mut map = Map::new();
        map.text(1, "a")
            .i64(2, -6000)
            .bool(3, true)
            .bytes(4, &[0xDE, 0xAD])
            .u64(500, 1 << 40);
        assert_eq!(
            map.finish(),
            [
                0xA5, // a map of five fields
                0x01, 0x61, b'a', // 1: "a"
                0x02, 0x39, 0x17, 0x6F, // 2: -6000 (-1 - 5999)
                0x03, 0xF5, // 3: true
                0x04, 0x42, 0xDE, 0xAD, // 4: two bytes
                0x19, 0x01, 0xF4, // 500:
                0x1B, 0x00, 0x00, 0x01, 0x00, 0x00, 0x00, 0x00, 0x00, // 2^40
            ]
        );
        assert_eq!(Map::new().finish(), [0xA0]);
        assert_eq!(array::<Vec<u8>>(&[]), [0x80]);
    }

    #[test]
    fn an_old_program_reads_what_a_new_one_wrote_and_the_other_way() {
        let new = New {
            name: "Voce".to_owned(),
            gain: -3500,
            muted: true,
            sends: vec![7, 1 << 33],
        };
        let bytes = write_new(&new);
        assert_eq!(read_new(&bytes).expect("its own"), new);
        // The old program skips the keys 3 and 7, a list of maps among
        // them, and reads what it knows.
        let old = read_old(&bytes).expect("the old reads the new");
        assert_eq!(
            old,
            Old {
                name: "Voce".to_owned(),
                gain: -3500
            }
        );
        // The new program reads the old: what is not there has the
        // value it had before it existed.
        let read = read_new(&write_old(&old)).expect("the new reads the old");
        assert_eq!(
            read,
            New {
                name: "Voce".to_owned(),
                gain: -3500,
                muted: false,
                sends: Vec::new()
            }
        );
        // And writes the same bytes the old one did.
        assert_eq!(write_new(&read), write_old(&old));
    }

    #[test]
    #[should_panic(expected = "ascending order of key")]
    fn a_program_that_writes_keys_out_of_order_is_stopped() {
        let mut map = Map::new();
        map.u64(2, 0).u64(2, 0);
    }

    #[test]
    fn what_was_not_written_by_these_rules_is_refused() {
        let message = |bytes: &[u8]| read_old(bytes).expect_err("refused").to_string();
        // Keys 2 then 1; key 1 twice.
        assert!(message(&[0xA2, 0x02, 0x00, 0x01, 0x61, b'a']).contains("ascending order"));
        assert!(message(&[0xA2, 0x01, 0x61, b'a', 0x01, 0x61, b'b']).contains("ascending order"));
        // A map that ends with a mark instead of saying its length.
        assert!(message(&[0xBF, 0x01, 0x61, b'a', 0xFF]).contains("length at the start"));
        // A key that is a text; a key of more than 32 bits.
        assert!(read_old(&[0xA1, 0x61, b'a', 0x00]).is_err());
        assert!(read_old(&[0xA1, 0x1B, 0, 0, 0, 1, 0, 0, 0, 0, 0x00]).is_err());
        // A known key with a value of another type.
        assert!(read_old(&[0xA1, 0x02, 0x61, b'a']).is_err());
        // Something after the map.
        assert!(message(&[0xA0, 0x00]).contains("left after"));
        // An array with a mark, where one with a length is wanted.
        assert!(read_array(&mut Decoder::new(&[0x9F, 0xFF])).is_err());
    }

    #[test]
    fn bytes_cut_short_or_spoiled_never_do_worse_than_an_error() {
        let bytes = write_new(&New {
            name: "Batteria, sopra".to_owned(),
            gain: i64::MIN,
            muted: true,
            sends: vec![0, u64::MAX, 3],
        });
        for length in 0..bytes.len() {
            assert!(read_new(&bytes[..length]).is_err(), "cut at {length}");
            assert!(read_old(&bytes[..length]).is_err(), "cut at {length}");
        }
        // Every byte changed to every other value: an error or another
        // value, never a panic, never a wait. A map that says it has
        // 2^64 fields ends at the end of the bytes like any other.
        let mut spoiled = bytes.clone();
        for index in 0..bytes.len() {
            for value in 0..=u8::MAX {
                spoiled[index] = value;
                let _ = read_new(&spoiled);
                let _ = read_old(&spoiled);
            }
            spoiled[index] = bytes[index];
        }
        assert!(read_old(&[0xBB, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0xFF, 0x01]).is_err());
    }
}
