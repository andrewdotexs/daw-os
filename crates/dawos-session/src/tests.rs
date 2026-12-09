//! The session against what it promises: what was done is found again
//! however the session ended, the author of a command is who the
//! kernel says, and a client that talks nonsense harms only itself.

use std::fs::File;
use std::path::{Path, PathBuf};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use dawos_codec::frame::{Frame, Type, BODY_BYTES_MAX};
use dawos_codec::id::{Id, Kind, Source};
use dawos_command::args::{Args, Val};
use dawos_command::commit::Commit;
use dawos_command::envelope::{Author, Envelope, Heard, Origin, Reply};
use dawos_command::spec;
use dawos_journal::journal::{Journal, Options, SEGMENT_BYTES_MIN};
use dawos_journal::record::Kind as RecordKind;
use dawos_model::project::Project;
use dawos_rt::socket::Connection;

use crate::client::{self, Client};
use crate::desk::{Desk, Error, Mark, Settings, Stage};
use crate::serve::{listen, owner_of, serve};
use crate::wire::{self, Event, Fault, Hello, Request, Status};

/// A place for a test, removed when the test passes.
struct Place(PathBuf);

impl Place {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("dawos-session-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir(&path).expect("a folder");
        Self(path)
    }

    fn project(&self) -> PathBuf {
        self.0.join("song")
    }

    fn socket(&self) -> PathBuf {
        self.0.join("s.sock")
    }

    fn done(self) {
        std::fs::remove_dir_all(&self.0).expect("removed");
    }
}

fn settings(segment_bytes: u64, checkpoint_every: u64) -> Settings {
    Settings {
        segment_bytes,
        sync_ms: 20,
        checkpoint_every,
    }
}

struct Hand {
    ids: Source<File>,
    /// Counts the names given, so that no two are the same.
    named: usize,
}

impl Hand {
    fn new() -> Self {
        Self {
            ids: Source::open().expect("chance"),
            named: 0,
        }
    }

    fn envelope(&mut self, name: &str, pairs: Vec<(&str, Val)>) -> Envelope {
        let spec = spec::find(name).expect("a command");
        Envelope {
            id: self.ids.make().expect("an identifier"),
            issued_ms: 0,
            author: Author::System("somebody else".to_owned()),
            origin: Origin::Shell,
            txn: None,
            base: None,
            name: name.to_owned(),
            args: Args::of(spec, pairs).expect("arguments"),
        }
    }
}

fn text(text: &str) -> Val {
    Val::Text(text.to_owned())
}

fn applied(reply: &Reply) -> (u64, Vec<(Kind, Id)>) {
    match reply {
        Reply::Applied { revision, made } => (*revision, made.clone()),
        Reply::Refused(refusal) => panic!("refused: {refusal}"),
    }
}

fn heard(heard: &Heard) -> (u64, Vec<(Kind, Id)>) {
    match heard {
        Heard::Applied { revision, made } => (*revision, made.clone()),
        Heard::Refused { code, what } => panic!("refused: {code}: {what}"),
    }
}

