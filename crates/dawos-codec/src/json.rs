//! JSON, as much of it as the manifest of a project needs: objects,
//! arrays, strings, whole numbers, `true`, `false` and `null`.
//!
//! Numbers with a fraction or an exponent are refused when read and
//! cannot be written: nothing in a project is kept as a binary fraction
//! in text, where two programs may print it differently. Times are whole
//! ticks or whole nanoseconds, gains are whole thousandths of a decibel.
//!
//! An object keeps its members in the order they were given, and is
//! written in that order: the same value always gives the same bytes. A
//! name twice in one object is refused when read.
//!
//! Written by hand, a few hundred lines, instead of taking a crate for
//! it: see `docs/fasi/fase-2/dipendenze.md`.

use std::fmt::{self, Write};

/// How deep arrays and objects may be one inside the other.
pub const DEPTH_MAX: usize = 64;

/// A JSON value.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Value {
    /// `null`.
    Null,
    /// `true` or `false`.
    Bool(bool),
    /// A whole number.
    Int(i64),
    /// A text.
    Text(String),
    /// An array.
    Array(Vec<Value>),
    /// An object: names and values, in order.
    Object(Vec<(String, Value)>),
}

/// Why a text is not the JSON read here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct JsonError {
    /// The byte at which reading stopped, counted from zero.
    pub at: usize,
    /// What was wrong there.
    pub what: &'static str,
}

impl fmt::Display for JsonError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "at byte {}: {}", self.at, self.what)
    }
}

impl std::error::Error for JsonError {}

impl Value {
    /// The value of the member `name`, if this is an object that has it.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&Self> {
        match self {
            Self::Object(members) => members
                .iter()
                .find_map(|(member, value)| (member == name).then_some(value)),
            _ => None,
        }
    }

    /// The text, if this is one.
    #[must_use]
    pub fn as_text(&self) -> Option<&str> {
        match self {
            Self::Text(text) => Some(text),
            _ => None,
        }
    }

    /// The number, if this is one.
    #[must_use]
    pub const fn as_int(&self) -> Option<i64> {
        match self {
            Self::Int(number) => Some(*number),
            _ => None,
        }
    }

    /// The elements, if this is an array.
    #[must_use]
    pub fn as_array(&self) -> Option<&[Self]> {
        match self {
            Self::Array(elements) => Some(elements),
            _ => None,
        }
    }

    /// The text of this value: two spaces of indentation, one member or
    /// element per line, a newline at the end. A person can read it and
    /// a tool that compares texts shows what changed.
    #[must_use]
    pub fn to_text(&self) -> String {
        let mut text = String::new();
        self.write(&mut text, 0);
        text.push('\n');
        text
    }

    fn write(&self, text: &mut String, depth: usize) {
        match self {
            Self::Null => text.push_str("null"),
            Self::Bool(true) => text.push_str("true"),
            Self::Bool(false) => text.push_str("false"),
            Self::Int(number) => {
                // Writing to a String does not fail.
                let _ = write!(text, "{number}");
            }
            Self::Text(string) => write_text(text, string),
            Self::Array(elements) if elements.is_empty() => text.push_str("[]"),
            Self::Array(elements) => {
                text.push('[');
                for (index, element) in elements.iter().enumerate() {
                    text.push_str(if index == 0 { "\n" } else { ",\n" });
                    indent(text, depth + 1);
                    element.write(text, depth + 1);
                }
                text.push('\n');
                indent(text, depth);
                text.push(']');
            }
            Self::Object(members) if members.is_empty() => text.push_str("{}"),
            Self::Object(members) => {
                text.push('{');
                for (index, (name, value)) in members.iter().enumerate() {
                    text.push_str(if index == 0 { "\n" } else { ",\n" });
                    indent(text, depth + 1);
                    write_text(text, name);
                    text.push_str(": ");
                    value.write(text, depth + 1);
                }
                text.push('\n');
                indent(text, depth);
                text.push('}');
            }
        }
    }

    /// Read a text that is one JSON value and nothing else.
    ///
    /// # Errors
    ///
    /// A [`JsonError`] that says where reading stopped and why.
    pub fn parse(text: &str) -> Result<Self, JsonError> {
        let mut reader = Reader {
            bytes: text.as_bytes(),
            at: 0,
        };
        reader.blanks();
        let value = reader.value(0)?;
        reader.blanks();
        if reader.at == reader.bytes.len() {
            Ok(value)
        } else {
            Err(reader.error("something after the value"))
        }
    }
}

