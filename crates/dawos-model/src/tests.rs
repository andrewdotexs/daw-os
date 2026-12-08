//! The tests of the project and of its bytes.

use std::sync::Arc;

use dawos_codec::crc::crc32c;
use dawos_codec::id::Id;

use crate::codec::{DecodeError, FORMAT};
use crate::project::{
    Curve, CurvePoint, Fault, Input, Media, Output, Position, Project, Send, Shape, Target,
    TimeBase, Track,
};
use crate::sample::{self, Ids};
use crate::time::TICKS_PER_QUARTER;

fn small() -> Project {
    sample::project(8, 4)
}

/// The project after `change`, and what `check` says of it.
fn after(change: impl FnOnce(&mut Project)) -> Result<(), Fault> {
    let mut project = small();
    change(&mut project);
    project.check()
}

fn first_track(project: &mut Project) -> &mut Track {
    Arc::make_mut(&mut project.tracks[0])
}

#[test]
fn the_sample_project_may_exist() {
    assert_eq!(small().check(), Ok(()));
    assert_eq!(sample::project(0, 0).check(), Ok(()));
    let project = sample::project(256, 16);
    assert_eq!(project.check(), Ok(()));
    assert_eq!(project.rate(), 96_000);
    assert_eq!(project.resources.len(), 256);
}

#[test]
fn a_change_makes_a_new_project_and_shares_what_did_not_change() {
    let old = small();
    let mut new = old.clone();
    let id = old.tracks[2].id;
    new.track_mut(id).expect("there").strip.gain_mdb = -3000;

    // The old one is as it was.
    assert_eq!(old.track(id).expect("there").strip.gain_mdb, -6000);
    assert_eq!(new.track(id).expect("there").strip.gain_mdb, -3000);
    assert_eq!(old, small());
    // One track was copied; the others, the buses, the resources and
    // the time are the very same memory.
    for index in 0..old.tracks.len() {
        assert_eq!(
            Arc::ptr_eq(&old.tracks[index], &new.tracks[index]),
            index != 2
        );
    }
    assert!(old
        .buses
        .iter()
        .zip(&new.buses)
        .all(|(a, b)| Arc::ptr_eq(a, b)));
    assert!(old
        .resources
        .iter()
        .zip(&new.resources)
        .all(|(a, b)| Arc::ptr_eq(a, b)));
    assert!(Arc::ptr_eq(&old.tempo, &new.tempo));

    // A second change of the same track in the new project copies
    // nothing more: nobody else holds that copy.
    let copy = Arc::as_ptr(&new.tracks[2]);
    new.track_mut(id).expect("there").armed = true;
    assert_eq!(Arc::as_ptr(&new.tracks[2]), copy);

    // Giving up the new project is letting it go.
    drop(new);
    assert_eq!(Arc::strong_count(&old.tracks[2]), 1);
}

#[test]
fn things_are_found_by_their_identifier() {
    let mut project = small();
    let track = project.tracks[5].id;
    let clip = project.tracks[5].clips[3].id;
    let bus = project.buses[1].id;
    let resource = project.resources[4].id;
    assert_eq!(
        project.track(track).map(|track| track.name.as_str()),
        Some("Traccia 6")
    );
    assert_eq!(
        project.track_of_clip(clip).map(|track| track.id),
        Some(track)
    );
    assert_eq!(
        project
            .track(track)
            .and_then(|track| track.clip(clip))
            .map(|clip| clip.id),
        Some(clip)
    );
    assert_eq!(
        project.bus(bus).map(|bus| bus.name.as_str()),
        Some("Riverbero")
    );
    assert_eq!(
        project.resource(resource).map(|resource| resource.id),
        Some(resource)
    );
    project.bus_mut(bus).expect("there").strip.muted = true;
    assert!(project.bus(bus).expect("there").strip.muted);
    // An identifier of something else finds nothing.
    assert!(project.track(bus).is_none() && project.bus(track).is_none());
    assert!(project.resource(clip).is_none() && project.track_of_clip(track).is_none());
    // A resource is added in its place, once.
    let mut copy = *project.resource(resource).expect("there");
    assert!(!project.add_resource(copy));
    copy.id = Ids::new().make();
    assert!(project.add_resource(copy));
    assert_eq!(project.check(), Err(Fault::Twice(copy.id)));
}