#[test]
fn what_goes_in_the_frames_comes_back_as_it_was() {
    let mut hand = Hand::new();
    let hello = Hello::of("ctl");
    assert_eq!(Hello::read(&hello.write()).expect("read"), hello.clone());
    assert_eq!(hello.agree(&Hello::of("session")), Some(1));
    let later = Hello {
        lowest: 2,
        highest: 5,
        ..hello.clone()
    };
    assert_eq!(hello.agree(&later), None);
    let both = Hello {
        lowest: 1,
        highest: 5,
        ..hello.clone()
    };
    assert_eq!(later.agree(&both), Some(5));
    assert_eq!(hello.agree(&both), Some(1));

    let envelope = hand.envelope("project.rename", vec![("name", text("Canzone"))]);
    for request in [
        Request::Command(Box::new(envelope)),
        Request::Status,
        Request::Project,
        Request::Close,
    ] {
        assert_eq!(Request::read(&request.write()).expect("read"), request);
    }
    let status = Status {
        project: hand.ids.make().expect("an identifier"),
        name: "Canzone".to_owned(),
        rate: 96_000,
        revision: 12,
        safe: 11,
        undoable: 7,
        redoable: 1,
        transaction: Some(hand.ids.make().expect("an identifier")),
        segment: 3,
        clients: 2,
    };
    assert_eq!(Status::read(&status.write()).expect("read"), status.clone());
    let quiet = Status {
        transaction: None,
        ..status
    };
    assert_eq!(Status::read(&quiet.write()).expect("read"), quiet);
    for event in [Event::Safe(4), Event::Changed(5), Event::Closing(6)] {
        assert_eq!(Event::read(&event.write()).expect("read"), Some(event));
    }
    let fault = Fault::new("no_hello", "the first frame is a hello");
    assert_eq!(Fault::read(&fault.write()).expect("read"), fault);
    assert_eq!(
        wire::read_project(&wire::write_project(9, &[1, 2, 3])).expect("read"),
        (9, vec![1, 2, 3])
    );
    assert_eq!(wire::read_closed(&wire::write_closed(9)).expect("read"), 9);
    for closed in [false, true] {
        let mark = Mark {
            closed,
            by: "dawos-session 0.1.0".to_owned(),
            at_ms: 1_796_000_000_000,
        };
        assert_eq!(Mark::from_bytes(&mark.to_bytes()).expect("read"), mark);
    }
    // Not requests.
    assert!(Request::read(&[0xa0]).is_err());
    assert!(Request::read(&[0xa1, 0x01, 0x09]).is_err());
    assert!(Request::read(&[0xa1, 0x01, 0x01]).is_err());
}

/// Tracks added and renamed: `count` commands, each one revision.
fn work(desk: &mut Desk, hand: &mut Hand, count: usize) {
    let mut tracks: Vec<Id> = desk.project().tracks.iter().map(|track| track.id).collect();
    for _ in 0..count {
        hand.named += 1;
        let at = hand.named;
        let envelope = if at % 3 == 0 || tracks.is_empty() {
            hand.envelope("track.add", vec![("name", text(&format!("Traccia {at}")))])
        } else {
            let track = tracks[at % tracks.len()];
            hand.envelope(
                "track.rename",
                vec![
                    ("track", Val::Id(Kind::Track, track)),
                    ("name", text(&format!("Nome {at}"))),
                ],
            )
        };
        let before = desk.revision();
        let (revision, made) = applied(&desk.command(envelope));
        assert_eq!(revision, before + 1);
        tracks.extend(made.iter().map(|(_, id)| *id));
    }
}

