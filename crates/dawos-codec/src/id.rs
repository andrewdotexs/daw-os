//! Identifiers: 128 bits that sort by the time they were made (UUID
//! version 7, RFC 9562), and their text form.
//!
//! Every thing of a project has one: the project, a track, a clip, a
//! file of sound, a command. In text an identifier carries a prefix that
//! says what it names, as in `trk_0193285e-7c3a-7d1e-9a41-3f1c2b7a9e10`:
//! a track identifier given where a clip is wanted is refused when it is
//! read, not later.
//!
//! The bits, from the most significant: 48 of time in milliseconds since
//! 1970, 4 that say "version 7", 12 of a counter, 2 that say which
//! family of UUID this is, 62 of chance. The counter makes two
//! identifiers made in the same millisecond sort in the order they were
//! made; when it is full the time is moved a millisecond ahead instead.
//! A [`Source`] never gives an identifier that sorts before one it gave
//! earlier, whatever the clock of the machine does.

use std::fmt;
use std::fs::File;
use std::io::{self, Read};
use std::time::{SystemTime, UNIX_EPOCH};

/// What an identifier names.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// A project.
    Project,
    /// A track.
    Track,
    /// A bus.
    Bus,
    /// A node of the graph.
    Node,
    /// A clip.
    Clip,
    /// A resource: a file of sound or of MIDI.
    Resource,
    /// A command.
    Command,
    /// A transaction.
    Transaction,
}

impl Kind {
    /// Every kind.
    pub const ALL: [Self; 8] = [
        Self::Project,
        Self::Track,
        Self::Bus,
        Self::Node,
        Self::Clip,
        Self::Resource,
        Self::Command,
        Self::Transaction,
    ];

    /// The three letters before the underscore.
    #[must_use]
    pub const fn prefix(self) -> &'static str {
        match self {
            Self::Project => "prj",
            Self::Track => "trk",
            Self::Bus => "bus",
            Self::Node => "nod",
            Self::Clip => "clp",
            Self::Resource => "res",
            Self::Command => "cmd",
            Self::Transaction => "txn",
        }
    }

    fn of_prefix(prefix: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.prefix() == prefix)
    }
}

/// An identifier.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Id(u128);

/// Why a text is not an identifier.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum IdError {
    /// No prefix of three letters and an underscore that names a kind.
    Prefix,
    /// The prefix names another kind than the one wanted.
    Kind {
        /// The kind wanted.
        wanted: Kind,
        /// The kind found.
        found: Kind,
    },
    /// Not 32 hexadecimal digits in groups of 8, 4, 4, 4 and 12.
    Shape,
    /// The bits that say "UUID version 7" are not there.
    Version,
}

impl fmt::Display for IdError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Prefix => write!(
                f,
                "an identifier begins with what it names, as in trk_ or clp_"
            ),
            Self::Kind { wanted, found } => write!(
                f,
                "an identifier of kind {}_ was wanted, this one is of kind {}_",
                wanted.prefix(),
                found.prefix()
            ),
            Self::Shape => write!(
                f,
                "after the prefix come 32 hexadecimal digits in groups of 8, 4, 4, 4 and 12"
            ),
            Self::Version => write!(f, "not an identifier made here (UUID version 7)"),
        }
    }
}

impl std::error::Error for IdError {}

const VERSION: u128 = 0x7 << 76;
const VERSION_MASK: u128 = 0xF << 76;
const VARIANT: u128 = 0b10 << 62;
const VARIANT_MASK: u128 = 0b11 << 62;
const COUNTER_MAX: u16 = 0x0FFF;

impl Id {
    /// The identifier made of these parts: milliseconds since 1970 (48
    /// bits of them), a counter (12 bits of it) and chance (62 bits of
    /// it).
    #[must_use]
    pub const fn from_parts(millis: u64, counter: u16, chance: u64) -> Self {
        let time = (millis as u128 & 0xFFFF_FFFF_FFFF) << 80;
        let counter = ((counter & COUNTER_MAX) as u128) << 64;
        let chance = chance as u128 & 0x3FFF_FFFF_FFFF_FFFF;
        Self(time | VERSION | counter | VARIANT | chance)
    }

    /// The 16 bytes, the most significant first: the form kept in files.
    #[must_use]
    pub const fn to_bytes(self) -> [u8; 16] {
        self.0.to_be_bytes()
    }

