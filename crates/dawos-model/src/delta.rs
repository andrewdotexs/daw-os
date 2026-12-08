//! What changed between two projects (step P2.2d, ADR 0029 point 2).
//!
//! A [`Change`] says of one thing what it was and what it is. The list
//! of the changes from a project to another is found by [`diff`], by
//! comparing the two: a command does not have to remember what it
//! touched, and so it cannot forget. [`apply`] makes the second project
//! from the first and the list, and refuses if the first is not the one
//! the list was made from; [`invert`] gives the list that goes back.
//!
//! The things a change is about:
//!
//! - the name of the project, its tempo map, its metre;
//! - the head of a track or of a bus: all of it but its clips and its
//!   curves;
//! - the order of the tracks, and of the buses;
//! - one clip of a track; one curve of a track or of a bus;
//! - one resource.
//!
//! So a clip moved is a change of some sixty bytes, whatever the track
//! it is on holds.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::sync::Arc;

use dawos_codec::cbor::{self, Decoder, Error, Map};
use dawos_codec::id::Id;

use crate::codec::{
    missing, read_bus, read_clip, read_curve, read_id, read_list, read_meter_point, read_resource,
    read_tempo_point, read_track, write_bus, write_clip, write_curve, write_list,
    write_meter_point, write_resource, write_tempo_point, write_track,
};
use crate::project::{Bus, Clip, Curve, Fault, Project, Resource, Track};
use crate::time::{MeterMap, MeterPoint, TempoMap, TempoPoint};

/// One thing that changed: what it was, what it is. `None` is "not
/// there".
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    /// The name of the project.
    Name {
        /// The name before.
        before: String,
        /// The name after.
        after: String,
    },
    /// The tempo map, whole.
    Tempo {
        /// Its points before.
        before: Vec<TempoPoint>,
        /// Its points after.
        after: Vec<TempoPoint>,
    },
    /// The metre, whole.
    Meter {
        /// Its points before.
        before: Vec<MeterPoint>,
        /// Its points after.
        after: Vec<MeterPoint>,
    },
    /// A track but for its clips and its curves, which are empty here.
    Track {
        /// The track before.
        before: Option<Arc<Track>>,
        /// The track after.
        after: Option<Arc<Track>>,
    },
    /// A bus but for its curves, which are empty here.
    Bus {
        /// The bus before.
        before: Option<Arc<Bus>>,
        /// The bus after.
        after: Option<Arc<Bus>>,
    },
    /// The order of the tracks.
    Tracks {
        /// Their identifiers before.
        before: Vec<Id>,
        /// Their identifiers after.
        after: Vec<Id>,
    },
    /// The order of the buses.
    Buses {
        /// Their identifiers before.
        before: Vec<Id>,
        /// Their identifiers after.
        after: Vec<Id>,
    },
    /// A clip of a track.
    Clip {
        /// The track.
        track: Id,
        /// The clip before.
        before: Option<Clip>,
        /// The clip after.
        after: Option<Clip>,
    },
    /// A curve of a track or of a bus.
    Curve {
        /// The track or the bus.
        on: Id,
        /// The curve before.
        before: Option<Curve>,
        /// The curve after.
        after: Option<Curve>,
    },
    /// A resource.
    Resource {
        /// The resource before.
        before: Option<Arc<Resource>>,
        /// The resource after.
        after: Option<Arc<Resource>>,
    },
}

/// A list of changes was not made from the project it is applied to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Diverged(pub &'static str);

impl fmt::Display for Diverged {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "the changes are not of this project: {} is not as they say",
            self.0
        )
    }
}

impl std::error::Error for Diverged {}

fn track_head(track: &Track) -> Track {
    Track {
        id: track.id,
        name: track.name.clone(),
        content: track.content,
        channels: track.channels,
        base: track.base,
        input: track.input,
        output: track.output,
        armed: track.armed,
        live: track.live,
        strip: track.strip,
        sends: track.sends.clone(),
        nodes: track.nodes.clone(),
        clips: Vec::new(),
        curves: Vec::new(),
    }
}

