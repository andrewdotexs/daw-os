//! A project as bytes: the form of the restore points of the journal
//! (step P2.2c), by the rules of [`dawos_codec::cbor`].
//!
//! Every thing is a map, every field has a number, and **the numbers
//! below are for ever**: a field that is no longer used keeps its
//! number, and a new field takes one never used before. The list of
//! them, with what each means, is kept in
//! `docs/fasi/fase-2/formato-del-progetto.md`; a test fails when the
//! bytes of a known project change.
//!
//! A field at the value it has when it is absent is not written: false,
//! zero gain, an empty list, the step among the shapes. Identifiers
//! are written as their 16 bytes: the field says what they name.
//!
//! A choice among kinds (sound or MIDI, musical or absolute) is a
//! number; a number this program does not know is an error, not a
//! guess: a project that uses a kind of thing made after this program
//! cannot be opened by it, and says so.

use std::fmt;
use std::sync::Arc;

use dawos_codec::cbor::{self, Decoder, Error, Map};
use dawos_codec::id::Id;

use crate::project::{
    Bus, Clip, Content, Curve, CurvePoint, Fault, Input, Media, Node, Output, Position, Project,
    Resource, SampleFormat, Send, Shape, Strip, Take, Target, TimeBase, Track,
};
use crate::time::{MeterMap, MeterPoint, TempoCurve, TempoMap, TempoPoint, TimeError};

/// The number of this form of the project. A program opens the forms
/// it knows.
pub const FORMAT: u64 = 1;

/// Why bytes are not a project.
#[derive(Debug)]
pub enum DecodeError {
    /// Not the encoding expected.
    Cbor(Error),
    /// A form of the project this program does not know.
    Format(u64),
    /// The tempo or the metre is not a map.
    Time(TimeError),
    /// Read, but not a project that may exist.
    Fault(Fault),
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Cbor(error) => write!(f, "not a project: {error}"),
            Self::Format(format) => write!(
                f,
                "a project of form {format}: this program knows form {FORMAT}"
            ),
            Self::Time(error) => write!(f, "the time of the project: {error}"),
            Self::Fault(fault) => write!(f, "a project that cannot be: {fault}"),
        }
    }
}

impl std::error::Error for DecodeError {}

pub(crate) fn missing(what: &'static str) -> Error {
    Error::message(what)
}

pub(crate) fn read_id(decoder: &mut Decoder<'_>) -> Result<Id, Error> {
    let at = decoder.position();
    let bytes: [u8; 16] = decoder
        .bytes()?
        .try_into()
        .map_err(|_| Error::message("an identifier is 16 bytes").at(at))?;
    Id::from_bytes(bytes).map_err(|_| Error::message("not an identifier made here").at(at))
}

/// Read a list. The length it says is not trusted to set room aside:
/// bytes cut short say any length they like.
pub(crate) fn read_list<'b, T>(
    decoder: &mut Decoder<'b>,
    mut item: impl FnMut(&mut Decoder<'b>) -> Result<T, Error>,
) -> Result<Vec<T>, Error> {
    let mut list = Vec::new();
    for _ in 0..cbor::read_array(decoder)? {
        list.push(item(decoder)?);
    }
    Ok(list)
}

pub(crate) fn write_list<T>(items: &[T], item: impl Fn(&T) -> Vec<u8>) -> Vec<u8> {
    cbor::array(&items.iter().map(item).collect::<Vec<_>>())
}

// Position: 1 ticks, 2 samples; one of the two.
fn write_position(at: Position) -> Vec<u8> {
    let mut map = Map::new();
    match at {
        Position::Ticks(tick) => map.i64(1, tick),
        Position::Samples(sample) => map.u64(2, sample),
    };
    map.finish()
}

