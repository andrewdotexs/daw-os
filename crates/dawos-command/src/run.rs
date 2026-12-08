//! What each command does to a project.
//!
//! [`run`] is given a project to change in place: a copy, which costs
//! little because it shares with the original all that is not touched.
//! A command that is refused may leave the copy half changed; who calls
//! throws it away. No command here writes down what it changed: that is
//! found afterwards by comparing the copy with the original
//! ([`dawos_model::delta::diff`]).
//!
//! The rules of the project (a gain within its limits, a clip inside
//! its resource, no ring of buses) are not checked here but by the
//! model, on what the command touched, after it. Here are the checks
//! that only the command can make: that what it names is there, and
//! that its arguments go together.

use dawos_codec::id::{Id, Kind};
use dawos_model::project::{
    Bus, Clip, Content, Curve, CurvePoint, Input, Media, Node, Output, Position, Project, Resource,
    SampleFormat, Send, Shape, Strip, Target, TimeBase, Track,
};
use dawos_model::time::{ns_per_quarter_of_millibpm, MeterPoint, TempoPoint};

use crate::args::Args;
use crate::envelope::Refusal;
use crate::spec::Spec;

/// What a command made.
pub type Made = Vec<(Kind, Id)>;

/// The arguments of a command with its description: to ask for them by
/// name.
struct Call<'a> {
    spec: &'a Spec,
    args: &'a Args,
}

fn bad(name: &str, why: &'static str) -> Refusal {
    Refusal::BadArgument {
        name: name.to_owned(),
        why,
    }
}

impl Call<'_> {
    fn id(&self, name: &str) -> Result<Id, Refusal> {
        self.args
            .id(self.spec, name)
            .ok_or_else(|| bad(name, "the command cannot do without it"))
    }

    fn int(&self, name: &str) -> Result<i64, Refusal> {
        self.args
            .int(self.spec, name)
            .ok_or_else(|| bad(name, "the command cannot do without it"))
    }

    fn flag(&self, name: &str) -> Result<bool, Refusal> {
        self.args
            .flag(self.spec, name)
            .ok_or_else(|| bad(name, "the command cannot do without it"))
    }

    fn text(&self, name: &str) -> Result<&str, Refusal> {
        self.args
            .text(self.spec, name)
            .ok_or_else(|| bad(name, "the command cannot do without it"))
    }

    fn opt(&self, name: &str) -> Option<i64> {
        self.args.int(self.spec, name)
    }

    /// A whole number that fits the type `T`: the limits of the
    /// argument say it does.
    fn fit<T: TryFrom<i64>>(&self, name: &str) -> Result<T, Refusal> {
        T::try_from(self.int(name)?).map_err(|_| bad(name, "beyond its limits"))
    }

    fn opt_fit<T: TryFrom<i64>>(&self, name: &str) -> Result<Option<T>, Refusal> {
        self.opt(name)
            .map(|number| T::try_from(number).map_err(|_| bad(name, "beyond its limits")))
            .transpose()
    }

    fn base(&self, name: &str) -> Option<TimeBase> {
        self.opt(name).map(|at| match at {
            0 => TimeBase::Musical,
            _ => TimeBase::Absolute,
        })
    }
}

fn no(kind: Kind, id: Id) -> Refusal {
    Refusal::NotFound(id.text(kind))
}

fn track_mut(project: &mut Project, id: Id) -> Result<&mut Track, Refusal> {
    project.track_mut(id).ok_or_else(|| no(Kind::Track, id))
}

fn bus_mut(project: &mut Project, id: Id) -> Result<&mut Bus, Refusal> {
    project.bus_mut(id).ok_or_else(|| no(Kind::Bus, id))
}

/// A place on a clock, from the whole number a command carries.
fn place(base: TimeBase, at: i64) -> Position {
    match base {
        TimeBase::Musical => Position::Ticks(at),
        TimeBase::Absolute => Position::Samples(at.unsigned_abs()),
    }
}

/// The parts a track and a bus have in common, to change them.
struct Channel<'a> {
    base: TimeBase,
    output: &'a mut Output,
    sends: &'a mut Vec<Send>,
    nodes: &'a mut Vec<Node>,
    curves: &'a mut Vec<Curve>,
}

