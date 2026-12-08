//! What a project is made of (design P2.1, section 4; decision D-15).
//!
//! A [`Project`] is a value. It is never changed where it is: a change
//! makes a new project that **shares with the old one everything that
//! did not change**. Tracks, buses and resources are held through
//! shared pointers: to copy a project is to copy a few lists of
//! pointers, and to change one track is to copy that track alone
//! ([`Project::track_mut`]). The project before the change is still
//! there, whole, for whoever holds it: a transaction that is given up,
//! the undo, a reader that is half way through.
//!
//! Nothing here is a fraction: gains are thousandths of a decibel, pans
//! thousandths of the way to one side, times are ticks or samples.
//!
//! The fields are public and a change may leave them saying something
//! impossible; [`Project::check`] says whether a project is one that
//! may exist, and what is wrong if not. The commands (step P2.2d) are
//! the only ones that change a project, and they check.

use std::collections::BTreeSet;
use std::fmt;
use std::sync::Arc;

use dawos_codec::id::Id;

use crate::time::{MeterMap, TempoMap, RATES};

/// The longest name, in bytes.
pub const NAME_BYTES_MAX: usize = 255;

/// The loudest a gain may be, in thousandths of a decibel: +24 dB.
pub const GAIN_MDB_MAX: i32 = 24_000;

/// The gain that is silence, and the softest one: -144 dB, below the
/// last bit of 24.
pub const GAIN_MDB_MIN: i32 = -144_000;

/// As far as a pan goes to one side, in thousandths.
pub const PAN_MAX: i16 = 1000;

/// The channels of the sound card are counted from 1 to this.
pub const HARDWARE_CHANNELS_MAX: u16 = 256;

/// Which clock the things on a track or a bus are tied to (ADR 0030).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TimeBase {
    /// To ticks: they move when the tempo changes.
    Musical,
    /// To samples: they stay where they are.
    Absolute,
}

/// A place in the song, on one of the two clocks.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Position {
    /// So many ticks from the start (zero or more).
    Ticks(i64),
    /// So many samples from the start.
    Samples(u64),
}

impl Position {
    /// The clock it is on.
    #[must_use]
    pub const fn base(self) -> TimeBase {
        match self {
            Self::Ticks(_) => TimeBase::Musical,
            Self::Samples(_) => TimeBase::Absolute,
        }
    }

    /// The sample it falls in, with this tempo.
    #[must_use]
    pub fn sample(self, tempo: &TempoMap) -> Option<u64> {
        match self {
            Self::Ticks(tick) => tempo.sample_of(tick),
            Self::Samples(sample) => Some(sample),
        }
    }

    /// The same place on the other clock, with this tempo.
    #[must_use]
    pub fn on(self, base: TimeBase, tempo: &TempoMap) -> Option<Self> {
        match (self, base) {
            (Self::Ticks(_), TimeBase::Musical) | (Self::Samples(_), TimeBase::Absolute) => {
                Some(self)
            }
            (Self::Ticks(tick), TimeBase::Absolute) => tempo.sample_of(tick).map(Self::Samples),
            (Self::Samples(sample), TimeBase::Musical) => tempo.tick_of(sample).map(Self::Ticks),
        }
    }
}

/// What a track carries.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Content {
    /// Sound.
    Audio,
    /// Notes and controls.
    Midi,
}

/// Where a track takes what it records.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Input {
    /// From the sound card: as many channels as the track has, from
    /// this one (counted from 1).
    Hardware {
        /// The first channel.
        first: u16,
    },
    /// From a MIDI port, by its number in the list of the session.
    Midi {
        /// The port.
        port: u16,
        /// One channel of it, 1 to 16; all of them when `None`.
        channel: Option<u8>,
    },
}

/// Where a track or a bus sends what it makes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Output {
    /// Nowhere.
    None,
    /// To a bus.
    Bus(Id),
    /// To the sound card: as many channels as the sender has, from this
    /// one (counted from 1).
    Hardware {
        /// The first channel.
        first: u16,
    },
}

/// Level, place between left and right, and silence: the end of every
/// track and bus. By default: no gain, centre, sounding.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Strip {
    /// The gain, in thousandths of a decibel.
    pub gain_mdb: i32,
    /// The pan, in thousandths: -1000 all left, 0 centre, 1000 all
    /// right.
    pub pan: i16,
    /// Silenced.
    pub muted: bool,
}

