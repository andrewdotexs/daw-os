//! Tests of the commands: the list, the encodings, what each does, and
//! above all that whatever is asked, in whatever order, the project
//! stays one that may exist and its history can be read again.

use std::collections::BTreeSet;
use std::path::PathBuf;

use dawos_codec::cbor::{self, Map};
use dawos_codec::id::{Id, Kind};
use dawos_codec::json::Value;
use dawos_journal::journal::{Journal, Options};
use dawos_journal::record::Kind as RecordKind;
use dawos_model::delta::{apply, check_after, diff, invert, read_changes, write_changes};
use dawos_model::project::{Output, Position, Project, TimeBase};
use dawos_model::sample::{self, Ids};

use crate::args::{Args, Val};
use crate::book::{Book, Outcome, Record, ReplayError, HISTORY_MAX, HISTORY_SLACK, TXN_SILENCE_MS};
use crate::commit::Commit;
use crate::envelope::{Author, Envelope, Heard, Origin, Refusal, Reply};
use crate::run::run;
use crate::spec::{self, Type, COMMANDS};

/// A book with what is needed to send it commands.
struct Rig {
    book: Book,
    ids: Ids,
    sent: u64,
    now_ms: u64,
    records: Vec<Record>,
}

fn int(number: i64) -> Val {
    Val::Int(number)
}

fn text(text: &str) -> Val {
    Val::Text(text.to_owned())
}

impl Rig {
    fn new(project: Project) -> Self {
        let mut ids = Ids::new();
        // Past the identifiers the sample project took.
        for _ in 0..100_000 {
            ids.make();
        }
        Self {
            book: Book::new(project, 0),
            ids,
            sent: 0,
            now_ms: 1_796_000_000_000,
            records: Vec::new(),
        }
    }

    fn envelope(&mut self, name: &str, pairs: Vec<(&str, Val)>) -> Envelope {
        self.sent += 1;
        let spec = spec::find(name).expect("a command of the list");
        Envelope {
            id: Id::from_parts(1_797_000_000_000, 0, self.sent),
            issued_ms: self.now_ms,
            author: Author::User(1000),
            origin: Origin::Script,
            txn: self.book.transaction(),
            base: None,
            name: name.to_owned(),
            args: Args::of(spec, pairs).expect("arguments of the command"),
        }
    }

    fn submit(&mut self, envelope: Envelope) -> Outcome {
        let ids = &mut self.ids;
        let outcome = self.book.submit(envelope, self.now_ms, &mut || ids.make());
        self.records.extend(outcome.record.clone());
        outcome
    }

    fn send(&mut self, name: &str, pairs: Vec<(&str, Val)>) -> Reply {
        let envelope = self.envelope(name, pairs);
        self.submit(envelope).reply
    }

    /// Send a command that must be done; what it made.
    fn done(&mut self, name: &str, pairs: Vec<(&str, Val)>) -> Vec<(Kind, Id)> {
        match self.send(name, pairs) {
            Reply::Applied { made, .. } => made,
            Reply::Refused(refusal) => panic!("{name} refused: {refusal}"),
        }
    }

    fn refused(&mut self, name: &str, pairs: Vec<(&str, Val)>) -> Refusal {
        match self.send(name, pairs) {
            Reply::Refused(refusal) => refusal,
            Reply::Applied { .. } => panic!("{name} was done"),
        }
    }

    fn bytes(&self) -> Vec<u8> {
        self.book.project().to_bytes()
    }
}

fn track(id: Id) -> Val {
    Val::Id(Kind::Track, id)
}

fn bus(id: Id) -> Val {
    Val::Id(Kind::Bus, id)
}

fn clip(id: Id) -> Val {
    Val::Id(Kind::Clip, id)
}

#[test]
fn the_list_of_commands_is_well_made() {
    let mut names = BTreeSet::new();
    for spec in COMMANDS {
        assert!(names.insert(spec.name), "{} twice", spec.name);
        let (space, verb) = spec.name.split_once('.').expect("a namespace and a verb");
        assert!(!space.is_empty() && !verb.is_empty() && !verb.contains('.'));
        assert!(!spec.about.is_empty());
        let mut seen = BTreeSet::new();
        for pair in spec.args.windows(2) {
            assert!(pair[0].key < pair[1].key, "{}: keys in order", spec.name);
        }
        for arg in spec.args {
            assert!(arg.key >= 1, "{}: keys from 1", spec.name);
            assert!(seen.insert(arg.name), "{}: {} twice", spec.name, arg.name);
            assert!(!arg.about.is_empty());
            if let Type::Int { min, max } = arg.kind {
                assert!(min <= max);
            }
        }
    }
    assert_eq!(COMMANDS.len(), 45);
}

#[test]
fn every_command_of_the_list_is_done_by_something() {
    let of_the_book = [
        "history.undo",
        "history.redo",
        "history.mark",
        "txn.begin",
        "txn.commit",
        "txn.abort",
    ];
    let mut ids = Ids::new();
    for spec in COMMANDS {
        let mut project = sample::project(2, 2);
        let result = run(spec, &Args::default(), &mut project, &mut || ids.make());
        let unknown = matches!(result, Err(Refusal::UnknownCommand(_)));
        assert_eq!(unknown, of_the_book.contains(&spec.name), "{}", spec.name);
    }
    // And those of the book are done by the book.
    let mut rig = Rig::new(sample::project(2, 2));
    for name in of_the_book {
        let pairs = if name == "history.mark" {
            vec![("name", text("here"))]
        } else {
            Vec::new()
        };
        let reply = rig.send(name, pairs);
        assert!(
            !matches!(reply, Reply::Refused(Refusal::UnknownCommand(_))),
            "{name}"
        );
    }
}

#[test]
fn arguments_go_to_json_and_to_bytes_and_come_back() {
    let spec = spec::find("curve.set").expect("there");
    let mut ids = Ids::new();
    let args = Args::of(
        spec,
        vec![
            ("on", bus(ids.make())),
            ("target", int(3)),
            ("node", Val::Id(Kind::Node, ids.make())),
            ("param", int(7)),
            (
                "points",
                Val::Table(vec![vec![0, -6000, 1], vec![960, i64::MIN, 0]]),
            ),
        ],
    )
    .expect("good");
    let json = args.to_json(spec);
    assert_eq!(json.get("target").and_then(Value::as_text), Some("param"));
    assert!(json
        .get("on")
        .and_then(Value::as_text)
        .is_some_and(|on| on.starts_with("bus_")));
    let again = Value::parse(&json.to_text()).expect("JSON");
    assert_eq!(Args::from_json(spec, Some(&again)).expect("good"), args);
    let bytes = args.write(spec);
    let read = dawos_codec::cbor::read_whole(&bytes, |decoder| Args::read(spec, decoder));
    assert_eq!(read.expect("read"), args);
}