fn channel_mut(project: &mut Project, id: Id) -> Result<Channel<'_>, Refusal> {
    if project.track(id).is_some() {
        let track = track_mut(project, id)?;
        return Ok(Channel {
            base: track.base,
            output: &mut track.output,
            sends: &mut track.sends,
            nodes: &mut track.nodes,
            curves: &mut track.curves,
        });
    }
    let bus = project.bus_mut(id).ok_or_else(|| {
        Refusal::NotFound(format!(
            "{} or {}",
            id.text(Kind::Track),
            id.text(Kind::Bus)
        ))
    })?;
    Ok(Channel {
        base: bus.base,
        output: &mut bus.output,
        sends: &mut bus.sends,
        nodes: &mut bus.nodes,
        curves: &mut bus.curves,
    })
}

/// The track or the bus that has this node in its chain.
fn channel_of_node(project: &Project, node: Id) -> Result<Id, Refusal> {
    let has = |nodes: &[Node]| nodes.iter().any(|other| other.id == node);
    project
        .tracks
        .iter()
        .find(|track| has(&track.nodes))
        .map(|track| track.id)
        .or_else(|| {
            project
                .buses
                .iter()
                .find(|bus| has(&bus.nodes))
                .map(|bus| bus.id)
        })
        .ok_or_else(|| no(Kind::Node, node))
}

fn set_strip(strip: &mut Strip, call: &Call<'_>) -> Result<(), Refusal> {
    let (gain, pan) = (call.opt_fit("gain")?, call.opt_fit("pan")?);
    let muted = call.args.flag(call.spec, "muted");
    if gain.is_none() && pan.is_none() && muted.is_none() {
        return Err(bad("gain", "one of gain, pan and muted is needed"));
    }
    strip.gain_mdb = gain.unwrap_or(strip.gain_mdb);
    strip.pan = pan.unwrap_or(strip.pan);
    strip.muted = muted.unwrap_or(strip.muted);
    Ok(())
}

/// Put what is at `from` at `to`, or at the end when `to` is beyond it.
fn shift<T>(list: &mut Vec<T>, from: usize, to: usize) {
    let item = list.remove(from);
    list.insert(to.min(list.len()), item);
}

fn target(call: &Call<'_>) -> Result<Target, Refusal> {
    let (node, param) = (call.args.id(call.spec, "node"), call.opt_fit("param")?);
    Ok(match (call.int("target")?, node, param) {
        (0, None, None) => Target::Gain,
        (1, None, None) => Target::Pan,
        (2, None, None) => Target::Mute,
        (3, Some(node), Some(param)) => Target::Node { node, param },
        (3, ..) => return Err(bad("node", "a parameter is of a node, and has a number")),
        _ => return Err(bad("node", "only a parameter has a node and a number")),
    })
}

/// The clip, with the track it is on.
fn clip_of(project: &Project, id: Id) -> Result<(Id, Clip), Refusal> {
    project
        .track_of_clip(id)
        .and_then(|track| Some((track.id, *track.clip(id)?)))
        .ok_or_else(|| no(Kind::Clip, id))
}

/// Change a clip where it is, and put the clips of its track back in
/// order.
fn with_clip(project: &mut Project, id: Id, change: impl FnOnce(&mut Clip)) -> Result<(), Refusal> {
    let (track, _) = clip_of(project, id)?;
    let track = track_mut(project, track)?;
    if let Some(clip) = track.clips.iter_mut().find(|clip| clip.id == id) {
        change(clip);
    }
    track.sort_clips();
    Ok(())
}

/// How much of its resource a clip has played when the song is at `at`
/// on the clock of its track: the place where it is cut in two.
fn cut_of(project: &Project, track: &Track, clip: &Clip, at: i64) -> Result<u64, Refusal> {
    let outside = || bad("at", "not inside the clip");
    let resource = project
        .resource(clip.resource)
        .ok_or_else(|| no(Kind::Resource, clip.resource))?;
    let cut = match (resource.media, clip.at, place(track.base, at)) {
        (Media::Midi, Position::Ticks(start), Position::Ticks(at)) => {
            u64::try_from(at - start).map_err(|_| outside())?
        }
        (Media::Audio { rate, .. }, start, at) => {
            let sample = |place: Position| place.sample(&project.tempo).ok_or_else(outside);
            let samples = sample(at)?
                .checked_sub(sample(start)?)
                .ok_or_else(outside)?;
            let frames = u128::from(samples) * u128::from(rate) / u128::from(project.rate());
            u64::try_from(frames).map_err(|_| outside())?
        }
        _ => return Err(outside()),
    };
    if cut == 0 || cut >= clip.length {
        return Err(outside());
    }
    Ok(cut)
}