/// A copy of the signal sent to a bus besides the output.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Send {
    /// The bus.
    pub to: Id,
    /// The gain of the copy, in thousandths of a decibel.
    pub gain_mdb: i32,
    /// Taken before the strip (`true`) or after it.
    pub pre: bool,
}

/// A node of the chain of a track or a bus: one of those the engine
/// has built in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Node {
    /// Its identifier.
    pub id: Id,
    /// Which node it is, by the name the engine knows it by.
    pub kind: String,
    /// Its parameters: number and value, in ascending order of number.
    /// What a number and a value mean is the kind's to say.
    pub params: Vec<(u32, i64)>,
    /// By how many samples it says it delays what goes through it.
    pub delay: u32,
    /// Left out of the chain: the signal goes past it.
    pub bypassed: bool,
}

/// What a curve of automation moves.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Target {
    /// The gain of the strip.
    Gain,
    /// The pan of the strip.
    Pan,
    /// The silence of the strip: 0 or 1.
    Mute,
    /// A parameter of a node of the chain.
    Node {
        /// The node.
        node: Id,
        /// The number of the parameter.
        param: u32,
    },
}

/// How a curve goes from a point to the next.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// It stays, and jumps at the next point.
    Step,
    /// In a straight line.
    Linear,
}

/// A point of a curve.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CurvePoint {
    /// Where.
    pub at: Position,
    /// The value there.
    pub value: i64,
    /// How the curve goes from here to the next point.
    pub shape: Shape,
}

/// The automation of one thing: its value along the song.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Curve {
    /// What it moves.
    pub target: Target,
    /// Its points, in ascending order of place, each place once.
    pub points: Vec<CurvePoint>,
}

/// A piece of a resource placed on a track.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Clip {
    /// Its identifier.
    pub id: Id,
    /// The resource it plays.
    pub resource: Id,
    /// Where it starts, on the clock of its track.
    pub at: Position,
    /// Where in the resource it starts: samples of the resource for
    /// sound, ticks for MIDI.
    pub offset: u64,
    /// How long it is, in the same unit. More than zero.
    pub length: u64,
    /// Its gain, in thousandths of a decibel.
    pub gain_mdb: i32,
    /// The length of the fade at its start, in the unit of `length`.
    pub fade_in: u64,
    /// The length of the fade at its end.
    pub fade_out: u64,
    /// Silenced.
    pub muted: bool,
}

/// How the samples of a file of sound are written.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SampleFormat {
    /// Whole numbers of 16 bits.
    Int16,
    /// Whole numbers of 24 bits.
    Int24,
    /// Floating point of 32 bits.
    Float32,
}

/// What a resource is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Media {
    /// A file of sound; its length is in frames.
    Audio {
        /// Frames per second of the file.
        rate: u32,
        /// Channels of the file.
        channels: u8,
        /// How its samples are written.
        format: SampleFormat,
    },
    /// A file of MIDI; its length is in ticks.
    Midi,
}

/// What is known of a resource that was recorded here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Take {
    /// The sample of the song at which its first frame was played or
    /// heard, the delays of the way in already taken off.
    pub at: u64,
    /// The track it was recorded on.
    pub track: Id,
}

/// A file of the project: it is written once and never changed. Its
/// name is its identifier (`audio/res_….wav`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Resource {
    /// Its identifier.
    pub id: Id,
    /// What it is.
    pub media: Media,
    /// How long it is: frames for sound, ticks for MIDI.
    pub length: u64,
    /// The BLAKE3 hash of the file, when it has been reckoned: not
    /// while it is being recorded.
    pub hash: Option<[u8; 32]>,
    /// If it was recorded here, when and where.
    pub take: Option<Take>,
}

/// A track.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Track {
    /// Its identifier.
    pub id: Id,
    /// Its name.
    pub name: String,
    /// What it carries.
    pub content: Content,
    /// Its channels: 1 or 2.
    pub channels: u8,
    /// The clock its clips and curves are tied to.
    pub base: TimeBase,
    /// Where it records from.
    pub input: Option<Input>,
    /// Where it sends its sound.
    pub output: Output,
    /// Ready to record.
    pub armed: bool,
    /// Reckoned on the live CPUs (`true`) or ahead of time.
    pub live: bool,
    /// Its level, pan and silence.
    pub strip: Strip,
    /// Its sends, at most one to a bus.
    pub sends: Vec<Send>,
    /// Its chain of nodes, in the order the signal goes through them.
    pub nodes: Vec<Node>,
    /// Its clips, in ascending order of place and then of identifier.
    pub clips: Vec<Clip>,
    /// Its automation, in ascending order of target, each once.
    pub curves: Vec<Curve>,
}