fn indent(text: &mut String, depth: usize) {
    for _ in 0..depth {
        text.push_str("  ");
    }
}

fn write_text(text: &mut String, string: &str) {
    text.push('"');
    for character in string.chars() {
        match character {
            '"' => text.push_str("\\\""),
            '\\' => text.push_str("\\\\"),
            '\n' => text.push_str("\\n"),
            '\r' => text.push_str("\\r"),
            '\t' => text.push_str("\\t"),
            control if u32::from(control) < 0x20 => {
                let _ = write!(text, "\\u{:04x}", u32::from(control));
            }
            other => text.push(other),
        }
    }
    text.push('"');
}

struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Reader<'_> {
    const fn error(&self, what: &'static str) -> JsonError {
        JsonError { at: self.at, what }
    }

    fn peek(&self) -> Option<u8> {
        self.bytes.get(self.at).copied()
    }

    fn blanks(&mut self) {
        while matches!(self.peek(), Some(b' ' | b'\n' | b'\r' | b'\t')) {
            self.at += 1;
        }
    }

    fn word(&mut self, word: &'static str, value: Value) -> Result<Value, JsonError> {
        if self.bytes[self.at..].starts_with(word.as_bytes()) {
            self.at += word.len();
            Ok(value)
        } else {
            Err(self.error("not a value"))
        }
    }

    fn value(&mut self, depth: usize) -> Result<Value, JsonError> {
        if depth > DEPTH_MAX {
            return Err(self.error("arrays and objects too deep one inside the other"));
        }
        match self.peek() {
            None => Err(self.error("the text ends where a value was expected")),
            Some(b'n') => self.word("null", Value::Null),
            Some(b't') => self.word("true", Value::Bool(true)),
            Some(b'f') => self.word("false", Value::Bool(false)),
            Some(b'"') => self.text().map(Value::Text),
            Some(b'-' | b'0'..=b'9') => self.number(),
            Some(b'[') => self.array(depth),
            Some(b'{') => self.object(depth),
            Some(_) => Err(self.error("not a value")),
        }
    }

    fn number(&mut self) -> Result<Value, JsonError> {
        let start = self.at;
        if self.peek() == Some(b'-') {
            self.at += 1;
        }
        let digits = self.at;
        while matches!(self.peek(), Some(b'0'..=b'9')) {
            self.at += 1;
        }
        if self.at == digits {
            return Err(self.error("a number has digits"));
        }
        if self.bytes[digits] == b'0' && self.at - digits > 1 {
            self.at = digits;
            return Err(self.error("a number does not begin with a zero it does not need"));
        }
        if matches!(self.peek(), Some(b'.' | b'e' | b'E')) {
            return Err(self.error("only whole numbers are read here"));
        }
        // The bytes are ASCII digits and a sign: they are text.
        let text = std::str::from_utf8(&self.bytes[start..self.at]).unwrap_or("");
        text.parse().map(Value::Int).map_err(|_| JsonError {
            at: start,
            what: "a number too large for 64 bits",
        })
    }

    fn hex4(&mut self) -> Result<u32, JsonError> {
        let digits = self
            .bytes
            .get(self.at..self.at + 4)
            .and_then(|four| std::str::from_utf8(four).ok())
            .filter(|four| four.bytes().all(|byte| byte.is_ascii_hexdigit()))
            .ok_or_else(|| self.error("\\u is followed by four hexadecimal digits"))?;
        self.at += 4;
        u32::from_str_radix(digits, 16)
            .map_err(|_| self.error("\\u is followed by four hexadecimal digits"))
    }

    fn escape(&mut self) -> Result<char, JsonError> {
        let escaped = self
            .peek()
            .ok_or_else(|| self.error("the text ends inside a string"))?;
        self.at += 1;
        Ok(match escaped {
            b'"' => '"',
            b'\\' => '\\',
            b'/' => '/',
            b'b' => '\u{8}',
            b'f' => '\u{c}',
            b'n' => '\n',
            b'r' => '\r',
            b't' => '\t',
            b'u' => {
                let first = self.hex4()?;
                let code = if (0xD800..0xDC00).contains(&first) {
                    // The first half of a character outside the first
                    // 65 536: the second half follows.
                    if !self.bytes[self.at..].starts_with(b"\\u") {
                        return Err(self.error("half a character: the second \\u is missing"));
                    }
                    self.at += 2;
                    let second = self.hex4()?;
                    if !(0xDC00..0xE000).contains(&second) {
                        return Err(
                            self.error("half a character: the second \\u is not its other half")
                        );
                    }
                    0x1_0000 + ((first - 0xD800) << 10) + (second - 0xDC00)
                } else {
                    first
                };
                char::from_u32(code)
                    .ok_or_else(|| self.error("half a character: a second half alone"))?
            }
            _ => {
                self.at -= 1;
                return Err(self.error("no such escape"));
            }
        })
    }

    fn text(&mut self) -> Result<String, JsonError> {
        // The opening quote.
        self.at += 1;
        let mut text = String::new();
        loop {
            let start = self.at;
            while let Some(byte) = self.peek() {
                if byte == b'"' || byte == b'\\' || byte < 0x20 {
                    break;
                }
                self.at += 1;
            }
            // The input was a &str and the piece ends before an ASCII
            // byte: it is whole characters.
            text.push_str(std::str::from_utf8(&self.bytes[start..self.at]).unwrap_or(""));
            match self.peek() {
                None => return Err(self.error("the text ends inside a string")),
                Some(b'"') => {
                    self.at += 1;
                    return Ok(text);
                }
                Some(b'\\') => {
                    self.at += 1;
                    text.push(self.escape()?);
                }
                Some(_) => {
                    return Err(self.error("a control character inside a string is written with \\"))
                }
            }
        }
    }

    fn array(&mut self, depth: usize) -> Result<Value, JsonError> {
        self.at += 1;
        let mut elements = Vec::new();
        self.blanks();
        if self.peek() == Some(b']') {
            self.at += 1;
            return Ok(Value::Array(elements));
        }
        loop {
            self.blanks();
            elements.push(self.value(depth + 1)?);
            self.blanks();
            match self.peek() {
                Some(b',') => self.at += 1,
                Some(b']') => {
                    self.at += 1;
                    return Ok(Value::Array(elements));
                }
                _ => {
                    return Err(self.error("after an element comes a comma or the end of the array"))
                }
            }
        }
    }

    fn object(&mut self, depth: usize) -> Result<Value, JsonError> {
        self.at += 1;
        let mut members: Vec<(String, Value)> = Vec::new();
        self.blanks();
        if self.peek() == Some(b'}') {
            self.at += 1;
            return Ok(Value::Object(members));
        }
        loop {
            self.blanks();
            if self.peek() != Some(b'"') {
                return Err(self.error("a member begins with its name in quotes"));
            }
            let name_at = self.at;
            let name = self.text()?;
            if members.iter().any(|(member, _)| *member == name) {
                return Err(JsonError {
                    at: name_at,
                    what: "the same name twice in one object",
                });
            }
            self.blanks();
            if self.peek() != Some(b':') {
                return Err(self.error("after the name of a member comes a colon"));
            }
            self.at += 1;
            self.blanks();
            let value = self.value(depth + 1)?;
            members.push((name, value));
            self.blanks();
            match self.peek() {
                Some(b',') => self.at += 1,
                Some(b'}') => {
                    self.at += 1;
                    return Ok(Value::Object(members));
                }
                _ => {
                    return Err(self.error("after a member comes a comma or the end of the object"))
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn object(members: &[(&str, Value)]) -> Value {
        Value::Object(
            members
                .iter()
                .map(|(name, value)| ((*name).to_owned(), value.clone()))
                .collect(),
        )
    }

    #[test]
    fn a_value_is_written_the_same_way_every_time_and_reads_back() {
        let value = object(&[
            ("format", Value::Int(1)),
            (
                "name",
                Value::Text("Brano \"uno\"\n\tè qui \u{1F3B9} \u{1}".to_owned()),
            ),
            (
                "tracks",
                Value::Array(vec![
                    Value::Int(-5),
                    Value::Null,
                    Value::Bool(true),
                    Value::Bool(false),
                ]),
            ),
            ("empty", object(&[])),
            ("none", Value::Array(Vec::new())),
            (
                "limits",
                Value::Array(vec![Value::Int(i64::MAX), Value::Int(i64::MIN)]),
            ),
        ]);
        let text = value.to_text();
        assert_eq!(
            text,
            "{\n  \"format\": 1,\n  \"name\": \"Brano \\\"uno\\\"\\n\\tè qui \u{1F3B9} \\u0001\",\n  \"tracks\": [\n    -5,\n    null,\n    true,\n    false\n  ],\n  \"empty\": {},\n  \"none\": [],\n  \"limits\": [\n    9223372036854775807,\n    -9223372036854775808\n  ]\n}\n"
        );
        assert_eq!(Value::parse(&text), Ok(value.clone()));
        assert_eq!(value.to_text(), text);
        assert_eq!(value.get("format").and_then(Value::as_int), Some(1));
        assert_eq!(
            value
                .get("tracks")
                .and_then(Value::as_array)
                .map(<[Value]>::len),
            Some(4)
        );
        assert_eq!(value.get("absent"), None);
    }

    #[test]
    fn what_another_program_wrote_is_read() {
        let text =
            " {\"a\" : [ 1 ,2 ],\r\n\t\"b\":\"\\u00e8\\ud83c\\udfb9\\/\\b\\f\" , \"c\":-0 } ";
        assert_eq!(
            Value::parse(text),
            Ok(object(&[
                ("a", Value::Array(vec![Value::Int(1), Value::Int(2)])),
                ("b", Value::Text("è\u{1F3B9}/\u{8}\u{c}".to_owned())),
                ("c", Value::Int(0)),
            ]))
        );
    }

    #[test]
    fn what_is_not_read_here_is_refused_with_the_place() {
        for (text, at, what) in [
            ("", 0, "the text ends where a value was expected"),
            ("1.5", 1, "only whole numbers are read here"),
            ("1e3", 1, "only whole numbers are read here"),
            (
                "01",
                0,
                "a number does not begin with a zero it does not need",
            ),
            ("-", 1, "a number has digits"),
            ("9223372036854775808", 0, "a number too large for 64 bits"),
            ("nul", 0, "not a value"),
            ("[1,]", 3, "not a value"),
            (
                "[1 2]",
                3,
                "after an element comes a comma or the end of the array",
            ),
            ("{\"a\":1,\"a\":2}", 7, "the same name twice in one object"),
            ("{a:1}", 1, "a member begins with its name in quotes"),
            ("{\"a\" 1}", 5, "after the name of a member comes a colon"),
            ("\"abc", 4, "the text ends inside a string"),
            (
                "\"a\nb\"",
                2,
                "a control character inside a string is written with \\",
            ),
            ("\"\\x\"", 2, "no such escape"),
            ("\"\\u12\"", 3, "\\u is followed by four hexadecimal digits"),
            (
                "\"\\ud83c\"",
                7,
                "half a character: the second \\u is missing",
            ),
            (
                "\"\\ud83c\\u0041\"",
                13,
                "half a character: the second \\u is not its other half",
            ),
            ("\"\\udfb9\"", 7, "half a character: a second half alone"),
            ("1 2", 2, "something after the value"),
        ] {
            assert_eq!(Value::parse(text), Err(JsonError { at, what }), "{text:?}");
        }
    }

    #[test]
    fn depth_has_a_limit() {
        let deep = |depth: usize| format!("{}{}", "[".repeat(depth), "]".repeat(depth));
        assert!(Value::parse(&deep(DEPTH_MAX + 1)).is_ok());
        assert_eq!(
            Value::parse(&deep(DEPTH_MAX + 2)).map_err(|error| error.what),
            Err("arrays and objects too deep one inside the other")
        );
        // Far deeper than the stack of a thread would bear without it.
        assert!(Value::parse(&"[".repeat(1_000_000)).is_err());
    }
}
