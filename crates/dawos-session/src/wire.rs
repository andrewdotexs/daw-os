//! What the frames of the socket of the session carry (channel C1).
//!
//! Every body is one CBOR map with numbers as keys, read by skipping
//! the keys one does not know.
//!
//! - `HELLO`: 1 the role, 2 the lowest and 3 the highest version of
//!   this protocol one speaks, 4 the build. The client sends the first;
//!   the session answers with the one version chosen in 2 and 3.
//! - `REQ`: 1 what is asked (1 a command, 2 the status, 3 the project,
//!   4 close), 2 the envelope when a command is.
//! - `RES` to a command: the answer (see `dawos_command`); to the
//!   status: [`Status`]; to the project: 1 the revision, 2 the bytes
//!   of the project file; to close: 1 the revision the project was
//!   closed at.
//! - `EVT`: 1 what happened (1 safe, 2 changed, 3 closing), 2 the
//!   revision.
//! - `ERR`: 1 a code, 2 the reason in words.

use dawos_codec::cbor::{self, Decoder, Error, Map};
use dawos_codec::id::Id;
use dawos_command::envelope::Envelope;

/// The lowest version of the protocol of C1 this program speaks.
pub const VERSION_MIN: u64 = 1;

/// The highest version of the protocol of C1 this program speaks.
pub const VERSION_MAX: u64 = 1;

/// Where the session listens when it is not told otherwise.
pub const SOCKET: &str = "/run/dawos/session.sock";

/// What each side says first.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Hello {
    /// What one is: "session", "ctl".
    pub role: String,
    /// The lowest version of the protocol one speaks.
    pub lowest: u64,
    /// The highest.
    pub highest: u64,
    /// The program and its version.
    pub build: String,
}

impl Hello {
    /// The hello of this program in the role given.
    #[must_use]
    pub fn of(role: &str) -> Self {
        Self {
            role: role.to_owned(),
            lowest: VERSION_MIN,
            highest: VERSION_MAX,
            build: format!("dawos {}", env!("CARGO_PKG_VERSION")),
        }
    }

    /// The highest version both speak.
    #[must_use]
    pub fn agree(&self, other: &Self) -> Option<u64> {
        let version = self.highest.min(other.highest);
        (version >= self.lowest.max(other.lowest)).then_some(version)
    }

    /// The body of the frame.
    #[must_use]
    pub fn write(&self) -> Vec<u8> {
        let mut map = Map::new();
        map.text(1, &self.role)
            .u64(2, self.lowest)
            .u64(3, self.highest)
            .text(4, &self.build);
        map.finish()
    }

    /// A hello from the body of a frame.
    ///
    /// # Errors
    ///
    /// Bytes that are not one.
    pub fn read(bytes: &[u8]) -> Result<Self, Error> {
        cbor::read_whole(bytes, |decoder| {
            let (mut role, mut lowest, mut highest, mut build) = (None, None, None, String::new());
            cbor::read_map(decoder, |key, decoder| {
                match key {
                    1 => role = Some(decoder.str()?.to_owned()),
                    2 => lowest = Some(decoder.u64()?),
                    3 => highest = Some(decoder.u64()?),
                    4 => decoder.str()?.clone_into(&mut build),
                    _ => return Ok(false),
                }
                Ok(true)
            })?;
            match (role, lowest, highest) {
                (Some(role), Some(lowest), Some(highest)) if lowest <= highest => Ok(Self {
                    role,
                    lowest,
                    highest,
                    build,
                }),
                _ => Err(Error::message("a hello without its role or its versions")),
            }
        })
    }
}

/// What a client asks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    /// Do this command.
    Command(Box<Envelope>),
    /// How the session is.
    Status,
    /// The whole project.
    Project,
    /// Close the project and end.
    Close,
}

impl Request {
    /// The body of the frame.
    #[must_use]
    pub fn write(&self) -> Vec<u8> {
        let mut map = Map::new();
        match self {
            Self::Command(envelope) => map.u64(1, 1).item(2, &envelope.write()),
            Self::Status => map.u64(1, 2),
            Self::Project => map.u64(1, 3),
            Self::Close => map.u64(1, 4),
        };
        map.finish()
    }