fn bus_head(bus: &Bus) -> Bus {
    Bus {
        id: bus.id,
        name: bus.name.clone(),
        channels: bus.channels,
        base: bus.base,
        output: bus.output,
        assistant: bus.assistant,
        strip: bus.strip,
        sends: bus.sends.clone(),
        nodes: bus.nodes.clone(),
        curves: Vec::new(),
    }
}

fn diff_curves(on: Id, before: &[Curve], after: &[Curve], changes: &mut Vec<Change>) {
    if before == after {
        return;
    }
    for curve in before {
        let now = after.iter().find(|other| other.target == curve.target);
        if now != Some(curve) {
            changes.push(Change::Curve {
                on,
                before: Some(curve.clone()),
                after: now.cloned(),
            });
        }
    }
    for curve in after {
        if !before.iter().any(|other| other.target == curve.target) {
            changes.push(Change::Curve {
                on,
                before: None,
                after: Some(curve.clone()),
            });
        }
    }
}

fn diff_clips(track: Id, before: &[Clip], after: &[Clip], changes: &mut Vec<Change>) {
    // Most changes of a track do not touch its clips: two lists that
    // are the same are told so at once, without sorting them by name.
    if before == after {
        return;
    }
    let mut were: BTreeMap<Id, &Clip> = before.iter().map(|clip| (clip.id, clip)).collect();
    for clip in after {
        let was = were.remove(&clip.id);
        if was != Some(clip) {
            changes.push(Change::Clip {
                track,
                before: was.copied(),
                after: Some(*clip),
            });
        }
    }
    for clip in before {
        if were.contains_key(&clip.id) {
            changes.push(Change::Clip {
                track,
                before: Some(*clip),
                after: None,
            });
        }
    }
}

fn diff_track(before: Option<&Track>, after: Option<&Track>, changes: &mut Vec<Change>) {
    let heads = (before.map(track_head), after.map(track_head));
    if heads.0 != heads.1 {
        changes.push(Change::Track {
            before: heads.0.map(Arc::new),
            after: heads.1.map(Arc::new),
        });
    }
    let Some(id) = before.or(after).map(|track| track.id) else {
        return;
    };
    diff_clips(
        id,
        before.map_or(&[], |track| &track.clips),
        after.map_or(&[], |track| &track.clips),
        changes,
    );
    diff_curves(
        id,
        before.map_or(&[], |track| &track.curves),
        after.map_or(&[], |track| &track.curves),
        changes,
    );
}

fn diff_bus(before: Option<&Bus>, after: Option<&Bus>, changes: &mut Vec<Change>) {
    let heads = (before.map(bus_head), after.map(bus_head));
    if heads.0 != heads.1 {
        changes.push(Change::Bus {
            before: heads.0.map(Arc::new),
            after: heads.1.map(Arc::new),
        });
    }
    let Some(id) = before.or(after).map(|bus| bus.id) else {
        return;
    };
    diff_curves(
        id,
        before.map_or(&[], |bus| &bus.curves),
        after.map_or(&[], |bus| &bus.curves),
        changes,
    );
}

/// The pairs, by identifier, of the things of two lists that are not
/// the very same piece of memory in both.
fn pairs<'a, T>(
    before: &'a [Arc<T>],
    after: &'a [Arc<T>],
    id: impl Fn(&T) -> Id,
) -> Vec<(Option<&'a T>, Option<&'a T>)> {
    let same = before.len() == after.len()
        && before
            .iter()
            .zip(after)
            .all(|(one, other)| Arc::ptr_eq(one, other));
    if same {
        return Vec::new();
    }
    let mut were: BTreeMap<Id, &Arc<T>> = before.iter().map(|one| (id(one), one)).collect();
    let mut pairs = Vec::new();
    for now in after {
        match were.remove(&id(now)) {
            Some(was) if Arc::ptr_eq(was, now) => {}
            was => pairs.push((was.map(Arc::as_ref), Some(now.as_ref()))),
        }
    }
    for was in before {
        if were.contains_key(&id(was)) {
            pairs.push((Some(was.as_ref()), None));
        }
    }
    pairs
}