fn read_position(decoder: &mut Decoder<'_>) -> Result<Position, Error> {
    let at = decoder.position();
    let mut position = None;
    let mut fields = 0;
    cbor::read_map(decoder, |key, decoder| {
        fields += 1;
        position = Some(match key {
            1 => Position::Ticks(decoder.i64()?),
            2 => Position::Samples(decoder.u64()?),
            _ => {
                return Err(Error::message(
                    "a place on a clock this program does not know",
                ))
            }
        });
        Ok(true)
    })?;
    position
        .filter(|_| fields == 1)
        .ok_or_else(|| Error::message("a place is on one clock").at(at))
}

// Strip: 1 gain, 2 pan, 3 muted.
fn write_strip(strip: Strip) -> Vec<u8> {
    let mut map = Map::new();
    if strip.gain_mdb != 0 {
        map.i64(1, strip.gain_mdb.into());
    }
    if strip.pan != 0 {
        map.i64(2, strip.pan.into());
    }
    if strip.muted {
        map.bool(3, true);
    }
    map.finish()
}

fn read_strip(decoder: &mut Decoder<'_>) -> Result<Strip, Error> {
    let mut strip = Strip::default();
    cbor::read_map(decoder, |key, decoder| {
        match key {
            1 => strip.gain_mdb = decoder.i32()?,
            2 => strip.pan = decoder.i16()?,
            3 => strip.muted = decoder.bool()?,
            _ => return Ok(false),
        }
        Ok(true)
    })?;
    Ok(strip)
}

// Send: 1 bus, 2 gain, 3 before the strip.
fn write_send(send: &Send) -> Vec<u8> {
    let mut map = Map::new();
    map.bytes(1, &send.to.to_bytes());
    if send.gain_mdb != 0 {
        map.i64(2, send.gain_mdb.into());
    }
    if send.pre {
        map.bool(3, true);
    }
    map.finish()
}

fn read_send(decoder: &mut Decoder<'_>) -> Result<Send, Error> {
    let (mut to, mut gain_mdb, mut pre) = (None, 0, false);
    cbor::read_map(decoder, |key, decoder| {
        match key {
            1 => to = Some(read_id(decoder)?),
            2 => gain_mdb = decoder.i32()?,
            3 => pre = decoder.bool()?,
            _ => return Ok(false),
        }
        Ok(true)
    })?;
    Ok(Send {
        to: to.ok_or_else(|| missing("a send without its bus"))?,
        gain_mdb,
        pre,
    })
}

// Output: 1 a bus, 2 the first channel of the sound card; one of the
// two. No output: the field is absent in the track or the bus.
fn write_output(output: Output) -> Option<Vec<u8>> {
    let mut map = Map::new();
    match output {
        Output::None => return None,
        Output::Bus(bus) => map.bytes(1, &bus.to_bytes()),
        Output::Hardware { first } => map.u64(2, first.into()),
    };
    Some(map.finish())
}

fn read_output(decoder: &mut Decoder<'_>) -> Result<Output, Error> {
    let at = decoder.position();
    let mut output = None;
    let mut fields = 0;
    cbor::read_map(decoder, |key, decoder| {
        fields += 1;
        output = Some(match key {
            1 => Output::Bus(read_id(decoder)?),
            2 => Output::Hardware {
                first: decoder.u16()?,
            },
            _ => {
                return Err(Error::message(
                    "an output of a kind this program does not know",
                ))
            }
        });
        Ok(true)
    })?;
    output
        .filter(|_| fields == 1)
        .ok_or_else(|| Error::message("an output goes to one place").at(at))
}

// Input: 1 the first channel of the sound card; or 2 a MIDI port, with
// 3 one channel of it.
fn write_input(input: Input) -> Vec<u8> {
    let mut map = Map::new();
    match input {
        Input::Hardware { first } => {
            map.u64(1, first.into());
        }
        Input::Midi { port, channel } => {
            map.u64(2, port.into());
            if let Some(channel) = channel {
                map.u64(3, channel.into());
            }
        }
    }
    map.finish()
}