#[test]
fn a_place_is_moved_from_one_clock_to_the_other() {
    let project = small();
    let quarter = TICKS_PER_QUARTER;
    // Two bars at 120 and 96 kHz.
    let ticks = Position::Ticks(8 * quarter);
    assert_eq!(ticks.sample(&project.tempo), Some(4 * 96_000));
    assert_eq!(
        ticks.on(TimeBase::Absolute, &project.tempo),
        Some(Position::Samples(4 * 96_000))
    );
    assert_eq!(
        Position::Samples(4 * 96_000).on(TimeBase::Musical, &project.tempo),
        Some(ticks)
    );
    assert_eq!(ticks.on(TimeBase::Musical, &project.tempo), Some(ticks));
    assert_eq!(ticks.base(), TimeBase::Musical);
    assert_eq!(
        Position::Ticks(-1).on(TimeBase::Absolute, &project.tempo),
        None
    );
}

#[test]
#[allow(clippy::too_many_lines)]
fn what_may_not_exist_is_refused_and_said() {
    let project = small();
    let track = project.tracks[0].id;
    let clip = project.tracks[0].clips[1].id;
    let node = project.tracks[0].nodes[0].id;
    let master = project.buses[0].id;
    let effects = project.buses[1].id;
    let click = project.buses[2].id;
    let stranger = Ids::new().make();
    assert!(project.track(stranger).is_none());

    assert_eq!(after(|p| p.name.clear()), Err(Fault::Name(p_id())));
    assert_eq!(
        after(|p| first_track(p).name = "a\nb".to_owned()),
        Err(Fault::Name(track))
    );
    assert_eq!(
        after(|p| first_track(p).name = "x".repeat(256)),
        Err(Fault::Name(track))
    );
    assert_eq!(
        after(|p| first_track(p).channels = 3),
        Err(Fault::Channels(track))
    );
    assert_eq!(
        after(|p| first_track(p).strip.gain_mdb = 24_001),
        Err(Fault::Level(track))
    );
    assert_eq!(
        after(|p| first_track(p).strip.pan = -1001),
        Err(Fault::Level(track))
    );
    assert_eq!(
        after(|p| first_track(p).sends[0].gain_mdb = -144_001),
        Err(Fault::Level(track))
    );
    assert_eq!(
        after(|p| first_track(p).clips[1].gain_mdb = 30_000),
        Err(Fault::Level(clip))
    );
    // Inputs and outputs.
    assert_eq!(
        after(|p| first_track(p).input = Some(Input::Hardware { first: 0 })),
        Err(Fault::Port(track))
    );
    assert_eq!(
        after(|p| first_track(p).input = Some(Input::Hardware { first: 256 })),
        Err(Fault::Port(track))
    );
    assert_eq!(
        after(|p| first_track(p).input = Some(Input::Midi {
            port: 0,
            channel: None
        })),
        Err(Fault::Port(track))
    );
    assert_eq!(
        after(|p| first_track(p).output = Output::Hardware { first: 256 }),
        Err(Fault::Port(track))
    );
    assert_eq!(
        after(|p| first_track(p).output = Output::Hardware { first: 255 }),
        Ok(())
    );
    assert_eq!(after(|p| first_track(p).output = Output::None), Ok(()));
    assert_eq!(
        after(|p| first_track(p).output = Output::Bus(stranger)),
        Err(Fault::NoBus {
            from: track,
            to: stranger
        })
    );
    assert_eq!(
        after(|p| first_track(p).output = Output::Bus(track)),
        Err(Fault::NoBus {
            from: track,
            to: track
        })
    );
    assert_eq!(
        after(|p| {
            let send = first_track(p).sends[0];
            first_track(p).sends.push(send);
        }),
        Err(Fault::NoBus {
            from: track,
            to: effects
        })
    );
    // Buses: a ring of two, a bus into itself, the assistant.
    let send = |to| Send {
        to,
        gain_mdb: 0,
        pre: false,
    };
    assert_eq!(
        after(|p| Arc::make_mut(&mut p.buses[0]).sends.push(send(effects))),
        Err(Fault::Ring(master))
    );
    assert_eq!(
        after(|p| Arc::make_mut(&mut p.buses[0]).output = Output::Bus(master)),
        Err(Fault::NoBus {
            from: master,
            to: master
        })
    );
    assert_eq!(
        after(|p| Arc::make_mut(&mut p.buses[2]).sends.push(send(master))),
        Err(Fault::Assistant(click))
    );
    assert_eq!(
        after(|p| Arc::make_mut(&mut p.buses[2]).output = Output::Bus(master)),
        Err(Fault::Assistant(click))
    );
    // A send from the master to the bus of the assistant is no ring.
    assert_eq!(
        after(|p| Arc::make_mut(&mut p.buses[0]).sends.push(send(click))),
        Ok(())
    );
    // Identifiers twice: a track and a bus, two clips on two tracks.
    assert_eq!(
        after(|p| Arc::make_mut(&mut p.tracks[1]).id = master),
        Err(Fault::Twice(master))
    );
    assert_eq!(
        after(|p| {
            let other = p.tracks[1].clips[0].id;
            first_track(p).clips[3].id = other;
        }),
        Err(Fault::Twice(project.tracks[1].clips[0].id))
    );
    assert_eq!(
        after(|p| first_track(p).nodes[0].id = master),
        Err(Fault::Twice(master))
    );
    // Nodes.
    assert_eq!(
        after(|p| first_track(p).nodes[0].kind.clear()),
        Err(Fault::Node(node))
    );
    assert_eq!(
        after(|p| first_track(p).nodes[0].params = vec![(2, 0), (1, 0)]),
        Err(Fault::Node(node))
    );
    // Clips.
    assert_eq!(
        after(|p| first_track(p).clips[1].resource = stranger),
        Err(Fault::NoResource {
            clip,
            resource: stranger
        })
    );
    assert_eq!(
        after(|p| first_track(p).clips[1].at = Position::Ticks(0)),
        Err(Fault::Clock(clip))
    );
    assert_eq!(
        after(|p| first_track(p).base = TimeBase::Musical),
        Err(Fault::Curve(track))
    );
    assert_eq!(
        after(|p| first_track(p).clips[1].length = 0),
        Err(Fault::Extent(clip))
    );
    assert_eq!(
        after(|p| first_track(p).clips[1].offset = u64::MAX),
        Err(Fault::Extent(clip))
    );
    assert_eq!(after(|p| first_track(p).clips[1].length += 1), Ok(()));
    assert_eq!(
        after(|p| first_track(p).clips[3].length += 1),
        Err(Fault::Extent(project.tracks[0].clips[3].id))
    );
    assert_eq!(
        after(|p| {
            let length = first_track(p).clips[1].length;
            first_track(p).clips[1].fade_in = length;
        }),
        Err(Fault::Extent(clip))
    );
    assert_eq!(
        after(|p| first_track(p).clips.swap(1, 2)),
        Err(Fault::Order(clip))
    );
    assert_eq!(
        after(|p| {
            first_track(p).clips.swap(1, 2);
            first_track(p).sort_clips();
        }),
        Ok(())
    );
    // Two clips at the same place are in order of identifier, and may
    // lie one over the other.
    assert_eq!(
        after(|p| {
            let at = first_track(p).clips[1].at;
            first_track(p).clips[2].at = at;
        }),
        Ok(())
    );
    // A track of MIDI is on the musical clock and takes MIDI.
    assert_eq!(
        after(|p| {
            let track = first_track(p);
            track.content = crate::project::Content::Midi;
            track.clips.clear();
            track.input = None;
        }),
        Err(Fault::Clock(track))
    );
    assert_eq!(
        after(|p| {
            let track = Arc::make_mut(&mut p.tracks[3]);
            track.content = crate::project::Content::Midi;
            track.input = Some(Input::Midi {
                port: 0,
                channel: Some(17),
            });
        }),
        Err(Fault::Port(project.tracks[3].id))
    );
    assert_eq!(
        after(|p| Arc::make_mut(&mut p.tracks[3]).content = crate::project::Content::Midi),
        Err(Fault::Content(project.tracks[3].clips[0].id))
    );
    // Curves.
    let point = |at, value| CurvePoint {
        at,
        value,
        shape: Shape::Step,
    };
    let curve = |target, points| Curve { target, points };
    let set = |curves: Vec<Curve>| after(|p| first_track(p).curves = curves);
    assert_eq!(set(vec![]), Ok(()));
    assert_eq!(
        set(vec![curve(
            Target::Mute,
            vec![point(Position::Samples(0), 1)]
        )]),
        Ok(())
    );
    assert_eq!(
        set(vec![curve(
            Target::Mute,
            vec![point(Position::Samples(0), 2)]
        )]),
        Err(Fault::Curve(track))
    );
    assert_eq!(
        set(vec![curve(
            Target::Pan,
            vec![point(Position::Samples(0), 1001)]
        )]),
        Err(Fault::Curve(track))
    );
    assert_eq!(
        set(vec![curve(
            Target::Gain,
            vec![point(Position::Samples(0), 1 << 40)]
        )]),
        Err(Fault::Curve(track))
    );
    assert_eq!(
        set(vec![curve(Target::Gain, vec![])]),
        Err(Fault::Curve(track))
    );
    assert_eq!(
        set(vec![curve(
            Target::Gain,
            vec![point(Position::Ticks(0), 0)]
        )]),
        Err(Fault::Curve(track))
    );
    assert_eq!(
        set(vec![curve(
            Target::Gain,
            vec![
                point(Position::Samples(5), 0),
                point(Position::Samples(5), 1)
            ]
        )]),
        Err(Fault::Curve(track))
    );
    assert_eq!(
        set(vec![
            curve(Target::Pan, vec![point(Position::Samples(0), 0)]),
            curve(Target::Gain, vec![point(Position::Samples(0), 0)])
        ]),
        Err(Fault::Curve(track))
    );
    assert_eq!(
        set(vec![curve(
            Target::Node {
                node: stranger,
                param: 1
            },
            vec![point(Position::Samples(0), 0)]
        )]),
        Err(Fault::Curve(track))
    );
    // Resources.
    let resource = project.resources[0].id;
    assert_eq!(
        after(|p| {
            if let Media::Audio { rate, .. } = &mut Arc::make_mut(&mut p.resources[0]).media {
                *rate = 22_050;
            }
        }),
        Err(Fault::Resource(resource))
    );
    // A take may name a track that is no longer there: the track can be
    // taken away, and the file stays (ADR 0031).
    assert_eq!(
        after(|p| {
            if let Some(take) = &mut Arc::make_mut(&mut p.resources[0]).take {
                take.track = stranger;
            }
        }),
        Ok(())
    );
    assert_eq!(
        after(|p| p.resources.swap(0, 1)),
        Err(Fault::Order(resource))
    );
    // Every fault says what and where.
    let text = Fault::Extent(clip).to_string();
    assert!(text.contains("clip") && text.contains("Id("), "{text}");
}