    /// The identifier these 16 bytes are, if they are one made here.
    ///
    /// # Errors
    ///
    /// [`IdError::Version`] when the bits of the version and of the
    /// family are not those of a UUID version 7.
    pub const fn from_bytes(bytes: [u8; 16]) -> Result<Self, IdError> {
        let value = u128::from_be_bytes(bytes);
        if value & VERSION_MASK != VERSION || value & VARIANT_MASK != VARIANT {
            return Err(IdError::Version);
        }
        Ok(Self(value))
    }

    /// Milliseconds since 1970 at which it was made.
    #[must_use]
    pub const fn millis(self) -> u64 {
        (self.0 >> 80) as u64
    }

    /// The text form, with the prefix of `kind`.
    #[must_use]
    pub fn text(self, kind: Kind) -> String {
        let hex = format!("{:032x}", self.0);
        format!(
            "{}_{}-{}-{}-{}-{}",
            kind.prefix(),
            &hex[0..8],
            &hex[8..12],
            &hex[12..16],
            &hex[16..20],
            &hex[20..32]
        )
    }

    /// Read a text form, whatever it names.
    ///
    /// # Errors
    ///
    /// An [`IdError`] that says what is wrong with the text.
    pub fn parse_any(text: &str) -> Result<(Kind, Self), IdError> {
        let (prefix, rest) = text.split_once('_').ok_or(IdError::Prefix)?;
        let kind = Kind::of_prefix(prefix).ok_or(IdError::Prefix)?;
        let groups: Vec<&str> = rest.split('-').collect();
        let lengths = [8, 4, 4, 4, 12];
        if groups.len() != lengths.len()
            || groups.iter().zip(lengths).any(|(group, length)| {
                group.len() != length
                    || !group
                        .bytes()
                        .all(|byte| byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase())
            })
        {
            return Err(IdError::Shape);
        }
        let value = u128::from_str_radix(&groups.concat(), 16).map_err(|_| IdError::Shape)?;
        Ok((kind, Self::from_bytes(value.to_be_bytes())?))
    }

    /// Read the text form of an identifier of `kind`.
    ///
    /// # Errors
    ///
    /// An [`IdError`]; [`IdError::Kind`] when the text is a good
    /// identifier of something else.
    pub fn parse(text: &str, kind: Kind) -> Result<Self, IdError> {
        let (found, id) = Self::parse_any(text)?;
        if found == kind {
            Ok(id)
        } else {
            Err(IdError::Kind {
                wanted: kind,
                found,
            })
        }
    }
}

impl fmt::Debug for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Id({:032x})", self.0)
    }
}

/// Where identifiers come from: a clock and a source of chance.
pub struct Source<R> {
    chance: R,
    millis: u64,
    counter: u16,
}

impl Source<File> {
    /// A source that takes its chance from the kernel (`/dev/urandom`),
    /// opened once.
    ///
    /// # Errors
    ///
    /// The error of opening `/dev/urandom`.
    pub fn open() -> io::Result<Self> {
        Ok(Self::with(File::open("/dev/urandom")?))
    }
}

impl<R: Read> Source<R> {
    /// A source that takes its chance from `chance`.
    pub const fn with(chance: R) -> Self {
        Self {
            chance,
            millis: 0,
            counter: 0,
        }
    }

    /// A new identifier, at the time of the clock of the machine.
    ///
    /// # Errors
    ///
    /// The error of reading the chance.
    pub fn make(&mut self) -> io::Result<Id> {
        let millis = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(0, |since| {
                u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
            });
        self.next_at(millis)
    }