fn read_input(decoder: &mut Decoder<'_>) -> Result<Input, Error> {
    let at = decoder.position();
    let (mut first, mut port, mut channel) = (None, None, None);
    cbor::read_map(decoder, |key, decoder| {
        match key {
            1 => first = Some(decoder.u16()?),
            2 => port = Some(decoder.u16()?),
            3 => channel = Some(decoder.u8()?),
            _ => {
                return Err(Error::message(
                    "an input of a kind this program does not know",
                ))
            }
        }
        Ok(true)
    })?;
    match (first, port, channel) {
        (Some(first), None, None) => Ok(Input::Hardware { first }),
        (None, Some(port), channel) => Ok(Input::Midi { port, channel }),
        _ => Err(Error::message("an input comes from one place").at(at)),
    }
}

// Node: 1 identifier, 2 kind, 3 parameters (a list of maps: 1 number,
// 2 value), 4 delay, 5 bypassed.
fn write_node(node: &Node) -> Vec<u8> {
    let mut map = Map::new();
    map.bytes(1, &node.id.to_bytes()).text(2, &node.kind);
    if !node.params.is_empty() {
        let params = write_list(&node.params, |(number, value)| {
            let mut map = Map::new();
            map.u64(1, (*number).into()).i64(2, *value);
            map.finish()
        });
        map.item(3, &params);
    }
    if node.delay != 0 {
        map.u64(4, node.delay.into());
    }
    if node.bypassed {
        map.bool(5, true);
    }
    map.finish()
}

fn read_node(decoder: &mut Decoder<'_>) -> Result<Node, Error> {
    let (mut id, mut kind, mut params, mut delay, mut bypassed) =
        (None, None, Vec::new(), 0, false);
    cbor::read_map(decoder, |key, decoder| {
        match key {
            1 => id = Some(read_id(decoder)?),
            2 => kind = Some(decoder.str()?.to_owned()),
            3 => {
                params = read_list(decoder, |decoder| {
                    let (mut number, mut value) = (None, None);
                    cbor::read_map(decoder, |key, decoder| {
                        match key {
                            1 => number = Some(decoder.u32()?),
                            2 => value = Some(decoder.i64()?),
                            _ => return Ok(false),
                        }
                        Ok(true)
                    })?;
                    number
                        .zip(value)
                        .ok_or_else(|| missing("a parameter has a number and a value"))
                })?;
            }
            4 => delay = decoder.u32()?,
            5 => bypassed = decoder.bool()?,
            _ => return Ok(false),
        }
        Ok(true)
    })?;
    Ok(Node {
        id: id.ok_or_else(|| missing("a node without its identifier"))?,
        kind: kind.ok_or_else(|| missing("a node without its kind"))?,
        params,
        delay,
        bypassed,
    })
}

// Curve: 1 target (a map: 1 what — 0 gain, 1 pan, 2 silence, 3 a
// parameter of a node —, 2 the node, 3 the number of the parameter),
// 2 points (a list of maps: 1 place, 2 value, 3 shape — absent step,
// 1 straight line).
pub(crate) fn write_curve(curve: &Curve) -> Vec<u8> {
    let mut target = Map::new();
    match curve.target {
        Target::Gain => target.u64(1, 0),
        Target::Pan => target.u64(1, 1),
        Target::Mute => target.u64(1, 2),
        Target::Node { node, param } => target
            .u64(1, 3)
            .bytes(2, &node.to_bytes())
            .u64(3, param.into()),
    };
    let points = write_list(&curve.points, |point| {
        let mut map = Map::new();
        map.item(1, &write_position(point.at)).i64(2, point.value);
        if point.shape == Shape::Linear {
            map.u64(3, 1);
        }
        map.finish()
    });
    let mut map = Map::new();
    map.item(1, &target.finish()).item(2, &points);
    map.finish()
}