fn p_id() -> dawos_codec::id::Id {
    small().id
}

#[test]
fn a_project_comes_back_from_its_bytes_as_it_was() {
    for (tracks, clips) in [(0, 0), (1, 1), (8, 4), (256, 16)] {
        let project = sample::project(tracks, clips);
        let bytes = project.to_bytes();
        let back = Project::from_bytes(&bytes).expect("its own bytes");
        assert_eq!(back, project);
        assert_eq!(back.to_bytes(), bytes);
    }
}

#[test]
fn the_bytes_of_a_known_project_do_not_change() {
    // If this fails the form of the project on disk has changed: a
    // project written yesterday may no longer be read. Either undo the
    // change, or it is a new field with a new number, absent when at
    // its default (and then this does not fail).
    let bytes = small().to_bytes();
    assert_eq!(
        (bytes.len(), crc32c(&bytes)),
        (GOLDEN_LENGTH, GOLDEN_CRC),
        "{}",
        hex(&bytes[..64])
    );
    // The start, byte by byte: a map of 9 fields; 1: form 1; 2: 16
    // bytes of identifier; 3: a text of 23 bytes.
    assert_eq!(hex(&bytes[..6]), "a9 01 01 02 50 01");
    assert_eq!(hex(&bytes[21..25]), "03 77 53 65");
}