/// What changed from `before` to `after`. Two projects that share what
/// did not change, as a command leaves them, cost what changed and no
/// more.
#[must_use]
pub fn diff(before: &Project, after: &Project) -> Vec<Change> {
    let mut changes = Vec::new();
    if before.name != after.name {
        changes.push(Change::Name {
            before: before.name.clone(),
            after: after.name.clone(),
        });
    }
    if !Arc::ptr_eq(&before.tempo, &after.tempo) && before.tempo != after.tempo {
        changes.push(Change::Tempo {
            before: before.tempo.points().collect(),
            after: after.tempo.points().collect(),
        });
    }
    if !Arc::ptr_eq(&before.meter, &after.meter) && before.meter != after.meter {
        changes.push(Change::Meter {
            before: before.meter.points().collect(),
            after: after.meter.points().collect(),
        });
    }
    for (was, now) in pairs(&before.resources, &after.resources, |resource| resource.id) {
        if was != now {
            changes.push(Change::Resource {
                before: was.map(|resource| Arc::new(*resource)),
                after: now.map(|resource| Arc::new(*resource)),
            });
        }
    }
    for (was, now) in pairs(&before.buses, &after.buses, |bus| bus.id) {
        diff_bus(was, now, &mut changes);
    }
    for (was, now) in pairs(&before.tracks, &after.tracks, |track| track.id) {
        diff_track(was, now, &mut changes);
    }
    let order = |tracks: &[Arc<Track>]| tracks.iter().map(|track| track.id).collect::<Vec<_>>();
    if order(&before.tracks) != order(&after.tracks) {
        changes.push(Change::Tracks {
            before: order(&before.tracks),
            after: order(&after.tracks),
        });
    }
    let order = |buses: &[Arc<Bus>]| buses.iter().map(|bus| bus.id).collect::<Vec<_>>();
    if order(&before.buses) != order(&after.buses) {
        changes.push(Change::Buses {
            before: order(&before.buses),
            after: order(&after.buses),
        });
    }
    changes
}

/// The changes that undo these.
#[must_use]
pub fn invert(changes: &[Change]) -> Vec<Change> {
    changes
        .iter()
        .cloned()
        .map(|change| match change {
            Change::Name { before, after } => Change::Name {
                before: after,
                after: before,
            },
            Change::Tempo { before, after } => Change::Tempo {
                before: after,
                after: before,
            },
            Change::Meter { before, after } => Change::Meter {
                before: after,
                after: before,
            },
            Change::Track { before, after } => Change::Track {
                before: after,
                after: before,
            },
            Change::Bus { before, after } => Change::Bus {
                before: after,
                after: before,
            },
            Change::Tracks { before, after } => Change::Tracks {
                before: after,
                after: before,
            },
            Change::Buses { before, after } => Change::Buses {
                before: after,
                after: before,
            },
            Change::Clip {
                track,
                before,
                after,
            } => Change::Clip {
                track,
                before: after,
                after: before,
            },
            Change::Curve { on, before, after } => Change::Curve {
                on,
                before: after,
                after: before,
            },
            Change::Resource { before, after } => Change::Resource {
                before: after,
                after: before,
            },
        })
        .collect()
}

/// The curves of a track or of a bus, to change them.
fn curves_mut(project: &mut Project, on: Id) -> Option<&mut Vec<Curve>> {
    if project.track(on).is_some() {
        return project.track_mut(on).map(|track| &mut track.curves);
    }
    project.bus_mut(on).map(|bus| &mut bus.curves)
}

/// Put `after` where `before` is in a list kept by a key.
fn put<T: Clone + PartialEq, K: PartialEq>(
    list: &mut Vec<T>,
    key: impl Fn(&T) -> K,
    before: Option<&T>,
    after: Option<&T>,
    what: &'static str,
) -> Result<(), Diverged> {
    let Some(k) = before.or(after).map(&key) else {
        return Ok(());
    };
    let at = list.iter().position(|one| key(one) == k);
    match (at, before, after) {
        (Some(at), Some(before), after) if list[at] == *before => {
            match after {
                Some(after) => list[at] = after.clone(),
                None => {
                    list.remove(at);
                }
            }
            Ok(())
        }
        (None, None, Some(after)) => {
            list.push(after.clone());
            Ok(())
        }
        _ => Err(Diverged(what)),
    }
}