pub(crate) fn read_curve(decoder: &mut Decoder<'_>) -> Result<Curve, Error> {
    let (mut target, mut points) = (None, Vec::new());
    cbor::read_map(decoder, |key, decoder| {
        match key {
            1 => {
                let (mut what, mut node, mut param) = (None, None, None);
                cbor::read_map(decoder, |key, decoder| {
                    match key {
                        1 => what = Some(decoder.u64()?),
                        2 => node = Some(read_id(decoder)?),
                        3 => param = Some(decoder.u32()?),
                        _ => return Ok(false),
                    }
                    Ok(true)
                })?;
                target = Some(match (what, node, param) {
                    (Some(0), None, None) => Target::Gain,
                    (Some(1), None, None) => Target::Pan,
                    (Some(2), None, None) => Target::Mute,
                    (Some(3), Some(node), Some(param)) => Target::Node { node, param },
                    _ => {
                        return Err(Error::message(
                            "a curve for something this program does not know",
                        ))
                    }
                });
            }
            2 => {
                points = read_list(decoder, |decoder| {
                    let (mut at, mut value, mut shape) = (None, None, Shape::Step);
                    cbor::read_map(decoder, |key, decoder| {
                        match key {
                            1 => at = Some(read_position(decoder)?),
                            2 => value = Some(decoder.i64()?),
                            3 => {
                                shape = match decoder.u64()? {
                                    0 => Shape::Step,
                                    1 => Shape::Linear,
                                    _ => {
                                        return Err(Error::message(
                                            "a shape this program does not know",
                                        ))
                                    }
                                };
                            }
                            _ => return Ok(false),
                        }
                        Ok(true)
                    })?;
                    let (at, value) = at
                        .zip(value)
                        .ok_or_else(|| missing("a point has a place and a value"))?;
                    Ok(CurvePoint { at, value, shape })
                })?;
            }
            _ => return Ok(false),
        }
        Ok(true)
    })?;
    Ok(Curve {
        target: target.ok_or_else(|| missing("a curve without its target"))?,
        points,
    })
}

// Clip: 1 identifier, 2 resource, 3 place, 4 start in the resource,
// 5 length, 6 gain, 7 fade at the start, 8 fade at the end, 9 muted.
pub(crate) fn write_clip(clip: &Clip) -> Vec<u8> {
    let mut map = Map::new();
    map.bytes(1, &clip.id.to_bytes())
        .bytes(2, &clip.resource.to_bytes())
        .item(3, &write_position(clip.at));
    if clip.offset != 0 {
        map.u64(4, clip.offset);
    }
    map.u64(5, clip.length);
    if clip.gain_mdb != 0 {
        map.i64(6, clip.gain_mdb.into());
    }
    if clip.fade_in != 0 {
        map.u64(7, clip.fade_in);
    }
    if clip.fade_out != 0 {
        map.u64(8, clip.fade_out);
    }
    if clip.muted {
        map.bool(9, true);
    }
    map.finish()
}

pub(crate) fn read_clip(decoder: &mut Decoder<'_>) -> Result<Clip, Error> {
    let (mut id, mut resource, mut at, mut length) = (None, None, None, None);
    let (mut offset, mut gain_mdb, mut fade_in, mut fade_out, mut muted) = (0, 0, 0, 0, false);
    cbor::read_map(decoder, |key, decoder| {
        match key {
            1 => id = Some(read_id(decoder)?),
            2 => resource = Some(read_id(decoder)?),
            3 => at = Some(read_position(decoder)?),
            4 => offset = decoder.u64()?,
            5 => length = Some(decoder.u64()?),
            6 => gain_mdb = decoder.i32()?,
            7 => fade_in = decoder.u64()?,
            8 => fade_out = decoder.u64()?,
            9 => muted = decoder.bool()?,
            _ => return Ok(false),
        }
        Ok(true)
    })?;
    Ok(Clip {
        id: id.ok_or_else(|| missing("a clip without its identifier"))?,
        resource: resource.ok_or_else(|| missing("a clip without its resource"))?,
        at: at.ok_or_else(|| missing("a clip without its place"))?,
        offset,
        length: length.ok_or_else(|| missing("a clip without its length"))?,
        gain_mdb,
        fade_in,
        fade_out,
        muted,
    })
}

