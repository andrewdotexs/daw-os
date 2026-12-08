//! What a command costs before the disk (step P2.2d).
//!
//! ```text
//! cargo run --release -p dawos-command --example command-speed
//! ```
//!
//! On a project of 256 tracks of 200 clips each: the time from a
//! command in hand to its answer and the bytes of its record, and the
//! length of the record. Nothing is written to a disk.

use std::time::Instant;

use dawos_codec::id::{Id, Kind};
use dawos_codec::json::Value;
use dawos_command::args::{Args, Val};
use dawos_command::book::{Book, Record};
use dawos_command::envelope::{Author, Envelope, Origin, Reply};
use dawos_command::spec;
use dawos_model::sample::{self, Ids};

struct Bench {
    book: Book,
    ids: Ids,
    sent: u64,
}

impl Bench {
    fn envelope(&mut self, name: &str, pairs: Vec<(&str, Val)>) -> Envelope {
        self.sent += 1;
        let spec = spec::find(name).expect("a command of the list");
        Envelope {
            id: Id::from_parts(1_797_000_000_000, 0, self.sent),
            issued_ms: 0,
            author: Author::User(1000),
            origin: Origin::Script,
            txn: self.book.transaction(),
            base: None,
            name: name.to_owned(),
            args: Args::of(spec, pairs).expect("arguments of the command"),
        }
    }

    /// Do a command; nanoseconds it took and bytes of its record.
    fn send(&mut self, name: &str, pairs: Vec<(&str, Val)>) -> (u128, usize) {
        let envelope = self.envelope(name, pairs);
        let ids = &mut self.ids;
        let start = Instant::now();
        let outcome = self.book.submit(envelope, 0, &mut || ids.make());
        let took = start.elapsed().as_nanos();
        assert!(
            matches!(outcome.reply, Reply::Applied { .. }),
            "{name}: {:?}",
            outcome.reply
        );
        let bytes = match outcome.record {
            Some(Record::Commit { body, .. } | Record::Mark { body, .. }) => body.len(),
            None => 0,
        };
        (took, bytes)
    }

    /// The middle one of `times` runs of a command, and its record.
    fn middle(
        &mut self,
        times: usize,
        mut command: impl FnMut(&mut Self, usize) -> (u128, usize),
    ) -> (u128, usize) {
        let mut all: Vec<(u128, usize)> = (0..times).map(|turn| command(self, turn)).collect();
        all.sort_unstable();
        all[times / 2]
    }
}

fn line(what: &str, (ns, bytes): (u128, usize)) {
    println!("{what:<52} {:>9.1} us {bytes:>8} bytes", ns as f64 / 1000.0);
}

fn main() {
    let project = sample::project(256, 200);
    let tracks: Vec<Id> = project.tracks.iter().map(|track| track.id).collect();
    let last = *tracks.last().expect("tracks");
    let clip = project.track(last).expect("there").clips[199].id;
    let mut ids = Ids::new();
    for _ in 0..1_000_000 {
        ids.make();
    }
    let mut bench = Bench {
        book: Book::new(project.clone(), 0),
        ids,
        sent: 0,
    };
    let track = |id: Id| Val::Id(Kind::Track, id);

    let strip = |bench: &mut Bench, turn: usize| {
        let gain = Val::Int(-(turn as i64) - 1);
        bench.send(
            "track.strip",
            vec![("track", track(tracks[turn % 256])), ("gain", gain)],
        )
    };
    line("the gain of a track", bench.middle(1001, strip));
    line(
        "the gain of the last clip of the last track",
        bench.middle(1001, |bench, turn| {
            let gain = Val::Int(-(turn as i64) - 1);
            bench.send(
                "clip.gain",
                vec![("clip", Val::Id(Kind::Clip, clip)), ("gain", gain)],
            )
        }),
    );
    line(
        "undo of one of those",
        bench.middle(501, |bench, _| bench.send("history.undo", Vec::new())),
    );
    line(
        "a track of 200 clips taken away",
        bench.middle(21, |bench, turn| {
            bench.send("track.remove", vec![("track", track(tracks[turn]))])
        }),
    );
    line(
        "and brought back by an undo",
        bench.middle(21, |bench, _| bench.send("history.undo", Vec::new())),
    );

    bench.send("txn.begin", Vec::new());
    let inside = bench.middle(235, |bench, turn| {
        let muted = Val::Bool(true);
        bench.send(
            "track.strip",
            vec![("track", track(tracks[21 + turn])), ("muted", muted)],
        )
    });
    line("in a transaction: the mute of a track", inside);
    line(
        "the transaction of 235 mutes closed",
        bench.send("txn.commit", Vec::new()),
    );

    // A project opened again: a thousand records played.
    let mut writer = Bench {
        book: Book::new(project.clone(), 0),
        ids: Ids::new(),
        sent: 0,
    };
    let mut bodies = Vec::new();
    for turn in 0..1000_usize {
        let envelope = writer.envelope(
            "track.strip",
            vec![
                ("track", track(tracks[turn % 256])),
                ("gain", Val::Int(-(turn as i64) - 1)),
            ],
        );
        let ids = &mut writer.ids;
        if let Some(Record::Commit { revision, body }) =
            writer.book.submit(envelope, 0, &mut || ids.make()).record
        {
            bodies.push((revision, body));
        }
    }
    let mut reader = Book::new(project, 0);
    let start = Instant::now();
    for (revision, body) in &bodies {
        reader.replay(*revision, body, false).expect("replays");
    }
    let each = start.elapsed().as_nanos() / 1000;
    line(
        "a record played again, one of a thousand",
        (each, bodies[0].1.len()),
    );

    // What a client sends, read.
    let text = writer
        .envelope(
            "track.strip",
            vec![("track", track(tracks[0])), ("gain", Val::Int(-6000))],
        )
        .to_json()
        .to_text();
    let start = Instant::now();
    for _ in 0..10_000 {
        let value = Value::parse(&text).expect("JSON");
        let read = Envelope::from_json(&value, Author::User(1000)).expect("an envelope");
        std::hint::black_box(read);
    }
    line(
        "a command read from the JSON a client sends",
        (start.elapsed().as_nanos() / 10_000, text.len()),
    );
}
