//! What a command costs through the session, and what opening and
//! closing a project cost (step P2.2e).
//!
//! ```text
//! cargo run --release -p dawos-session --example session-speed [-- FOLDER]
//! ```
//!
//! A session is served by a thread of this program at a socket in
//! FOLDER (the temporary folder when none is given), and a client of
//! this program talks to it: the times are those a client sees. The
//! project is written in FOLDER: the disk measured is the one FOLDER
//! is on.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;
use std::time::Instant;

use dawos_codec::id::{Id, Kind, Source};
use dawos_command::args::{Args, Val};
use dawos_command::envelope::{Author, Envelope, Heard, Origin};
use dawos_command::spec;
use dawos_session::client::Client;
use dawos_session::desk::{Desk, Error, Settings};
use dawos_session::serve::{listen, owner_of, serve};
use dawos_session::wire::Event;

struct Hand {
    ids: Source<File>,
    named: usize,
}

impl Hand {
    fn envelope(&mut self, name: &str, pairs: Vec<(&str, Val)>) -> Envelope {
        let spec = spec::find(name).expect("a command of the list");
        Envelope {
            id: self.ids.make().expect("an identifier"),
            issued_ms: 0,
            author: Author::System("session-speed".to_owned()),
            origin: Origin::Script,
            txn: None,
            base: None,
            name: name.to_owned(),
            args: Args::of(spec, pairs).expect("arguments of the command"),
        }
    }

    fn rename(&mut self, track: Id) -> Envelope {
        self.named += 1;
        let name = format!("Nome {}", self.named);
        self.envelope(
            "track.rename",
            vec![
                ("track", Val::Id(Kind::Track, track)),
                ("name", Val::Text(name)),
            ],
        )
    }
}

struct Served {
    thread: JoinHandle<Result<u64, Error>>,
    socket: PathBuf,
}

impl Served {
    fn start(folder: &Path, desk: Desk) -> Self {
        let socket = folder.join("s.sock");
        let listener = listen(&socket).expect("a listener");
        let owner = owner_of(&socket).expect("an owner");
        let thread = std::thread::spawn(move || serve(desk, &listener, owner, &|| false));
        Self { thread, socket }
    }

    fn client(&self) -> Client {
        Client::connect(&self.socket, "session-speed").expect("connected")
    }

    /// Have the session close the project; milliseconds it took.
    fn stop(self) -> f64 {
        let mut client = self.client();
        let start = Instant::now();
        client.close().expect("closed");
        let took = start.elapsed().as_secs_f64() * 1e3;
        self.thread.join().expect("joined").expect("served");
        std::fs::remove_file(&self.socket).expect("removed");
        took
    }
}

fn applied(heard: &Heard) -> (u64, Vec<(Kind, Id)>) {
    match heard {
        Heard::Applied { revision, made } => (*revision, made.clone()),
        Heard::Refused { code, what } => panic!("refused: {code}: {what}"),
    }
}

/// The value below which `part` of the sorted values are.
fn at(sorted: &[f64], part: f64) -> f64 {
    sorted[((sorted.len() - 1) as f64 * part).round() as usize]
}

/// `count` renames, one after the other; the microseconds of each,
/// sorted.
fn renames(client: &mut Client, hand: &mut Hand, tracks: &[Id], count: usize) -> Vec<f64> {
    let mut times = Vec::with_capacity(count);
    for sent in 0..count {
        let envelope = hand.rename(tracks[sent % tracks.len()]);
        let start = Instant::now();
        let heard = client.command(envelope).expect("answered");
        times.push(start.elapsed().as_secs_f64() * 1e6);
        applied(&heard);
    }
    times.sort_by(f64::total_cmp);
    times
}

