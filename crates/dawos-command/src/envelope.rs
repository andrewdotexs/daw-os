//! A command with what goes around it (specification 2.2), the answer
//! to it, and the reasons a command is refused.
//!
//! The envelope is the same on the socket and in the journal: one CBOR
//! map. JSON is how it is shown and how the tools take it from a
//! person. One field is never read from who sends: the author. The session writes it, from what the kernel says of the
//! other end of the socket (ADR 0031, point 6).

use std::fmt;

use dawos_codec::cbor::{self, Decoder, Error, Map};
use dawos_codec::id::{Id, Kind};
use dawos_codec::json::Value;
use dawos_model::project::Fault;

use crate::args::Args;
use crate::spec::{self, Spec};

/// The form of the envelope this program writes.
pub const VERSION: u64 = 1;

/// Who asks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Author {
    /// A user of the system, by number.
    User(u32),
    /// A service of dawOS itself, by name.
    System(String),
}

/// From which surface a command comes. The client says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    /// The command line.
    Shell,
    /// The command palette of the interface.
    Palette,
    /// A control surface.
    ControlSurface,
    /// A tool of the agent.
    Mcp,
    /// A script.
    Script,
    /// dawOS itself.
    Internal,
}

const ORIGINS: [(Origin, &str); 6] = [
    (Origin::Shell, "shell"),
    (Origin::Palette, "palette"),
    (Origin::ControlSurface, "control_surface"),
    (Origin::Mcp, "mcp"),
    (Origin::Script, "script"),
    (Origin::Internal, "internal"),
];

impl Origin {
    /// Its word in JSON.
    #[must_use]
    pub fn word(self) -> &'static str {
        ORIGINS
            .iter()
            .find(|(origin, _)| *origin == self)
            .map_or("", |(_, word)| word)
    }
}

/// Why a command is refused. Nothing was changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// What was sent is not an envelope.
    BadEnvelope(&'static str),
    /// No command of this name.
    UnknownCommand(String),
    /// An argument unknown, missing, of the wrong type or beyond its
    /// limits, or two that do not go together.
    BadArgument {
        /// Its name.
        name: String,
        /// What is wrong.
        why: &'static str,
    },
    /// Nothing with this identifier in the project.
    NotFound(String),
    /// The project would not be one that may exist.
    Fault(Fault),
    /// The tempo or the metre would not be one that may exist.
    Time(String),
    /// The project is not at the revision the command was decided on.
    Stale {
        /// The revision the command names.
        base: u64,
        /// The revision the project is at.
        revision: u64,
    },
    /// A transaction is open and this command is not of it.
    Busy,
    /// The command names a transaction that is not open.
    NoTransaction,
    /// Nothing to undo.
    NothingToUndo,
    /// Nothing to redo.
    NothingToRedo,
    /// Something still uses what would be taken away.
    InUse(String),
    /// The history does not fit the project: a fault of the program.
    Broken(&'static str),
}

impl Refusal {
    /// The word a program reads to know which refusal it is.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::BadEnvelope(_) => "bad_envelope",
            Self::UnknownCommand(_) => "unknown_command",
            Self::BadArgument { .. } => "bad_argument",
            Self::NotFound(_) => "not_found",
            Self::Fault(_) => "not_allowed",
            Self::Time(_) => "bad_time",
            Self::Stale { .. } => "stale",
            Self::Busy => "busy",
            Self::NoTransaction => "no_transaction",
            Self::NothingToUndo => "nothing_to_undo",
            Self::NothingToRedo => "nothing_to_redo",
            Self::InUse(_) => "in_use",
            Self::Broken(_) => "broken",
        }
    }
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::BadEnvelope(why) => write!(f, "not a command: {why}"),
            Self::UnknownCommand(name) => write!(f, "no command \"{name}\""),
            Self::BadArgument { name, why } => write!(f, "argument \"{name}\": {why}"),
            Self::NotFound(id) => write!(f, "nothing in the project is {id}"),
            Self::Fault(fault) => write!(f, "{fault}"),
            Self::Time(why) => write!(f, "{why}"),
            Self::Stale { base, revision } => write!(
                f,
                "decided on revision {base}, and the project is at {revision}"
            ),
            Self::Busy => write!(f, "a transaction is open, and this command is not of it"),
            Self::NoTransaction => write!(f, "the transaction it names is not open"),
            Self::NothingToUndo => write!(f, "nothing to undo"),
            Self::NothingToRedo => write!(f, "nothing to redo"),
            Self::InUse(what) => write!(f, "still in use: {what}"),
            Self::Broken(why) => write!(f, "the history does not fit the project: {why}"),
        }
    }
}