// Resource: 1 identifier, 2 what it is (0 sound, 1 MIDI), 3 length,
// 4 rate, 5 channels, 6 format of the samples (0 16 bits, 1 24 bits,
// 2 floating point of 32), 7 hash, 8 take (a map: 1 sample, 2 track).
pub(crate) fn write_resource(resource: &Resource) -> Vec<u8> {
    let mut map = Map::new();
    map.bytes(1, &resource.id.to_bytes());
    match resource.media {
        Media::Audio {
            rate,
            channels,
            format,
        } => {
            map.u64(2, 0)
                .u64(3, resource.length)
                .u64(4, rate.into())
                .u64(5, channels.into());
            map.u64(
                6,
                match format {
                    SampleFormat::Int16 => 0,
                    SampleFormat::Int24 => 1,
                    SampleFormat::Float32 => 2,
                },
            );
        }
        Media::Midi => {
            map.u64(2, 1).u64(3, resource.length);
        }
    }
    if let Some(hash) = &resource.hash {
        map.bytes(7, hash);
    }
    if let Some(take) = &resource.take {
        let mut inner = Map::new();
        inner.u64(1, take.at).bytes(2, &take.track.to_bytes());
        map.item(8, &inner.finish());
    }
    map.finish()
}

pub(crate) fn read_resource(decoder: &mut Decoder<'_>) -> Result<Resource, Error> {
    let (mut id, mut what, mut length, mut rate, mut channels, mut format) =
        (None, None, None, None, None, None);
    let (mut hash, mut take) = (None, None);
    cbor::read_map(decoder, |key, decoder| {
        match key {
            1 => id = Some(read_id(decoder)?),
            2 => what = Some(decoder.u64()?),
            3 => length = Some(decoder.u64()?),
            4 => rate = Some(decoder.u32()?),
            5 => channels = Some(decoder.u8()?),
            6 => {
                format = Some(match decoder.u64()? {
                    0 => SampleFormat::Int16,
                    1 => SampleFormat::Int24,
                    2 => SampleFormat::Float32,
                    _ => {
                        return Err(Error::message(
                            "samples written in a way this program does not know",
                        ))
                    }
                });
            }
            7 => {
                let bytes: [u8; 32] = decoder
                    .bytes()?
                    .try_into()
                    .map_err(|_| Error::message("a hash is 32 bytes"))?;
                hash = Some(bytes);
            }
            8 => {
                let (mut at, mut track) = (None, None);
                cbor::read_map(decoder, |key, decoder| {
                    match key {
                        1 => at = Some(decoder.u64()?),
                        2 => track = Some(read_id(decoder)?),
                        _ => return Ok(false),
                    }
                    Ok(true)
                })?;
                let (at, track) = at
                    .zip(track)
                    .ok_or_else(|| missing("a take has a sample and a track"))?;
                take = Some(Take { at, track });
            }
            _ => return Ok(false),
        }
        Ok(true)
    })?;
    let media = match (what, rate, channels, format) {
        (Some(0), Some(rate), Some(channels), Some(format)) => Media::Audio {
            rate,
            channels,
            format,
        },
        (Some(1), None, None, None) => Media::Midi,
        _ => {
            return Err(Error::message(
                "a resource of a kind this program does not know",
            ))
        }
    };
    Ok(Resource {
        id: id.ok_or_else(|| missing("a resource without its identifier"))?,
        media,
        length: length.ok_or_else(|| missing("a resource without its length"))?,
        hash,
        take,
    })
}

const fn base_number(base: TimeBase) -> u64 {
    match base {
        TimeBase::Musical => 0,
        TimeBase::Absolute => 1,
    }
}

fn read_base(decoder: &mut Decoder<'_>) -> Result<TimeBase, Error> {
    match decoder.u64()? {
        0 => Ok(TimeBase::Musical),
        1 => Ok(TimeBase::Absolute),
        _ => Err(Error::message("a clock this program does not know")),
    }
}