const GOLDEN_LENGTH: usize = 4480;
const GOLDEN_CRC: u32 = 2_126_038_085;

fn hex(bytes: &[u8]) -> String {
    bytes
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect::<Vec<_>>()
        .join(" ")
}

#[test]
fn bytes_that_are_not_a_project_are_refused_at_the_right_step() {
    let project = small();
    let bytes = project.to_bytes();
    // Another form: said, whatever else the bytes hold.
    let mut other = bytes.clone();
    other[2] = 2;
    assert!(matches!(
        Project::from_bytes(&other),
        Err(DecodeError::Format(2))
    ));
    assert!(matches!(
        Project::from_bytes(&[0xA1, 0x01, 0x18, 0x63]),
        Err(DecodeError::Format(99))
    ));
    assert_eq!(FORMAT, 1);
    // No form, nothing at all, something after the end.
    assert!(matches!(
        Project::from_bytes(&[0xA0]),
        Err(DecodeError::Cbor(_))
    ));
    assert!(matches!(
        Project::from_bytes(&[]),
        Err(DecodeError::Cbor(_))
    ));
    let mut longer = bytes.clone();
    longer.push(0);
    assert!(matches!(
        Project::from_bytes(&longer),
        Err(DecodeError::Cbor(_))
    ));
    // Read, but the time is not a map; read, but it may not exist.
    let mut wrong = project.clone();
    Arc::make_mut(&mut wrong.tracks[0]).channels = 9;
    assert!(matches!(
        Project::from_bytes(&wrong.to_bytes()),
        Err(DecodeError::Fault(Fault::Channels(_)))
    ));
    let text = Project::from_bytes(&wrong.to_bytes())
        .expect_err("refused")
        .to_string();
    assert!(text.contains("channels are 1 or 2"), "{text}");
}