impl std::error::Error for Refusal {}

/// A command and what goes around it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Envelope {
    /// Its identifier, chosen by who sends. A command sent twice with
    /// the same identifier is done once.
    pub id: Id,
    /// The clock of who sent it, in milliseconds since 1970: to be
    /// shown, never to decide.
    pub issued_ms: u64,
    /// Who asks: written by the session.
    pub author: Author,
    /// From which surface.
    pub origin: Origin,
    /// The transaction it is part of.
    pub txn: Option<Id>,
    /// The revision it was decided on: refused if the project is at
    /// another.
    pub base: Option<u64>,
    /// The name of the command.
    pub name: String,
    /// Its arguments. Empty when the command is one this program does
    /// not know, read from a journal a later program wrote.
    pub args: Args,
}

impl Envelope {
    /// The description of the command, when this program knows it.
    #[must_use]
    pub fn spec(&self) -> Option<&'static Spec> {
        spec::find(&self.name)
    }

    /// The envelope a client sent, with the author the session found.
    ///
    /// ```json
    /// {"v": 1, "id": "cmd_…", "issued_at": 1796000000000,
    ///  "origin": "shell", "txn": "txn_…", "base_rev": 12,
    ///  "cmd": "track.rename", "args": {"track": "trk_…", "name": "Voce"}}
    /// ```
    ///
    /// `issued_at`, `origin`, `txn`, `base_rev` and `args` may be
    /// absent. An `author` sent is not read.
    ///
    /// # Errors
    ///
    /// The [`Refusal`] to answer with.
    pub fn from_json(value: &Value, author: Author) -> Result<Self, Refusal> {
        if !matches!(value, Value::Object(_)) {
            return Err(Refusal::BadEnvelope("a command is an object"));
        }
        if value.get("v").and_then(Value::as_int) != Some(1) {
            return Err(Refusal::BadEnvelope("\"v\" is not 1"));
        }
        let id = value
            .get("id")
            .and_then(Value::as_text)
            .and_then(|text| Id::parse(text, Kind::Command).ok())
            .ok_or(Refusal::BadEnvelope("no \"id\" of a command"))?;
        let issued_ms = match value.get("issued_at") {
            None => 0,
            Some(at) => at
                .as_int()
                .and_then(|at| u64::try_from(at).ok())
                .ok_or(Refusal::BadEnvelope("\"issued_at\" is not a time"))?,
        };
        let origin = match value.get("origin") {
            None => Origin::Shell,
            Some(word) => ORIGINS
                .iter()
                .find(|(_, other)| word.as_text() == Some(other))
                .map(|(origin, _)| *origin)
                .ok_or(Refusal::BadEnvelope("\"origin\" is not one known"))?,
        };
        let txn = match value.get("txn") {
            None | Some(Value::Null) => None,
            Some(text) => Some(
                text.as_text()
                    .and_then(|text| Id::parse(text, Kind::Transaction).ok())
                    .ok_or(Refusal::BadEnvelope("\"txn\" is not a transaction"))?,
            ),
        };
        let base = match value.get("base_rev") {
            None | Some(Value::Null) => None,
            Some(base) => Some(
                base.as_int()
                    .and_then(|base| u64::try_from(base).ok())
                    .ok_or(Refusal::BadEnvelope("\"base_rev\" is not a revision"))?,
            ),
        };
        let name = value
            .get("cmd")
            .and_then(Value::as_text)
            .ok_or(Refusal::BadEnvelope("no \"cmd\""))?;
        let spec = spec::find(name).ok_or_else(|| Refusal::UnknownCommand(name.to_owned()))?;
        Ok(Self {
            id,
            issued_ms,
            author,
            origin,
            txn,
            base,
            name: name.to_owned(),
            args: Args::from_json(spec, value.get("args"))?,
        })
    }

    /// The envelope as JSON, the author with it: as it is shown, and as
    /// a journal is rendered to be read.
    #[must_use]
    pub fn to_json(&self) -> Value {
        let int = |number: u64| Value::Int(i64::try_from(number).unwrap_or(i64::MAX));
        let mut fields = vec![
            ("v".to_owned(), Value::Int(1)),
            ("id".to_owned(), Value::Text(self.id.text(Kind::Command))),
            ("issued_at".to_owned(), int(self.issued_ms)),
            (
                "author".to_owned(),
                Value::Object(vec![match &self.author {
                    Author::User(user) => ("user".to_owned(), int((*user).into())),
                    Author::System(service) => ("system".to_owned(), Value::Text(service.clone())),
                }]),
            ),
            (
                "origin".to_owned(),
                Value::Text(self.origin.word().to_owned()),
            ),
        ];
        if let Some(txn) = self.txn {
            fields.push(("txn".to_owned(), Value::Text(txn.text(Kind::Transaction))));
        }
        if let Some(base) = self.base {
            fields.push(("base_rev".to_owned(), int(base)));
        }
        fields.push(("cmd".to_owned(), Value::Text(self.name.clone())));
        if let Some(spec) = self.spec() {
            fields.push(("args".to_owned(), self.args.to_json(spec)));
        }
        Value::Object(fields)
    }

    /// The envelope as one CBOR map.
    ///
    /// Envelope: 1 form, 2 identifier, 3 clock of who sent, 4 author,
    /// 5 origin, 6 transaction, 7 revision it was decided on, 8 name of
    /// the command, 9 arguments. Author: 1 number of the user, or 2
    /// name of the service. Origin: 0 shell, 1 palette, 2 control
    /// surface, 3 MCP, 4 script, 5 internal.
    #[must_use]
    pub fn write(&self) -> Vec<u8> {
        let mut author = Map::new();
        match &self.author {
            Author::User(user) => author.u64(1, (*user).into()),
            Author::System(service) => author.text(2, service),
        };
        let origin = ORIGINS
            .iter()
            .position(|(origin, _)| *origin == self.origin)
            .unwrap_or(0);
        let mut map = Map::new();
        map.u64(1, VERSION)
            .bytes(2, &self.id.to_bytes())
            .u64(3, self.issued_ms)
            .item(4, &author.finish())
            .u64(5, origin as u64);
        if let Some(txn) = self.txn {
            map.bytes(6, &txn.to_bytes());
        }
        if let Some(base) = self.base {
            map.u64(7, base);
        }
        map.text(8, &self.name);
        if let Some(spec) = self.spec() {
            map.item(9, &self.args.write(spec));
        }
        map.finish()
    }

    /// An envelope from the decoder. A command this program does not
    /// know is read all the same, without its arguments: what it
    /// changed is in the record beside it.
    ///
    /// # Errors
    ///
    /// Bytes that are not an envelope.
    pub fn read(decoder: &mut Decoder<'_>) -> Result<Self, Error> {
        let at = decoder.position();
        let id_at = |decoder: &mut Decoder<'_>| {
            let at = decoder.position();
            <[u8; 16]>::try_from(decoder.bytes()?)
                .ok()
                .and_then(|bytes| Id::from_bytes(bytes).ok())
                .ok_or_else(|| Error::message("not an identifier made here").at(at))
        };
        let (mut id, mut issued_ms, mut author, mut origin) = (None, 0, None, Origin::Shell);
        let (mut txn, mut base, mut name, mut args) = (None, None, None::<String>, Args::default());
        cbor::read_map(decoder, |key, decoder| {
            match key {
                1 => {
                    if decoder.u64()? != VERSION {
                        return Err(Error::message("an envelope of a form not known"));
                    }
                }
                2 => id = Some(id_at(decoder)?),
                3 => issued_ms = decoder.u64()?,
                4 => cbor::read_map(decoder, |key, decoder| {
                    match key {
                        1 => author = Some(Author::User(decoder.u32()?)),
                        2 => author = Some(Author::System(decoder.str()?.to_owned())),
                        _ => return Ok(false),
                    }
                    Ok(true)
                })?,
                5 => {
                    let at = decoder.position();
                    origin = usize::try_from(decoder.u64()?)
                        .ok()
                        .and_then(|at| ORIGINS.get(at))
                        .map(|(origin, _)| *origin)
                        .ok_or_else(|| Error::message("an origin not known").at(at))?;
                }
                6 => txn = Some(id_at(decoder)?),
                7 => base = Some(decoder.u64()?),
                8 => name = Some(decoder.str()?.to_owned()),
                9 => match name.as_deref().and_then(spec::find) {
                    Some(spec) => args = Args::read(spec, decoder)?,
                    None => return Ok(false),
                },
                _ => return Ok(false),
            }
            Ok(true)
        })?;
        let need = |what| Error::message(what).at(at);
        Ok(Self {
            id: id.ok_or_else(|| need("an envelope without its identifier"))?,
            issued_ms,
            author: author.ok_or_else(|| need("an envelope without its author"))?,
            origin,
            txn,
            base,
            name: name.ok_or_else(|| need("an envelope without its command"))?,
            args,
        })
    }
}