fn reorder<T>(
    list: &mut Vec<Arc<T>>,
    id: impl Fn(&T) -> Id,
    after: &[Id],
    what: &'static str,
) -> Result<(), Diverged> {
    let mut left: BTreeMap<Id, Arc<T>> = list.drain(..).map(|one| (id(&one), one)).collect();
    for wanted in after {
        list.push(left.remove(wanted).ok_or(Diverged(what))?);
    }
    if left.is_empty() {
        Ok(())
    } else {
        Err(Diverged(what))
    }
}

/// The project that `changes` make of `project`.
///
/// What is added is added first, what is taken away last, so the order
/// of the list does not matter: the list that [`invert`] gives is
/// applied the same way.
///
/// # Errors
///
/// [`Diverged`] when something is not as the changes say it was. The
/// project given is not touched.
pub fn apply(project: &Project, changes: &[Change]) -> Result<Project, Diverged> {
    let mut next = project.clone();
    let order = |tracks: &[Arc<Track>]| tracks.iter().map(|track| track.id).collect::<Vec<_>>();
    let bus_order = |buses: &[Arc<Bus>]| buses.iter().map(|bus| bus.id).collect::<Vec<_>>();
    // The order is as it was said to be, before anything is added.
    for change in changes {
        match change {
            Change::Tracks { before, .. } if *before != order(&next.tracks) => {
                return Err(Diverged("the order of the tracks"));
            }
            Change::Buses { before, .. } if *before != bus_order(&next.buses) => {
                return Err(Diverged("the order of the buses"));
            }
            _ => {}
        }
    }
    // What is added.
    for change in changes {
        match change {
            Change::Resource {
                before: None,
                after: Some(resource),
            } => {
                if !next.add_resource(**resource) {
                    return Err(Diverged("a resource"));
                }
            }
            Change::Track {
                before: None,
                after: Some(track),
            } => {
                if next.track(track.id).is_some() {
                    return Err(Diverged("a track"));
                }
                next.tracks.push(Arc::clone(track));
            }
            Change::Bus {
                before: None,
                after: Some(bus),
            } => {
                if next.bus(bus.id).is_some() {
                    return Err(Diverged("a bus"));
                }
                next.buses.push(Arc::clone(bus));
            }
            _ => {}
        }
    }
    // What is changed where it is.
    let mut sorted = BTreeSet::new();
    for change in changes {
        match change {
            Change::Name { before, after } => {
                if next.name != *before {
                    return Err(Diverged("the name"));
                }
                next.name.clone_from(after);
            }
            Change::Tempo { before, after } => {
                if !next.tempo.points().eq(before.iter().copied()) {
                    return Err(Diverged("the tempo"));
                }
                let map = TempoMap::new(next.rate(), after).map_err(|_| Diverged("the tempo"))?;
                next.tempo = Arc::new(map);
            }
            Change::Meter { before, after } => {
                if !next.meter.points().eq(before.iter().copied()) {
                    return Err(Diverged("the metre"));
                }
                next.meter = Arc::new(MeterMap::new(after).map_err(|_| Diverged("the metre"))?);
            }
            Change::Track {
                before: Some(before),
                after: Some(after),
            } => {
                let track = next
                    .track_mut(before.id)
                    .filter(|track| track_head(track) == **before && after.id == before.id)
                    .ok_or(Diverged("a track"))?;
                let clips = std::mem::take(&mut track.clips);
                let curves = std::mem::take(&mut track.curves);
                *track = Track {
                    clips,
                    curves,
                    ..track_head(after)
                };
            }
            Change::Bus {
                before: Some(before),
                after: Some(after),
            } => {
                let bus = next
                    .bus_mut(before.id)
                    .filter(|bus| bus_head(bus) == **before && after.id == before.id)
                    .ok_or(Diverged("a bus"))?;
                let curves = std::mem::take(&mut bus.curves);
                *bus = Bus {
                    curves,
                    ..bus_head(after)
                };
            }
            Change::Clip {
                track,
                before,
                after,
            } => {
                let track = next.track_mut(*track).ok_or(Diverged("a clip"))?;
                put(
                    &mut track.clips,
                    |clip| clip.id,
                    before.as_ref(),
                    after.as_ref(),
                    "a clip",
                )?;
                sorted.insert(track.id);
            }
            Change::Curve { on, before, after } => {
                let curves = curves_mut(&mut next, *on).ok_or(Diverged("a curve"))?;
                put(
                    curves,
                    |curve| curve.target,
                    before.as_ref(),
                    after.as_ref(),
                    "a curve",
                )?;
                curves.sort_by_key(|curve| curve.target);
            }
            _ => {}
        }
    }
    for track in sorted {
        if let Some(track) = next.track_mut(track) {
            track.sort_clips();
        }
    }
    // What is taken away.
    for change in changes {
        match change {
            Change::Track {
                before: Some(before),
                after: None,
            } => {
                let at = next
                    .tracks
                    .iter()
                    .position(|track| **track == **before)
                    .ok_or(Diverged("a track"))?;
                next.tracks.remove(at);
            }
            Change::Bus {
                before: Some(before),
                after: None,
            } => {
                let at = next
                    .buses
                    .iter()
                    .position(|bus| **bus == **before)
                    .ok_or(Diverged("a bus"))?;
                next.buses.remove(at);
            }
            Change::Resource {
                before: Some(before),
                after,
            } => {
                let at = next
                    .resources
                    .iter()
                    .position(|resource| **resource == **before)
                    .ok_or(Diverged("a resource"))?;
                match after {
                    Some(after) if after.id == before.id => next.resources[at] = Arc::clone(after),
                    Some(_) => return Err(Diverged("a resource")),
                    None => {
                        next.resources.remove(at);
                    }
                }
            }
            _ => {}
        }
    }
    // The order, of what is there now.
    for change in changes {
        match change {
            Change::Tracks { after, .. } => {
                reorder(
                    &mut next.tracks,
                    |track| track.id,
                    after,
                    "the order of the tracks",
                )?;
            }
            Change::Buses { after, .. } => {
                reorder(
                    &mut next.buses,
                    |bus| bus.id,
                    after,
                    "the order of the buses",
                )?;
            }
            _ => {}
        }
    }
    Ok(next)
}