#[test]
fn arguments_that_are_wrong_are_refused_by_name() {
    let spec = spec::find("track.strip").expect("there");
    let id = Ids::new().make().text(Kind::Track);
    let refused = |json: &str| {
        let value = Value::parse(json).expect("JSON");
        match Args::from_json(spec, Some(&value)) {
            Err(Refusal::BadArgument { name, .. }) => name,
            other => panic!("{json}: {other:?}"),
        }
    };
    assert_eq!(
        refused(&format!("{{\"track\":\"{id}\",\"volume\":1}}")),
        "volume"
    );
    assert_eq!(refused("{\"gain\":0}"), "track");
    assert_eq!(
        refused(&format!("{{\"track\":\"{id}\",\"gain\":24001}}")),
        "gain"
    );
    assert_eq!(
        refused(&format!("{{\"track\":\"{id}\",\"gain\":\"loud\"}}")),
        "gain"
    );
    assert_eq!(
        refused(&format!("{{\"track\":\"{id}\",\"muted\":1}}")),
        "muted"
    );
    let other = id.replace("trk_", "bus_");
    assert_eq!(
        refused(&format!("{{\"track\":\"{other}\",\"gain\":0}}")),
        "track"
    );
    assert_eq!(refused("[1]"), "args");
}

#[test]
fn an_envelope_goes_to_json_and_to_bytes_and_the_author_is_never_read() {
    let mut rig = Rig::new(sample::project(2, 2));
    let id = rig.book.project().tracks[0].id;
    let mut envelope = rig.envelope(
        "track.rename",
        vec![("track", track(id)), ("name", text("Voce"))],
    );
    envelope.txn = Some(rig.ids.make());
    envelope.base = Some(12);
    let json = Value::parse(&envelope.to_json().to_text()).expect("JSON");
    // What was written says user 1000; who reads it is told user 7.
    let read = Envelope::from_json(&json, Author::User(7)).expect("an envelope");
    assert_eq!(read.author, Author::User(7));
    assert_eq!(
        Envelope {
            author: Author::User(1000),
            ..read
        },
        envelope
    );
    let bytes = envelope.write();
    let read = dawos_codec::cbor::read_whole(&bytes, Envelope::read).expect("read");
    assert_eq!(read, envelope);
    // The least a client may send.
    let least = format!(
        "{{\"v\":1,\"id\":\"{}\",\"cmd\":\"history.undo\"}}",
        envelope.id.text(Kind::Command)
    );
    let read = Envelope::from_json(
        &Value::parse(&least).expect("JSON"),
        Author::System("test".to_owned()),
    )
    .expect("an envelope");
    assert_eq!(
        (read.origin, read.txn, read.base),
        (Origin::Shell, None, None)
    );
    for wrong in [
        "{\"v\":2,\"id\":\"x\",\"cmd\":\"history.undo\"}",
        "{\"v\":1,\"cmd\":\"history.undo\"}",
        "[]",
    ] {
        let value = Value::parse(wrong).expect("JSON");
        assert!(matches!(
            Envelope::from_json(&value, Author::User(0)),
            Err(Refusal::BadEnvelope(_))
        ));
    }
    let unknown = least.replace("history.undo", "history.forget");
    assert!(matches!(
        Envelope::from_json(&Value::parse(&unknown).expect("JSON"), Author::User(0)),
        Err(Refusal::UnknownCommand(_))
    ));
}

#[test]
fn a_song_is_put_together_command_by_command() {
    let project = Project::new(
        Ids::new().make(),
        "Brano",
        dawos_model::time::TempoMap::constant(48_000, 500_000_000).expect("a tempo"),
        dawos_model::time::MeterMap::constant(4, 4).expect("a metre"),
    );
    let mut rig = Rig::new(project);
    let master = rig.done("bus.add", vec![("name", text("Master"))])[0].1;
    rig.done(
        "route.output",
        vec![("from", bus(master)), ("to", int(2)), ("first", int(1))],
    );
    let voice = rig.done(
        "track.add",
        vec![("name", text("Voce")), ("channels", int(1))],
    )[0]
    .1;
    rig.done(
        "route.output",
        vec![("from", track(voice)), ("to", int(1)), ("bus", bus(master))],
    );
    let file = rig.done(
        "resource.add",
        vec![
            ("media", int(0)),
            ("length", int(480_000)),
            ("rate", int(48_000)),
            ("channels", int(1)),
            ("format", int(1)),
        ],
    )[0]
    .1;
    let first = rig.done(
        "clip.add",
        vec![
            ("track", track(voice)),
            ("resource", Val::Id(Kind::Resource, file)),
            ("at", int(15_360)),
            ("fade_out", int(4800)),
        ],
    )[0]
    .1;
    // A quarter is half a second, 24 000 frames: cut two quarters in.
    let second = rig.done(
        "clip.split",
        vec![("clip", clip(first)), ("at", int(3 * 15_360))],
    )[0]
    .1;
    rig.done("tempo.set", vec![("at", int(0)), ("millibpm", int(90_000))]);
    rig.done(
        "track.strip",
        vec![("track", track(voice)), ("gain", int(-3000))],
    );
    let node = rig.done(
        "node.add",
        vec![("on", track(voice)), ("kind", text("gain"))],
    )[0]
    .1;
    rig.done(
        "node.param",
        vec![
            ("node", Val::Id(Kind::Node, node)),
            ("param", int(1)),
            ("value", int(-6000)),
        ],
    );
    rig.done(
        "curve.set",
        vec![
            ("on", track(voice)),
            ("target", int(0)),
            (
                "points",
                Val::Table(vec![vec![0, 0, 1], vec![15_360, -6000, 0]]),
            ),
        ],
    );

    let project = rig.book.project().clone();
    project.check().expect("a project that may exist");
    let voice = project.track(voice).expect("the track");
    assert_eq!(voice.output, Output::Bus(master));
    assert_eq!(voice.strip.gain_mdb, -3000);
    assert_eq!(voice.nodes[0].params, vec![(1, -6000)]);
    let (one, two) = (voice.clips[0], voice.clips[1]);
    assert_eq!((one.id, two.id), (first, second));
    assert_eq!((one.length, one.fade_out), (48_000, 0));
    assert_eq!(
        (two.offset, two.length, two.fade_out),
        (48_000, 432_000, 4800)
    );
    assert_eq!(two.at, Position::Ticks(3 * 15_360));
    assert_eq!(project.tempo.ns_per_quarter_at(0), 666_666_667);
    assert_eq!(rig.book.revision(), 12);
    assert_eq!(rig.records.len(), 12);

    // What cannot be: each refused for its reason, and nothing changes.
    let before = rig.bytes();
    let refusals = [
        rig.refused(
            "clip.split",
            vec![("clip", clip(first)), ("at", int(15_360))],
        ),
        rig.refused("clip.gain", vec![("clip", clip(node)), ("gain", int(0))]),
        rig.refused(
            "resource.remove",
            vec![("resource", Val::Id(Kind::Resource, file))],
        ),
        rig.refused(
            "clip.trim",
            vec![("clip", clip(first)), ("length", int(480_001))],
        ),
        rig.refused(
            "track.rename",
            vec![("track", track(voice.id)), ("name", text(""))],
        ),
        rig.refused(
            "route.output",
            vec![("from", bus(master)), ("to", int(1)), ("bus", bus(master))],
        ),
        rig.refused("route.output", vec![("from", bus(master)), ("to", int(1))]),
        rig.refused("tempo.remove", vec![("at", int(0))]),
        rig.refused("track.strip", vec![("track", track(voice.id))]),
    ];
    let codes: Vec<&str> = refusals.iter().map(Refusal::code).collect();
    assert_eq!(
        codes,
        [
            "bad_argument",
            "not_found",
            "in_use",
            "not_allowed",
            "not_allowed",
            "not_allowed",
            "bad_argument",
            "bad_time",
            "bad_argument"
        ]
    );
    assert_eq!(rig.bytes(), before);
    assert_eq!(rig.book.revision(), 12);

    // The bus goes: what went to it goes nowhere, in one change, and
    // one undo brings all of it back.
    rig.done("bus.remove", vec![("bus", bus(master))]);
    let project = rig.book.project();
    assert_eq!(project.tracks[0].output, Output::None);
    project.check().expect("a project that may exist");
    rig.done("history.undo", Vec::new());
    assert_eq!(rig.bytes(), before);
}

