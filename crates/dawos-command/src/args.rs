//! The arguments of one command, checked against its description.
//!
//! There is one way in from outside, [`Args::from_json`], and it lets
//! through only what the description of the command allows: every name
//! known, every value of its type and within its limits, nothing needed
//! left out. What [`crate::run`] is given has been through it.

use dawos_codec::cbor::{self, Decoder, Error, Map};
use dawos_codec::id::{Id, Kind};
use dawos_codec::json::Value;

use crate::envelope::Refusal;
use crate::spec::{Arg, Spec, Type};

/// The value of one argument.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Val {
    /// An identifier, and what it names.
    Id(Kind, Id),
    /// A whole number; for a choice, its place in the list.
    Int(i64),
    /// Yes or no.
    Bool(bool),
    /// A text.
    Text(String),
    /// Rows of whole numbers.
    Table(Vec<Vec<i64>>),
}

/// The arguments of one command, in ascending order of number.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Args(Vec<(u32, Val)>);

fn bad(arg: &Arg, why: &'static str) -> Refusal {
    Refusal::BadArgument {
        name: arg.name.to_owned(),
        why,
    }
}

const fn channel_number(kind: Kind) -> Option<u8> {
    match kind {
        Kind::Track => Some(1),
        Kind::Bus => Some(2),
        _ => None,
    }
}

/// Whether a value is one the argument may have.
fn fits(arg: &Arg, value: &Val) -> Result<(), Refusal> {
    let good = match (arg.kind, value) {
        (Type::Id(kind), Val::Id(found, _)) => kind == *found,
        (Type::Channel, Val::Id(found, _)) => channel_number(*found).is_some(),
        (Type::Int { min, max }, Val::Int(number)) => (min..=max).contains(number),
        (Type::Choice(words), Val::Int(number)) => {
            usize::try_from(*number).is_ok_and(|at| at < words.len())
        }
        (Type::Bool, Val::Bool(_)) | (Type::Text, Val::Text(_)) => true,
        (Type::Table(columns), Val::Table(rows)) => rows.iter().all(|row| row.len() == columns),
        _ => false,
    };
    if good {
        Ok(())
    } else {
        Err(bad(arg, "not a value this argument may have"))
    }
}

fn val_of_json(arg: &Arg, value: &Value) -> Result<Val, Refusal> {
    let val = match (arg.kind, value) {
        (Type::Id(_) | Type::Channel, Value::Text(text)) => {
            let (kind, id) =
                Id::parse_any(text).map_err(|_| bad(arg, "not the text of an identifier"))?;
            Val::Id(kind, id)
        }
        (Type::Int { .. }, Value::Int(number)) => Val::Int(*number),
        (Type::Choice(words), Value::Text(text)) => {
            let at = words
                .iter()
                .position(|word| word == text)
                .ok_or_else(|| bad(arg, "not one of the words this argument may be"))?;
            Val::Int(i64::try_from(at).unwrap_or(i64::MAX))
        }
        (Type::Bool, Value::Bool(flag)) => Val::Bool(*flag),
        (Type::Text, Value::Text(text)) => Val::Text(text.clone()),
        (Type::Table(_), Value::Array(rows)) => {
            let mut table = Vec::new();
            for row in rows {
                let row = row
                    .as_array()
                    .ok_or_else(|| bad(arg, "a table is a list of lists of whole numbers"))?;
                let row: Option<Vec<i64>> = row.iter().map(Value::as_int).collect();
                table.push(row.ok_or_else(|| bad(arg, "a table holds whole numbers only"))?);
            }
            Val::Table(table)
        }
        _ => return Err(bad(arg, "not of the type of this argument")),
    };
    fits(arg, &val)?;
    Ok(val)
}

fn json_of_val(arg: &Arg, value: &Val) -> Value {
    match (arg.kind, value) {
        (_, Val::Id(kind, id)) => Value::Text(id.text(*kind)),
        (Type::Choice(words), Val::Int(number)) => Value::Text(
            usize::try_from(*number)
                .ok()
                .and_then(|at| words.get(at))
                .map_or_else(String::new, |word| (*word).to_owned()),
        ),
        (_, Val::Int(number)) => Value::Int(*number),
        (_, Val::Bool(flag)) => Value::Bool(*flag),
        (_, Val::Text(text)) => Value::Text(text.clone()),
        (_, Val::Table(rows)) => Value::Array(
            rows.iter()
                .map(|row| Value::Array(row.iter().copied().map(Value::Int).collect()))
                .collect(),
        ),
    }
}