/// The answer to a command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reply {
    /// Done: the project is changed and the record is given to the
    /// journal. In a transaction: done on the copy of the transaction.
    Applied {
        /// The revision of the project after it.
        revision: u64,
        /// What it made, in the order it made it.
        made: Vec<(Kind, Id)>,
    },
    /// Not done; nothing was changed.
    Refused(Refusal),
}

impl Reply {
    /// The answer as JSON, for the command with identifier `id`.
    ///
    /// ```json
    /// {"id": "cmd_…", "applied": {"revision": 13, "made": ["trk_…"]}}
    /// {"id": "cmd_…", "refused": {"code": "not_found", "what": "…"}}
    /// ```
    #[must_use]
    pub fn to_json(&self, id: Option<Id>) -> Value {
        self.heard().to_json(id)
    }
}

/// An answer as who asked hears it: read from the socket. A refusal
/// arrives as its code and its words, not as the [`Refusal`] it was.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Heard {
    /// Done.
    Applied {
        /// The revision of the project after it.
        revision: u64,
        /// What it made, in the order it made it.
        made: Vec<(Kind, Id)>,
    },
    /// Not done.
    Refused {
        /// The code of the refusal: see [`Refusal::code`].
        code: String,
        /// The reason, in words.
        what: String,
    },
}