/// Whether `project`, which was one that may exist before `changes`,
/// still is: the checks of [`Project::check`] on what the changes
/// touch, and no more. A whole check of a large project costs
/// milliseconds; this costs what was touched.
///
/// What it does not see: an identifier used twice in two different
/// tracks. Identifiers are made by the session, never taken from who
/// asks.
///
/// # Errors
///
/// The first thing found wrong.
pub fn check_after(project: &Project, changes: &[Change]) -> Result<(), Fault> {
    let mut channels = BTreeSet::new();
    let (mut ways, mut rings, mut resources) = (false, false, false);
    for change in changes {
        match change {
            Change::Name { .. } => project.check_name()?,
            Change::Tempo { .. } | Change::Meter { .. } | Change::Tracks { .. } => {}
            Change::Buses { .. } => rings = true,
            Change::Track { after, .. } => {
                channels.extend(after.as_ref().map(|track| track.id));
            }
            Change::Bus { before, after } => {
                rings = true;
                ways |= before.is_some() && after.is_none();
                channels.extend(after.as_ref().map(|bus| bus.id));
            }
            Change::Clip { track, .. } => {
                channels.insert(*track);
            }
            Change::Curve { on, .. } => {
                channels.insert(*on);
            }
            Change::Resource { before, after } => {
                if let Some(resource) = after {
                    Project::check_resource(resource)?;
                }
                resources |= before.is_some();
            }
        }
    }
    for channel in channels {
        project.check_channel(channel)?;
    }
    if ways {
        project.check_ways()?;
    }
    if rings {
        project.check_rings()?;
    }
    if resources {
        // A resource went or changed: every clip that plays one is
        // looked at again.
        let ids: Vec<Id> = project.tracks.iter().map(|track| track.id).collect();
        for id in ids {
            project.check_channel(id)?;
        }
    }
    Ok(())
}

// Change: 1 what it is about, 2 the track or the bus it is in, 3 what
// it was, 4 what it is. What it is about: 1 the name, 2 the tempo, 3
// the metre, 4 a track, 5 a bus, 6 the order of the tracks, 7 the order
// of the buses, 8 a clip, 9 a curve, 10 a resource.
fn write_ids(ids: &[Id]) -> Vec<u8> {
    let mut map = Map::new();
    let mut bytes = Vec::with_capacity(ids.len() * 16);
    for id in ids {
        bytes.extend_from_slice(&id.to_bytes());
    }
    map.bytes(1, &bytes);
    map.finish()
}