#[test]
fn bytes_cut_short_or_spoiled_never_do_worse_than_an_error() {
    let bytes = sample::project(3, 2).to_bytes();
    for length in 0..bytes.len() {
        assert!(
            Project::from_bytes(&bytes[..length]).is_err(),
            "cut at {length}"
        );
    }
    let mut spoiled = bytes.clone();
    let mut read = 0_u32;
    for index in 0..bytes.len() {
        for value in [
            0x00, 0x01, 0x17, 0x18, 0x1B, 0x3B, 0x40, 0x5F, 0x7F, 0x80, 0x9F, 0xA0, 0xBF, 0xF5,
            0xFB, 0xFF,
        ] {
            spoiled[index] = bytes[index] ^ value;
            // What is read from spoiled bytes is still a project that
            // may exist.
            if let Ok(project) = Project::from_bytes(&spoiled) {
                assert_eq!(project.check(), Ok(()));
                read += 1;
            }
        }
        spoiled[index] = bytes[index];
    }
    // Some changes give another good project (a gain, a name, a
    // length): most give an error.
    assert!(read > 0);
}

#[test]
fn a_field_this_program_does_not_know_is_skipped() {
    use dawos_codec::cbor::Map;
    // A project as a later program may write it: a field 200 in the
    // project, with a list of maps inside.
    let project = sample::project(0, 0);
    let mut inner = Map::new();
    inner.text(1, "later").u64(9, 7);
    let mut map = Map::new();
    let tempo = dawos_codec::cbor::array(&[{
        let mut point = Map::new();
        point.i64(1, 0).u64(2, 500_000_000).u64(77, 1);
        point.finish()
    }]);
    let meter = dawos_codec::cbor::array(&[{
        let mut point = Map::new();
        point.i64(1, 0).u64(2, 4).u64(3, 4);
        point.finish()
    }]);
    map.u64(1, FORMAT)
        .bytes(2, &project.id.to_bytes())
        .text(3, "Later")
        .u64(4, 48_000)
        .item(5, &tempo)
        .item(6, &meter)
        .item(200, &dawos_codec::cbor::array(&[inner.finish()]));
    let read = Project::from_bytes(&map.finish()).expect("read");
    assert_eq!(read.name, "Later");
    assert_eq!(read.rate(), 48_000);
    assert!(read.tracks.is_empty());
}