#[test]
fn a_track_put_on_the_other_clock_keeps_its_clips_where_they_sound() {
    let mut rig = Rig::new(sample::project(8, 4));
    let project = rig.book.project().clone();
    let musical = project
        .tracks
        .iter()
        .find(|track| track.base == TimeBase::Musical && !track.clips.is_empty())
        .expect("a track on the musical clock");
    let sounds = |project: &Project, id: Id| -> Vec<Option<u64>> {
        let track = project.track(id).expect("the track");
        let clips = track.clips.iter();
        clips.map(|clip| clip.at.sample(&project.tempo)).collect()
    };
    let before = sounds(&project, musical.id);
    rig.done(
        "track.base",
        vec![("track", track(musical.id)), ("base", int(1))],
    );
    let now = rig.book.project();
    assert_eq!(
        now.track(musical.id).expect("there").base,
        TimeBase::Absolute
    );
    assert_eq!(sounds(now, musical.id), before);
    now.check().expect("a project that may exist");
    rig.done(
        "track.base",
        vec![("track", track(musical.id)), ("base", int(0))],
    );
    assert_eq!(sounds(rig.book.project(), musical.id), before);
    rig.book
        .project()
        .check()
        .expect("a project that may exist");
}

/// Numbers that look like chance and are the same at every run.
struct Chance(u64);

impl Chance {
    fn next(&mut self) -> u64 {
        self.0 = self
            .0
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        self.0 >> 33
    }

    fn below(&mut self, limit: usize) -> usize {
        (self.next() % limit.max(1) as u64) as usize
    }

    fn between(&mut self, least: i64, most: i64) -> i64 {
        least + (self.next() % (most - least + 1).unsigned_abs()) as i64
    }
}