fn read_ids(decoder: &mut Decoder<'_>) -> Result<Vec<Id>, Error> {
    let mut ids = Vec::new();
    cbor::read_map(decoder, |key, decoder| {
        if key != 1 {
            return Ok(false);
        }
        let at = decoder.position();
        let bytes = decoder.bytes()?;
        if bytes.len() % 16 != 0 {
            return Err(Error::message("identifiers are 16 bytes each").at(at));
        }
        for chunk in bytes.chunks_exact(16) {
            let mut one = [0; 16];
            one.copy_from_slice(chunk);
            ids.push(
                Id::from_bytes(one)
                    .map_err(|_| Error::message("not an identifier made here").at(at))?,
            );
        }
        Ok(true)
    })?;
    Ok(ids)
}

fn write_change(change: &Change) -> Vec<u8> {
    let mut map = Map::new();
    let sides = |map: &mut Map, kind: u64, on: Option<Id>, sides: [Option<Vec<u8>>; 2]| {
        map.u64(1, kind);
        if let Some(on) = on {
            map.bytes(2, &on.to_bytes());
        }
        for (key, side) in [3, 4].into_iter().zip(sides) {
            if let Some(side) = side {
                map.item(key, &side);
            }
        }
    };
    match change {
        Change::Name { before, after } => {
            map.u64(1, 1).text(3, before).text(4, after);
        }
        Change::Tempo { before, after } => sides(
            &mut map,
            2,
            None,
            [before, after].map(|points| Some(write_list(points, write_tempo_point))),
        ),
        Change::Meter { before, after } => sides(
            &mut map,
            3,
            None,
            [before, after].map(|points| Some(write_list(points, write_meter_point))),
        ),
        Change::Track { before, after } => sides(
            &mut map,
            4,
            None,
            [before, after].map(|track| track.as_deref().map(write_track)),
        ),
        Change::Bus { before, after } => sides(
            &mut map,
            5,
            None,
            [before, after].map(|bus| bus.as_deref().map(write_bus)),
        ),
        Change::Tracks { before, after } => sides(
            &mut map,
            6,
            None,
            [before, after].map(|ids| Some(write_ids(ids))),
        ),
        Change::Buses { before, after } => sides(
            &mut map,
            7,
            None,
            [before, after].map(|ids| Some(write_ids(ids))),
        ),
        Change::Clip {
            track,
            before,
            after,
        } => sides(
            &mut map,
            8,
            Some(*track),
            [before, after].map(|clip| clip.as_ref().map(write_clip)),
        ),
        Change::Curve { on, before, after } => sides(
            &mut map,
            9,
            Some(*on),
            [before, after].map(|curve| curve.as_ref().map(write_curve)),
        ),
        Change::Resource { before, after } => sides(
            &mut map,
            10,
            None,
            [before, after].map(|resource| resource.as_deref().map(write_resource)),
        ),
    }
    map.finish()
}

/// One side of a change, as it was read.
enum Side {
    Text(String),
    Tempo(Vec<TempoPoint>),
    Meter(Vec<MeterPoint>),
    Track(Track),
    Bus(Bus),
    Ids(Vec<Id>),
    Clip(Clip),
    Curve(Curve),
    Resource(Resource),
}

fn read_side(kind: u64, decoder: &mut Decoder<'_>) -> Result<Side, Error> {
    Ok(match kind {
        1 => Side::Text(decoder.str()?.to_owned()),
        2 => Side::Tempo(read_list(decoder, read_tempo_point)?),
        3 => Side::Meter(read_list(decoder, read_meter_point)?),
        4 => Side::Track(read_track(decoder)?),
        5 => Side::Bus(read_bus(decoder)?),
        6 | 7 => Side::Ids(read_ids(decoder)?),
        8 => Side::Clip(read_clip(decoder)?),
        9 => Side::Curve(read_curve(decoder)?),
        10 => Side::Resource(read_resource(decoder)?),
        _ => {
            return Err(Error::message(
                "a change of a kind this program does not know",
            ))
        }
    })
}