    /// A request from the body of a frame.
    ///
    /// # Errors
    ///
    /// Bytes that are not one: among others a command whose arguments
    /// are not of the types its description says.
    pub fn read(bytes: &[u8]) -> Result<Self, Error> {
        cbor::read_whole(bytes, |decoder| {
            let (mut what, mut envelope) = (None, None);
            cbor::read_map(decoder, |key, decoder| {
                match key {
                    1 => what = Some(decoder.u64()?),
                    2 if what == Some(1) => envelope = Some(Envelope::read(decoder)?),
                    _ => return Ok(false),
                }
                Ok(true)
            })?;
            match (what, envelope) {
                (Some(1), Some(envelope)) => Ok(Self::Command(Box::new(envelope))),
                (Some(2), _) => Ok(Self::Status),
                (Some(3), _) => Ok(Self::Project),
                (Some(4), _) => Ok(Self::Close),
                _ => Err(Error::message("a request this program does not know")),
            }
        })
    }
}

/// How the session is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    /// The project that is open.
    pub project: Id,
    /// Its name.
    pub name: String,
    /// Its rate.
    pub rate: u32,
    /// The revision it is at.
    pub revision: u64,
    /// The revision that is safe on the disk.
    pub safe: u64,
    /// How many revisions can be undone.
    pub undoable: u64,
    /// How many can be redone.
    pub redoable: u64,
    /// The transaction that is open.
    pub transaction: Option<Id>,
    /// The segment of the journal being written.
    pub segment: u64,
    /// How many clients are connected.
    pub clients: u64,
}

impl Status {
    /// The body of the frame: 1 project, 2 name, 3 rate, 4 revision,
    /// 5 safe revision, 6 undoable, 7 redoable, 8 transaction,
    /// 9 segment, 10 clients.
    #[must_use]
    pub fn write(&self) -> Vec<u8> {
        let mut map = Map::new();
        map.bytes(1, &self.project.to_bytes())
            .text(2, &self.name)
            .u64(3, self.rate.into())
            .u64(4, self.revision)
            .u64(5, self.safe)
            .u64(6, self.undoable)
            .u64(7, self.redoable);
        if let Some(transaction) = self.transaction {
            map.bytes(8, &transaction.to_bytes());
        }
        map.u64(9, self.segment).u64(10, self.clients);
        map.finish()
    }

    /// A status from the body of a frame.
    ///
    /// # Errors
    ///
    /// Bytes that are not one.
    pub fn read(bytes: &[u8]) -> Result<Self, Error> {
        cbor::read_whole(bytes, |decoder| {
            let mut status = Self {
                project: Id::from_parts(0, 0, 0),
                name: String::new(),
                rate: 0,
                revision: 0,
                safe: 0,
                undoable: 0,
                redoable: 0,
                transaction: None,
                segment: 0,
                clients: 0,
            };
            let mut found = false;
            cbor::read_map(decoder, |key, decoder| {
                match key {
                    1 => {
                        status.project = read_id(decoder)?;
                        found = true;
                    }
                    2 => decoder.str()?.clone_into(&mut status.name),
                    3 => status.rate = decoder.u32()?,
                    4 => status.revision = decoder.u64()?,
                    5 => status.safe = decoder.u64()?,
                    6 => status.undoable = decoder.u64()?,
                    7 => status.redoable = decoder.u64()?,
                    8 => status.transaction = Some(read_id(decoder)?),
                    9 => status.segment = decoder.u64()?,
                    10 => status.clients = decoder.u64()?,
                    _ => return Ok(false),
                }
                Ok(true)
            })?;
            if found {
                Ok(status)
            } else {
                Err(Error::message("a status without its project"))
            }
        })
    }
}

fn read_id(decoder: &mut Decoder<'_>) -> Result<Id, Error> {
    let at = decoder.position();
    <[u8; 16]>::try_from(decoder.bytes()?)
        .ok()
        .and_then(|bytes| Id::from_bytes(bytes).ok())
        .ok_or_else(|| Error::message("not an identifier made here").at(at))
}

/// Something that happened, told to every client.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Event {
    /// Everything up to this revision is safe on the disk.
    Safe(u64),
    /// The project is now at this revision.
    Changed(u64),
    /// The session is closing the project, at this revision.
    Closing(u64),
}