/// A command made by chance on the project as it is: most can be done,
/// some cannot, and which is not known here.
fn any_command(project: &Project, chance: &mut Chance) -> (&'static str, Vec<(&'static str, Val)>) {
    let stranger = Id::from_parts(1, 2, 3);
    let a_track = |chance: &mut Chance| match project.tracks.len() {
        0 => stranger,
        many => project.tracks[chance.below(many)].id,
    };
    let a_bus = |chance: &mut Chance| match project.buses.len() {
        0 => stranger,
        many => project.buses[chance.below(many)].id,
    };
    let a_channel = |chance: &mut Chance| {
        if chance.below(3) == 0 {
            bus(a_bus(chance))
        } else {
            track(a_track(chance))
        }
    };
    let a_clip = |chance: &mut Chance| {
        let clips = &project
            .track(a_track(chance))
            .map_or(&[][..], |track| &track.clips);
        match clips.len() {
            0 => stranger,
            many => clips[chance.below(many)].id,
        }
    };
    let a_node = |chance: &mut Chance| {
        let nodes: Vec<Id> = project
            .tracks
            .iter()
            .flat_map(|track| &track.nodes)
            .chain(project.buses.iter().flat_map(|bus| &bus.nodes))
            .map(|node| node.id)
            .collect();
        match nodes.len() {
            0 => stranger,
            many => nodes[chance.below(many)],
        }
    };
    let a_resource = |chance: &mut Chance| match project.resources.len() {
        0 => stranger,
        many => project.resources[chance.below(many)].id,
    };
    let node = |id: Id| Val::Id(Kind::Node, id);
    match chance.below(46) {
        0 => ("project.rename", vec![("name", text("Altro"))]),
        1 => (
            "track.add",
            vec![
                ("name", text("Nuova")),
                ("content", int(chance.between(0, 1))),
                ("base", int(0)),
                ("at", int(chance.between(0, 10))),
            ],
        ),
        2 => ("track.remove", vec![("track", track(a_track(chance)))]),
        3 => (
            "track.rename",
            vec![
                ("track", track(a_track(chance))),
                ("name", text("Rinominata")),
            ],
        ),
        4 => (
            "track.move",
            vec![
                ("track", track(a_track(chance))),
                ("to", int(chance.between(0, 9))),
            ],
        ),
        5 | 6 => (
            "track.strip",
            vec![
                ("track", track(a_track(chance))),
                ("gain", int(chance.between(-20_000, 6000))),
                ("muted", Val::Bool(chance.below(2) == 0)),
            ],
        ),
        7 => (
            "track.arm",
            vec![
                ("track", track(a_track(chance))),
                ("armed", Val::Bool(chance.below(2) == 0)),
            ],
        ),
        8 => (
            "track.live",
            vec![
                ("track", track(a_track(chance))),
                ("live", Val::Bool(chance.below(2) == 0)),
            ],
        ),
        9 => (
            "track.input",
            vec![
                ("track", track(a_track(chance))),
                ("source", int(1)),
                ("first", int(chance.between(1, 256))),
            ],
        ),
        10 => (
            "track.base",
            vec![
                ("track", track(a_track(chance))),
                ("base", int(chance.between(0, 1))),
            ],
        ),
        11 => (
            "bus.add",
            vec![
                ("name", text("Gruppo")),
                ("channels", int(chance.between(1, 2))),
            ],
        ),
        12 => ("bus.remove", vec![("bus", bus(a_bus(chance)))]),
        13 => (
            "bus.move",
            vec![
                ("bus", bus(a_bus(chance))),
                ("to", int(chance.between(0, 4))),
            ],
        ),
        14 => (
            "bus.strip",
            vec![
                ("bus", bus(a_bus(chance))),
                ("pan", int(chance.between(-1000, 1000))),
            ],
        ),
        15 | 16 => (
            "route.output",
            vec![
                ("from", a_channel(chance)),
                ("to", int(1)),
                ("bus", bus(a_bus(chance))),
            ],
        ),
        17 | 18 => (
            "route.send",
            vec![
                ("from", a_channel(chance)),
                ("to", bus(a_bus(chance))),
                ("gain", int(chance.between(-30_000, 0))),
            ],
        ),
        19 => (
            "route.unsend",
            vec![("from", a_channel(chance)), ("to", bus(a_bus(chance)))],
        ),
        20 => (
            "node.add",
            vec![
                ("on", a_channel(chance)),
                ("kind", text("gain")),
                ("at", int(chance.between(0, 3))),
            ],
        ),
        21 => ("node.remove", vec![("node", node(a_node(chance)))]),
        22 => (
            "node.move",
            vec![
                ("node", node(a_node(chance))),
                ("to", int(chance.between(0, 3))),
            ],
        ),
        23 | 24 => (
            "node.param",
            vec![
                ("node", node(a_node(chance))),
                ("param", int(chance.between(0, 5))),
                ("value", int(chance.between(-100, 100))),
            ],
        ),
        25 => (
            "node.param",
            vec![
                ("node", node(a_node(chance))),
                ("param", int(chance.between(0, 5))),
            ],
        ),
        26 => (
            "node.bypass",
            vec![
                ("node", node(a_node(chance))),
                ("bypassed", Val::Bool(true)),
            ],
        ),
        27 => (
            "curve.set",
            vec![
                ("on", a_channel(chance)),
                ("target", int(chance.between(0, 2))),
                (
                    "points",
                    Val::Table(vec![vec![0, 0, 1], vec![chance.between(1, 99_999), 1, 0]]),
                ),
            ],
        ),
        28 => (
            "curve.set",
            vec![
                ("on", a_channel(chance)),
                ("target", int(3)),
                ("node", node(a_node(chance))),
                ("param", int(1)),
                (
                    "points",
                    Val::Table(vec![vec![chance.between(0, 999), 5, 0]]),
                ),
            ],
        ),
        29 => (
            "curve.clear",
            vec![
                ("on", a_channel(chance)),
                ("target", int(chance.between(0, 2))),
            ],
        ),
        30 => (
            "resource.add",
            vec![
                ("media", int(0)),
                ("length", int(chance.between(1, 1_000_000))),
                ("rate", int(96_000)),
                ("channels", int(2)),
                ("format", int(chance.between(0, 2))),
            ],
        ),
        31 => (
            "resource.remove",
            vec![("resource", Val::Id(Kind::Resource, a_resource(chance)))],
        ),
        32 | 33 => (
            "clip.add",
            vec![
                ("track", track(a_track(chance))),
                ("resource", Val::Id(Kind::Resource, a_resource(chance))),
                ("at", int(chance.between(0, 5_000_000))),
                ("offset", int(chance.between(0, 100))),
                ("length", int(chance.between(1, 5000))),
            ],
        ),
        34 => ("clip.remove", vec![("clip", clip(a_clip(chance)))]),
        35 => (
            "clip.move",
            vec![
                ("clip", clip(a_clip(chance))),
                ("at", int(chance.between(0, 5_000_000))),
                ("track", track(a_track(chance))),
            ],
        ),
        36 => (
            "clip.trim",
            vec![
                ("clip", clip(a_clip(chance))),
                ("length", int(chance.between(0, 200_000))),
            ],
        ),
        37 => (
            "clip.fade",
            vec![
                ("clip", clip(a_clip(chance))),
                ("fade_in", int(chance.between(0, 3000))),
            ],
        ),
        38 => (
            "tempo.set",
            vec![
                ("at", int(chance.between(0, 300) * 15_360)),
                ("millibpm", int(chance.between(40_000, 240_000))),
            ],
        ),
        40 => (
            "bus.rename",
            vec![("bus", bus(a_bus(chance))), ("name", text("Altro gruppo"))],
        ),
        41 => (
            "clip.gain",
            vec![
                ("clip", clip(a_clip(chance))),
                ("gain", int(chance.between(-12_000, 6000))),
            ],
        ),
        42 => (
            "clip.mute",
            vec![
                ("clip", clip(a_clip(chance))),
                ("muted", Val::Bool(chance.below(2) == 0)),
            ],
        ),
        43 => {
            // Somewhere near the start of a clip: inside it or not.
            let id = a_clip(chance);
            let start = project
                .track_of_clip(id)
                .and_then(|track| track.clip(id))
                .map_or(0, |clip| match clip.at {
                    Position::Ticks(tick) => tick,
                    Position::Samples(sample) => i64::try_from(sample).unwrap_or(0),
                });
            (
                "clip.split",
                vec![
                    ("clip", clip(id)),
                    ("at", int(start + chance.between(0, 2000))),
                ],
            )
        }
        44 => (
            "tempo.remove",
            vec![("at", int(chance.between(0, 300) * 15_360))],
        ),
        45 => (
            "meter.remove",
            vec![("at", int(chance.between(0, 40) * 4 * 15_360))],
        ),
        _ => (
            "meter.set",
            vec![
                ("at", int(chance.between(0, 40) * 4 * 15_360)),
                ("beats", int(chance.between(2, 7))),
                ("unit", int(4)),
            ],
        ),
    }
}