impl Reply {
    /// The answer as one CBOR map, for the socket: 1 the revision and
    /// 2 what was made (an array of identifiers in their text form)
    /// when it was done; 3 the code and 4 the reason when it was not.
    #[must_use]
    pub fn write(&self) -> Vec<u8> {
        let mut map = Map::new();
        match self {
            Self::Applied { revision, made } => {
                let made: Vec<Vec<u8>> = made
                    .iter()
                    .map(|(kind, id)| cbor::text(&id.text(*kind)))
                    .collect();
                map.u64(1, *revision).item(2, &cbor::array(&made));
            }
            Self::Refused(refusal) => {
                map.text(3, refusal.code()).text(4, &refusal.to_string());
            }
        }
        map.finish()
    }

    /// The answer as who asks hears it.
    #[must_use]
    pub fn heard(&self) -> Heard {
        match self {
            Self::Applied { revision, made } => Heard::Applied {
                revision: *revision,
                made: made.clone(),
            },
            Self::Refused(refusal) => Heard::Refused {
                code: refusal.code().to_owned(),
                what: refusal.to_string(),
            },
        }
    }
}

impl Heard {
    /// An answer from the decoder: what [`Reply::write`] wrote.
    ///
    /// # Errors
    ///
    /// Bytes that are not an answer.
    pub fn read(decoder: &mut Decoder<'_>) -> Result<Self, Error> {
        let at = decoder.position();
        let (mut revision, mut made, mut code, mut what) = (None, Vec::new(), None, String::new());
        cbor::read_map(decoder, |key, decoder| {
            match key {
                1 => revision = Some(decoder.u64()?),
                2 => {
                    for _ in 0..cbor::read_array(decoder)? {
                        let at = decoder.position();
                        made.push(
                            Id::parse_any(decoder.str()?)
                                .map_err(|_| Error::message("not an identifier").at(at))?,
                        );
                    }
                }
                3 => code = Some(decoder.str()?.to_owned()),
                4 => decoder.str()?.clone_into(&mut what),
                _ => return Ok(false),
            }
            Ok(true)
        })?;
        match (revision, code) {
            (Some(revision), None) => Ok(Self::Applied { revision, made }),
            (None, Some(code)) => Ok(Self::Refused { code, what }),
            _ => Err(Error::message("an answer that is neither done nor refused").at(at)),
        }
    }

    /// The answer as JSON, as [`Reply::to_json`] gives it.
    #[must_use]
    pub fn to_json(&self, id: Option<Id>) -> Value {
        let mut fields = Vec::new();
        if let Some(id) = id {
            fields.push(("id".to_owned(), Value::Text(id.text(Kind::Command))));
        }
        fields.push(match self {
            Self::Applied { revision, made } => (
                "applied".to_owned(),
                Value::Object(vec![
                    (
                        "revision".to_owned(),
                        Value::Int(i64::try_from(*revision).unwrap_or(i64::MAX)),
                    ),
                    (
                        "made".to_owned(),
                        Value::Array(
                            made.iter()
                                .map(|(kind, id)| Value::Text(id.text(*kind)))
                                .collect(),
                        ),
                    ),
                ]),
            ),
            Self::Refused { code, what } => (
                "refused".to_owned(),
                Value::Object(vec![
                    ("code".to_owned(), Value::Text(code.clone())),
                    ("what".to_owned(), Value::Text(what.clone())),
                ]),
            ),
        });
        Value::Object(fields)
    }
}