#[test]
fn the_check_of_what_changed_finds_what_the_whole_check_finds() {
    use crate::delta::{apply, check_after, diff, invert, read_changes, write_changes};
    let project = sample::project(8, 4);
    let spare = project.buses[1].id;
    type Wrong = Box<dyn Fn(&mut Project)>;
    let wrongs: Vec<Wrong> = vec![
        Box::new(|p| p.name.clear()),
        Box::new(|p| Arc::make_mut(&mut p.tracks[2]).strip.gain_mdb = 24_001),
        Box::new(|p| Arc::make_mut(&mut p.tracks[2]).clips[1].length = u64::MAX / 2),
        Box::new(|p| Arc::make_mut(&mut p.tracks[2]).clips[1].resource = Id::from_parts(9, 9, 9)),
        Box::new(|p| Arc::make_mut(&mut p.tracks[3]).clips[0].fade_in = u64::MAX / 4),
        Box::new(|p| Arc::make_mut(&mut p.tracks[3]).curves[0].points.clear()),
        Box::new(|p| Arc::make_mut(&mut p.tracks[4]).output = Output::Bus(Id::from_parts(9, 9, 9))),
        Box::new(|p| Arc::make_mut(&mut p.tracks[4]).name = "a\u{7}".to_owned()),
        Box::new(move |p| {
            // A ring: the master into the bus of effects, which goes
            // into the master.
            Arc::make_mut(&mut p.buses[0]).output = Output::Bus(spare);
        }),
        Box::new(|p| {
            // A bus taken away with what goes to it left as it was.
            p.buses.remove(1);
        }),
        Box::new(|p| {
            // A resource taken away with the clips that play it.
            p.resources.remove(0);
        }),
        Box::new(|p| {
            // The bus of the assistant sent into another.
            let master = p.buses[0].id;
            let assistant = p.buses.iter().position(|bus| bus.assistant).expect("one");
            Arc::make_mut(&mut p.buses[assistant]).output = Output::Bus(master);
        }),
    ];
    for (number, wrong) in wrongs.iter().enumerate() {
        let mut spoiled = project.clone();
        wrong(&mut spoiled);
        let whole = spoiled.check();
        assert!(whole.is_err(), "wrong {number} is not wrong");
        let changes = diff(&project, &spoiled);
        assert!(!changes.is_empty(), "wrong {number} changed nothing");
        assert!(
            check_after(&spoiled, &changes).is_err(),
            "wrong {number}: the whole check says {whole:?}, the check of the changes nothing"
        );
        // Wrong or not, the changes say what was done, and go back.
        assert_eq!(apply(&project, &changes).expect("applies"), spoiled);
        assert_eq!(
            apply(&spoiled, &invert(&changes)).expect("goes back"),
            project
        );
        let bytes = write_changes(&changes);
        let read = dawos_codec::cbor::read_whole(&bytes, read_changes);
        assert_eq!(read.expect("read"), changes, "wrong {number}");
    }
    // And of two projects that are the same there is nothing to say,
    // and a list is not applied to a project it was not made from.
    assert!(diff(&project, &project.clone()).is_empty());
    let mut other = project.clone();
    Arc::make_mut(&mut other.tracks[0]).name = "Altra".to_owned();
    let mut third = project.clone();
    Arc::make_mut(&mut third.tracks[0]).name = "Terza".to_owned();
    assert!(apply(&third, &diff(&project, &other)).is_err());
}