// Track: 1 identifier, 2 name, 3 what it carries (0 sound, 1 MIDI),
// 4 channels, 5 clock (0 musical, 1 absolute), 6 input, 7 output,
// 8 armed, 9 live, 10 strip, 11 sends, 12 nodes, 13 clips, 14 curves.
pub(crate) fn write_track(track: &Track) -> Vec<u8> {
    let mut map = Map::new();
    map.bytes(1, &track.id.to_bytes())
        .text(2, &track.name)
        .u64(3, u64::from(track.content == Content::Midi))
        .u64(4, track.channels.into())
        .u64(5, base_number(track.base));
    if let Some(input) = track.input {
        map.item(6, &write_input(input));
    }
    if let Some(output) = write_output(track.output) {
        map.item(7, &output);
    }
    if track.armed {
        map.bool(8, true);
    }
    if track.live {
        map.bool(9, true);
    }
    if track.strip != Strip::default() {
        map.item(10, &write_strip(track.strip));
    }
    if !track.sends.is_empty() {
        map.item(11, &write_list(&track.sends, write_send));
    }
    if !track.nodes.is_empty() {
        map.item(12, &write_list(&track.nodes, write_node));
    }
    if !track.clips.is_empty() {
        map.item(13, &write_list(&track.clips, write_clip));
    }
    if !track.curves.is_empty() {
        map.item(14, &write_list(&track.curves, write_curve));
    }
    map.finish()
}

pub(crate) fn read_track(decoder: &mut Decoder<'_>) -> Result<Track, Error> {
    let (mut id, mut name, mut content, mut channels, mut base) = (None, None, None, None, None);
    let (mut input, mut output, mut armed, mut live, mut strip) =
        (None, Output::None, false, false, Strip::default());
    let (mut sends, mut nodes, mut clips, mut curves) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    cbor::read_map(decoder, |key, decoder| {
        match key {
            1 => id = Some(read_id(decoder)?),
            2 => name = Some(decoder.str()?.to_owned()),
            3 => {
                content = Some(match decoder.u64()? {
                    0 => Content::Audio,
                    1 => Content::Midi,
                    _ => {
                        return Err(Error::message(
                            "a track of something this program does not know",
                        ))
                    }
                });
            }
            4 => channels = Some(decoder.u8()?),
            5 => base = Some(read_base(decoder)?),
            6 => input = Some(read_input(decoder)?),
            7 => output = read_output(decoder)?,
            8 => armed = decoder.bool()?,
            9 => live = decoder.bool()?,
            10 => strip = read_strip(decoder)?,
            11 => sends = read_list(decoder, read_send)?,
            12 => nodes = read_list(decoder, read_node)?,
            13 => clips = read_list(decoder, read_clip)?,
            14 => curves = read_list(decoder, read_curve)?,
            _ => return Ok(false),
        }
        Ok(true)
    })?;
    Ok(Track {
        id: id.ok_or_else(|| missing("a track without its identifier"))?,
        name: name.ok_or_else(|| missing("a track without its name"))?,
        content: content.ok_or_else(|| missing("a track that does not say what it carries"))?,
        channels: channels.ok_or_else(|| missing("a track without its channels"))?,
        base: base.ok_or_else(|| missing("a track without its clock"))?,
        input,
        output,
        armed,
        live,
        strip,
        sends,
        nodes,
        clips,
        curves,
    })
}

// Bus: 1 identifier, 2 name, 3 channels, 4 clock, 5 output, 6 of the
// assistant, 7 strip, 8 sends, 9 nodes, 10 curves.
pub(crate) fn write_bus(bus: &Bus) -> Vec<u8> {
    let mut map = Map::new();
    map.bytes(1, &bus.id.to_bytes())
        .text(2, &bus.name)
        .u64(3, bus.channels.into())
        .u64(4, base_number(bus.base));
    if let Some(output) = write_output(bus.output) {
        map.item(5, &output);
    }
    if bus.assistant {
        map.bool(6, true);
    }
    if bus.strip != Strip::default() {
        map.item(7, &write_strip(bus.strip));
    }
    if !bus.sends.is_empty() {
        map.item(8, &write_list(&bus.sends, write_send));
    }
    if !bus.nodes.is_empty() {
        map.item(9, &write_list(&bus.nodes, write_node));
    }
    if !bus.curves.is_empty() {
        map.item(10, &write_list(&bus.curves, write_curve));
    }
    map.finish()
}

