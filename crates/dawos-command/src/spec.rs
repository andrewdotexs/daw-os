//! The list of the commands and of their arguments.
//!
//! Everything that needs to know what a command takes reads it here:
//! the check of what a client sends, the encoding in the journal (the
//! `key` of an argument is its number there, given once and never used
//! for another), the rendering in JSON (its `name`), and the document
//! `docs/fasi/fase-2/comandi.md`, which a test compares with this list.
//!
//! Places in time (`at`) are whole numbers on the clock of the track or
//! of the bus they are on: ticks when it is musical, samples of the
//! project when it is absolute. Gains are thousandths of a decibel.

use dawos_codec::id::Kind;

/// What an argument is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Type {
    /// The identifier of something of this kind.
    Id(Kind),
    /// The identifier of a track or of a bus.
    Channel,
    /// A whole number between two, both allowed.
    Int {
        /// The least.
        min: i64,
        /// The most.
        max: i64,
    },
    /// Yes or no.
    Bool,
    /// A text.
    Text,
    /// One of these words. In the journal, its place in the list.
    Choice(&'static [&'static str]),
    /// Rows of this many whole numbers each.
    Table(usize),
}

/// One argument of a command.
#[derive(Clone, Copy, Debug)]
pub struct Arg {
    /// Its number in the journal.
    pub key: u32,
    /// Its name in JSON.
    pub name: &'static str,
    /// What it is.
    pub kind: Type,
    /// Whether the command cannot do without it.
    pub needed: bool,
    /// What it means, in a line.
    pub about: &'static str,
}

/// One command.
#[derive(Clone, Copy, Debug)]
pub struct Spec {
    /// Its name: a namespace, a dot, a verb.
    pub name: &'static str,
    /// What it does, in a line.
    pub about: &'static str,
    /// Its arguments, in ascending order of number.
    pub args: &'static [Arg],
    /// What it makes, if it makes something: the answer carries the
    /// identifier.
    pub makes: Option<Kind>,
}

impl Spec {
    /// The argument with this name.
    #[must_use]
    pub fn arg(&self, name: &str) -> Option<&'static Arg> {
        self.args.iter().find(|arg| arg.name == name)
    }

    /// The argument with this number.
    #[must_use]
    pub fn arg_of_key(&self, key: u32) -> Option<&'static Arg> {
        self.args.iter().find(|arg| arg.key == key)
    }
}

const fn need(key: u32, name: &'static str, kind: Type, about: &'static str) -> Arg {
    Arg {
        key,
        name,
        kind,
        needed: true,
        about,
    }
}

const fn may(key: u32, name: &'static str, kind: Type, about: &'static str) -> Arg {
    Arg {
        key,
        name,
        kind,
        needed: false,
        about,
    }
}

const fn spec(
    name: &'static str,
    about: &'static str,
    args: &'static [Arg],
    makes: Option<Kind>,
) -> Spec {
    Spec {
        name,
        about,
        args,
        makes,
    }
}

const TRACK: Type = Type::Id(Kind::Track);
const BUS: Type = Type::Id(Kind::Bus);
const NODE: Type = Type::Id(Kind::Node);
const CLIP: Type = Type::Id(Kind::Clip);
const RESOURCE: Type = Type::Id(Kind::Resource);
const NUMBER: Type = Type::Int {
    min: i64::MIN,
    max: i64::MAX,
};
const COUNT: Type = Type::Int {
    min: 0,
    max: i64::MAX,
};
const INDEX: Type = Type::Int {
    min: 0,
    max: 65_535,
};
const GAIN: Type = Type::Int {
    min: -144_000,
    max: 24_000,
};
const PAN: Type = Type::Int {
    min: -1000,
    max: 1000,
};
const CHANNELS: Type = Type::Int { min: 1, max: 2 };
const PORT: Type = Type::Int { min: 1, max: 256 };
const PARAM: Type = Type::Int {
    min: 0,
    max: 0xFFFF_FFFF,
};
/// The clocks a track or a bus can be on.
pub const BASES: &[&str] = &["musical", "absolute"];
/// What a track can carry.
pub const CONTENTS: &[&str] = &["audio", "midi"];
/// Where a track can take what it records.
pub const SOURCES: &[&str] = &["none", "hardware", "midi"];
/// Where a track or a bus can send what it makes.
pub const SINKS: &[&str] = &["none", "bus", "hardware"];
/// What a curve can move.
pub const TARGETS: &[&str] = &["gain", "pan", "mute", "param"];
/// How the samples of a file of sound can be written.
pub const FORMATS: &[&str] = &["int16", "int24", "float32"];