/// A bus: where signals meet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bus {
    /// Its identifier.
    pub id: Id,
    /// Its name.
    pub name: String,
    /// Its channels: 1 or 2.
    pub channels: u8,
    /// The clock its curves are tied to.
    pub base: TimeBase,
    /// Where it sends its sound.
    pub output: Output,
    /// The bus of the assistant (the metronome): it goes to the sound
    /// card only, never into another bus (requirement S-07).
    pub assistant: bool,
    /// Its level, pan and silence.
    pub strip: Strip,
    /// Its sends, at most one to a bus.
    pub sends: Vec<Send>,
    /// Its chain of nodes.
    pub nodes: Vec<Node>,
    /// Its automation.
    pub curves: Vec<Curve>,
}

/// A project.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Project {
    /// Its identifier.
    pub id: Id,
    /// Its name.
    pub name: String,
    /// The tempo along the song; it carries the rate of the project.
    pub tempo: Arc<TempoMap>,
    /// The metre along the song.
    pub meter: Arc<MeterMap>,
    /// The tracks, in the order they are shown.
    pub tracks: Vec<Arc<Track>>,
    /// The buses, in the order they are shown.
    pub buses: Vec<Arc<Bus>>,
    /// The resources, in ascending order of identifier: the order they
    /// were made in.
    pub resources: Vec<Arc<Resource>>,
}

/// Why a project is not one that may exist.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Fault {
    /// A name is empty, too long, or has a control character in it.
    Name(Id),
    /// Two things have the same identifier.
    Twice(Id),
    /// Channels that are not 1 or 2.
    Channels(Id),
    /// A gain or a pan beyond its limits.
    Level(Id),
    /// A channel of the sound card that is not 1 to 256, or of MIDI
    /// that is not 1 to 16; or an input that is not of what the track
    /// carries.
    Port(Id),
    /// An output or a send to a bus that is not there, twice to the
    /// same bus, or of a bus to itself.
    NoBus {
        /// Who sends.
        from: Id,
        /// The bus.
        to: Id,
    },
    /// Buses that send into one another in a ring.
    Ring(Id),
    /// The bus of the assistant sends into another bus.
    Assistant(Id),
    /// A node without a kind, or with parameters out of order.
    Node(Id),
    /// A clip of a resource that is not there.
    NoResource {
        /// The clip.
        clip: Id,
        /// The resource.
        resource: Id,
    },
    /// A clip of sound on a track of MIDI, or the other way.
    Content(Id),
    /// A clip or a point of a curve on the clock that is not the one of
    /// its track; a track of MIDI that is not on the musical clock; a
    /// tick before zero.
    Clock(Id),
    /// A clip of no length, that goes beyond the end of its resource,
    /// or whose fades are longer than itself.
    Extent(Id),
    /// Clips or resources out of order.
    Order(Id),
    /// A curve for a node that is not in the chain, twice for the same
    /// thing, with points out of order, or with a value its target
    /// cannot have.
    Curve(Id),
    /// A resource of sound at a rate no file has, without channels, or
    /// with a take on a track that is not there.
    Resource(Id),
}

impl fmt::Display for Fault {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (what, id) = match self {
            Self::Name(id) => ("a name is 1 to 255 bytes without control characters", id),
            Self::Twice(id) => ("the same identifier twice", id),
            Self::Channels(id) => ("channels are 1 or 2", id),
            Self::Level(id) => ("a gain is -144 to +24 dB, a pan -1000 to 1000", id),
            Self::Port(id) => (
                "an input or an output that does not exist or does not suit",
                id,
            ),
            Self::NoBus { from, .. } => ("a bus that is not there, twice, or itself", from),
            Self::Ring(id) => ("buses that send into one another in a ring", id),
            Self::Assistant(id) => ("the bus of the assistant goes to the sound card only", id),
            Self::Node(id) => ("a node has a kind, and parameters in ascending order", id),
            Self::NoResource { clip, .. } => ("a clip of a resource that is not there", clip),
            Self::Content(id) => ("a clip of what its track does not carry", id),
            Self::Clock(id) => ("a place on the wrong clock, or before the start", id),
            Self::Extent(id) => ("a clip of no length, beyond its resource, or all fades", id),
            Self::Order(id) => ("out of order", id),
            Self::Curve(id) => ("a curve that moves nothing, or not in order", id),
            Self::Resource(id) => ("a resource that cannot be", id),
        };
        write!(f, "{what} ({id:?})")
    }
}