#[test]
fn whatever_is_asked_the_project_may_exist_and_its_history_reads_back() {
    let start = sample::project(8, 4);
    let mut rig = Rig::new(start.clone());
    let mut chance = Chance(2026);
    let (mut applied, mut refused) = (0, BTreeSet::new());
    let mut names = BTreeSet::new();
    for step in 0..4000 {
        let before = rig.book.project().clone();
        let revision = rig.book.revision();
        // Now and then an undo or a redo among the rest.
        let (name, pairs) = match chance.below(12) {
            0 => ("history.undo", Vec::new()),
            1 => ("history.redo", Vec::new()),
            _ => any_command(&before, &mut chance),
        };
        let envelope = rig.envelope(name, pairs);
        let outcome = rig.submit(envelope);
        let after = rig.book.project();
        match (&outcome.reply, &outcome.record) {
            (Reply::Applied { .. }, Some(Record::Commit { revision: at, body })) => {
                applied += 1;
                names.insert(name);
                assert_eq!((*at, rig.book.revision()), (revision + 1, revision + 1));
                // The whole check agrees with the check of what was
                // touched, which let the command through.
                after
                    .check()
                    .unwrap_or_else(|fault| panic!("step {step}, {name}: {fault}"));
                // The record alone makes the project of after from the
                // one of before, and its inverse goes back.
                let commit = Commit::from_bytes(body).expect("a record");
                // The same changes as comparing the two projects finds,
                // in whatever order.
                let sorted = |changes: &[dawos_model::delta::Change]| {
                    let mut lines: Vec<String> =
                        changes.iter().map(|change| format!("{change:?}")).collect();
                    lines.sort();
                    lines
                };
                assert_eq!(
                    sorted(&commit.changes),
                    sorted(&diff(&before, after)),
                    "step {step}, {name}"
                );
                let forward = apply(&before, &commit.changes).expect("applies");
                assert_eq!(forward.to_bytes(), after.to_bytes(), "step {step}, {name}");
                let back = apply(after, &invert(&commit.changes)).expect("goes back");
                assert_eq!(back.to_bytes(), before.to_bytes(), "step {step}, {name}");
                check_after(after, &commit.changes).expect("as the whole check");
            }
            (Reply::Applied { .. }, None) => {
                assert_eq!(after.to_bytes(), before.to_bytes(), "step {step}, {name}");
            }
            (Reply::Refused(refusal), None) => {
                // To take something away is refused only when it is
                // not there: a command that left the project wrong
                // would be refused by the check after it, and would
                // show here as a refusal, not as a fault.
                let takes_away = ["track.remove", "bus.remove", "node.remove", "clip.remove"];
                assert!(
                    !takes_away.contains(&name) || refusal.code() == "not_found",
                    "step {step}, {name}: {refusal}"
                );
                refused.insert(refusal.code());
                assert_eq!(after.to_bytes(), before.to_bytes(), "step {step}, {name}");
                assert_eq!(rig.book.revision(), revision);
            }
            other => panic!("step {step}, {name}: {other:?}"),
        }
    }
    // The test did what it is for: most commands done, of every kind,
    // and refusals of every reason a command by chance can meet.
    assert!(applied > 2000, "{applied} done");
    assert!(names.len() >= 41, "{} kinds done: {names:?}", names.len());
    for code in [
        "not_found",
        "not_allowed",
        "nothing_to_redo",
        "bad_argument",
        "in_use",
    ] {
        assert!(
            refused.contains(code),
            "never refused as {code}: {refused:?}"
        );
    }

    // Criterion 5: the records played again from the start give the
    // same project, to the byte, and the same history.
    let mut again = Book::new(start.clone(), 0);
    for record in &rig.records {
        if let Record::Commit { revision, body } = record {
            again.replay(*revision, body, false).expect("replays");
        }
    }
    assert_eq!(again.project().to_bytes(), rig.bytes());
    assert_eq!(again.revision(), rig.book.revision());
    assert_eq!(again.undoable(), rig.book.undoable());
    assert_eq!(again.redoable(), rig.book.redoable());

    // And undone to the end it is the project of the start.
    let mut undone = 0;
    while matches!(rig.send("history.undo", Vec::new()), Reply::Applied { .. }) {
        undone += 1;
    }
    assert!(undone > 100, "{undone} undone");
    assert_eq!(rig.bytes(), start.to_bytes());
    assert_eq!(
        rig.refused("history.undo", Vec::new()),
        Refusal::NothingToUndo
    );
}

#[test]
fn undo_and_redo_are_one_line_and_a_new_change_closes_what_was_undone() {
    let mut rig = Rig::new(sample::project(2, 2));
    let id = rig.book.project().tracks[0].id;
    let name = |rig: &Rig| rig.book.project().tracks[0].name.clone();
    let first = name(&rig);
    for new in ["Uno", "Due", "Tre"] {
        rig.done(
            "track.rename",
            vec![("track", track(id)), ("name", text(new))],
        );
    }
    assert_eq!(rig.book.undoable(), [1, 2, 3]);
    rig.done("history.undo", Vec::new());
    rig.done("history.undo", Vec::new());
    assert_eq!((name(&rig).as_str(), rig.book.revision()), ("Uno", 5));
    assert_eq!(
        (rig.book.undoable(), rig.book.redoable()),
        (&[1][..], &[3, 2][..])
    );
    rig.done("history.redo", Vec::new());
    assert_eq!(name(&rig), "Due");
    assert_eq!(
        (rig.book.undoable(), rig.book.redoable()),
        (&[1, 2][..], &[3][..])
    );
    // A new change: "Tre" can no longer be done again.
    rig.done(
        "track.rename",
        vec![("track", track(id)), ("name", text("Quattro"))],
    );
    assert_eq!(
        rig.refused("history.redo", Vec::new()),
        Refusal::NothingToRedo
    );
    assert_eq!(rig.book.undoable(), [1, 2, 7]);
    for expected in ["Due", "Uno", first.as_str()] {
        rig.done("history.undo", Vec::new());
        assert_eq!(name(&rig), expected);
    }
    assert_eq!(
        rig.refused("history.undo", Vec::new()),
        Refusal::NothingToUndo
    );
    // Every record names what it undoes or does again.
    let cited: Vec<(Option<u64>, Option<u64>)> = rig
        .records
        .iter()
        .map(|record| match record {
            Record::Commit { body, .. } => {
                let commit = Commit::from_bytes(body).expect("a record");
                (commit.undoes, commit.redoes)
            }
            Record::Mark { .. } => (None, None),
        })
        .collect();
    assert_eq!(
        cited,
        [
            (None, None),
            (None, None),
            (None, None),
            (Some(3), None),
            (Some(2), None),
            (None, Some(2)),
            (None, None),
            (Some(7), None),
            (Some(2), None),
            (Some(1), None)
        ]
    );
}