const STRIP: [Arg; 3] = [
    may(2, "gain", GAIN, "gain, in thousandths of a decibel"),
    may(3, "pan", PAN, "pan, from -1000 (left) to 1000 (right)"),
    may(4, "muted", Type::Bool, "whether it is silent"),
];

const TARGET: [Arg; 3] = [
    need(2, "target", Type::Choice(TARGETS), "what the curve moves"),
    may(3, "node", NODE, "the node, when the target is a parameter"),
    may(4, "param", PARAM, "the number of the parameter"),
];

/// Every command, in the order of the document.
pub static COMMANDS: &[Spec] = &[
    spec(
        "project.rename",
        "give the project another name",
        &[need(1, "name", Type::Text, "the new name")],
        None,
    ),
    spec(
        "track.add",
        "add a track",
        &[
            need(1, "name", Type::Text, "its name"),
            may(
                2,
                "content",
                Type::Choice(CONTENTS),
                "what it carries; audio when absent",
            ),
            may(3, "channels", CHANNELS, "1 or 2; 2 when absent"),
            may(
                4,
                "base",
                Type::Choice(BASES),
                "its clock; musical when absent",
            ),
            may(
                5,
                "at",
                INDEX,
                "its place among the tracks, from 0; the last when absent",
            ),
        ],
        Some(Kind::Track),
    ),
    spec(
        "track.remove",
        "take a track away, with its clips",
        &[need(1, "track", TRACK, "the track")],
        None,
    ),
    spec(
        "track.rename",
        "give a track another name",
        &[
            need(1, "track", TRACK, "the track"),
            need(2, "name", Type::Text, "the new name"),
        ],
        None,
    ),
    spec(
        "track.move",
        "put a track at another place among the tracks",
        &[
            need(1, "track", TRACK, "the track"),
            need(2, "to", INDEX, "the place, from 0"),
        ],
        None,
    ),
    spec(
        "track.strip",
        "set gain, pan and mute of a track; what is absent stays",
        &[
            need(1, "track", TRACK, "the track"),
            STRIP[0],
            STRIP[1],
            STRIP[2],
        ],
        None,
    ),
    spec(
        "track.arm",
        "arm a track for recording, or disarm it",
        &[
            need(1, "track", TRACK, "the track"),
            need(2, "armed", Type::Bool, "whether it records"),
        ],
        None,
    ),
    spec(
        "track.live",
        "put a track on the live path, or take it off",
        &[
            need(1, "track", TRACK, "the track"),
            need(2, "live", Type::Bool, "whether it is played now"),
        ],
        None,
    ),
    spec(
        "track.input",
        "say where a track takes what it records",
        &[
            need(1, "track", TRACK, "the track"),
            need(2, "source", Type::Choice(SOURCES), "what kind of input"),
            may(
                3,
                "first",
                PORT,
                "hardware: the first channel of the sound card, from 1",
            ),
            may(
                4,
                "port",
                INDEX,
                "midi: the port, by its number in the list of the session",
            ),
            may(
                5,
                "channel",
                Type::Int { min: 1, max: 16 },
                "midi: one channel; all when absent",
            ),
        ],
        None,
    ),
    spec(
        "track.base",
        "put a track on the other clock; its clips and curves stay where they sound",
        &[
            need(1, "track", TRACK, "the track"),
            need(2, "base", Type::Choice(BASES), "the clock"),
        ],
        None,
    ),
    spec(
        "bus.add",
        "add a bus",
        &[
            need(1, "name", Type::Text, "its name"),
            may(3, "channels", CHANNELS, "1 or 2; 2 when absent"),
            may(
                4,
                "base",
                Type::Choice(BASES),
                "its clock; musical when absent",
            ),
            may(
                5,
                "at",
                INDEX,
                "its place among the buses, from 0; the last when absent",
            ),
            may(
                6,
                "assistant",
                Type::Bool,
                "the bus of the metronome: it sends to no bus",
            ),
        ],
        Some(Kind::Bus),
    ),
    spec(
        "bus.remove",
        "take a bus away; what went to it goes nowhere",
        &[need(1, "bus", BUS, "the bus")],
        None,
    ),
    spec(
        "bus.rename",
        "give a bus another name",
        &[
            need(1, "bus", BUS, "the bus"),
            need(2, "name", Type::Text, "the new name"),
        ],
        None,
    ),
    spec(
        "bus.move",
        "put a bus at another place among the buses",
        &[
            need(1, "bus", BUS, "the bus"),
            need(2, "to", INDEX, "the place, from 0"),
        ],
        None,
    ),
    spec(
        "bus.strip",
        "set gain, pan and mute of a bus; what is absent stays",
        &[need(1, "bus", BUS, "the bus"), STRIP[0], STRIP[1], STRIP[2]],
        None,
    ),
    spec(
        "route.output",
        "say where a track or a bus sends what it makes",
        &[
            need(1, "from", Type::Channel, "the track or the bus"),
            need(2, "to", Type::Choice(SINKS), "what kind of output"),
            may(3, "bus", BUS, "bus: which one"),
            may(
                4,
                "first",
                PORT,
                "hardware: the first channel of the sound card, from 1",
            ),
        ],
        None,
    ),
    spec(
        "route.send",
        "add a send to a bus, or change the one that is there",
        &[
            need(1, "from", Type::Channel, "the track or the bus"),
            need(2, "to", BUS, "the bus it sends to"),
            may(
                3,
                "gain",
                GAIN,
                "its gain; as it is, or 0 for a new one, when absent",
            ),
            may(
                4,
                "pre",
                Type::Bool,
                "taken before the fader; as it is, or no, when absent",
            ),
        ],
        None,
    ),
    spec(
        "route.unsend",
        "take a send away",
        &[
            need(1, "from", Type::Channel, "the track or the bus"),
            need(2, "to", BUS, "the bus it sends to"),
        ],
        None,
    ),
    spec(
        "node.add",
        "add a node to the chain of a track or of a bus",
        &[
            need(1, "on", Type::Channel, "the track or the bus"),
            need(2, "kind", Type::Text, "the name of the native node"),
            may(
                3,
                "at",
                INDEX,
                "its place in the chain, from 0; the last when absent",
            ),
            may(
                4,
                "delay",
                PARAM,
                "the delay it declares, in samples; 0 when absent",
            ),
        ],
        Some(Kind::Node),
    ),
    spec(
        "node.remove",
        "take a node away, with the curves that move it",
        &[need(1, "node", NODE, "the node")],
        None,
    ),
    spec(
        "node.move",
        "put a node at another place in its chain",
        &[
            need(1, "node", NODE, "the node"),
            need(2, "to", INDEX, "the place, from 0"),
        ],
        None,
    ),
    spec(
        "node.param",
        "set a parameter of a node, or put it back as the node has it",
        &[
            need(1, "node", NODE, "the node"),
            need(2, "param", PARAM, "the number of the parameter"),
            may(
                3,
                "value",
                NUMBER,
                "its value; back to that of the node when absent",
            ),
        ],
        None,
    ),
    spec(
        "node.bypass",
        "let the sound go past a node, or through it again",
        &[
            need(1, "node", NODE, "the node"),
            need(2, "bypassed", Type::Bool, "whether the sound goes past it"),
        ],
        None,
    ),
    spec(
        "curve.set",
        "give a track or a bus a curve of automation, in the place of the one it has",
        &[
            need(1, "on", Type::Channel, "the track or the bus"),
            TARGET[0],
            TARGET[1],
            TARGET[2],
            need(
                5,
                "points",
                Type::Table(3),
                "rows of: place, value, shape (0 step, 1 line)",
            ),
        ],
        None,
    ),
    spec(
        "curve.clear",
        "take a curve away",
        &[
            need(1, "on", Type::Channel, "the track or the bus"),
            TARGET[0],
            TARGET[1],
            TARGET[2],
        ],
        None,
    ),
    spec(
        "resource.add",
        "say that a file is of the project",
        &[
            need(1, "media", Type::Choice(CONTENTS), "what it is"),
            need(2, "length", COUNT, "frames for sound, ticks for MIDI"),
            may(3, "rate", COUNT, "audio: frames per second of the file"),
            may(
                4,
                "channels",
                Type::Int { min: 1, max: 255 },
                "audio: channels of the file",
            ),
            may(
                5,
                "format",
                Type::Choice(FORMATS),
                "audio: how its samples are written",
            ),
            may(
                6,
                "hash",
                Type::Text,
                "the BLAKE3 hash of the file: 64 hexadecimal digits",
            ),
        ],
        Some(Kind::Resource),
    ),
    spec(
        "resource.remove",
        "say that a file is no longer of the project; the file stays",
        &[need(1, "resource", RESOURCE, "the resource")],
        None,
    ),
    spec(
        "clip.add",
        "put a piece of a resource on a track",
        &[
            need(1, "track", TRACK, "the track"),
            need(2, "resource", RESOURCE, "the resource"),
            need(3, "at", COUNT, "where it starts, on the clock of the track"),
            may(
                4,
                "offset",
                COUNT,
                "where in the resource it starts; 0 when absent",
            ),
            may(
                5,
                "length",
                COUNT,
                "how much of the resource; to its end when absent",
            ),
            may(6, "gain", GAIN, "its gain; 0 when absent"),
            may(
                7,
                "fade_in",
                COUNT,
                "length of the fade at its start; 0 when absent",
            ),
            may(
                8,
                "fade_out",
                COUNT,
                "length of the fade at its end; 0 when absent",
            ),
            may(9, "muted", Type::Bool, "whether it is silent"),
        ],
        Some(Kind::Clip),
    ),
    spec(
        "clip.remove",
        "take a clip away; its resource stays",
        &[need(1, "clip", CLIP, "the clip")],
        None,
    ),
    spec(
        "clip.move",
        "put a clip at another place, or on another track of the same clock",
        &[
            need(1, "clip", CLIP, "the clip"),
            may(2, "at", COUNT, "where it starts; where it is when absent"),
            may(3, "track", TRACK, "the track; the one it is on when absent"),
        ],
        None,
    ),
    spec(
        "clip.trim",
        "change which piece of its resource a clip plays; what is absent stays",
        &[
            need(1, "clip", CLIP, "the clip"),
            may(2, "at", COUNT, "where it starts, on the clock of the track"),
            may(3, "offset", COUNT, "where in the resource it starts"),
            may(4, "length", COUNT, "how much of the resource"),
        ],
        None,
    ),
    spec(
        "clip.gain",
        "set the gain of a clip",
        &[
            need(1, "clip", CLIP, "the clip"),
            need(2, "gain", GAIN, "its gain"),
        ],
        None,
    ),
    spec(
        "clip.fade",
        "set the fades of a clip; what is absent stays",
        &[
            need(1, "clip", CLIP, "the clip"),
            may(2, "fade_in", COUNT, "length of the fade at its start"),
            may(3, "fade_out", COUNT, "length of the fade at its end"),
        ],
        None,
    ),
    spec(
        "clip.mute",
        "make a clip silent, or sound again",
        &[
            need(1, "clip", CLIP, "the clip"),
            need(2, "muted", Type::Bool, "whether it is silent"),
        ],
        None,
    ),
    spec(
        "clip.split",
        "cut a clip in two; the answer names the second",
        &[
            need(1, "clip", CLIP, "the clip"),
            need(
                2,
                "at",
                COUNT,
                "where, on the clock of the track: inside the clip",
            ),
        ],
        Some(Kind::Clip),
    ),
    spec(
        "tempo.set",
        "set the tempo from a tick on",
        &[
            need(1, "at", COUNT, "the tick"),
            may(2, "ns_per_quarter", COUNT, "nanoseconds per quarter note"),
            may(
                3,
                "millibpm",
                COUNT,
                "or: thousandths of a quarter note per minute",
            ),
        ],
        None,
    ),
    spec(
        "tempo.remove",
        "take a change of tempo away; not the one at tick 0",
        &[need(1, "at", COUNT, "the tick")],
        None,
    ),
    spec(
        "meter.set",
        "set the metre from a tick on, where a bar begins",
        &[
            need(1, "at", COUNT, "the tick"),
            need(2, "beats", Type::Int { min: 1, max: 64 }, "beats in a bar"),
            need(
                3,
                "unit",
                Type::Int { min: 1, max: 64 },
                "the note that is a beat: 4 a quarter",
            ),
        ],
        None,
    ),
    spec(
        "meter.remove",
        "take a change of metre away; not the one at tick 0",
        &[need(1, "at", COUNT, "the tick")],
        None,
    ),
    spec(
        "history.undo",
        "undo the last change that is not undone",
        &[],
        None,
    ),
    spec("history.redo", "do again the last change undone", &[], None),
    spec(
        "history.mark",
        "leave a named mark in the history",
        &[need(1, "name", Type::Text, "the name of the mark")],
        None,
    ),
    spec(
        "txn.begin",
        "open a transaction: the commands that name it are one change",
        &[],
        Some(Kind::Transaction),
    ),
    spec(
        "txn.commit",
        "close the transaction and keep what it did",
        &[],
        None,
    ),
    spec(
        "txn.abort",
        "close the transaction and keep nothing",
        &[],
        None,
    ),
];

/// The command with this name.
#[must_use]
pub fn find(name: &str) -> Option<&'static Spec> {
    COMMANDS.iter().find(|spec| spec.name == name)
}