#[test]
fn what_was_done_is_found_again_however_the_session_ended() {
    let place = Place::new("found-again");
    let mut hand = Hand::new();
    let mut desk =
        Desk::create(&place.project(), "Canzone", 48_000, settings(1 << 20, 1000)).expect("made");
    assert_eq!((desk.revision(), desk.safe(), desk.restore()), (0, 0, 0));
    work(&mut desk, &mut hand, 40);
    assert_eq!(desk.revision(), 40);
    // Written, and not yet safe; then time passes and it is.
    assert!(desk.safe() < 40);
    assert!(desk.wait_ms().is_some());
    std::thread::sleep(Duration::from_millis(25));
    assert_eq!(desk.tick(), Some(40));
    assert_eq!((desk.safe(), desk.wait_ms(), desk.tick()), (40, None, None));
    work(&mut desk, &mut hand, 5);
    let (bytes, undoable) = (desk.project().to_bytes(), desk.book().undoable().to_vec());
    // A second session cannot have the project while this one has it.
    let second = Desk::open(&place.project(), settings(1 << 20, 1000));
    assert!(
        matches!(
            second,
            Err(Error::Journal(dawos_journal::journal::Error::Busy))
        ),
        "opened twice"
    );
    // The session ends without closing anything: as when it is killed.
    desk.settle();
    drop(desk);

    let (mut desk, found) = Desk::open(&place.project(), settings(1 << 20, 1000)).expect("opened");
    assert!(!found.clean);
    assert_eq!((found.restore, found.replayed, found.discarded), (0, 45, 0));
    assert_eq!(desk.project().to_bytes(), bytes);
    assert_eq!((desk.revision(), desk.safe()), (45, 45));
    assert_eq!(desk.book().undoable(), undoable);
    desk.project().check().expect("a project that may exist");
    work(&mut desk, &mut hand, 3);
    let (bytes, undoable) = (desk.project().to_bytes(), desk.book().undoable().to_vec());
    assert_eq!(desk.close().expect("closed"), 48);

    // Closed as it should: a restore point, nothing to do again, and
    // what can be undone is still there.
    let (mut desk, found) = Desk::open(&place.project(), settings(1 << 20, 1000)).expect("opened");
    assert!(found.clean);
    assert_eq!((found.restore, found.replayed), (48, 0));
    assert_eq!(desk.project().to_bytes(), bytes);
    assert_eq!(desk.book().undoable(), undoable);
    let (revision, _) = applied(&desk.command(hand.envelope("history.undo", Vec::new())));
    assert_eq!(revision, 49);
    assert_ne!(desk.project().to_bytes(), bytes);
    // Closed without a change since the restore point: no new one.
    let (mut desk, _) = {
        assert_eq!(desk.close().expect("closed"), 49);
        Desk::open(&place.project(), settings(1 << 20, 1000)).expect("opened")
    };
    let segment = desk.status(0).segment;
    desk.settle();
    assert_eq!(desk.close().expect("closed"), 49);
    let (mut desk, found) = Desk::open(&place.project(), settings(1 << 20, 1000)).expect("opened");
    assert!(found.clean);
    assert_eq!(desk.status(0).segment, segment);
    desk.settle();
    drop(desk);
    place.done();
}

#[test]
fn restore_points_are_made_by_count_and_when_the_segment_fills() {
    let place = Place::new("restore-points");
    let mut hand = Hand::new();
    let small = settings(SEGMENT_BYTES_MIN, 10);
    let mut desk = Desk::create(&place.project(), "Canzone", 48_000, small.clone()).expect("made");
    // By count: every ten revisions.
    // By count: every ten revisions, made by another thread while the
    // commands go on.
    work(&mut desk, &mut hand, 25);
    desk.settle();
    assert!(desk.restore() >= 10, "restore point at {}", desk.restore());
    work(&mut desk, &mut hand, 15);
    desk.settle();
    assert!(desk.restore() >= 20, "restore point at {}", desk.restore());

    // A record that does not fit in what is left of the segment: one
    // transaction that renames the project with long names. The
    // restore point is made first, and the record opens the new
    // segment at the revision of the restore point.
    let long = |letter: char| text(&letter.to_string().repeat(250));
    let mut fills = 0;
    desk.settle();
    while desk.room() > 1900 {
        // One restore point by count every thousand: none comes
        // between, and the segment fills.
        work(&mut desk, &mut hand, 1);
        fills += 1;
        assert!(fills < 400, "the segment never fills");
    }
    assert!(!desk.restoring());
    let (restore, segment) = (desk.restore(), desk.status(0).segment);
    let begin = desk.command(hand.envelope("txn.begin", Vec::new()));
    let txn = applied(&begin).1[0].1;
    for letter in ['a', 'b', 'c', 'd', 'e', 'f'] {
        let mut envelope = hand.envelope("project.rename", vec![("name", long(letter))]);
        envelope.txn = Some(txn);
        applied(&desk.command(envelope));
    }
    let mut commit = hand.envelope("txn.commit", Vec::new());
    commit.txn = Some(txn);
    let (revision, _) = applied(&desk.command(commit));
    assert_eq!(revision, desk.revision());
    assert!(desk.restore() > restore, "no restore point was made");
    assert_eq!(desk.restore(), revision);
    assert_eq!(desk.status(0).segment, segment + 1);
    assert_eq!(desk.project().name, "f".repeat(250));
    let (bytes, undoable) = (desk.project().to_bytes(), desk.book().undoable().to_vec());
    desk.settle();
    drop(desk);

    // Opened again: the record of the revision of the restore point is
    // not done twice, and it can still be undone.
    let (mut desk, found) = Desk::open(&place.project(), small.clone()).expect("opened");
    assert_eq!((found.restore, found.replayed), (revision, 0));
    assert_eq!(desk.project().to_bytes(), bytes);
    assert_eq!(desk.book().undoable(), undoable);
    applied(&desk.command(hand.envelope("history.undo", Vec::new())));
    assert_eq!(desk.project().name, "Canzone");

    // Everything undone, across every restore point: an empty project.
    let mut undone = 1;
    while matches!(
        desk.command(hand.envelope("history.undo", Vec::new())),
        Reply::Applied { .. }
    ) {
        undone += 1;
        assert!(undone < 1000);
    }
    assert_eq!(undone, undoable.len());
    assert!(desk.project().tracks.is_empty());
    let bytes = desk.project().to_bytes();
    let revision = desk.revision();
    assert_eq!(desk.close().expect("closed"), revision);
    let (mut desk, found) = Desk::open(&place.project(), small).expect("opened");
    assert!(found.clean);
    assert_eq!(desk.project().to_bytes(), bytes);
    desk.settle();
    drop(desk);
    place.done();
}

