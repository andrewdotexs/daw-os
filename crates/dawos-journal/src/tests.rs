//! The tests of the journal on a real disk: the temporary folder of
//! the machine.

use std::fs::{self, File, OpenOptions};
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};

use dawos_codec::id::Id;

use crate::journal::{make_ahead, prepare_spare, Error, Journal, Options, Recovered};
use crate::manifest::Manifest;
use crate::record::{record_bytes, End, Kind, Record};

const SEGMENT: u64 = 16 * 1024;

fn options() -> Options {
    Options {
        segment_bytes: SEGMENT,
        written_by: ("0.1.0".to_owned(), "test".to_owned()),
    }
}

fn id() -> Id {
    Id::from_parts(1_796_000_000_000, 7, 99)
}

/// A folder for one test, empty, taken away when the test ends well.
struct Place(PathBuf);

impl Place {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("dawos-journal-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(&path).expect("a folder");
        Self(path)
    }

    fn project(&self) -> PathBuf {
        self.0.join("Brano.dawos")
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
}

fn create(place: &Place) -> Journal {
    Journal::create(
        &place.project(),
        options(),
        id(),
        "Brano",
        96_000,
        b"the project at zero",
    )
    .expect("made")
}

fn open(place: &Place) -> (Journal, Recovered) {
    Journal::open(&place.project(), options()).expect("opened")
}

fn body(revision: u64) -> Vec<u8> {
    (0..revision % 40 + 3)
        .map(|byte| (byte * 7 + revision) as u8)
        .collect()
}

/// Write the commits of revisions `from..to`.
fn commits(journal: &mut Journal, from: u64, to: u64) {
    for revision in from..to {
        journal
            .append(Kind::Commit, revision, &body(revision))
            .expect("written");
    }
}

fn revisions(records: &[Record]) -> Vec<u64> {
    records.iter().map(|record| record.revision).collect()
}

fn segment_path(place: &Place, sequence: u64) -> PathBuf {
    place.project().join(format!("journal/{sequence:06}.dwj"))
}

fn copy_folder(from: &Path, to: &Path) {
    fs::create_dir_all(to).expect("a folder");
    for entry in fs::read_dir(from).expect("a folder") {
        let entry = entry.expect("an entry");
        let target = to.join(entry.file_name());
        if entry.file_type().expect("a type").is_dir() {
            copy_folder(&entry.path(), &target);
        } else {
            fs::copy(entry.path(), target).expect("copied");
        }
    }
}

#[test]
fn a_new_project_has_its_folder_and_opens_empty() {
    let place = Place::new("new");
    let journal = create(&place);
    assert_eq!(
        (journal.sequence(), journal.revision(), journal.unsynced()),
        (1, 0, 0)
    );
    assert_eq!(journal.project(), id());
    drop(journal);
    let folder = place.project();
    for inner in [
        "journal/checkpoints",
        "audio",
        "midi",
        "cache",
        ".lock",
        "manifest.json",
    ] {
        assert!(folder.join(inner).exists(), "{inner}");
    }
    assert_eq!(
        fs::metadata(segment_path(&place, 1))
            .expect("a segment")
            .len(),
        SEGMENT
    );
    assert_eq!(
        fs::read(folder.join("journal/checkpoints/0000000000.cbor")).expect("a file"),
        b"the project at zero"
    );
    let manifest =
        Manifest::from_text(&fs::read_to_string(folder.join("manifest.json")).expect("a text"))
            .expect("a manifest");
    assert_eq!(
        (manifest.project, manifest.name.as_str(), manifest.rate),
        (id(), "Brano", 96_000)
    );
    assert_eq!(
        (manifest.revision, manifest.segment.as_str()),
        (0, "journal/000001.dwj")
    );
    assert_eq!(manifest.checkpoint, "journal/checkpoints/0000000000.cbor");
    assert_eq!(manifest.written_by, ("0.1.0".to_owned(), "test".to_owned()));

    let (journal, found) = open(&place);
    assert_eq!(found.checkpoint, b"the project at zero");
    assert_eq!(
        (
            found.revision,
            found.records.len(),
            found.end,
            found.discarded
        ),
        (0, 0, End::Clean, 0)
    );
    assert_eq!(found.manifest, Some(manifest));
    assert_eq!(journal.sequence(), 1);
    // A folder that is there already is not made again.
    drop(journal);
    assert!(matches!(
        Journal::create(&folder, options(), id(), "Brano", 96_000, b""),
        Err(Error::Io(_))
    ));
}

#[test]
fn what_was_written_is_found_and_the_writing_goes_on() {
    let place = Place::new("append");
    let mut journal = create(&place);
    commits(&mut journal, 1, 30);
    assert!(journal.unsynced() > 0);
    journal.sync().expect("safe");
    assert_eq!(journal.unsynced(), 0);
    journal
        .append(Kind::Take, 29, b"a take began")
        .expect("written");
    journal.append(Kind::Mark, 29, b"").expect("written");
    journal.sync().expect("safe");
    drop(journal);

    let (mut journal, found) = open(&place);
    assert_eq!(
        revisions(&found.records),
        (1..30).chain([29, 29]).collect::<Vec<_>>()
    );
    assert_eq!(found.records[4].body, body(5));
    assert_eq!(
        (found.records[29].kind, found.records[30].kind),
        (Kind::Take, Kind::Mark)
    );
    assert_eq!((found.end, journal.revision()), (End::Clean, 29));
    // The writing goes on after the last record, on its fingerprint.
    commits(&mut journal, 30, 40);
    journal.sync().expect("safe");
    drop(journal);
    let (_, found) = open(&place);
    assert_eq!(found.records.len(), 41);
    assert_eq!(found.end, End::Clean);
}

#[test]
fn only_one_process_has_a_project_open() {
    let place = Place::new("lock");
    let journal = create(&place);
    assert!(matches!(
        Journal::open(&place.project(), options()),
        Err(Error::Busy)
    ));
    drop(journal);
    let (first, _) = open(&place);
    assert!(matches!(
        Journal::open(&place.project(), options()),
        Err(Error::Busy)
    ));
    drop(first);
    let _ = open(&place);
}

#[test]
fn records_are_refused_for_what_they_are() {
    let place = Place::new("refused");
    let mut journal = create(&place);
    commits(&mut journal, 1, 5);
    // A revision that goes back; a body beyond the limit.
    assert!(matches!(
        journal.append(Kind::Commit, 3, b"x"),
        Err(Error::Refused)
    ));
    assert!(matches!(
        journal.append(Kind::Commit, 5, &vec![0; (16 << 20) + 1]),
        Err(Error::Refused)
    ));
    assert!(matches!(
        journal.checkpoint(3, b"", "Brano", 96_000),
        Err(Error::Refused)
    ));
    // A body that does not fit what is left of the segment: nothing is
    // written, and after a restore point it goes in.
    commits(&mut journal, 5, 16);
    let large = vec![7; 15_800];
    let room = journal.room();
    assert!(matches!(
        journal.append(Kind::Commit, 16, &large),
        Err(Error::Full)
    ));
    assert_eq!(journal.room(), room);
    journal
        .checkpoint(15, b"at fifteen", "Brano", 96_000)
        .expect("a restore point");
    journal.append(Kind::Commit, 16, &large).expect("written");
    journal.sync().expect("safe");
    drop(journal);
    let (_, found) = open(&place);
    assert_eq!(
        (found.revision, found.checkpoint.as_slice()),
        (15, b"at fifteen".as_slice())
    );
    assert_eq!(found.records.len(), 1);
    assert_eq!(found.records[0].body, large);
    assert!(matches!(
        Journal::create(
            &place.0.join("small"),
            Options {
                segment_bytes: 100,
                ..options()
            },
            id(),
            "x",
            48_000,
            b""
        ),
        Err(Error::Refused)
    ));
}

#[test]
fn a_restore_point_begins_a_segment_and_cuts_the_one_before() {
    let place = Place::new("checkpoint");
    let mut journal = create(&place);
    commits(&mut journal, 1, 11);
    let used: u64 = 64
        + record_bytes(40) as u64
        + (1..11)
            .map(|revision| record_bytes(body(revision).len()) as u64)
            .sum::<u64>();
    journal
        .checkpoint(10, b"the project at ten", "Brano nuovo", 96_000)
        .expect("a restore point");
    assert_eq!(
        (journal.sequence(), journal.revision(), journal.unsynced()),
        (2, 10, 0)
    );
    // The first segment is cut to what it holds, the second is whole.
    assert_eq!(
        fs::metadata(segment_path(&place, 1))
            .expect("a segment")
            .len(),
        used
    );
    assert_eq!(
        fs::metadata(segment_path(&place, 2))
            .expect("a segment")
            .len(),
        SEGMENT
    );
    commits(&mut journal, 11, 15);
    journal.sync().expect("safe");
    // The history: the segment before, from its restore point.
    let history = journal.history(1).expect("the first segment");
    assert_eq!(history[0].kind, Kind::Checkpoint);
    assert_eq!(revisions(&history[1..]), (1..11).collect::<Vec<_>>());
    assert!(journal.history(3).is_none());
    drop(journal);

    let (journal, found) = open(&place);
    assert_eq!(
        (found.revision, found.checkpoint.as_slice()),
        (10, b"the project at ten".as_slice())
    );
    assert_eq!(revisions(&found.records), (11..15).collect::<Vec<_>>());
    let manifest = found.manifest.expect("a manifest");
    assert_eq!(
        (manifest.name.as_str(), manifest.revision),
        ("Brano nuovo", 10)
    );
    assert_eq!(manifest.segment, "journal/000002.dwj");
    assert_eq!(journal.sequence(), 2);
    // The chain goes from one segment into the next: the header of
    // the second carries the fingerprint of the last record of the
    // first.
    let second = fs::read(segment_path(&place, 2)).expect("a segment");
    assert_eq!(second[40..56], history[10].link);
}

#[test]
fn the_spare_segment_is_taken_by_the_next_restore_point() {
    let place = Place::new("spare");
    let mut journal = create(&place);
    let spare = place.project().join("journal/spare.dwj");
    prepare_spare(&place.project(), SEGMENT).expect("a spare");
    assert_eq!(fs::metadata(&spare).expect("a spare").len(), SEGMENT);
    // Asked again, nothing is done: the same file.
    let made = fs::metadata(&spare)
        .expect("a spare")
        .modified()
        .expect("a time");
    prepare_spare(&place.project(), SEGMENT).expect("a spare");
    assert_eq!(
        fs::metadata(&spare)
            .expect("a spare")
            .modified()
            .expect("a time"),
        made
    );
    // A spare is not a segment: opening does not look at it.
    commits(&mut journal, 1, 4);
    journal
        .checkpoint(3, b"at three", "Brano", 96_000)
        .expect("a restore point");
    assert!(!spare.exists());
    assert_eq!(
        fs::metadata(segment_path(&place, 2))
            .expect("a segment")
            .len(),
        SEGMENT
    );
    // A spare of another size is not taken: it is made again.
    File::create(&spare)
        .expect("a file")
        .set_len(100)
        .expect("short");
    journal
        .checkpoint(3, b"at three again", "Brano", 96_000)
        .expect("a restore point");
    assert_eq!(
        fs::metadata(segment_path(&place, 3))
            .expect("a segment")
            .len(),
        SEGMENT
    );
    drop(journal);
    let (_, found) = open(&place);
    assert_eq!(found.checkpoint, b"at three again");
}

#[test]
fn stopped_while_writing_the_records_before_are_found() {
    let place = Place::new("torn");
    let mut journal = create(&place);
    commits(&mut journal, 1, 21);
    journal.sync().expect("safe");
    drop(journal);
    let whole = fs::read(segment_path(&place, 1)).expect("a segment");
    let last = record_bytes(body(20).len());
    let end = 64
        + record_bytes(40)
        + (1..21)
            .map(|revision| record_bytes(body(revision).len()))
            .sum::<usize>();
    assert!(
        whole[end..].iter().all(|byte| *byte == 0)
            && whole[end - 1 - 7..end].iter().any(|byte| *byte != 0)
    );

    // The last record half written, in every way a disk may leave it:
    // cut at any byte with zeros after, or with rubbish after.
    // (Not in the zeros that fill it to eight bytes: zeros over zeros
    // would leave it whole.)
    let written = end - last + 40 + body(20).len();
    for cut in (end - last..written).step_by(3) {
        for rubbish in [0x00, 0xFF] {
            let mut torn = whole.clone();
            torn[cut..end].fill(rubbish);
            fs::write(segment_path(&place, 1), &torn).expect("written");
            let (mut journal, found) = open(&place);
            assert_eq!(
                revisions(&found.records),
                (1..20).collect::<Vec<_>>(),
                "cut at {cut}"
            );
            assert_ne!(found.end, End::Chain);
            assert_eq!(journal.revision(), 19);
            // And the writing goes on over what was torn.
            commits(&mut journal, 20, 23);
            journal.sync().expect("safe");
            drop(journal);
            let (_, found) = open(&place);
            assert_eq!(revisions(&found.records), (1..23).collect::<Vec<_>>());
            assert_eq!(found.end, End::Clean);
        }
    }
}

#[test]
fn records_of_an_earlier_use_are_not_taken_for_new_ones() {
    let place = Place::new("remnant");
    let mut journal = create(&place);
    commits(&mut journal, 1, 31);
    journal.sync().expect("safe");
    drop(journal);
    let old = fs::read(segment_path(&place, 1)).expect("a segment");
    // The machine stops and the disk has kept the records up to the
    // tenth, lost the eleventh, and kept those after it.
    let start = |revision: u64| {
        64 + record_bytes(40)
            + (1..revision)
                .map(|r| record_bytes(body(r).len()))
                .sum::<usize>()
    };
    let mut torn = old.clone();
    torn[start(11) + 4] ^= 0xFF;
    fs::write(segment_path(&place, 1), &torn).expect("written");
    let (mut journal, found) = open(&place);
    assert_eq!((found.records.len(), found.end), (10, End::Crc));
    // A new record of the very length of the lost one: after it the
    // old twelfth is still there, whole.
    journal
        .append(Kind::Commit, 11, &vec![0xEE; body(11).len()])
        .expect("written");
    journal.sync().expect("safe");
    drop(journal);
    let now = fs::read(segment_path(&place, 1)).expect("a segment");
    assert_eq!(now[start(12)..], old[start(12)..]);
    let (_, found) = open(&place);
    assert_eq!(found.records.len(), 11);
    assert_eq!(found.records[10].body, vec![0xEE; body(11).len()]);
    assert_eq!(found.end, End::Chain);
}

/// The folder as a stop of the machine would leave it at each step of
/// a restore point, made by hand from the folder before and the folder
/// after.
#[test]
fn stopped_while_making_a_restore_point_the_project_opens() {
    let place = Place::new("rotation");
    let mut journal = create(&place);
    commits(&mut journal, 1, 8);
    journal.sync().expect("safe");
    let before = place.0.join("before");
    copy_folder(&place.project(), &before);
    journal
        .checkpoint(7, b"the project at seven", "Brano", 96_000)
        .expect("a restore point");
    commits(&mut journal, 8, 10);
    journal.sync().expect("safe");
    drop(journal);
    let after = place.project();
    let try_open = |folder: &Path| Journal::open(folder, options()).map(|(_, found)| found);
    let stage = |name: &str| {
        let folder = place.0.join(name);
        copy_folder(&before, &folder);
        folder
    };

    // Step 1 only: the file of the project is there, nobody names it.
    let folder = stage("one");
    fs::copy(
        after.join("journal/checkpoints/0000000007.cbor"),
        folder.join("journal/checkpoints/0000000007.cbor"),
    )
    .expect("copied");
    let found = try_open(&folder).expect("opened");
    assert_eq!(
        (found.revision, found.records.len(), found.discarded),
        (0, 7, 0)
    );

    // Stopped inside step 3: the new segment is there, made of zeros;
    // or with its header and no record; or with half a record.
    for (name, bytes) in [("zeros", 0), ("header", 64), ("half", 64 + 50)] {
        let folder = stage(name);
        fs::copy(
            after.join("journal/checkpoints/0000000007.cbor"),
            folder.join("journal/checkpoints/0000000007.cbor"),
        )
        .expect("copied");
        let new = fs::read(after.join("journal/000002.dwj")).expect("a segment");
        let mut partial = vec![0; new.len()];
        partial[..bytes].copy_from_slice(&new[..bytes]);
        fs::write(folder.join("journal/000002.dwj"), partial).expect("written");
        let found = try_open(&folder).expect("opened");
        assert_eq!(
            (found.revision, found.records.len(), found.discarded),
            (0, 7, 1),
            "{name}"
        );
        // What could not be opened is kept aside, and the next restore
        // point takes the number again.
        assert!(folder.join("journal/aside/000002.dwj").exists());
        let (mut journal, _) = Journal::open(&folder, options()).expect("opened");
        journal
            .checkpoint(7, b"again", "Brano", 96_000)
            .expect("a restore point");
        drop(journal);
        assert_eq!(try_open(&folder).expect("opened").checkpoint, b"again");
    }

    // Step 3 done, the old segment not yet cut, the manifest the old
    // one: the new segment is the one opened, whatever the manifest
    // says.
    let folder = stage("three");
    fs::copy(
        after.join("journal/checkpoints/0000000007.cbor"),
        folder.join("journal/checkpoints/0000000007.cbor"),
    )
    .expect("copied");
    fs::copy(
        after.join("journal/000002.dwj"),
        folder.join("journal/000002.dwj"),
    )
    .expect("copied");
    let found = try_open(&folder).expect("opened");
    assert_eq!(
        (found.revision, revisions(&found.records), found.discarded),
        (7, vec![8, 9], 0)
    );
    assert_eq!(found.manifest.expect("a manifest").revision, 0);

    // The new segment whole but its file of the project spoiled or
    // gone: the segment before is the one opened.
    for spoil in [true, false] {
        let folder = stage(if spoil { "spoiled" } else { "gone" });
        fs::copy(
            after.join("journal/000002.dwj"),
            folder.join("journal/000002.dwj"),
        )
        .expect("copied");
        if spoil {
            fs::write(
                folder.join("journal/checkpoints/0000000007.cbor"),
                b"the project at SEVEN",
            )
            .expect("written");
        }
        let found = try_open(&folder).expect("opened");
        assert_eq!(
            (found.revision, found.records.len(), found.discarded),
            (0, 7, 1)
        );
    }
}

#[test]
fn the_manifest_is_the_door_and_not_the_truth() {
    let place = Place::new("manifest");
    let mut journal = create(&place);
    commits(&mut journal, 1, 4);
    journal.sync().expect("safe");
    drop(journal);
    let manifest = place.project().join("manifest.json");
    let text = fs::read_to_string(&manifest).expect("a text");
    // Gone, or not a manifest: the journal is enough.
    for bad in [None, Some("not json"), Some("{}")] {
        match bad {
            None => fs::remove_file(&manifest).expect("removed"),
            Some(bad) => fs::write(&manifest, bad).expect("written"),
        }
        let (journal, found) = open(&place);
        assert!(found.manifest.is_none());
        assert_eq!((found.records.len(), journal.project()), (3, id()));
    }
    // Of a later form: the project is not opened, and nothing of it is
    // touched.
    fs::write(&manifest, text.replace("\"major\": 1", "\"major\": 2")).expect("written");
    assert!(matches!(
        Journal::open(&place.project(), options()),
        Err(Error::Manifest(_))
    ));
    // Of another project: its segments are not of this one.
    fs::write(&manifest, text.replace("prj_01a229f1", "prj_01a229f2")).expect("written");
    assert!(matches!(
        Journal::open(&place.project(), options()),
        Err(Error::NoRestorePoint)
    ));
    // The next restore point writes it again.
    fs::remove_file(&manifest).expect("removed");
    let (mut journal, _) = open(&place);
    journal
        .checkpoint(3, b"at three", "Brano", 96_000)
        .expect("a restore point");
    drop(journal);
    assert_eq!(open(&place).1.manifest.expect("a manifest").revision, 3);
}

#[test]
fn a_folder_without_a_restore_point_is_said_to_be_one() {
    let place = Place::new("none");
    drop(create(&place));
    let segment = OpenOptions::new()
        .write(true)
        .open(segment_path(&place, 1))
        .expect("a segment");
    segment.write_all_at(&[0xFF; 8], 70).expect("written");
    drop(segment);
    assert!(matches!(
        Journal::open(&place.project(), options()),
        Err(Error::NoRestorePoint)
    ));
    assert!(matches!(
        Journal::open(&place.0.join("nowhere"), options()),
        Err(Error::Io(_))
    ));
    // Every error says what it is.
    for error in [
        Error::Busy,
        Error::NoRestorePoint,
        Error::Full,
        Error::Refused,
        Error::Broken,
    ] {
        assert!(error.to_string().len() > 10);
    }
}

#[test]
fn a_project_of_the_model_goes_through_a_restore_point_and_comes_back() {
    use dawos_model::project::Project;
    let place = Place::new("model");
    let project = dawos_model::sample::project(8, 4);
    let mut journal = Journal::create(
        &place.project(),
        options(),
        project.id,
        &project.name,
        project.rate(),
        &project.to_bytes(),
    )
    .expect("made");
    let mut changed = project.clone();
    changed
        .track_mut(project.tracks[1].id)
        .expect("there")
        .strip
        .muted = true;
    journal
        .checkpoint(1, &changed.to_bytes(), &changed.name, changed.rate())
        .expect("a restore point");
    drop(journal);
    let (journal, found) = open(&place);
    assert_eq!(
        Project::from_bytes(&found.checkpoint).expect("a project"),
        changed
    );
    assert_eq!(journal.project(), project.id);
    // The restore point before is still there, for the history.
    let first =
        fs::read(place.project().join("journal/checkpoints/0000000000.cbor")).expect("a file");
    assert_eq!(Project::from_bytes(&first).expect("a project"), project);
}

#[test]
fn a_long_segment_is_read_as_far_as_its_records_go_and_no_further() {
    // Segments are read a piece at a time: records that cross the end
    // of a piece, and a fault far into the file, are found as when the
    // whole file is read.
    let place = Place::new("long");
    let big = Options {
        segment_bytes: 8 << 20,
        ..options()
    };
    let mut journal = Journal::create(
        &place.project(),
        big.clone(),
        id(),
        "Brano",
        96_000,
        b"the project at zero",
    )
    .expect("made");
    let body_of = |revision: u64| vec![(revision % 251) as u8; 300_000 + revision as usize];
    for revision in 1..=20 {
        journal
            .append(Kind::Commit, revision, &body_of(revision))
            .expect("written");
    }
    journal.sync().expect("safe");
    drop(journal);
    let (journal, found) = Journal::open(&place.project(), big.clone()).expect("opened");
    assert_eq!(revisions(&found.records), (1..=20).collect::<Vec<_>>());
    assert_eq!(found.end, End::Clean);
    for record in &found.records {
        assert!(record.body == body_of(record.revision));
    }
    // The writing goes on where the records end.
    let mut journal = journal;
    journal.append(Kind::Commit, 21, b"after").expect("written");
    journal.sync().expect("safe");
    drop(journal);
    let (journal, found) = Journal::open(&place.project(), big.clone()).expect("opened");
    assert_eq!(found.records.len(), 21);
    drop(journal);

    // One byte changed in the body of the fifteenth record, past four
    // million bytes: the fourteen before are found, and the reason.
    let path = segment_path(&place, 1);
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(&path)
        .expect("the segment");
    let at = 14 * 300_100 + 150_000;
    let mut byte = [0_u8; 1];
    file.read_exact_at(&mut byte, at).expect("read");
    file.write_all_at(&[byte[0] ^ 0x40], at).expect("written");
    drop(file);
    let (_, found) = Journal::open(&place.project(), big).expect("opened");
    assert_eq!(revisions(&found.records), (1..=14).collect::<Vec<_>>());
    assert_eq!(found.end, End::Crc);
}

/// The folder of a project copied as it is: what a machine that stops
/// now leaves, opened.
fn stopped_now(place: &Place, name: &str) -> (PathBuf, Journal, Recovered) {
    let copy = place.0.join(name);
    copy_folder(&place.project(), &copy);
    let (journal, found) = Journal::open(&copy, options()).expect("the copy opens");
    (copy, journal, found)
}

#[test]
fn a_restore_point_made_ahead_takes_what_was_written_meanwhile() {
    let place = Place::new("ahead");
    let mut journal = create(&place);
    commits(&mut journal, 1, 6);
    journal.sync().expect("safe");
    let cut = SEGMENT - journal.room();
    let ahead = journal.ahead(5).expect("a ticket");
    // The journal goes on while the restore point is made.
    commits(&mut journal, 6, 9);
    let later: Vec<_> = (6..9).map(|at| (Kind::Commit, at, body(at))).collect();
    let made = make_ahead(ahead, b"at five").expect("made ahead");
    journal.sync().expect("safe");

    // Stopped here: the segment made ahead is no segment yet.
    let (copy, _, found) = stopped_now(&place, "made");
    assert_eq!((found.revision, found.discarded), (0, 0));
    assert_eq!(revisions(&found.records), (1..9).collect::<Vec<_>>());
    assert!(!copy.join("journal/next.tmp").exists());

    let handover = journal.take(made, &later, "Brano", 96_000).expect("taken");
    assert_eq!(journal.sequence(), 2);
    commits(&mut journal, 9, 11);

    // Stopped here: what was written after the taking is lost, and
    // nothing said it was safe.
    let (_, _, found) = stopped_now(&place, "taken");
    assert_eq!(found.revision, 0);
    assert_eq!(revisions(&found.records), (1..9).collect::<Vec<_>>());

    handover.publish().expect("published");
    journal.sync().expect("safe");

    // Stopped here: the new segment is the one opened; the old one
    // still holds what it took meanwhile.
    let (_, old, found) = stopped_now(&place, "published");
    assert_eq!(
        (found.revision, found.checkpoint.as_slice()),
        (5, &b"at five"[..])
    );
    assert_eq!(revisions(&found.records), (6..11).collect::<Vec<_>>());
    assert_eq!(
        revisions(&old.history(1).expect("the old segment")),
        (0..9).collect::<Vec<_>>()
    );

    handover.tidy().expect("tidied");
    assert_eq!(
        fs::metadata(segment_path(&place, 1))
            .expect("a segment")
            .len(),
        cut
    );
    commits(&mut journal, 11, 13);
    journal.sync().expect("safe");
    drop(journal);
    let (journal, found) = open(&place);
    assert_eq!((found.revision, found.end), (5, End::Clean));
    assert_eq!(revisions(&found.records), (6..13).collect::<Vec<_>>());
    assert_eq!(
        found.manifest.expect("a manifest").segment,
        "journal/000002.dwj"
    );
    assert_eq!(
        revisions(&journal.history(1).expect("the old segment")),
        (0..6).collect::<Vec<_>>()
    );
}

#[test]
fn a_segment_made_ahead_for_another_state_is_not_taken() {
    let place = Place::new("ahead-refused");
    let mut journal = create(&place);
    commits(&mut journal, 1, 4);
    assert!(matches!(journal.ahead(2), Err(Error::Refused)));
    let ahead = journal.ahead(3).expect("a ticket");
    let made = make_ahead(ahead, b"at three").expect("made ahead");
    // A restore point made the slow way in between: the segment made
    // ahead has the number of another.
    journal
        .checkpoint(3, b"at three", "Brano", 96_000)
        .expect("a restore point");
    assert!(matches!(
        journal.take(made, &[], "Brano", 96_000),
        Err(Error::Refused)
    ));
    // What does not fit is not taken, and the journal is as it was.
    let ahead = journal.ahead(3).expect("a ticket");
    let made = make_ahead(ahead, b"at three").expect("made ahead");
    let much: Vec<_> = (4..40).map(|at| (Kind::Commit, at, vec![7; 600])).collect();
    assert!(matches!(
        journal.take(made, &much, "Brano", 96_000),
        Err(Error::Full)
    ));
    assert_eq!(journal.sequence(), 2);
    commits(&mut journal, 4, 6);
    journal.sync().expect("safe");
    drop(journal);
    let (_, found) = open(&place);
    assert_eq!(revisions(&found.records), vec![4, 5]);
}