impl Args {
    /// The arguments of `spec` from pairs of name and value: for the
    /// programs that make a command themselves, and for the tests.
    ///
    /// # Errors
    ///
    /// As [`Args::from_json`].
    pub fn of(spec: &Spec, pairs: Vec<(&str, Val)>) -> Result<Self, Refusal> {
        let mut args = Vec::new();
        for (name, value) in pairs {
            let arg = spec.arg(name).ok_or_else(|| Refusal::BadArgument {
                name: name.to_owned(),
                why: "the command has no argument of this name",
            })?;
            fits(arg, &value)?;
            args.push((arg.key, value));
        }
        Self::whole(spec, args)
    }

    fn whole(spec: &Spec, mut args: Vec<(u32, Val)>) -> Result<Self, Refusal> {
        args.sort_by_key(|(key, _)| *key);
        let args = Self(args);
        args.check(spec)?;
        Ok(args)
    }

    /// Whether these are arguments the command can be done with: none
    /// given twice, none missing that it cannot do without. Arguments
    /// read from bytes ([`Args::read`]) are of the right types and
    /// within their limits, and may still fail this.
    ///
    /// # Errors
    ///
    /// [`Refusal::BadArgument`].
    pub fn check(&self, spec: &Spec) -> Result<(), Refusal> {
        let mut keys: Vec<u32> = self.0.iter().map(|(key, _)| *key).collect();
        keys.sort_unstable();
        if let Some(pair) = keys.windows(2).find(|pair| pair[0] == pair[1]) {
            let name = spec.arg_of_key(pair[0]).map_or("", |arg| arg.name);
            return Err(Refusal::BadArgument {
                name: name.to_owned(),
                why: "given twice",
            });
        }
        for arg in spec.args {
            if arg.needed && !keys.contains(&arg.key) {
                return Err(bad(arg, "the command cannot do without it"));
            }
        }
        Ok(())
    }

    /// The arguments of `spec` from the JSON a client sent: an object
    /// of names and values, or nothing for a command that takes none.
    ///
    /// # Errors
    ///
    /// [`Refusal::BadArgument`], with the name of the first argument
    /// that is unknown, of the wrong type, beyond its limits, given
    /// twice or missing.
    pub fn from_json(spec: &Spec, value: Option<&Value>) -> Result<Self, Refusal> {
        let pairs = match value {
            None | Some(Value::Null) => &[][..],
            Some(Value::Object(pairs)) => pairs,
            Some(_) => {
                return Err(Refusal::BadArgument {
                    name: "args".to_owned(),
                    why: "the arguments are an object of names and values",
                })
            }
        };
        let mut args = Vec::new();
        for (name, value) in pairs {
            let arg = spec.arg(name).ok_or_else(|| Refusal::BadArgument {
                name: name.clone(),
                why: "the command has no argument of this name",
            })?;
            args.push((arg.key, val_of_json(arg, value)?));
        }
        Self::whole(spec, args)
    }

    /// The arguments as the JSON object [`Args::from_json`] reads.
    #[must_use]
    pub fn to_json(&self, spec: &Spec) -> Value {
        Value::Object(
            self.0
                .iter()
                .filter_map(|(key, value)| {
                    let arg = spec.arg_of_key(*key)?;
                    Some((arg.name.to_owned(), json_of_val(arg, value)))
                })
                .collect(),
        )
    }

    /// The arguments as one CBOR map, each under its number.
    ///
    /// An identifier is its 16 bytes; that of a track or a bus, where
    /// either may be given, has a byte before them: 1 a track, 2 a bus.
    /// A choice is its place in the list. A table is a list of lists.
    #[must_use]
    pub fn write(&self, spec: &Spec) -> Vec<u8> {
        let mut map = Map::new();
        for (key, value) in &self.0 {
            let channel = spec
                .arg_of_key(*key)
                .is_some_and(|arg| arg.kind == Type::Channel);
            match value {
                Val::Id(kind, id) if channel => {
                    let mut bytes = vec![channel_number(*kind).unwrap_or(0)];
                    bytes.extend_from_slice(&id.to_bytes());
                    map.bytes(*key, &bytes);
                }
                Val::Id(_, id) => {
                    map.bytes(*key, &id.to_bytes());
                }
                Val::Int(number) => {
                    map.i64(*key, *number);
                }
                Val::Bool(flag) => {
                    map.bool(*key, *flag);
                }
                Val::Text(text) => {
                    map.text(*key, text);
                }
                Val::Table(rows) => {
                    let rows: Vec<Vec<u8>> = rows
                        .iter()
                        .map(|row| {
                            let cells: Vec<Vec<u8>> =
                                row.iter().map(|cell| cbor::int(*cell)).collect();
                            cbor::array(&cells)
                        })
                        .collect();
                    map.item(*key, &cbor::array(&rows));
                }
            }
        }
        map.finish()
    }