fn copy_folder(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).expect("a folder");
    for entry in std::fs::read_dir(from).expect("a folder") {
        let entry = entry.expect("an entry");
        let target = to.join(entry.file_name());
        if entry.file_type().expect("a type").is_dir() {
            copy_folder(&entry.path(), &target);
        } else if std::fs::copy(entry.path(), target).is_err() {
            // A file given another name while it was looked at: as
            // when the machine stops between the two.
        }
    }
}

#[test]
fn stopped_at_any_moment_of_a_restore_point_made_meanwhile_nothing_safe_is_lost() {
    let place = Place::new("meanwhile");
    let mut hand = Hand::new();
    let often = Settings {
        segment_bytes: 1 << 20,
        sync_ms: 3,
        checkpoint_every: 10,
    };
    let mut desk = Desk::create(&place.project(), "Canzone", 48_000, often.clone()).expect("made");
    // The project at every revision.
    let mut at = vec![desk.project().to_bytes()];
    let (mut during, mut stops) = (0, 0);
    for step in 0..400 {
        work(&mut desk, &mut hand, 1);
        at.push(desk.project().to_bytes());
        desk.tick();
        if step % 5 == 0 {
            std::thread::sleep(Duration::from_millis(1));
        }
        if step % 3 != 0 {
            continue;
        }
        // The folder as it is now is what a machine that stops now
        // leaves, or more: the safe revision is read first.
        let safe = desk.safe();
        during += usize::from(desk.restoring());
        let copy = place.0.join("copy");
        copy_folder(&place.project(), &copy);
        let (mut found, _) = Desk::open(&copy, often.clone()).expect("the copy opens");
        let revision = usize::try_from(found.revision()).expect("a revision");
        assert!(
            found.revision() >= safe && revision < at.len(),
            "step {step}: found at {revision}, safe was {safe}"
        );
        assert_eq!(found.project().to_bytes(), at[revision], "step {step}");
        // What the history offers can be done, back to the last
        // thing it remembers.
        let mut back = revision;
        while matches!(
            found.command(hand.envelope("history.undo", Vec::new())),
            Reply::Applied { .. }
        ) {
            back -= 1;
            assert_eq!(
                found.project().to_bytes(),
                at[back],
                "step {step}, undo to {back}"
            );
        }
        assert!(back == 0 || revision - back >= 1, "step {step}");
        found.settle();
        drop(found);
        std::fs::remove_dir_all(&copy).expect("removed");
        stops += 1;
    }
    assert!(stops > 100);
    assert!(during > 0, "never stopped during a restore point");
    desk.settle();
    assert!(desk.restore() >= 300, "restore point at {}", desk.restore());
    let revision = desk.revision();
    assert_eq!(desk.close().expect("closed"), revision);
    place.done();
}

