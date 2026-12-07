//! Projects made by rule, the same at every run: for the tests and for
//! the measures.

use std::sync::Arc;

use dawos_codec::id::Id;

use crate::project::{
    Bus, Clip, Content, Curve, CurvePoint, Input, Media, Node, Output, Position, Project, Resource,
    SampleFormat, Send, Shape, Strip, Take, Target, TimeBase, Track,
};
use crate::time::{MeterMap, MeterPoint, TempoMap, TempoPoint, TICKS_PER_QUARTER};

/// Identifiers in order, the same at every run.
pub struct Ids(u64);

impl Ids {
    /// From the first.
    #[must_use]
    pub const fn new() -> Self {
        Self(0)
    }

    /// The next one.
    pub fn make(&mut self) -> Id {
        self.0 += 1;
        Id::from_parts(
            1_796_000_000_000 + self.0 / 1000,
            (self.0 % 1000) as u16,
            self.0 * 0x9E37_79B9,
        )
    }
}

impl Default for Ids {
    fn default() -> Self {
        Self::new()
    }
}

/// A project with `tracks` tracks of sound of `clips` clips each, at 96
/// kHz, with a master bus, a bus of effects every track sends to, the
/// bus of the assistant, two changes of tempo and one of metre. Every
/// fourth track is on the musical clock; the first is live, armed and
/// has an input; every track has a node and a curve.
///
/// # Panics
///
/// Never: the maps are made of points known to be good.
#[must_use]
pub fn project(tracks: usize, clips: usize) -> Project {
    let mut ids = Ids::new();
    let quarter = TICKS_PER_QUARTER;
    let tempo = TempoMap::new(
        96_000,
        &[
            TempoPoint::step(0, 500_000_000),
            TempoPoint::step(64 * quarter + 7, 468_750_123),
            TempoPoint::step(128 * quarter, 521_739_130),
        ],
    )
    .expect("a map");
    let meter = MeterMap::new(&[
        MeterPoint {
            tick: 0,
            beats: 4,
            unit: 4,
        },
        MeterPoint {
            tick: 64 * quarter,
            beats: 6,
            unit: 8,
        },
    ])
    .expect("a map");
    let mut project = Project::new(ids.make(), "Sessione di riferimento", tempo, meter);

    let master = ids.make();
    let effects = ids.make();
    let click = ids.make();
    let bus = |id, name: &str, output, assistant| Bus {
        id,
        name: name.to_owned(),
        channels: 2,
        base: TimeBase::Absolute,
        output,
        assistant,
        strip: Strip::default(),
        sends: Vec::new(),
        nodes: Vec::new(),
        curves: Vec::new(),
    };
    project.buses = vec![
        Arc::new(bus(master, "Master", Output::Hardware { first: 1 }, false)),
        Arc::new(bus(effects, "Riverbero", Output::Bus(master), false)),
        Arc::new(bus(click, "Metronomo", Output::Hardware { first: 3 }, true)),
    ];

    // Five minutes of sound for each track, as in the reference session.
    let frames: u64 = 96_000 * 300;
    for number in 0..tracks {
        let track = ids.make();
        let musical = number % 4 == 3;
        let resource = ids.make();
        project.add_resource(Resource {
            id: resource,
            media: Media::Audio {
                rate: 96_000,
                channels: 2,
                format: SampleFormat::Float32,
            },
            length: frames,
            hash: (number % 2 == 0).then_some([u8::try_from(number % 251).expect("small"); 32]),
            take: (number % 3 == 0).then_some(Take { at: 4800, track }),
        });
        let node = ids.make();
        let at = |index: u64| {
            if musical {
                Position::Ticks(i64::try_from(index).expect("small") * 8 * quarter)
            } else {
                Position::Samples(index * 4 * 96_000)
            }
        };
        let length = frames / u64::try_from(clips.max(1)).expect("small");
        let clips = (0..u64::try_from(clips).expect("small"))
            .map(|index| Clip {
                id: ids.make(),
                resource,
                at: at(index),
                offset: index * length,
                length,
                gain_mdb: if index % 5 == 0 { -1500 } else { 0 },
                fade_in: if index % 2 == 0 { 480 } else { 0 },
                fade_out: 960,
                muted: index % 7 == 6,
            })
            .collect();
        project.tracks.push(Arc::new(Track {
            id: track,
            name: format!("Traccia {}", number + 1),
            content: Content::Audio,
            channels: 2,
            base: if musical {
                TimeBase::Musical
            } else {
                TimeBase::Absolute
            },
            input: (number == 0).then_some(Input::Hardware { first: 1 }),
            output: Output::Bus(master),
            armed: number == 0,
            live: number == 0,
            strip: Strip {
                gain_mdb: -6000,
                pan: i16::try_from(number % 21).expect("small") * 100 - 1000,
                muted: false,
            },
            sends: vec![Send {
                to: effects,
                gain_mdb: -12_000,
                pre: number % 2 == 1,
            }],
            nodes: vec![Node {
                id: node,
                kind: "dawos.delay".to_owned(),
                params: vec![(1, 480), (2, -3000)],
                delay: 480,
                bypassed: false,
            }],
            clips,
            curves: vec![
                Curve {
                    target: Target::Gain,
                    points: vec![
                        CurvePoint {
                            at: at(0),
                            value: -6000,
                            shape: Shape::Linear,
                        },
                        CurvePoint {
                            at: at(8),
                            value: 0,
                            shape: Shape::Step,
                        },
                    ],
                },
                Curve {
                    target: Target::Node { node, param: 2 },
                    points: vec![CurvePoint {
                        at: at(2),
                        value: -9000,
                        shape: Shape::Step,
                    }],
                },
            ],
        }));
    }
    project
}