#[test]
fn a_transaction_is_one_record_and_one_revision_or_nothing() {
    let mut rig = Rig::new(sample::project(4, 2));
    let before = rig.bytes();
    let ids: Vec<Id> = rig
        .book
        .project()
        .tracks
        .iter()
        .map(|track| track.id)
        .collect();
    let txn = rig.done("txn.begin", Vec::new())[0].1;
    assert_eq!(rig.book.transaction(), Some(txn));
    for id in &ids {
        rig.done(
            "track.strip",
            vec![("track", track(*id)), ("muted", Val::Bool(true))],
        );
    }
    // Nothing is seen outside until it is closed.
    assert_eq!(
        (rig.bytes(), rig.book.revision(), rig.records.len()),
        (before.clone(), 0, 0)
    );
    // A command that is not of it waits its turn; one that names
    // another transaction, or comes from another author, is wrong.
    let mut outside = rig.envelope("project.rename", vec![("name", text("Fuori"))]);
    outside.txn = None;
    assert_eq!(rig.submit(outside).reply, Reply::Refused(Refusal::Busy));
    let mut other = rig.envelope("project.rename", vec![("name", text("Fuori"))]);
    other.txn = Some(rig.ids.make());
    assert_eq!(
        rig.submit(other).reply,
        Reply::Refused(Refusal::NoTransaction)
    );
    let mut stranger = rig.envelope("project.rename", vec![("name", text("Fuori"))]);
    stranger.author = Author::User(1001);
    assert_eq!(
        rig.submit(stranger).reply,
        Reply::Refused(Refusal::NoTransaction)
    );
    assert_eq!(rig.refused("history.undo", Vec::new()), Refusal::Busy);
    // A command of it that is refused leaves it as it was.
    rig.refused(
        "track.rename",
        vec![("track", track(ids[0])), ("name", text(""))],
    );
    rig.done("txn.commit", Vec::new());
    assert_eq!((rig.book.revision(), rig.records.len()), (1, 1));
    assert!(rig
        .book
        .project()
        .tracks
        .iter()
        .all(|track| track.strip.muted));
    let Record::Commit { body, .. } = &rig.records[0] else {
        panic!("a commit");
    };
    let commit = Commit::from_bytes(body).expect("a record");
    assert_eq!(commit.envelopes.len(), 5);
    assert_eq!(commit.envelopes[4].name, "txn.commit");
    // One undo takes all of it back.
    rig.done("history.undo", Vec::new());
    assert_eq!(rig.bytes(), before);

    // Given up, by who opened it, by silence, or because they left:
    // nothing is left.
    for way in 0..3 {
        let revision = rig.book.revision();
        rig.done("txn.begin", Vec::new());
        rig.done("project.rename", vec![("name", text("A metà"))]);
        match way {
            0 => {
                rig.done("txn.abort", Vec::new());
            }
            1 => {
                rig.now_ms += TXN_SILENCE_MS - 1;
                assert!(!rig.book.tick(rig.now_ms));
                rig.now_ms += 1;
                assert!(rig.book.tick(rig.now_ms));
            }
            _ => rig.book.leave(&Author::User(1000)),
        }
        assert_eq!(rig.book.transaction(), None);
        assert_eq!(
            (rig.bytes(), rig.book.revision()),
            (before.clone(), revision)
        );
        assert_eq!(
            rig.refused("txn.commit", Vec::new()),
            Refusal::NoTransaction
        );
    }
    // A transaction that changed nothing writes nothing.
    let records = rig.records.len();
    rig.done("txn.begin", Vec::new());
    rig.done("txn.commit", Vec::new());
    assert_eq!(rig.records.len(), records);
}

#[test]
fn a_command_sent_twice_is_done_once_and_one_decided_on_the_past_is_refused() {
    let mut rig = Rig::new(sample::project(2, 2));
    let envelope = rig.envelope("track.add", vec![("name", text("Una sola"))]);
    let first = rig.submit(envelope.clone());
    let second = rig.submit(envelope.clone());
    assert!(!first.again && second.again);
    assert_eq!(first.reply, second.reply);
    assert_eq!((second.record, rig.book.project().tracks.len()), (None, 3));
    // Also in a transaction, and after it is closed.
    rig.done("txn.begin", Vec::new());
    let inside = rig.envelope("track.add", vec![("name", text("Dentro"))]);
    let first = rig.submit(inside.clone());
    assert_eq!(rig.submit(inside.clone()).reply, first.reply);
    rig.done("txn.commit", Vec::new());
    assert_eq!(rig.submit(inside).reply, first.reply);
    assert_eq!(rig.book.project().tracks.len(), 4);
    // And after the project is opened again from its records.
    let mut again = Book::new(sample::project(2, 2), 0);
    for record in &rig.records {
        if let Record::Commit { revision, body } = record {
            again.replay(*revision, body, false).expect("replays");
        }
    }
    let mut ids = Ids::new();
    let outcome = again.submit(envelope, 0, &mut || ids.make());
    assert!(outcome.again && outcome.record.is_none());
    assert_eq!(again.project().tracks.len(), 4);

    let mut stale = rig.envelope("project.rename", vec![("name", text("Tardi"))]);
    stale.base = Some(1);
    assert_eq!(
        rig.submit(stale.clone()).reply,
        Reply::Refused(Refusal::Stale {
            base: 1,
            revision: 2
        })
    );
    stale.base = Some(2);
    assert!(matches!(
        rig.submit(stale).reply,
        Reply::Applied { revision: 3, .. }
    ));
}

#[test]
fn a_mark_is_a_record_that_changes_nothing() {
    let mut rig = Rig::new(sample::project(2, 2));
    let before = rig.bytes();
    rig.done("history.mark", vec![("name", text("prima del ritornello"))]);
    assert_eq!((rig.bytes(), rig.book.revision()), (before, 0));
    let Record::Mark { revision: 0, body } = &rig.records[0] else {
        panic!("a mark");
    };
    let envelope = crate::commit::mark_from_bytes(body).expect("a mark");
    let spec = envelope.spec().expect("known");
    assert_eq!(
        envelope.args.text(spec, "name"),
        Some("prima del ritornello")
    );
    assert_eq!(
        rig.refused("history.undo", Vec::new()),
        Refusal::NothingToUndo
    );
}

#[test]
fn records_that_do_not_fit_are_refused_and_spoiled_ones_never_do_worse() {
    let mut rig = Rig::new(sample::project(4, 3));
    let id = rig.book.project().tracks[1].id;
    rig.done(
        "track.rename",
        vec![("track", track(id)), ("name", text("Uno"))],
    );
    rig.done("track.remove", vec![("track", track(id))]);
    let bodies: Vec<&Vec<u8>> = rig
        .records
        .iter()
        .map(|record| match record {
            Record::Commit { body, .. } | Record::Mark { body, .. } => body,
        })
        .collect();
    // Out of turn, or on a project that is not the one it was made on.
    let mut book = Book::new(sample::project(4, 3), 0);
    assert_eq!(
        book.replay(2, bodies[1], false),
        Err(ReplayError::Revision {
            found: 2,
            wanted: 1
        })
    );
    assert_eq!(
        book.replay(1, bodies[1], false),
        Err(ReplayError::Diverged("a track"))
    );
    assert_eq!(book.project().to_bytes(), sample::project(4, 3).to_bytes());
    book.replay(1, bodies[0], false).expect("in turn");
    book.replay(2, bodies[1], false).expect("in turn");
    assert_eq!(book.project().to_bytes(), rig.bytes());

    // Cut at every length, and every byte changed in four ways: an
    // error or a record, never a fall; and what is read, written again,
    // is read the same.
    let body = bodies[1];
    let mut read = 0;
    for cut in 0..body.len() {
        assert!(Commit::from_bytes(&body[..cut]).is_err(), "cut at {cut}");
    }
    for at in 0..body.len() {
        for change in [0x01, 0x20, 0x80, 0xFF] {
            let mut spoiled = body.clone();
            spoiled[at] ^= change;
            if let Ok(commit) = Commit::from_bytes(&spoiled) {
                read += 1;
                let again = Commit::from_bytes(&commit.to_bytes()).expect("its own bytes");
                assert_eq!(again, commit);
                // Whatever it says, applying it is refused or gives a
                // project: the book does not fall.
                let mut book = Book::new(sample::project(4, 3), 0);
                let _ = book.replay(1, &spoiled, false);
            }
        }
    }
    assert!(read > 0, "no spoiled record was ever read");
}