impl std::error::Error for Fault {}

fn name_is_good(name: &str) -> bool {
    !name.is_empty() && name.len() <= NAME_BYTES_MAX && !name.chars().any(char::is_control)
}

const fn gain_is_good(gain_mdb: i32) -> bool {
    gain_mdb >= GAIN_MDB_MIN && gain_mdb <= GAIN_MDB_MAX
}

const fn hardware_is_good(first: u16, channels: u8) -> bool {
    first >= 1 && first + channels as u16 - 1 <= HARDWARE_CHANNELS_MAX
}

const fn position_is_good(at: Position, base: TimeBase) -> bool {
    match (at, base) {
        (Position::Ticks(tick), TimeBase::Musical) => tick >= 0,
        (Position::Samples(_), TimeBase::Absolute) => true,
        _ => false,
    }
}

/// What a track and a bus have in common, for the checks.
struct Channel<'a> {
    id: Id,
    name: &'a str,
    channels: u8,
    base: TimeBase,
    output: Output,
    strip: Strip,
    sends: &'a [Send],
    nodes: &'a [Node],
    curves: &'a [Curve],
}

impl Channel<'_> {
    fn check(&self, buses: &[Arc<Bus>], ids: &mut BTreeSet<Id>) -> Result<(), Fault> {
        let id = self.id;
        if !ids.insert(id) {
            return Err(Fault::Twice(id));
        }
        if !name_is_good(self.name) {
            return Err(Fault::Name(id));
        }
        if !(1..=2).contains(&self.channels) {
            return Err(Fault::Channels(id));
        }
        if !gain_is_good(self.strip.gain_mdb) || self.strip.pan.abs() > PAN_MAX {
            return Err(Fault::Level(id));
        }
        let is_bus = |to: Id| to != id && buses.iter().any(|bus| bus.id == to);
        match self.output {
            Output::None => {}
            Output::Bus(to) if is_bus(to) => {}
            Output::Bus(to) => return Err(Fault::NoBus { from: id, to }),
            Output::Hardware { first } if hardware_is_good(first, self.channels) => {}
            Output::Hardware { .. } => return Err(Fault::Port(id)),
        }
        for (index, send) in self.sends.iter().enumerate() {
            if !is_bus(send.to) || self.sends[..index].iter().any(|other| other.to == send.to) {
                return Err(Fault::NoBus {
                    from: id,
                    to: send.to,
                });
            }
            if !gain_is_good(send.gain_mdb) {
                return Err(Fault::Level(id));
            }
        }
        for node in self.nodes {
            if !ids.insert(node.id) {
                return Err(Fault::Twice(node.id));
            }
            if !name_is_good(&node.kind)
                || !node.params.windows(2).all(|pair| pair[0].0 < pair[1].0)
            {
                return Err(Fault::Node(node.id));
            }
        }
        for (index, curve) in self.curves.iter().enumerate() {
            let target_is_good = match curve.target {
                Target::Node { node, .. } => self.nodes.iter().any(|other| other.id == node),
                _ => true,
            };
            let value_is_good = |value: i64| match curve.target {
                Target::Gain => i32::try_from(value).is_ok_and(gain_is_good),
                Target::Pan => value.abs() <= i64::from(PAN_MAX),
                Target::Mute => value == 0 || value == 1,
                Target::Node { .. } => true,
            };
            if !target_is_good
                || (index > 0 && self.curves[index - 1].target >= curve.target)
                || curve.points.is_empty()
                || !curve.points.windows(2).all(|pair| pair[0].at < pair[1].at)
                || !curve.points.iter().all(|point| {
                    position_is_good(point.at, self.base) && value_is_good(point.value)
                })
            {
                return Err(Fault::Curve(id));
            }
        }
        Ok(())
    }
}

impl Track {
    fn channel(&self) -> Channel<'_> {
        Channel {
            id: self.id,
            name: &self.name,
            channels: self.channels,
            base: self.base,
            output: self.output,
            strip: self.strip,
            sends: &self.sends,
            nodes: &self.nodes,
            curves: &self.curves,
        }
    }

    /// The clip with this identifier.
    #[must_use]
    pub fn clip(&self, id: Id) -> Option<&Clip> {
        self.clips.iter().find(|clip| clip.id == id)
    }

    /// Put the clips back in their order after one was added or moved.
    pub fn sort_clips(&mut self) {
        self.clips.sort_by_key(|clip| (clip.at, clip.id));
    }
}