/// A project with a restore point begun at revision 5 and three
/// commands done while it is made (the last of them an undo, with
/// `undo`); the other thread is done with its first part.
fn begun(place: &Place, undo: bool) -> (Desk, Hand, Vec<Vec<u8>>, Settings) {
    let mut hand = Hand::new();
    let rare = settings(1 << 20, 1_000_000);
    let mut desk = Desk::create(&place.project(), "Canzone", 48_000, rare.clone()).expect("made");
    let mut at = vec![desk.project().to_bytes()];
    let step = |desk: &mut Desk, hand: &mut Hand, at: &mut Vec<Vec<u8>>| {
        work(desk, hand, 1);
        at.push(desk.project().to_bytes());
    };
    for _ in 0..5 {
        step(&mut desk, &mut hand, &mut at);
    }
    assert!(desk.begin());
    for _ in 0..2 {
        step(&mut desk, &mut hand, &mut at);
    }
    if undo {
        applied(&desk.command(hand.envelope("history.undo", Vec::new())));
        at.push(desk.project().to_bytes());
    } else {
        step(&mut desk, &mut hand, &mut at);
    }
    let started = Instant::now();
    while !matches!(&desk.stage, Some(Stage::Making { thread, .. }) if thread.is_finished()) {
        assert!(started.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(1));
    }
    (desk, hand, at, rare)
}

/// Open a copy of the project as it is now, and undo all its history
/// offers: every step back is the project as it was.
fn stopped_now(place: &Place, hand: &mut Hand, at: &[Vec<u8>], rare: &Settings) -> (u64, usize) {
    let copy = place.0.join("copy");
    copy_folder(&place.project(), &copy);
    let (mut found, _) = Desk::open(&copy, rare.clone()).expect("the copy opens");
    let revision = usize::try_from(found.revision()).expect("a revision");
    assert_eq!(found.project().to_bytes(), at[revision]);
    let mut back = revision;
    while matches!(
        found.command(hand.envelope("history.undo", Vec::new())),
        Reply::Applied { .. }
    ) {
        back -= 1;
        assert_eq!(found.project().to_bytes(), at[back], "undo to {back}");
    }
    found.settle();
    drop(found);
    std::fs::remove_dir_all(&copy).expect("removed");
    (revision as u64, back)
}

static HOLD: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(true);