fn hash_of(text: &str) -> Result<[u8; 32], Refusal> {
    let wrong = || bad("hash", "a hash is 64 hexadecimal digits");
    if text.len() != 64 || !text.is_ascii() {
        return Err(wrong());
    }
    let mut hash = [0; 32];
    for (byte, pair) in hash.iter_mut().zip(text.as_bytes().chunks_exact(2)) {
        let pair = std::str::from_utf8(pair).map_err(|_| wrong())?;
        *byte = u8::from_str_radix(pair, 16).map_err(|_| wrong())?;
    }
    Ok(hash)
}

/// Do the command `spec` with `args` on `project`. `make` gives a new
/// identifier each time it is called.
///
/// The commands of the history and of the transactions are not done
/// here: they are about the [`crate::book::Book`], not about a project.
///
/// # Errors
///
/// The [`Refusal`]; `project` may be half changed and is to be thrown
/// away.
#[allow(clippy::too_many_lines)]
pub fn run(
    spec: &Spec,
    args: &Args,
    project: &mut Project,
    make: &mut dyn FnMut() -> Id,
) -> Result<Made, Refusal> {
    let call = Call { spec, args };
    let mut made = Made::new();
    match spec.name {
        "project.rename" => call.text("name")?.clone_into(&mut project.name),
        "track.add" => {
            let id = make();
            let content = match call.opt("content") {
                Some(1) => Content::Midi,
                _ => Content::Audio,
            };
            let track = Track {
                id,
                name: call.text("name")?.to_owned(),
                content,
                channels: call.opt_fit("channels")?.unwrap_or(2),
                base: call.base("base").unwrap_or(TimeBase::Musical),
                input: None,
                output: Output::None,
                armed: false,
                live: false,
                strip: Strip::default(),
                sends: Vec::new(),
                nodes: Vec::new(),
                clips: Vec::new(),
                curves: Vec::new(),
            };
            let at = call.opt_fit::<usize>("at")?.unwrap_or(usize::MAX);
            project
                .tracks
                .insert(at.min(project.tracks.len()), track.into());
            made.push((Kind::Track, id));
        }
        "track.remove" => {
            let id = call.id("track")?;
            track_mut(project, id)?;
            project.tracks.retain(|track| track.id != id);
        }
        "track.rename" => {
            call.text("name")?
                .clone_into(&mut track_mut(project, call.id("track")?)?.name);
        }
        "track.move" => {
            let id = call.id("track")?;
            let from = project
                .tracks
                .iter()
                .position(|track| track.id == id)
                .ok_or_else(|| no(Kind::Track, id))?;
            shift(&mut project.tracks, from, call.fit("to")?);
        }
        "track.strip" => set_strip(&mut track_mut(project, call.id("track")?)?.strip, &call)?,
        "track.arm" => track_mut(project, call.id("track")?)?.armed = call.flag("armed")?,
        "track.live" => track_mut(project, call.id("track")?)?.live = call.flag("live")?,
        "track.input" => {
            let (first, port) = (call.opt_fit("first")?, call.opt_fit("port")?);
            let channel = call.opt_fit("channel")?;
            let input = match (call.int("source")?, first, port, channel) {
                (0, None, None, None) => None,
                (1, Some(first), None, None) => Some(Input::Hardware { first }),
                (2, None, Some(port), channel) => Some(Input::Midi { port, channel }),
                _ => return Err(bad("source", "its other arguments do not go with it")),
            };
            track_mut(project, call.id("track")?)?.input = input;
        }
        "track.base" => {
            let base = call.base("base").unwrap_or(TimeBase::Musical);
            let tempo = project.tempo.clone();
            let track = track_mut(project, call.id("track")?)?;
            let moved = |at: Position| {
                at.on(base, &tempo)
                    .ok_or_else(|| bad("base", "a place does not fit the other clock"))
            };
            for clip in &mut track.clips {
                clip.at = moved(clip.at)?;
            }
            for point in track.curves.iter_mut().flat_map(|curve| &mut curve.points) {
                point.at = moved(point.at)?;
            }
            // Two points of a curve a tick apart may fall on one sample.
            for curve in &mut track.curves {
                curve.points.dedup_by_key(|point| point.at);
            }
            track.base = base;
            track.sort_clips();
        }
        "bus.add" => {
            let id = make();
            let bus = Bus {
                id,
                name: call.text("name")?.to_owned(),
                channels: call.opt_fit("channels")?.unwrap_or(2),
                base: call.base("base").unwrap_or(TimeBase::Musical),
                output: Output::None,
                assistant: call.args.flag(spec, "assistant").unwrap_or(false),
                strip: Strip::default(),
                sends: Vec::new(),
                nodes: Vec::new(),
                curves: Vec::new(),
            };
            let at = call.opt_fit::<usize>("at")?.unwrap_or(usize::MAX);
            project
                .buses
                .insert(at.min(project.buses.len()), bus.into());
            made.push((Kind::Bus, id));
        }
        "bus.remove" => {
            let id = call.id("bus")?;
            bus_mut(project, id)?;
            project.buses.retain(|bus| bus.id != id);
            // What went to it goes nowhere. Only what did is touched:
            // the rest stays shared with the project before.
            let goes = |output: Output, sends: &[Send]| {
                output == Output::Bus(id) || sends.iter().any(|send| send.to == id)
            };
            let tracks: Vec<Id> = project
                .tracks
                .iter()
                .filter(|track| goes(track.output, &track.sends))
                .map(|track| track.id)
                .collect();
            let buses: Vec<Id> = project
                .buses
                .iter()
                .filter(|bus| goes(bus.output, &bus.sends))
                .map(|bus| bus.id)
                .collect();
            for channel in tracks.into_iter().chain(buses) {
                let channel = channel_mut(project, channel)?;
                if *channel.output == Output::Bus(id) {
                    *channel.output = Output::None;
                }
                channel.sends.retain(|send| send.to != id);
            }
        }
        "bus.rename" => {
            call.text("name")?
                .clone_into(&mut bus_mut(project, call.id("bus")?)?.name);
        }
        "bus.move" => {
            let id = call.id("bus")?;
            let from = project
                .buses
                .iter()
                .position(|bus| bus.id == id)
                .ok_or_else(|| no(Kind::Bus, id))?;
            shift(&mut project.buses, from, call.fit("to")?);
        }
        "bus.strip" => set_strip(&mut bus_mut(project, call.id("bus")?)?.strip, &call)?,
        "route.output" => {
            let (bus, first) = (call.args.id(spec, "bus"), call.opt_fit("first")?);
            let output = match (call.int("to")?, bus, first) {
                (0, None, None) => Output::None,
                (1, Some(bus), None) => Output::Bus(bus),
                (2, None, Some(first)) => Output::Hardware { first },
                _ => return Err(bad("to", "its other arguments do not go with it")),
            };
            *channel_mut(project, call.id("from")?)?.output = output;
        }
        "route.send" => {
            let to = call.id("to")?;
            let (gain, pre) = (call.opt_fit("gain")?, call.args.flag(spec, "pre"));
            let channel = channel_mut(project, call.id("from")?)?;
            match channel.sends.iter_mut().find(|send| send.to == to) {
                Some(send) => {
                    send.gain_mdb = gain.unwrap_or(send.gain_mdb);
                    send.pre = pre.unwrap_or(send.pre);
                }
                None => channel.sends.push(Send {
                    to,
                    gain_mdb: gain.unwrap_or(0),
                    pre: pre.unwrap_or(false),
                }),
            }
        }
        "route.unsend" => {
            let to = call.id("to")?;
            let channel = channel_mut(project, call.id("from")?)?;
            let before = channel.sends.len();
            channel.sends.retain(|send| send.to != to);
            if channel.sends.len() == before {
                return Err(no(Kind::Bus, to));
            }
        }
        "node.add" => {
            let id = make();
            let node = Node {
                id,
                kind: call.text("kind")?.to_owned(),
                params: Vec::new(),
                delay: call.opt_fit("delay")?.unwrap_or(0),
                bypassed: false,
            };
            let at = call.opt_fit::<usize>("at")?.unwrap_or(usize::MAX);
            let channel = channel_mut(project, call.id("on")?)?;
            channel.nodes.insert(at.min(channel.nodes.len()), node);
            made.push((Kind::Node, id));
        }
        "node.remove" | "node.move" | "node.param" | "node.bypass" => {
            let id = call.id("node")?;
            let channel = channel_mut(project, channel_of_node(project, id)?)?;
            let at = channel
                .nodes
                .iter()
                .position(|node| node.id == id)
                .ok_or_else(|| no(Kind::Node, id))?;
            match spec.name {
                "node.remove" => {
                    channel.nodes.remove(at);
                    channel.curves.retain(
                        |curve| !matches!(curve.target, Target::Node { node, .. } if node == id),
                    );
                }
                "node.move" => shift(channel.nodes, at, call.fit("to")?),
                "node.bypass" => channel.nodes[at].bypassed = call.flag("bypassed")?,
                _ => {
                    let param: u32 = call.fit("param")?;
                    let params = &mut channel.nodes[at].params;
                    let found = params.binary_search_by_key(&param, |(number, _)| *number);
                    match (found, call.opt("value")) {
                        (Ok(place), Some(value)) => params[place].1 = value,
                        (Ok(place), None) => {
                            params.remove(place);
                        }
                        (Err(place), Some(value)) => params.insert(place, (param, value)),
                        (Err(_), None) => {}
                    }
                }
            }
        }
        "curve.set" | "curve.clear" => {
            let target = target(&call)?;
            let channel = channel_mut(project, call.id("on")?)?;
            let had = channel.curves.len();
            channel.curves.retain(|curve| curve.target != target);
            if spec.name == "curve.clear" {
                if channel.curves.len() == had {
                    return Err(Refusal::NotFound("a curve of this target".to_owned()));
                }
            } else {
                let rows = call.args.table(spec, "points").unwrap_or(&[]);
                let mut points = Vec::with_capacity(rows.len());
                for row in rows {
                    let shape = match row[2] {
                        0 => Shape::Step,
                        1 => Shape::Linear,
                        _ => return Err(bad("points", "a shape is 0 or 1")),
                    };
                    if row[0] < 0 {
                        return Err(bad("points", "a place is not before the start"));
                    }
                    points.push(CurvePoint {
                        at: place(channel.base, row[0]),
                        value: row[1],
                        shape,
                    });
                }
                channel.curves.push(Curve { target, points });
                channel.curves.sort_by_key(|curve| curve.target);
            }
        }
        "resource.add" => {
            let id = make();
            let (rate, channels) = (call.opt_fit("rate")?, call.opt_fit("channels")?);
            let format = call.opt("format");
            let media = match (call.int("media")?, rate, channels, format) {
                (0, Some(rate), Some(channels), Some(format)) => Media::Audio {
                    rate,
                    channels,
                    format: match format {
                        0 => SampleFormat::Int16,
                        1 => SampleFormat::Int24,
                        _ => SampleFormat::Float32,
                    },
                },
                (0, ..) => return Err(bad("media", "sound has a rate, channels and a format")),
                (_, None, None, None) => Media::Midi,
                _ => return Err(bad("media", "MIDI has no rate, channels or format")),
            };
            let resource = Resource {
                id,
                media,
                length: call.fit("length")?,
                hash: call.args.text(spec, "hash").map(hash_of).transpose()?,
                take: None,
            };
            project.add_resource(resource);
            made.push((Kind::Resource, id));
        }
        "resource.remove" => {
            let id = call.id("resource")?;
            project.resource(id).ok_or_else(|| no(Kind::Resource, id))?;
            let user = project
                .tracks
                .iter()
                .flat_map(|track| &track.clips)
                .find(|clip| clip.resource == id);
            if let Some(clip) = user {
                return Err(Refusal::InUse(clip.id.text(Kind::Clip)));
            }
            project.resources.retain(|resource| resource.id != id);
        }
        "clip.add" => {
            let id = make();
            let resource = call.id("resource")?;
            let length = project
                .resource(resource)
                .ok_or_else(|| no(Kind::Resource, resource))?
                .length;
            let offset: u64 = call.opt_fit("offset")?.unwrap_or(0);
            let track = track_mut(project, call.id("track")?)?;
            track.clips.push(Clip {
                id,
                resource,
                at: place(track.base, call.int("at")?),
                offset,
                length: call
                    .opt_fit("length")?
                    .unwrap_or_else(|| length.saturating_sub(offset)),
                gain_mdb: call.opt_fit("gain")?.unwrap_or(0),
                fade_in: call.opt_fit("fade_in")?.unwrap_or(0),
                fade_out: call.opt_fit("fade_out")?.unwrap_or(0),
                muted: call.args.flag(spec, "muted").unwrap_or(false),
            });
            track.sort_clips();
            made.push((Kind::Clip, id));
        }
        "clip.remove" => {
            let id = call.id("clip")?;
            let (track, _) = clip_of(project, id)?;
            track_mut(project, track)?
                .clips
                .retain(|clip| clip.id != id);
        }
        "clip.move" => {
            let id = call.id("clip")?;
            let (from, mut clip) = clip_of(project, id)?;
            let (at, to) = (call.opt("at"), call.args.id(spec, "track"));
            if at.is_none() && to.is_none() {
                return Err(bad("at", "one of at and track is needed"));
            }
            let to = to.unwrap_or(from);
            let base = project.track(to).ok_or_else(|| no(Kind::Track, to))?.base;
            if base != clip.at.base() {
                return Err(bad("track", "the track is on the other clock"));
            }
            if let Some(at) = at {
                clip.at = place(base, at);
            }
            track_mut(project, from)?
                .clips
                .retain(|other| other.id != id);
            let track = track_mut(project, to)?;
            track.clips.push(clip);
            track.sort_clips();
        }
        "clip.trim" => {
            let id = call.id("clip")?;
            let at = call.opt("at");
            let (offset, length) = (call.opt_fit("offset")?, call.opt_fit("length")?);
            if at.is_none() && offset.is_none() && length.is_none() {
                return Err(bad("at", "one of at, offset and length is needed"));
            }
            with_clip(project, id, |clip| {
                if let Some(at) = at {
                    clip.at = place(clip.at.base(), at);
                }
                clip.offset = offset.unwrap_or(clip.offset);
                clip.length = length.unwrap_or(clip.length);
            })?;
        }
        "clip.gain" => {
            let gain = call.fit("gain")?;
            with_clip(project, call.id("clip")?, |clip| clip.gain_mdb = gain)?;
        }
        "clip.fade" => {
            let (fade_in, fade_out) = (call.opt_fit("fade_in")?, call.opt_fit("fade_out")?);
            if fade_in.is_none() && fade_out.is_none() {
                return Err(bad("fade_in", "one of fade_in and fade_out is needed"));
            }
            with_clip(project, call.id("clip")?, |clip| {
                clip.fade_in = fade_in.unwrap_or(clip.fade_in);
                clip.fade_out = fade_out.unwrap_or(clip.fade_out);
            })?;
        }
        "clip.mute" => {
            let muted = call.flag("muted")?;
            with_clip(project, call.id("clip")?, |clip| clip.muted = muted)?;
        }
        "clip.split" => {
            let id = call.id("clip")?;
            let at = call.int("at")?;
            let (track, clip) = clip_of(project, id)?;
            let cut = {
                let track = project.track(track).ok_or_else(|| no(Kind::Track, track))?;
                cut_of(project, track, &clip, at)?
            };
            let second = make();
            let track = track_mut(project, track)?;
            let rest = clip.length - cut;
            track.clips.push(Clip {
                id: second,
                at: place(track.base, at),
                offset: clip.offset + cut,
                length: rest,
                fade_in: 0,
                fade_out: clip.fade_out.min(rest),
                ..clip
            });
            if let Some(first) = track.clips.iter_mut().find(|other| other.id == id) {
                first.length = cut;
                first.fade_in = clip.fade_in.min(cut);
                first.fade_out = 0;
            }
            track.sort_clips();
            made.push((Kind::Clip, second));
        }
        "tempo.set" => {
            let ns: Option<u64> = call.opt_fit("ns_per_quarter")?;
            let millibpm: Option<u64> = call.opt_fit("millibpm")?;
            let ns = match (ns, millibpm) {
                (Some(ns), None) => ns,
                (None, Some(millibpm)) => ns_per_quarter_of_millibpm(millibpm)
                    .ok_or_else(|| bad("millibpm", "not a tempo"))?,
                _ => return Err(bad("ns_per_quarter", "one of ns_per_quarter and millibpm")),
            };
            let map = project
                .tempo
                .with_point(TempoPoint::step(call.int("at")?, ns))
                .map_err(|error| Refusal::Time(error.to_string()))?;
            project.tempo = map.into();
        }
        "tempo.remove" => {
            let map = project
                .tempo
                .without_point(call.int("at")?)
                .map_err(|error| Refusal::Time(error.to_string()))?;
            project.tempo = map.into();
        }
        "meter.set" => {
            let point = MeterPoint {
                tick: call.int("at")?,
                beats: call.fit("beats")?,
                unit: call.fit("unit")?,
            };
            let map = project
                .meter
                .with_point(point)
                .map_err(|error| Refusal::Time(error.to_string()))?;
            project.meter = map.into();
        }
        "meter.remove" => {
            let map = project
                .meter
                .without_point(call.int("at")?)
                .map_err(|error| Refusal::Time(error.to_string()))?;
            project.meter = map.into();
        }
        other => return Err(Refusal::UnknownCommand(other.to_owned())),
    }
    Ok(made)
}