impl Bus {
    fn channel(&self) -> Channel<'_> {
        Channel {
            id: self.id,
            name: &self.name,
            channels: self.channels,
            base: self.base,
            output: self.output,
            strip: self.strip,
            sends: &self.sends,
            nodes: &self.nodes,
            curves: &self.curves,
        }
    }

    /// The buses this one sends into.
    fn feeds(&self) -> impl Iterator<Item = Id> + '_ {
        let output = match self.output {
            Output::Bus(to) => Some(to),
            _ => None,
        };
        output
            .into_iter()
            .chain(self.sends.iter().map(|send| send.to))
    }
}

impl Project {
    /// An empty project.
    #[must_use]
    pub fn new(id: Id, name: &str, tempo: TempoMap, meter: MeterMap) -> Self {
        Self {
            id,
            name: name.to_owned(),
            tempo: Arc::new(tempo),
            meter: Arc::new(meter),
            tracks: Vec::new(),
            buses: Vec::new(),
            resources: Vec::new(),
        }
    }

    /// Frames per second.
    #[must_use]
    pub fn rate(&self) -> u32 {
        self.tempo.rate()
    }

    /// The track with this identifier.
    #[must_use]
    pub fn track(&self, id: Id) -> Option<&Track> {
        self.tracks
            .iter()
            .find(|track| track.id == id)
            .map(Arc::as_ref)
    }

    /// The track with this identifier, to change it: the track is
    /// copied if somebody else holds it, and the other tracks are not
    /// touched.
    pub fn track_mut(&mut self, id: Id) -> Option<&mut Track> {
        self.tracks
            .iter_mut()
            .find(|track| track.id == id)
            .map(Arc::make_mut)
    }

    /// The bus with this identifier.
    #[must_use]
    pub fn bus(&self, id: Id) -> Option<&Bus> {
        self.buses.iter().find(|bus| bus.id == id).map(Arc::as_ref)
    }

    /// The bus with this identifier, to change it.
    pub fn bus_mut(&mut self, id: Id) -> Option<&mut Bus> {
        self.buses
            .iter_mut()
            .find(|bus| bus.id == id)
            .map(Arc::make_mut)
    }

    /// The resource with this identifier.
    #[must_use]
    pub fn resource(&self, id: Id) -> Option<&Resource> {
        self.resources
            .binary_search_by_key(&id, |resource| resource.id)
            .ok()
            .map(|index| self.resources[index].as_ref())
    }

    /// Add a resource in its place. `false`, and nothing done, when one
    /// with its identifier is there already.
    pub fn add_resource(&mut self, resource: Resource) -> bool {
        match self
            .resources
            .binary_search_by_key(&resource.id, |other| other.id)
        {
            Ok(_) => false,
            Err(index) => {
                self.resources.insert(index, Arc::new(resource));
                true
            }
        }
    }

    /// The track that has the clip with this identifier.
    #[must_use]
    pub fn track_of_clip(&self, clip: Id) -> Option<&Track> {
        self.tracks
            .iter()
            .find(|track| track.clip(clip).is_some())
            .map(Arc::as_ref)
    }

    /// Whether this project is one that may exist.
    ///
    /// # Errors
    ///
    /// The first thing found wrong.
    pub fn check(&self) -> Result<(), Fault> {
        let mut ids = BTreeSet::new();
        ids.insert(self.id);
        if !name_is_good(&self.name) {
            return Err(Fault::Name(self.id));
        }
        for pair in self.resources.windows(2) {
            if pair[0].id >= pair[1].id {
                return Err(Fault::Order(pair[1].id));
            }
        }
        for resource in &self.resources {
            let id = resource.id;
            if !ids.insert(id) {
                return Err(Fault::Twice(id));
            }
            Self::check_resource(resource)?;
        }
        for bus in &self.buses {
            bus.channel().check(&self.buses, &mut ids)?;
            if bus.assistant && bus.feeds().next().is_some() {
                return Err(Fault::Assistant(bus.id));
            }
        }
        self.check_rings()?;
        for track in &self.tracks {
            track.channel().check(&self.buses, &mut ids)?;
            self.check_track(track, &mut ids)?;
        }
        Ok(())
    }

    pub(crate) fn check_resource(resource: &Resource) -> Result<(), Fault> {
        let media_is_good = match resource.media {
            Media::Audio { rate, channels, .. } => RATES.contains(&rate) && channels >= 1,
            Media::Midi => true,
        };
        if media_is_good {
            Ok(())
        } else {
            Err(Fault::Resource(resource.id))
        }
    }