impl Event {
    /// The body of the frame.
    #[must_use]
    pub fn write(self) -> Vec<u8> {
        let (what, revision) = match self {
            Self::Safe(revision) => (1, revision),
            Self::Changed(revision) => (2, revision),
            Self::Closing(revision) => (3, revision),
        };
        let mut map = Map::new();
        map.u64(1, what).u64(2, revision);
        map.finish()
    }

    /// An event from the body of a frame; `None` for one this program
    /// does not know, which is not an error: a later session may tell
    /// of more.
    ///
    /// # Errors
    ///
    /// Bytes that are not an event.
    pub fn read(bytes: &[u8]) -> Result<Option<Self>, Error> {
        let (what, revision) = read_pair(bytes)?;
        Ok(match what {
            1 => Some(Self::Safe(revision)),
            2 => Some(Self::Changed(revision)),
            3 => Some(Self::Closing(revision)),
            _ => None,
        })
    }
}

fn read_pair(bytes: &[u8]) -> Result<(u64, u64), Error> {
    cbor::read_whole(bytes, |decoder| {
        let (mut first, mut second) = (None, 0);
        cbor::read_map(decoder, |key, decoder| {
            match key {
                1 => first = Some(decoder.u64()?),
                2 => second = decoder.u64()?,
                _ => return Ok(false),
            }
            Ok(true)
        })?;
        first
            .map(|first| (first, second))
            .ok_or_else(|| Error::message("a map without its first field"))
    })
}

/// The body of the answer to [`Request::Project`].
#[must_use]
pub fn write_project(revision: u64, project: &[u8]) -> Vec<u8> {
    let mut map = Map::new();
    map.u64(1, revision).bytes(2, project);
    map.finish()
}

/// The revision and the bytes of the project file, from the answer to
/// [`Request::Project`].
///
/// # Errors
///
/// Bytes that are not that answer.
pub fn read_project(bytes: &[u8]) -> Result<(u64, Vec<u8>), Error> {
    cbor::read_whole(bytes, |decoder| {
        let (mut revision, mut project) = (None, None);
        cbor::read_map(decoder, |key, decoder| {
            match key {
                1 => revision = Some(decoder.u64()?),
                2 => project = Some(decoder.bytes()?.to_vec()),
                _ => return Ok(false),
            }
            Ok(true)
        })?;
        revision
            .zip(project)
            .ok_or_else(|| Error::message("a project without its revision or its bytes"))
    })
}

/// The body of the answer to [`Request::Close`].
#[must_use]
pub fn write_closed(revision: u64) -> Vec<u8> {
    let mut map = Map::new();
    map.u64(1, revision);
    map.finish()
}

/// The revision the project was closed at, from the answer to
/// [`Request::Close`].
///
/// # Errors
///
/// Bytes that are not that answer.
pub fn read_closed(bytes: &[u8]) -> Result<u64, Error> {
    read_pair(bytes).map(|(revision, _)| revision)
}

/// Why a request was not served: the body of an `ERR` frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Fault {
    /// `bad_frame`, `no_hello`, `version`, `bad_request`, `not_allowed`.
    pub code: String,
    /// The reason, in words.
    pub what: String,
}

impl Fault {
    /// A fault.
    #[must_use]
    pub fn new(code: &str, what: &str) -> Self {
        Self {
            code: code.to_owned(),
            what: what.to_owned(),
        }
    }

    /// The body of the frame.
    #[must_use]
    pub fn write(&self) -> Vec<u8> {
        let mut map = Map::new();
        map.text(1, &self.code).text(2, &self.what);
        map.finish()
    }

    /// A fault from the body of a frame.
    ///
    /// # Errors
    ///
    /// Bytes that are not one.
    pub fn read(bytes: &[u8]) -> Result<Self, Error> {
        cbor::read_whole(bytes, |decoder| {
            let (mut code, mut what) = (None, String::new());
            cbor::read_map(decoder, |key, decoder| {
                match key {
                    1 => code = Some(decoder.str()?.to_owned()),
                    2 => decoder.str()?.clone_into(&mut what),
                    _ => return Ok(false),
                }
                Ok(true)
            })?;
            code.map(|code| Self { code, what })
                .ok_or_else(|| Error::message("a fault without its code"))
        })
    }
}

impl std::fmt::Display for Fault {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}: {}", self.code, self.what)
    }
}