pub(crate) fn read_bus(decoder: &mut Decoder<'_>) -> Result<Bus, Error> {
    let (mut id, mut name, mut channels, mut base) = (None, None, None, None);
    let (mut output, mut assistant, mut strip) = (Output::None, false, Strip::default());
    let (mut sends, mut nodes, mut curves) = (Vec::new(), Vec::new(), Vec::new());
    cbor::read_map(decoder, |key, decoder| {
        match key {
            1 => id = Some(read_id(decoder)?),
            2 => name = Some(decoder.str()?.to_owned()),
            3 => channels = Some(decoder.u8()?),
            4 => base = Some(read_base(decoder)?),
            5 => output = read_output(decoder)?,
            6 => assistant = decoder.bool()?,
            7 => strip = read_strip(decoder)?,
            8 => sends = read_list(decoder, read_send)?,
            9 => nodes = read_list(decoder, read_node)?,
            10 => curves = read_list(decoder, read_curve)?,
            _ => return Ok(false),
        }
        Ok(true)
    })?;
    Ok(Bus {
        id: id.ok_or_else(|| missing("a bus without its identifier"))?,
        name: name.ok_or_else(|| missing("a bus without its name"))?,
        channels: channels.ok_or_else(|| missing("a bus without its channels"))?,
        base: base.ok_or_else(|| missing("a bus without its clock"))?,
        output,
        assistant,
        strip,
        sends,
        nodes,
        curves,
    })
}

// Point of tempo: 1 tick, 2 nanoseconds per quarter, 3 how it goes to
// the next (absent: it stays).
pub(crate) fn write_tempo_point(point: &TempoPoint) -> Vec<u8> {
    let mut map = Map::new();
    map.i64(1, point.tick).u64(2, point.ns_per_quarter);
    match point.curve {
        TempoCurve::Step => {}
    }
    map.finish()
}

pub(crate) fn read_tempo_point(decoder: &mut Decoder<'_>) -> Result<TempoPoint, Error> {
    let (mut tick, mut ns_per_quarter) = (None, None);
    cbor::read_map(decoder, |key, decoder| {
        match key {
            1 => tick = Some(decoder.i64()?),
            2 => ns_per_quarter = Some(decoder.u64()?),
            3 => {
                if decoder.u64()? != 0 {
                    return Err(Error::message(
                        "a tempo that changes in a way this program does not know",
                    ));
                }
            }
            _ => return Ok(false),
        }
        Ok(true)
    })?;
    let (tick, ns_per_quarter) = tick
        .zip(ns_per_quarter)
        .ok_or_else(|| missing("a point of tempo has a tick and a tempo"))?;
    Ok(TempoPoint::step(tick, ns_per_quarter))
}

// Point of metre: 1 tick, 2 beats in a bar, 3 the note that is a beat.
pub(crate) fn write_meter_point(point: &MeterPoint) -> Vec<u8> {
    let mut map = Map::new();
    map.i64(1, point.tick)
        .u64(2, point.beats.into())
        .u64(3, point.unit.into());
    map.finish()
}

pub(crate) fn read_meter_point(decoder: &mut Decoder<'_>) -> Result<MeterPoint, Error> {
    let (mut tick, mut beats, mut unit) = (None, None, None);
    cbor::read_map(decoder, |key, decoder| {
        match key {
            1 => tick = Some(decoder.i64()?),
            2 => beats = Some(decoder.u8()?),
            3 => unit = Some(decoder.u8()?),
            _ => return Ok(false),
        }
        Ok(true)
    })?;
    match (tick, beats, unit) {
        (Some(tick), Some(beats), Some(unit)) => Ok(MeterPoint { tick, beats, unit }),
        _ => Err(missing("a point of metre has a tick, beats and a note")),
    }
}