fn main() {
    let folder = std::env::args().nth(1).map_or_else(
        || std::env::temp_dir().join(format!("dawos-session-speed-{}", std::process::id())),
        |given| PathBuf::from(given).join(format!("dawos-session-speed-{}", std::process::id())),
    );
    std::fs::create_dir_all(&folder).expect("a folder");
    let project = folder.join("song");
    let mut hand = Hand {
        ids: Source::open().expect("chance"),
        named: 0,
    };
    println!("session-speed in {}", folder.display());

    // 1. Commands that wait at most 100 ms to be safe.
    let mut desk =
        Desk::create(&project, "Misura", 48_000, Settings::default()).expect("a new project");
    desk.settle();
    let served = Served::start(&folder, desk);
    let mut client = served.client();
    let mut tracks = Vec::new();
    for at in 0..16 {
        let add = hand.envelope("track.add", vec![("name", Val::Text(format!("T{at}")))]);
        tracks.push(applied(&client.command(add).expect("answered")).1[0].1);
    }
    let times = renames(&mut client, &mut hand, &tracks, 2000);
    println!(
        "command through the socket, safe within 100 ms (2000): median {:.1} us, 99% {:.1} us, \
         worst {:.2} ms",
        at(&times, 0.5),
        at(&times, 0.99),
        at(&times, 1.0) / 1e3
    );

    // 2. From a command to the news that it is safe.
    let mut waits = Vec::new();
    for sent in 0..20 {
        client.safe(0).expect("safe");
        let envelope = hand.rename(tracks[sent % tracks.len()]);
        let start = Instant::now();
        let (revision, _) = applied(&client.command(envelope).expect("answered"));
        loop {
            if matches!(client.event().expect("an event"), Event::Safe(safe) if safe >= revision) {
                break;
            }
        }
        waits.push(start.elapsed().as_secs_f64() * 1e3);
    }
    waits.sort_by(f64::total_cmp);
    println!(
        "from a command to the news that it is safe (20): median {:.1} ms, worst {:.1} ms",
        at(&waits, 0.5),
        at(&waits, 1.0)
    );

    // 3. The project asked for by a client.
    for at in 0..600 {
        let name = format!("{at:04} {}", "n".repeat(240));
        let add = hand.envelope("track.add", vec![("name", Val::Text(name))]);
        applied(&client.command(add).expect("answered"));
    }
    let start = Instant::now();
    let (_, bytes) = client.project().expect("a project");
    println!(
        "the project asked for by a client ({} KiB): {:.2} ms",
        bytes.len() / 1024,
        start.elapsed().as_secs_f64() * 1e3
    );
    drop(client);
    println!("closing, with a restore point: {:.1} ms", served.stop());

    // 4. Every command safe before its answer.
    let start = Instant::now();
    let (mut desk, _) = Desk::open(
        &project,
        Settings {
            sync_ms: 0,
            ..Settings::default()
        },
    )
    .expect("opened");
    println!(
        "opening after a close as it should be: {:.1} ms",
        start.elapsed().as_secs_f64() * 1e3
    );
    desk.settle();
    let served = Served::start(&folder, desk);
    let mut client = served.client();
    let times = renames(&mut client, &mut hand, &tracks, 500);
    println!(
        "command through the socket, safe before its answer (500): median {:.2} ms, 99% {:.2} \
         ms, worst {:.2} ms",
        at(&times, 0.5) / 1e3,
        at(&times, 0.99) / 1e3,
        at(&times, 1.0) / 1e3
    );
    drop(client);
    served.stop();

    // 5. Opening with 2000 records to do again: a session that ended
    // without closing.
    let lazy = Settings {
        checkpoint_every: 1_000_000,
        ..Settings::default()
    };
    let (mut desk, _) = Desk::open(&project, lazy.clone()).expect("opened");
    for sent in 0..2000 {
        let envelope = hand.rename(tracks[sent % tracks.len()]);
        assert!(matches!(
            desk.command(envelope),
            dawos_command::envelope::Reply::Applied { .. }
        ));
    }
    desk.settle();
    drop(desk);
    let start = Instant::now();
    let (mut desk, found) = Desk::open(&project, lazy).expect("opened");
    println!(
        "opening with {} records to do again: {:.1} ms",
        found.replayed,
        start.elapsed().as_secs_f64() * 1e3
    );
    desk.settle();
    drop(desk);
    std::fs::remove_dir_all(&folder).expect("removed");
}