fn read_change(decoder: &mut Decoder<'_>) -> Result<Change, Error> {
    let at = decoder.position();
    let (mut kind, mut on, mut before, mut after) = (None, None, None, None);
    cbor::read_map(decoder, |key, decoder| {
        match (key, kind) {
            (1, _) => kind = Some(decoder.u64()?),
            (2, _) => on = Some(read_id(decoder)?),
            (3, Some(kind)) => before = Some(read_side(kind, decoder)?),
            (4, Some(kind)) => after = Some(read_side(kind, decoder)?),
            _ => return Ok(false),
        }
        Ok(true)
    })?;
    let bad = || missing("a change that does not say what it needs").at(at);
    let both = |before: Option<Side>, after: Option<Side>| before.zip(after).ok_or_else(bad);
    let change = match kind.ok_or_else(bad)? {
        1 => match both(before, after)? {
            (Side::Text(before), Side::Text(after)) => Change::Name { before, after },
            _ => return Err(bad()),
        },
        2 => match both(before, after)? {
            (Side::Tempo(before), Side::Tempo(after)) => Change::Tempo { before, after },
            _ => return Err(bad()),
        },
        3 => match both(before, after)? {
            (Side::Meter(before), Side::Meter(after)) => Change::Meter { before, after },
            _ => return Err(bad()),
        },
        6 => match both(before, after)? {
            (Side::Ids(before), Side::Ids(after)) => Change::Tracks { before, after },
            _ => return Err(bad()),
        },
        7 => match both(before, after)? {
            (Side::Ids(before), Side::Ids(after)) => Change::Buses { before, after },
            _ => return Err(bad()),
        },
        _ if before.is_none() && after.is_none() => return Err(bad()),
        4 => {
            let side = |side| match side {
                Some(Side::Track(track)) => {
                    Some(Arc::new(track)).filter(|t| t.clips.is_empty() && t.curves.is_empty())
                }
                _ => None,
            };
            let (had, has) = (before.is_some(), after.is_some());
            let (before, after) = (side(before), side(after));
            if before.is_some() != had || after.is_some() != has {
                return Err(bad());
            }
            Change::Track { before, after }
        }
        5 => {
            let side = |side| match side {
                Some(Side::Bus(bus)) => Some(Arc::new(bus)).filter(|bus| bus.curves.is_empty()),
                _ => None,
            };
            let (had, has) = (before.is_some(), after.is_some());
            let (before, after) = (side(before), side(after));
            if before.is_some() != had || after.is_some() != has {
                return Err(bad());
            }
            Change::Bus { before, after }
        }
        8 => {
            let side = |side| match side {
                Some(Side::Clip(clip)) => Some(clip),
                _ => None,
            };
            Change::Clip {
                track: on.ok_or_else(bad)?,
                before: side(before),
                after: side(after),
            }
        }
        9 => {
            let side = |side| match side {
                Some(Side::Curve(curve)) => Some(curve),
                _ => None,
            };
            let (before, after) = (side(before), side(after));
            let targets = (
                before.as_ref().map(|curve| curve.target),
                after.as_ref().map(|curve| curve.target),
            );
            if matches!(targets, (Some(one), Some(other)) if one != other) {
                return Err(bad());
            }
            Change::Curve {
                on: on.ok_or_else(bad)?,
                before,
                after,
            }
        }
        10 => {
            let side = |side| match side {
                Some(Side::Resource(resource)) => Some(Arc::new(resource)),
                _ => None,
            };
            Change::Resource {
                before: side(before),
                after: side(after),
            }
        }
        _ => return Err(bad()),
    };
    Ok(change)
}

/// A list of changes as one CBOR item.
#[must_use]
pub fn write_changes(changes: &[Change]) -> Vec<u8> {
    write_list(changes, write_change)
}

/// A list of changes from the decoder.
///
/// # Errors
///
/// Bytes that are not a list of changes this program knows.
pub fn read_changes(decoder: &mut Decoder<'_>) -> Result<Vec<Change>, Error> {
    read_list(decoder, read_change)
}