#[test]
fn a_record_of_a_later_program_is_read_for_what_is_known() {
    let mut rig = Rig::new(sample::project(2, 2));
    let id = rig.book.project().tracks[0].id;
    let mut envelope = rig.envelope(
        "track.rename",
        vec![("track", track(id)), ("name", text("Domani"))],
    );
    // A command this program does not have, with the changes it made.
    envelope.name = "track.rename_all".to_owned();
    let before = rig.book.project().clone();
    let mut after = before.clone();
    after.track_mut(id).expect("there").name = "Domani".to_owned();
    let commit = Commit {
        envelopes: vec![envelope],
        changes: diff(&before, &after),
        undoes: None,
        redoes: None,
    };
    let read = Commit::from_bytes(&commit.to_bytes()).expect("read");
    assert_eq!(read.envelopes[0].name, "track.rename_all");
    assert!(read.envelopes[0].spec().is_none());
    let mut book = Book::new(before, 0);
    book.replay(1, &commit.to_bytes(), false).expect("replays");
    assert_eq!(book.project().to_bytes(), after.to_bytes());
    // And changes go to bytes and back by themselves.
    let bytes = write_changes(&commit.changes);
    let back = dawos_codec::cbor::read_whole(&bytes, read_changes).expect("read");
    assert_eq!(back, commit.changes);
}

/// A folder for one test, empty, taken away when the test ends well.
struct Place(PathBuf);

impl Place {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("dawos-command-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("a folder");
        Self(path)
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}

#[test]
fn a_project_closed_and_opened_again_is_the_same_and_can_still_be_undone() {
    let place = Place::new("reopen");
    let folder = place.0.join("Brano.dawos");
    let options = || Options {
        segment_bytes: 1 << 20,
        written_by: ("0.1.0".to_owned(), "test".to_owned()),
    };
    let start = sample::project(8, 4);
    let mut journal = Journal::create(
        &folder,
        options(),
        start.id,
        &start.name,
        start.rate(),
        &start.to_bytes(),
    )
    .expect("made");
    let mut rig = Rig::new(start.clone());
    let mut chance = Chance(7);
    let mut written = 0;
    let mut write = |rig: &mut Rig, journal: &mut Journal| {
        for record in &rig.records[written..] {
            match record {
                Record::Commit { revision, body } => {
                    journal
                        .append(RecordKind::Commit, *revision, body)
                        .expect("written");
                }
                Record::Mark { revision, body } => {
                    journal
                        .append(RecordKind::Mark, *revision, body)
                        .expect("written");
                }
            }
        }
        written = rig.records.len();
        journal.sync().expect("safe");
    };
    for round in 0..3 {
        for _ in 0..300 {
            let (name, pairs) = any_command(rig.book.project(), &mut chance);
            rig.send(name, pairs);
        }
        rig.done("history.mark", vec![("name", text("giro"))]);
        write(&mut rig, &mut journal);
        if round < 2 {
            // A restore point: what comes after is in a new segment.
            let project = rig.book.project();
            journal
                .checkpoint(
                    rig.book.revision(),
                    &project.to_bytes(),
                    &project.name,
                    project.rate(),
                )
                .expect("a restore point");
        }
    }
    let (bytes, revision) = (rig.bytes(), rig.book.revision());
    let undoable = rig.book.undoable().to_vec();
    assert!(undoable.len() > 300, "{} to undo", undoable.len());
    drop(journal);

    // Opened again: the restore point, then the records after it; and
    // before them, for what can be undone, those of the segments
    // before.
    let (journal, found) = Journal::open(&folder, options()).expect("opened");
    assert_eq!(journal.sequence(), 3);
    let mut book = Book::new(
        Project::from_bytes(&found.checkpoint).expect("a project"),
        found.revision,
    );
    for sequence in 1..journal.sequence() {
        for record in journal.history(sequence).expect("a segment") {
            if record.kind == RecordKind::Commit {
                book.replay(record.revision, &record.body, true)
                    .expect("known");
            }
        }
    }
    for record in &found.records {
        if record.kind == RecordKind::Commit {
            book.replay(record.revision, &record.body, false)
                .expect("replays");
        }
    }
    assert_eq!(book.project().to_bytes(), bytes);
    assert_eq!(book.revision(), revision);
    assert_eq!(book.undoable(), undoable);
    book.project().check().expect("a project that may exist");

    // Undone to the end, across the restore points: the project of the
    // start.
    let mut ids = Ids::new();
    let mut sent = 0_u64;
    loop {
        sent += 1;
        let envelope = Envelope {
            id: Id::from_parts(1_798_000_000_000, 0, sent),
            issued_ms: 0,
            author: Author::User(1000),
            origin: Origin::Shell,
            txn: None,
            base: None,
            name: "history.undo".to_owned(),
            args: Args::default(),
        };
        let outcome = book.submit(envelope, 0, &mut || ids.make());
        if outcome.reply == Reply::Refused(Refusal::NothingToUndo) {
            break;
        }
        assert!(
            matches!(outcome.reply, Reply::Applied { .. }),
            "{:?}",
            outcome.reply
        );
    }
    assert_eq!(book.project().to_bytes(), start.to_bytes());
}

/// The lines of the document of the commands that are made from the
/// list: a heading for each command, a row for each argument.
pub fn lines_of_the_document() -> Vec<String> {
    let mut lines = Vec::new();
    for spec in COMMANDS {
        lines.push(format!("### `{}`", spec.name));
        for arg in spec.args {
            let kind = match arg.kind {
                Type::Id(kind) => format!("`{}_…`", kind.prefix()),
                Type::Channel => "`trk_…` o `bus_…`".to_owned(),
                Type::Int { min, max } if min == i64::MIN => {
                    let _ = max;
                    "intero".to_owned()
                }
                Type::Int { min, max } if max == i64::MAX => format!("intero, da {min}"),
                Type::Int { min, max } => format!("intero, da {min} a {max}"),
                Type::Bool => "vero o falso".to_owned(),
                Type::Text => "testo".to_owned(),
                Type::Choice(words) => words
                    .iter()
                    .map(|word| format!("`{word}`"))
                    .collect::<Vec<_>>()
                    .join(", "),
                Type::Table(columns) => format!("tabella a {columns} colonne"),
            };
            let needed = if arg.needed { "sì" } else { "no" };
            lines.push(format!(
                "| `{}` | {} | {kind} | {needed} |",
                arg.name, arg.key
            ));
        }
    }
    lines
}

#[test]
fn the_document_of_the_commands_says_what_the_list_says() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../docs/fasi/fase-2/comandi.md");
    let document = std::fs::read_to_string(&path).expect("docs/fasi/fase-2/comandi.md");
    let mut at = 0;
    for line in lines_of_the_document() {
        let found = document[at..]
            .find(&line)
            .unwrap_or_else(|| panic!("comandi.md does not have, in its place: {line}"));
        at += found + line.len();
    }
    let headings = document
        .lines()
        .filter(|line| line.starts_with("### `"))
        .count();
    assert_eq!(
        headings,
        COMMANDS.len(),
        "a command in the document that is not in the list"
    );
    let rows = document
        .lines()
        .filter(|line| line.starts_with("| `"))
        .count();
    let args: usize = COMMANDS.iter().map(|spec| spec.args.len()).sum();
    assert_eq!(
        rows, args,
        "an argument in the document that is not in the list"
    );
}