    /// The arguments of `spec` from the decoder. A number the
    /// description does not have is skipped: it is of a later program.
    ///
    /// # Errors
    ///
    /// Bytes that are not the arguments of this command.
    pub fn read(spec: &Spec, decoder: &mut Decoder<'_>) -> Result<Self, Error> {
        let mut args = Vec::new();
        cbor::read_map(decoder, |key, decoder| {
            let Some(arg) = spec.arg_of_key(key) else {
                return Ok(false);
            };
            let at = decoder.position();
            let id = |bytes: &[u8]| {
                <[u8; 16]>::try_from(bytes)
                    .ok()
                    .and_then(|bytes| Id::from_bytes(bytes).ok())
                    .ok_or_else(|| Error::message("not an identifier made here").at(at))
            };
            let value = match arg.kind {
                Type::Id(kind) => Val::Id(kind, id(decoder.bytes()?)?),
                Type::Channel => {
                    let bytes = decoder.bytes()?;
                    let kind = match bytes.first() {
                        Some(1) => Kind::Track,
                        Some(2) => Kind::Bus,
                        _ => return Err(Error::message("neither a track nor a bus").at(at)),
                    };
                    Val::Id(kind, id(&bytes[1..])?)
                }
                Type::Int { .. } | Type::Choice(_) => Val::Int(decoder.i64()?),
                Type::Bool => Val::Bool(decoder.bool()?),
                Type::Text => Val::Text(decoder.str()?.to_owned()),
                Type::Table(_) => {
                    let mut rows = Vec::new();
                    for _ in 0..cbor::read_array(decoder)? {
                        let mut row = Vec::new();
                        for _ in 0..cbor::read_array(decoder)? {
                            row.push(decoder.i64()?);
                        }
                        rows.push(row);
                    }
                    Val::Table(rows)
                }
            };
            fits(arg, &value)
                .map_err(|_| Error::message("an argument beyond its limits").at(at))?;
            args.push((key, value));
            Ok(true)
        })?;
        Ok(Self(args))
    }

    fn get(&self, spec: &Spec, name: &str) -> Option<&Val> {
        let key = spec.arg(name)?.key;
        self.0
            .iter()
            .find(|(other, _)| *other == key)
            .map(|(_, value)| value)
    }

    /// The identifier given for `name`, if one was.
    #[must_use]
    pub fn id(&self, spec: &Spec, name: &str) -> Option<Id> {
        match self.get(spec, name) {
            Some(Val::Id(_, id)) => Some(*id),
            _ => None,
        }
    }

    /// The whole number given for `name`, if one was.
    #[must_use]
    pub fn int(&self, spec: &Spec, name: &str) -> Option<i64> {
        match self.get(spec, name) {
            Some(Val::Int(number)) => Some(*number),
            _ => None,
        }
    }

    /// The yes or no given for `name`, if one was.
    #[must_use]
    pub fn flag(&self, spec: &Spec, name: &str) -> Option<bool> {
        match self.get(spec, name) {
            Some(Val::Bool(flag)) => Some(*flag),
            _ => None,
        }
    }

    /// The text given for `name`, if one was.
    #[must_use]
    pub fn text(&self, spec: &Spec, name: &str) -> Option<&str> {
        match self.get(spec, name) {
            Some(Val::Text(text)) => Some(text),
            _ => None,
        }
    }

    /// The table given for `name`, if one was.
    #[must_use]
    pub fn table(&self, spec: &Spec, name: &str) -> Option<&[Vec<i64>]> {
        match self.get(spec, name) {
            Some(Val::Table(rows)) => Some(rows),
            _ => None,
        }
    }
}