    /// Whether the name of the project is one it may have.
    pub(crate) fn check_name(&self) -> Result<(), Fault> {
        if name_is_good(&self.name) {
            Ok(())
        } else {
            Err(Fault::Name(self.id))
        }
    }

    /// The checks of one track or one bus, as [`Project::check`] makes
    /// them, but for the identifiers, which are only looked for twice
    /// inside it. `Ok(false)` when there is no such track or bus.
    pub(crate) fn check_channel(&self, id: Id) -> Result<bool, Fault> {
        let mut ids = BTreeSet::new();
        if let Some(track) = self.tracks.iter().find(|track| track.id == id) {
            track.channel().check(&self.buses, &mut ids)?;
            self.check_track(track, &mut ids)?;
            return Ok(true);
        }
        if let Some(bus) = self.buses.iter().find(|bus| bus.id == id) {
            bus.channel().check(&self.buses, &mut ids)?;
            if bus.assistant && bus.feeds().next().is_some() {
                return Err(Fault::Assistant(bus.id));
            }
            return Ok(true);
        }
        Ok(false)
    }

    /// Every output and every send goes to a bus that is there.
    pub(crate) fn check_ways(&self) -> Result<(), Fault> {
        let is_bus = |to: Id| self.buses.iter().any(|bus| bus.id == to);
        let tracks = self.tracks.iter().map(|track| track.channel());
        let buses = self.buses.iter().map(|bus| bus.channel());
        for channel in tracks.chain(buses) {
            let output = match channel.output {
                Output::Bus(to) => Some(to),
                _ => None,
            };
            for to in output
                .into_iter()
                .chain(channel.sends.iter().map(|send| send.to))
            {
                if !is_bus(to) {
                    return Err(Fault::NoBus {
                        from: channel.id,
                        to,
                    });
                }
            }
        }
        Ok(())
    }

    /// No bus sends, through others, into itself. A bus is taken away
    /// when no bus that is left sends into it; what cannot be taken
    /// away is in a ring.
    pub(crate) fn check_rings(&self) -> Result<(), Fault> {
        let mut left: Vec<&Bus> = self.buses.iter().map(Arc::as_ref).collect();
        loop {
            let before = left.len();
            let fed: BTreeSet<Id> = left.iter().flat_map(|bus| bus.feeds()).collect();
            left.retain(|bus| fed.contains(&bus.id));
            match left.first() {
                None => return Ok(()),
                Some(bus) if left.len() == before => return Err(Fault::Ring(bus.id)),
                Some(_) => {}
            }
        }
    }

    fn check_track(&self, track: &Track, ids: &mut BTreeSet<Id>) -> Result<(), Fault> {
        let id = track.id;
        if track.content == Content::Midi && track.base != TimeBase::Musical {
            return Err(Fault::Clock(id));
        }
        let input_is_good = match (track.input, track.content) {
            (None, _) => true,
            (Some(Input::Hardware { first }), Content::Audio) => {
                hardware_is_good(first, track.channels)
            }
            (Some(Input::Midi { channel, .. }), Content::Midi) => {
                channel.is_none_or(|channel| (1..=16).contains(&channel))
            }
            _ => false,
        };
        if !input_is_good {
            return Err(Fault::Port(id));
        }
        for (index, clip) in track.clips.iter().enumerate() {
            if !ids.insert(clip.id) {
                return Err(Fault::Twice(clip.id));
            }
            let resource = self.resource(clip.resource).ok_or(Fault::NoResource {
                clip: clip.id,
                resource: clip.resource,
            })?;
            let same_content = matches!(
                (resource.media, track.content),
                (Media::Audio { .. }, Content::Audio) | (Media::Midi, Content::Midi)
            );
            if !same_content {
                return Err(Fault::Content(clip.id));
            }
            if !position_is_good(clip.at, track.base) {
                return Err(Fault::Clock(clip.id));
            }
            let end = clip.offset.checked_add(clip.length);
            let fades = clip.fade_in.checked_add(clip.fade_out);
            if clip.length == 0
                || end.is_none_or(|end| end > resource.length)
                || fades.is_none_or(|fades| fades > clip.length)
            {
                return Err(Fault::Extent(clip.id));
            }
            if !gain_is_good(clip.gain_mdb) {
                return Err(Fault::Level(clip.id));
            }
            if index > 0 {
                let before = &track.clips[index - 1];
                if (before.at, before.id) >= (clip.at, clip.id) {
                    return Err(Fault::Order(clip.id));
                }
            }
        }
        Ok(())
    }
}