#[test]
fn an_answer_is_heard_from_its_bytes_as_it_was_given() {
    let mut ids = Ids::new();
    let done = Reply::Applied {
        revision: 12,
        made: vec![(Kind::Track, ids.make()), (Kind::Node, ids.make())],
    };
    let no = Reply::Refused(Refusal::NotFound("trk_x".to_owned()));
    for reply in [done, no] {
        let heard = cbor::read_whole(&reply.write(), Heard::read).expect("an answer");
        assert_eq!(heard, reply.heard());
        assert_eq!(heard.to_json(None), reply.to_json(None));
    }
    let Heard::Refused { code, .. } = Reply::Refused(Refusal::Busy).heard() else {
        panic!("a refusal");
    };
    assert_eq!(code, "busy");
    // Neither done nor refused, or both: not an answer.
    assert!(cbor::read_whole(&Map::new().finish(), Heard::read).is_err());
    let mut both = Map::new();
    both.u64(1, 3).text(3, "busy");
    assert!(cbor::read_whole(&both.finish(), Heard::read).is_err());
}

#[test]
fn a_command_read_from_bytes_without_what_it_needs_is_refused() {
    let mut rig = Rig::new(sample::project(2, 2));
    let track = rig.book.project().tracks[0].id;
    let spec = spec::find("track.rename").expect("a command");
    let whole = Args::of(
        spec,
        vec![
            ("track", Val::Id(Kind::Track, track)),
            ("name", Val::Text("Voce".to_owned())),
        ],
    )
    .expect("arguments");
    // The same map with the name left out, as a client could send it.
    let name_key = spec.arg("name").expect("an argument").key;
    let track_key = spec.arg("track").expect("an argument").key;
    assert!(track_key < name_key);
    let mut short = Map::new();
    short.bytes(track_key, &track.to_bytes());
    let args = cbor::read_whole(&short.finish(), |decoder| Args::read(spec, decoder))
        .expect("read as far as it goes");
    assert_ne!(args, whole);
    let mut envelope = rig.envelope("project.rename", vec![("name", text("x"))]);
    envelope.name = "track.rename".to_owned();
    envelope.args = args;
    let reply = rig.submit(envelope).reply;
    let Reply::Refused(refusal) = reply else {
        panic!("done without a name");
    };
    assert_eq!(refusal.code(), "bad_argument");
}

#[test]
fn the_oldest_of_what_can_be_undone_is_forgotten() {
    let mut rig = Rig::new(sample::project(1, 0));
    let total = HISTORY_MAX + HISTORY_SLACK + 500;
    for sent in 0..total {
        rig.done("project.rename", vec![("name", text(&format!("N{sent}")))]);
        let kept = rig.book.undoable().len();
        assert!(kept <= HISTORY_MAX + HISTORY_SLACK, "{kept} kept");
        assert!(kept >= (sent + 1).min(HISTORY_MAX), "{kept} kept");
    }
    // The last ones are those kept, and they are undone as ever.
    let kept = rig.book.undoable().to_vec();
    assert_eq!(kept.last(), Some(&(total as u64)));
    assert_eq!(kept.first(), Some(&((total - kept.len() + 1) as u64)));
    for _ in 0..kept.len() {
        rig.done("history.undo", Vec::new());
    }
    assert_eq!(
        rig.refused("history.undo", Vec::new()).code(),
        "nothing_to_undo"
    );
    let oldest = total - kept.len();
    assert_eq!(rig.book.project().name, format!("N{}", oldest - 1));
}

#[test]
fn a_history_that_begins_in_the_middle_is_a_shorter_history() {
    // Names given, some undone, some done again; then a session opens
    // the project knowing only the records from some point on.
    let mut rig = Rig::new(sample::project(1, 0));
    let script = "nnnuunurnnuuurrnunnruunnn";
    for (at, step) in script.chars().enumerate() {
        // A step that cannot be done (nothing to redo) is no step.
        let _ = match step {
            'n' => rig.send("project.rename", vec![("name", text(&format!("N{at}")))]),
            'u' => rig.send("history.undo", Vec::new()),
            _ => rig.send("history.redo", Vec::new()),
        };
    }
    let (bytes, revision) = (rig.bytes(), rig.book.revision());
    let whole = (rig.book.undoable().to_vec(), rig.book.redoable().to_vec());
    assert!(rig.records.len() > 20 && !whole.0.is_empty());
    for from in 0..=rig.records.len() {
        let mut book = Book::new(Project::from_bytes(&bytes).expect("a project"), revision);
        for record in &rig.records[from..] {
            let Record::Commit { revision, body } = record else {
                panic!("a mark");
            };
            book.replay(*revision, body, true).expect("known");
        }
        // Nothing the whole history does not have, and in its order.
        let short = (book.undoable().to_vec(), book.redoable().to_vec());
        if from == 0 {
            assert_eq!(short, whole);
        }
        assert!(short.0.iter().all(|one| whole.0.contains(one)), "{from}");
        assert!(short.1.iter().all(|one| whole.1.contains(one)), "{from}");
        // Whatever is offered can be done: redone to the end, then
        // undone to the end, never a refusal that says "broken".
        let mut ids = Ids::new();
        let mut sent = 1000;
        let mut all = |book: &mut Book, name: &str| loop {
            sent += 1;
            let envelope = Envelope {
                id: Id::from_parts(1_798_000_000_000, 0, sent),
                issued_ms: 0,
                author: Author::User(1000),
                origin: Origin::Script,
                txn: None,
                base: None,
                name: name.to_owned(),
                args: Args::default(),
            };
            match book.submit(envelope, 0, &mut || ids.make()).reply {
                Reply::Applied { .. } => {}
                Reply::Refused(Refusal::NothingToUndo | Refusal::NothingToRedo) => break,
                Reply::Refused(other) => panic!("from {from}: {name}: {other}"),
            }
        };
        all(&mut book, "history.redo");
        all(&mut book, "history.undo");
        book.project().check().expect("a project that may exist");
    }
}