    /// A new identifier, the clock saying `millis` milliseconds since
    /// 1970. It sorts after every identifier this source gave before,
    /// even if the clock went back.
    ///
    /// # Errors
    ///
    /// The error of reading the chance.
    pub fn next_at(&mut self, millis: u64) -> io::Result<Id> {
        if millis > self.millis {
            self.millis = millis;
            self.counter = 0;
        } else if self.counter < COUNTER_MAX {
            self.counter += 1;
        } else {
            self.millis += 1;
            self.counter = 0;
        }
        let mut bytes = [0_u8; 8];
        self.chance.read_exact(&mut bytes)?;
        Ok(Id::from_parts(
            self.millis,
            self.counter,
            u64::from_be_bytes(bytes),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Chance that is not: every byte the same.
    struct Same(u8);

    impl Read for Same {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            buffer.fill(self.0);
            Ok(buffer.len())
        }
    }

    #[test]
    fn the_text_form_is_the_one_of_the_specification() {
        // The example of the interface specification (document 0, 2.2).
        let text = "clp_0193285a-11f0-7b3c-8d2e-5a6b7c8d9e0f";
        let id = Id::parse(text, Kind::Clip).expect("a good identifier");
        assert_eq!(id.text(Kind::Clip), text);
        assert_eq!(id.millis(), 0x0193_285a_11f0);
        assert_eq!(Id::from_bytes(id.to_bytes()), Ok(id));
    }

    #[test]
    fn what_is_not_an_identifier_is_refused_and_said() {
        let good = "0193285a-11f0-7b3c-8d2e-5a6b7c8d9e0f";
        assert_eq!(Id::parse_any(good), Err(IdError::Prefix));
        assert_eq!(Id::parse_any(&format!("xyz_{good}")), Err(IdError::Prefix));
        assert_eq!(
            Id::parse(&format!("trk_{good}"), Kind::Clip),
            Err(IdError::Kind {
                wanted: Kind::Clip,
                found: Kind::Track
            })
        );
        for bad in [
            "clp_0193285a11f07b3c8d2e5a6b7c8d9e0f",
            "clp_0193285a-11f0-7b3c-8d2e-5a6b7c8d9e0",
            "clp_0193285a-11f0-7b3c-8d2e-5a6b7c8d9e0g",
            "clp_0193285A-11F0-7B3C-8D2E-5A6B7C8D9E0F",
            "clp_0193285a-11f0-7b3c-8d2e-5a6b7c8d9e0f-00",
        ] {
            assert_eq!(Id::parse_any(bad), Err(IdError::Shape), "{bad}");
        }
        // Version 4, and a family that is not the one of RFC 9562.
        assert_eq!(
            Id::parse_any("clp_0193285a-11f0-4b3c-8d2e-5a6b7c8d9e0f"),
            Err(IdError::Version)
        );
        assert_eq!(
            Id::parse_any("clp_0193285a-11f0-7b3c-cd2e-5a6b7c8d9e0f"),
            Err(IdError::Version)
        );
    }

    #[test]
    fn every_kind_has_a_prefix_of_its_own_and_reads_back() {
        let id = Id::from_parts(1_796_000_000_000, 5, 0x1234_5678_9ABC_DEF0);
        let mut prefixes = Vec::new();
        for kind in Kind::ALL {
            assert_eq!(Id::parse_any(&id.text(kind)), Ok((kind, id)));
            assert!(!prefixes.contains(&kind.prefix()));
            prefixes.push(kind.prefix());
        }
    }

    #[test]
    fn identifiers_sort_in_the_order_they_were_made() {
        let mut source = Source::with(Same(0xFF));
        let mut last = source.next_at(1000).expect("chance");
        // The same millisecond many times, more than the counter holds;
        // then the clock goes back; then ahead.
        let times = std::iter::repeat_n(1000, 5000)
            .chain([999, 500, 1001, 1001, 2000])
            .collect::<Vec<u64>>();
        for millis in times {
            let next = source.next_at(millis).expect("chance");
            assert!(next > last, "{next:?} after {last:?} at {millis}");
            assert!(next.text(Kind::Track) > last.text(Kind::Track));
            last = next;
        }
        // 5000 in one millisecond moved the time one millisecond ahead:
        // the clock at 1001 had already been passed.
        assert_eq!(last.millis(), 2000);
    }

    #[test]
    fn the_bits_that_are_not_chance_are_never_touched_by_it() {
        let all = Id::from_parts(u64::MAX, u16::MAX, u64::MAX);
        let none = Id::from_parts(0, 0, 0);
        for id in [all, none] {
            assert_eq!(Id::from_bytes(id.to_bytes()), Ok(id));
        }
        assert_eq!(
            none.text(Kind::Project),
            "prj_00000000-0000-7000-8000-000000000000"
        );
        assert_eq!(
            all.text(Kind::Project),
            "prj_ffffffff-ffff-7fff-bfff-ffffffffffff"
        );
    }

    #[test]
    fn the_kernel_gives_chance() {
        let mut source = Source::open().expect("/dev/urandom");
        let first = source.make().expect("chance");
        let second = source.make().expect("chance");
        assert!(second > first);
        // 62 bits of chance the same twice running: not in this life.
        assert_ne!(first.to_bytes()[8..], second.to_bytes()[8..]);
    }
}