/// What is read of a project before its time is made into maps.
#[derive(Default)]
struct Raw {
    format: Option<u64>,
    id: Option<Id>,
    name: Option<String>,
    rate: Option<u32>,
    tempo: Vec<TempoPoint>,
    meter: Vec<MeterPoint>,
    tracks: Vec<Track>,
    buses: Vec<Bus>,
    resources: Vec<Resource>,
}

impl Project {
    /// The bytes of this project.
    ///
    /// Project: 1 form, 2 identifier, 3 name, 4 rate, 5 tempo, 6 metre,
    /// 7 tracks, 8 buses, 9 resources.
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        let tempo: Vec<TempoPoint> = self.tempo.points().collect();
        let meter: Vec<MeterPoint> = self.meter.points().collect();
        let mut map = Map::new();
        map.u64(1, FORMAT)
            .bytes(2, &self.id.to_bytes())
            .text(3, &self.name)
            .u64(4, self.rate().into())
            .item(5, &write_list(&tempo, write_tempo_point))
            .item(6, &write_list(&meter, write_meter_point));
        if !self.tracks.is_empty() {
            map.item(7, &write_list(&self.tracks, |track| write_track(track)));
        }
        if !self.buses.is_empty() {
            map.item(8, &write_list(&self.buses, |bus| write_bus(bus)));
        }
        if !self.resources.is_empty() {
            map.item(
                9,
                &write_list(&self.resources, |resource| write_resource(resource)),
            );
        }
        map.finish()
    }

    /// The project these bytes are: read, and checked to be one that
    /// may exist.
    ///
    /// # Errors
    ///
    /// A [`DecodeError`] that says at which of the four steps it
    /// stopped.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, DecodeError> {
        let raw = cbor::read_whole(bytes, |decoder| {
            let mut raw = Raw::default();
            cbor::read_map(decoder, |key, decoder| {
                // The form comes first: nothing else is read of a form
                // this program does not know.
                if key != 1 && raw.format != Some(FORMAT) {
                    return Ok(false);
                }
                match key {
                    1 => raw.format = Some(decoder.u64()?),
                    2 => raw.id = Some(read_id(decoder)?),
                    3 => raw.name = Some(decoder.str()?.to_owned()),
                    4 => raw.rate = Some(decoder.u32()?),
                    5 => raw.tempo = read_list(decoder, read_tempo_point)?,
                    6 => raw.meter = read_list(decoder, read_meter_point)?,
                    7 => raw.tracks = read_list(decoder, read_track)?,
                    8 => raw.buses = read_list(decoder, read_bus)?,
                    9 => raw.resources = read_list(decoder, read_resource)?,
                    _ => return Ok(false),
                }
                Ok(true)
            })?;
            Ok(raw)
        })
        .map_err(DecodeError::Cbor)?;
        match raw.format {
            Some(FORMAT) => {}
            Some(other) => return Err(DecodeError::Format(other)),
            None => return Err(DecodeError::Cbor(missing("a project says its form first"))),
        }
        let need = |what| DecodeError::Cbor(missing(what));
        let rate = raw.rate.ok_or_else(|| need("a project without its rate"))?;
        let project = Self {
            id: raw
                .id
                .ok_or_else(|| need("a project without its identifier"))?,
            name: raw.name.ok_or_else(|| need("a project without its name"))?,
            tempo: Arc::new(TempoMap::new(rate, &raw.tempo).map_err(DecodeError::Time)?),
            meter: Arc::new(MeterMap::new(&raw.meter).map_err(DecodeError::Time)?),
            tracks: raw.tracks.into_iter().map(Arc::new).collect(),
            buses: raw.buses.into_iter().map(Arc::new).collect(),
            resources: raw.resources.into_iter().map(Arc::new).collect(),
        };
        project.check().map_err(DecodeError::Fault)?;
        Ok(project)
    }
}