#[test]
fn what_is_written_in_a_segment_without_a_name_is_not_called_safe() {
    let place = Place::new("no-name");
    let (mut desk, mut hand, mut at, rare) = begun(&place, false);
    // The other thread waits before it gives the new segment its name.
    desk.hand = |handover| {
        while HOLD.load(std::sync::atomic::Ordering::Relaxed) {
            std::thread::sleep(Duration::from_millis(1));
        }
        handover.finish()
    };
    // The next command takes the new segment and is written in it.
    for _ in 0..2 {
        work(&mut desk, &mut hand, 1);
        at.push(desk.project().to_bytes());
    }
    assert!(matches!(desk.stage, Some(Stage::Handing { .. })));
    assert_eq!(desk.status(0).segment, 2);
    std::thread::sleep(Duration::from_millis(30));
    // Time has passed, and the news does not come: a machine that
    // stops now is found at revision 8.
    assert_eq!(desk.tick(), None);
    assert!(desk.safe() <= 8, "safe at {}", desk.safe());
    assert!(desk.wait_ms().is_some_and(|wait| wait <= 2));
    assert_eq!(stopped_now(&place, &mut hand, &at, &rare), (8, 0));
    HOLD.store(false, std::sync::atomic::Ordering::Relaxed);
    let started = Instant::now();
    while desk.tick() != Some(10) {
        assert!(started.elapsed() < Duration::from_secs(20));
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(
        (desk.safe(), desk.restore(), desk.restoring()),
        (10, 5, false)
    );
    assert_eq!(stopped_now(&place, &mut hand, &at, &rare), (10, 0));
    desk.settle();
    drop(desk);
    place.done();
}

#[test]
fn records_left_in_the_segment_before_are_not_counted_twice() {
    let place = Place::new("twice");
    let (mut desk, mut hand, at, rare) = begun(&place, true);
    // The other thread gives the new segment its name and stops
    // there: the old one keeps what it took meanwhile (revisions 6 to
    // 8, the last of which undoes 7), which is in the new one too.
    desk.hand = |handover| handover.publish();
    assert_eq!(desk.tick(), None);
    assert!(matches!(desk.stage, Some(Stage::Handing { .. })));
    desk.settle();
    let both = dawos_journal::journal::read_all(&place.project()).expect("read");
    let revisions = |index: usize| -> Vec<u64> {
        both[index]
            .1
            .iter()
            .filter(|record| record.kind == RecordKind::Commit)
            .map(|record| record.revision)
            .collect()
    };
    assert_eq!(revisions(0), (1..9).collect::<Vec<_>>());
    assert_eq!(revisions(1), (6..9).collect::<Vec<_>>());

    // Found as it is: what can be undone and done again is what the
    // session that wrote it has, each thing once.
    let copy = place.0.join("copy");
    copy_folder(&place.project(), &copy);
    let (mut found, report) = Desk::open(&copy, rare).expect("the copy opens");
    assert_eq!(
        (found.revision(), report.restore, report.replayed),
        (8, 5, 3)
    );
    assert_eq!(found.project().to_bytes(), at[8]);
    assert_eq!(found.book().undoable(), desk.book().undoable());
    assert_eq!(found.book().redoable(), desk.book().redoable());
    assert_eq!(found.book().redoable(), [7]);
    applied(&found.command(hand.envelope("history.redo", Vec::new())));
    assert_eq!(found.project().to_bytes(), at[7]);
    assert!(!matches!(
        found.command(hand.envelope("history.redo", Vec::new())),
        Reply::Applied { .. }
    ));
    found.settle();
    drop((found, desk));
    place.done();
}

/// A session served by a thread of the test.
struct Served {
    thread: JoinHandle<Result<u64, Error>>,
    socket: PathBuf,
}

impl Served {
    fn start(place: &Place, desk: Desk) -> Self {
        let socket = place.socket();
        let listener = listen(&socket).expect("a listener");
        let owner = owner_of(&socket).expect("an owner");
        let thread = std::thread::spawn(move || serve(desk, &listener, owner, &|| false));
        Self { thread, socket }
    }

    fn client(&self) -> Client {
        Client::connect(&self.socket, "test").expect("connected")
    }

    fn stop(self) -> u64 {
        let closed = self.client().close().expect("closed");
        let revision = self.thread.join().expect("joined").expect("served");
        assert_eq!(closed, revision);
        revision
    }
}

fn me(path: &Path) -> u32 {
    owner_of(path).expect("an owner")
}

#[test]
fn the_author_of_a_command_is_who_the_kernel_says() {
    let place = Place::new("author");
    let mut hand = Hand::new();
    let desk =
        Desk::create(&place.project(), "Canzone", 48_000, settings(1 << 20, 1000)).expect("made");
    let served = Served::start(&place, desk);
    let user = me(&served.socket);
    let mut client = served.client();
    assert_eq!(client.session.role, "session");
    assert_eq!((client.session.lowest, client.session.highest), (1, 1));
    // The envelope says the author is somebody else.
    let envelope = hand.envelope("track.add", vec![("name", text("Voce"))]);
    assert_eq!(envelope.author, Author::System("somebody else".to_owned()));
    let id = envelope.id;
    let (revision, made) = heard(&client.command(envelope.clone()).expect("answered"));
    assert_eq!(revision, 1);
    assert_eq!(made[0].0, Kind::Track);
    // Sent twice: done once, and the same answer.
    let (again, _) = heard(&client.command(envelope).expect("answered"));
    assert_eq!(again, 1);
    let status = client.status().expect("a status");
    assert_eq!(
        (status.revision, status.undoable, status.clients),
        (1, 1, 1)
    );
    // A refusal is an answer.
    let refused = client
        .command(hand.envelope("project.rename", vec![("name", text(""))]))
        .expect("answered");
    assert!(matches!(refused, Heard::Refused { ref code, .. } if code == "not_allowed"));
    client.safe(1).expect("safe");
    assert_eq!(served.stop(), 1);

    // What the journal holds: the user of this process.
    let options = Options {
        segment_bytes: 1 << 20,
        ..Options::default()
    };
    let (journal, _) = Journal::open(&place.project(), options).expect("opened");
    let commits: Vec<Commit> = journal
        .history(1)
        .expect("the first segment")
        .iter()
        .filter(|record| record.kind == RecordKind::Commit)
        .map(|record| Commit::from_bytes(&record.body).expect("a commit"))
        .collect();
    assert_eq!(commits.len(), 1);
    assert_eq!(commits[0].envelopes[0].id, id);
    assert_eq!(commits[0].envelopes[0].author, Author::User(user));
    drop(journal);
    place.done();
}

#[test]
fn every_client_is_told_what_changed_and_what_is_safe() {
    let place = Place::new("events");
    let mut hand = Hand::new();
    let desk =
        Desk::create(&place.project(), "Canzone", 48_000, settings(1 << 20, 1000)).expect("made");
    let served = Served::start(&place, desk);
    let (mut first, mut second) = (served.client(), served.client());
    assert_eq!(second.status().expect("a status").clients, 2);
    let begun = Instant::now();
    heard(
        &first
            .command(hand.envelope("track.add", vec![("name", text("Voce"))]))
            .expect("answered"),
    );
    // The other hears of the change, then that it is safe; who asked
    // hears only that it is safe.
    assert_eq!(second.event().expect("an event"), Event::Changed(1));
    assert_eq!(second.event().expect("an event"), Event::Safe(1));
    assert_eq!(first.event().expect("an event"), Event::Safe(1));
    assert!(begun.elapsed() < Duration::from_secs(2));

    // A transaction of one keeps the other out, until its owner goes.
    let txn = heard(
        &first
            .command(hand.envelope("txn.begin", Vec::new()))
            .expect("answered"),
    )
    .1[0]
        .1;
    let mut inside = hand.envelope("project.rename", vec![("name", text("A metà"))]);
    inside.txn = Some(txn);
    heard(&first.command(inside).expect("answered"));
    let outside = second
        .command(hand.envelope("project.rename", vec![("name", text("Altro"))]))
        .expect("answered");
    assert!(matches!(outside, Heard::Refused { ref code, .. } if code == "busy"));
    assert_eq!(second.status().expect("a status").transaction, Some(txn));
    drop(first);
    let begun = Instant::now();
    loop {
        let outside = second
            .command(hand.envelope("project.rename", vec![("name", text("Altro"))]))
            .expect("answered");
        if matches!(outside, Heard::Applied { .. }) {
            break;
        }
        assert!(begun.elapsed() < Duration::from_secs(2), "still busy");
        std::thread::sleep(Duration::from_millis(5));
    }
    let (revision, bytes) = second.project().expect("a project");
    assert_eq!(revision, 2);
    assert_eq!(
        Project::from_bytes(&bytes).expect("a project").name,
        "Altro"
    );
    assert_eq!(served.stop(), 2);
    // Who was connected is told the session is closing, then loses it.
    loop {
        match second.event() {
            Ok(Event::Closing(2)) => break,
            Ok(_) => {}
            Err(error) => panic!("not told: {error}"),
        }
    }
    assert!(matches!(second.event(), Err(client::Error::Gone)));
    place.done();
}

#[test]
fn a_client_that_talks_nonsense_harms_only_itself() {
    let place = Place::new("nonsense");
    let mut hand = Hand::new();
    let desk =
        Desk::create(&place.project(), "Canzone", 48_000, settings(1 << 20, 1000)).expect("made");
    let served = Served::start(&place, desk);
    let mut good = served.client();
    let mut buffer = vec![0_u8; 70_000];
    let fault_of = |connection: &Connection, buffer: &mut Vec<u8>| {
        let length = connection.receive(buffer).expect("a packet");
        let frame = Frame::from_bytes(&buffer[..length]).expect("a frame");
        assert_eq!(frame.kind, Type::Error);
        Fault::read(&frame.body).expect("a fault").code
    };
    let gone = |connection: &Connection, buffer: &mut Vec<u8>| {
        assert_eq!(connection.receive(buffer).expect("the end"), 0);
    };

    // Not a frame.
    let raw = Connection::to(&served.socket).expect("connected");
    raw.send(b"hello there, session").expect("sent");
    assert_eq!(fault_of(&raw, &mut buffer), "bad_frame");
    gone(&raw, &mut buffer);
    // A request before the hello.
    let raw = Connection::to(&served.socket).expect("connected");
    let request = Frame::new(Type::Request, 7, Request::Status.write());
    raw.send(&request.to_bytes().expect("bytes")).expect("sent");
    assert_eq!(fault_of(&raw, &mut buffer), "no_hello");
    gone(&raw, &mut buffer);
    // A hello of a protocol the session does not speak.
    let raw = Connection::to(&served.socket).expect("connected");
    let later = Hello {
        lowest: 5,
        highest: 9,
        ..Hello::of("later")
    };
    let hello = Frame::new(Type::Hello, 0, later.write());
    raw.send(&hello.to_bytes().expect("bytes")).expect("sent");
    assert_eq!(fault_of(&raw, &mut buffer), "version");
    gone(&raw, &mut buffer);
    // A packet longer than a frame.
    let raw = Connection::to(&served.socket).expect("connected");
    raw.send(&vec![0_u8; 66_000]).expect("sent");
    assert_eq!(fault_of(&raw, &mut buffer), "bad_frame");
    gone(&raw, &mut buffer);

    // After the hello: a request that is not one is answered with a
    // fault, and the client stays.
    let nonsense = Frame::new(Type::Request, 99, vec![0xa1, 0x01, 0x18, 0x63]);
    good.send_raw(&nonsense.to_bytes().expect("bytes"))
        .expect("sent");
    let answer = good.receive_raw().expect("a frame");
    assert_eq!((answer.kind, answer.correlation), (Type::Error, 99));
    assert_eq!(
        Fault::read(&answer.body).expect("a fault").code,
        "bad_request"
    );
    // A command without what it needs: read from bytes, refused.
    let mut short = hand.envelope("project.rename", vec![("name", text("x"))]);
    short.name = "track.rename".to_owned();
    short.args = Args::default();
    let refused = good.command(short).expect("answered");
    assert!(matches!(refused, Heard::Refused { ref code, .. } if code == "bad_argument"));
    // A command the session does not know.
    let mut unknown = hand.envelope("project.rename", vec![("name", text("x"))]);
    unknown.name = "track.explode".to_owned();
    let refused = good.command(unknown).expect("answered");
    assert!(matches!(refused, Heard::Refused { ref code, .. } if code == "unknown_command"));

    // And the session still serves, and nothing of all this changed
    // the project.
    let status = good.status().expect("a status");
    assert_eq!((status.revision, status.clients), (0, 1));
    assert_eq!(served.stop(), 0);
    place.done();
}

#[test]
fn a_project_longer_than_a_frame_arrives_whole() {
    let place = Place::new("long");
    let mut hand = Hand::new();
    let mut desk =
        Desk::create(&place.project(), "Canzone", 48_000, settings(8 << 20, 1000)).expect("made");
    for at in 0..600 {
        let name = format!("{at:04} {}", "n".repeat(240));
        applied(&desk.command(hand.envelope("track.add", vec![("name", text(&name))])));
    }
    let bytes = desk.project().to_bytes();
    assert!(bytes.len() > 2 * BODY_BYTES_MAX, "{} bytes", bytes.len());
    let served = Served::start(&place, desk);
    let mut client = served.client();
    let (revision, arrived) = client.project().expect("a project");
    assert_eq!(revision, 600);
    assert!(arrived == bytes, "not the bytes of the project");
    // And the connection is still good for the next request.
    assert_eq!(client.status().expect("a status").revision, 600);
    assert_eq!(served.stop(), 600);
    place.done();
}
