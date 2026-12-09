//! The journal of a project on disk (ADR 0029).
//!
//! ```text
//! Brano.dawos/
//! ├── manifest.json            who the project is, where to begin
//! ├── journal/
//! │   ├── 000001.dwj           segments
//! │   ├── spare.dwj            the next segment, made ahead
//! │   └── checkpoints/
//! │       └── 0000001000.cbor  the whole project at revision 1000
//! ├── audio/  midi/  cache/
//! └── .lock                    held by the one process that has it open
//! ```
//!
//! **A segment begins with a restore point.** Its first record is a
//! `CHECKPOINT` that names a file with the whole project and carries
//! the hash of that file. To open a project is to take the last segment
//! whose first record and whose file are good, and the records after
//! it. The manifest is not needed for this, and is not believed.
//!
//! **A segment is made whole before it is used**: all its bytes are
//! written, as zeros. A record is then written over bytes that exist
//! already, and making it safe (`fdatasync`) does not have to change
//! the size of the file, which in the encrypted home costs twice as
//! much (open point A-34). When a segment is left for the next its
//! unused end is cut off.
//!
//! **A restore point is made in an order that may stop anywhere.**
//! The file of the project first, under its final name only once it is
//! whole and safe; then the new segment with its first record, safe;
//! then the old segment is cut; then the manifest. Stopped after the
//! first step there is a file nobody names; after the second, the new
//! segment is the one to open; stopped inside the second, the new
//! segment is not good and the old one, still whole, is.
//!
//! What a record of any other kind says is not known here: the body
//! is bytes. The commands and their changes are built on this (step
//! P2.2d).

use std::fmt;
use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::unix::fs::FileExt;
use std::path::{Path, PathBuf};

use dawos_codec::cbor::{self, Map};
use dawos_codec::chain::{self, Link, FIRST};
use dawos_codec::id::Id;
use dawos_rt::files::lock_exclusive;

use crate::manifest::{now_text, Manifest, ManifestError};
use crate::record::{
    encode, record_bytes, scan, End, Kind, Record, SegmentHeader, BODY_BYTES_MAX,
    SEGMENT_HEADER_BYTES,
};

/// The size a segment is made of, when nothing else is asked: 64 MiB.
pub const SEGMENT_BYTES: u64 = 64 << 20;

/// The smallest segment: room for its header and a few records.
pub const SEGMENT_BYTES_MIN: u64 = 4096;

/// How a journal is made and written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Options {
    /// The size segments are made of.
    pub segment_bytes: u64,
    /// The program that writes: its version and its build, for the
    /// manifest.
    pub written_by: (String, String),
}

impl Default for Options {
    fn default() -> Self {
        Self {
            segment_bytes: SEGMENT_BYTES,
            written_by: (env!("CARGO_PKG_VERSION").to_owned(), "dev".to_owned()),
        }
    }
}

/// Why a project could not be opened, made or written.
#[derive(Debug)]
pub enum Error {
    /// The disk said no.
    Io(io::Error),
    /// Another process has the project open.
    Busy,
    /// The manifest is not one this program can open.
    Manifest(ManifestError),
    /// No segment of the journal begins with a restore point that can
    /// be read.
    NoRestorePoint,
    /// The segment has no room for this record: a restore point makes
    /// a new one.
    Full,
    /// A record longer than a record may be, or of a revision before
    /// the last.
    Refused,
    /// A write did not reach the disk earlier: nothing more is written
    /// through this journal. The project is opened again, and what is
    /// on the disk is believed.
    Broken,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "the disk: {error}"),
            Self::Busy => write!(f, "the project is open in another process"),
            Self::Manifest(error) => write!(f, "{error}"),
            Self::NoRestorePoint => write!(f, "no restore point of the project can be read"),
            Self::Full => write!(f, "the segment of the journal is full"),
            Self::Refused => write!(f, "a record too long, or of a revision before the last"),
            Self::Broken => write!(
                f,
                "a write to the journal failed earlier: open the project again"
            ),
        }
    }
}

impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

/// What was found on opening a project.
#[derive(Debug)]
pub struct Recovered {
    /// The manifest, if it could be read: it is not needed.
    pub manifest: Option<Manifest>,
    /// The revision of the restore point.
    pub revision: u64,
    /// The project at the restore point: the bytes of its file.
    pub checkpoint: Vec<u8>,
    /// The records after the restore point, in order.
    pub records: Vec<Record>,
    /// Why the reading of the last segment stopped: [`End::Clean`]
    /// when nothing was cut short.
    pub end: End,
    /// Segments later than the one opened that had no good restore
    /// point (most likely one that was being made when the machine
    /// stopped): they were moved to `journal/aside/`.
    pub discarded: usize,
}

/// The journal of a project, open for writing.
#[derive(Debug)]
pub struct Journal {
    folder: PathBuf,
    options: Options,
    project: Id,
    created: String,
    _lock: File,
    segment: File,
    sequence: u64,
    /// Where the next record goes in the segment.
    at: u64,
    /// The fingerprint of the last record.
    link: Link,
    /// The revision of the last record.
    revision: u64,
    /// Bytes written and not yet made safe.
    unsynced: u64,
    broken: bool,
}

fn segment_name(sequence: u64) -> String {
    format!("journal/{sequence:06}.dwj")
}

fn checkpoint_name(revision: u64) -> String {
    format!("journal/checkpoints/{revision:010}.cbor")
}

const SPARE: &str = "journal/spare.dwj";

/// The segment a restore point is being made in, away from the thread
/// that writes: it has no name of a segment until it is one.
const NEXT: &str = "journal/next.tmp";

/// Make the entries of a folder safe: the names in it, not what the
/// files hold.
fn sync_folder(folder: &Path) -> io::Result<()> {
    File::open(folder)?.sync_all()
}

/// Write a file so that under its name there is either what was there
/// before or all of `bytes`, never a part: under another name first,
/// made safe, then given its name.
fn write_whole(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let folder = path.parent().ok_or(io::ErrorKind::InvalidInput)?;
    let mut name = path
        .file_name()
        .ok_or(io::ErrorKind::InvalidInput)?
        .to_owned();
    name.push(".tmp");
    let temporary = folder.join(name);
    let mut file = File::create(&temporary)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    fs::rename(&temporary, path)?;
    sync_folder(folder)
}

/// A file of `bytes` zeros, written and safe.
fn write_zeros(path: &Path, bytes: u64) -> io::Result<File> {
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(true)
        .open(path)?;
    let block = vec![0_u8; 1 << 20];
    let mut left = bytes;
    while left > 0 {
        let now = usize::try_from(left).unwrap_or(usize::MAX).min(block.len());
        file.write_all(&block[..now])?;
        left -= now as u64;
    }
    file.sync_all()?;
    Ok(file)
}

/// Make the spare segment of the project in `folder`, if it has none
/// of the size asked: the segment the next restore point will take.
/// It is the slow part of a restore point (all its bytes are written),
/// and may be done at any time, by any thread, ahead of it.
///
/// # Errors
///
/// The error of the disk.
pub fn prepare_spare(folder: &Path, segment_bytes: u64) -> io::Result<()> {
    let spare = folder.join(SPARE);
    if fs::metadata(&spare).is_ok_and(|found| found.len() == segment_bytes) {
        return Ok(());
    }
    let temporary = folder.join("journal/spare.tmp");
    write_zeros(&temporary, segment_bytes)?;
    fs::rename(&temporary, &spare)?;
    sync_folder(&folder.join("journal"))
}

/// What another thread needs to make the next segment while the
/// journal goes on writing in this one: [`Journal::ahead`] gives it,
/// [`make_ahead`] uses it.
#[derive(Clone, Debug)]
pub struct Ahead {
    folder: PathBuf,
    segment_bytes: u64,
    project: Id,
    /// The number the new segment will have.
    sequence: u64,
    /// The revision of the restore point.
    revision: u64,
    /// The fingerprint of the last record at that revision.
    previous: Link,
    /// Where the segment before ended at that revision.
    cut: u64,
}

/// A segment made ahead by [`make_ahead`]: its restore point is safe on
/// the disk, and it is not yet a segment of the journal.
#[derive(Debug)]
pub struct Made {
    ahead: Ahead,
    file: File,
    at: u64,
    link: Link,
}

/// The slow part of a restore point, for a thread that is not the one
/// that writes records: the file of the project (`checkpoint`, the
/// whole project at the revision [`Journal::ahead`] was asked for),
/// and a new segment that begins with it, both safe. The segment is
/// made under a name that is not one of a segment: who opens the
/// project does not see it, and the journal goes on in the segment it
/// has until [`Journal::take`].
///
/// # Errors
///
/// The error of the disk. Nothing of the journal is harmed by it.
pub fn make_ahead(ahead: Ahead, checkpoint: &[u8]) -> io::Result<Made> {
    let folder = &ahead.folder;
    write_whole(&folder.join(checkpoint_name(ahead.revision)), checkpoint)?;
    let path = folder.join(NEXT);
    let spare = folder.join(SPARE);
    let file = if fs::metadata(&spare).is_ok_and(|found| found.len() == ahead.segment_bytes) {
        fs::rename(&spare, &path)?;
        OpenOptions::new().read(true).write(true).open(&path)?
    } else {
        write_zeros(&path, ahead.segment_bytes)?
    };
    let header = SegmentHeader {
        project: ahead.project,
        sequence: ahead.sequence,
        first_revision: ahead.revision,
        previous: ahead.previous,
    };
    let mut bytes = header.to_bytes().to_vec();
    let link = encode(
        Kind::Checkpoint,
        ahead.revision,
        &ahead.previous,
        &checkpoint_body(checkpoint),
        &mut bytes,
    );
    file.write_all_at(&bytes, 0)?;
    file.sync_data()?;
    Ok(Made {
        at: bytes.len() as u64,
        ahead,
        file,
        link,
    })
}

/// What is left to do of a restore point after [`Journal::take`], for
/// a thread that is not the one that writes records.
#[derive(Debug)]
pub struct Handover {
    folder: PathBuf,
    old: File,
    new: File,
    cut: u64,
    sequence: u64,
    manifest: Manifest,
}

impl Handover {
    /// Make the new segment the one a reader opens: what the old one
    /// holds safe, then what the new one holds, then its name. Until
    /// this returns, a record written after [`Journal::take`] is not
    /// safe, whatever [`Journal::sync`] said.
    ///
    /// # Errors
    ///
    /// The error of the disk: the journal must be opened again.
    pub fn publish(&self) -> io::Result<()> {
        self.old.sync_data()?;
        self.new.sync_data()?;
        fs::rename(
            self.folder.join(NEXT),
            self.folder.join(segment_name(self.sequence)),
        )?;
        sync_folder(&self.folder.join("journal"))
    }

    /// After [`Handover::publish`]: cut the old segment to what it held
    /// at the restore point (what it took after is in the new one),
    /// and write the manifest.
    ///
    /// # Errors
    ///
    /// The error of the disk.
    pub fn tidy(self) -> io::Result<()> {
        self.old.set_len(self.cut)?;
        self.old.sync_all()?;
        write_whole(
            &self.folder.join("manifest.json"),
            self.manifest.to_text().as_bytes(),
        )
    }

    /// [`Handover::publish`], then [`Handover::tidy`].
    ///
    /// # Errors
    ///
    /// The error of the disk.
    pub fn finish(self) -> io::Result<()> {
        self.publish()?;
        self.tidy()
    }
}

/// The body of a `CHECKPOINT` record: 1 the BLAKE3 hash of the file of
/// the project, 2 its length in bytes.
fn checkpoint_body(bytes: &[u8]) -> Vec<u8> {
    let mut map = Map::new();
    map.bytes(1, &chain::hash(bytes)).u64(2, bytes.len() as u64);
    map.finish()
}

fn read_checkpoint_body(body: &[u8]) -> Option<([u8; 32], u64)> {
    cbor::read_whole(body, |decoder| {
        let (mut hash, mut length) = (None, None);
        cbor::read_map(decoder, |key, decoder| {
            match key {
                1 => hash = <[u8; 32]>::try_from(decoder.bytes()?).ok(),
                2 => length = Some(decoder.u64()?),
                _ => return Ok(false),
            }
            Ok(true)
        })?;
        Ok(hash.zip(length))
    })
    .ok()
    .flatten()
}

/// The numbers of the segments in the folder, in ascending order.
fn segments(folder: &Path) -> io::Result<Vec<u64>> {
    let mut found = Vec::new();
    for entry in fs::read_dir(folder.join("journal"))? {
        let name = entry?.file_name();
        let number = name
            .to_str()
            .and_then(|name| name.strip_suffix(".dwj"))
            .filter(|digits| digits.len() >= 6 && digits.bytes().all(|byte| byte.is_ascii_digit()))
            .and_then(|digits| digits.parse().ok());
        if let Some(number) = number {
            found.push(number);
        }
    }
    found.sort_unstable();
    Ok(found)
}

/// The records of every segment of the project in `folder`, read
/// without opening it: nothing is locked, nothing is written, and a
/// session may have the project open meanwhile. For the tools that
/// show a journal. Gives, for each segment in ascending order, its
/// number, its records and why their reading stopped; a segment that
/// cannot be read is left out.
///
/// # Errors
///
/// The error of listing the folder.
pub fn read_all(folder: &Path) -> io::Result<Vec<(u64, Vec<Record>, End)>> {
    Ok(segments(folder)?
        .into_iter()
        .filter_map(|sequence| {
            read_segment(folder, sequence, None)
                .map(|segment| (sequence, segment.records, segment.end))
        })
        .collect())
}

/// Move a segment that cannot be opened out of the way, under a name
/// no other has, and keep it.
fn put_aside(folder: &Path, sequence: u64) -> io::Result<()> {
    let aside = folder.join("journal/aside");
    fs::create_dir_all(&aside)?;
    let mut target = aside.join(format!("{sequence:06}.dwj"));
    let mut again = 0;
    while target.exists() {
        again += 1;
        target = aside.join(format!("{sequence:06}.{again}.dwj"));
    }
    fs::rename(folder.join(segment_name(sequence)), target)?;
    sync_folder(&aside)?;
    sync_folder(&folder.join("journal"))
}

/// A segment read from the disk: its header, its records, where they
/// end and why.
struct Read1 {
    header: SegmentHeader,
    records: Vec<Record>,
    used: u64,
    end: End,
}

/// How much of a segment is read at first: most segments hold less,
/// and what follows is zeros nobody needs to read.
const FIRST_READ: u64 = 1 << 20;

/// Read a segment: as much of the file as it takes to know where its
/// records end. The answer is the one reading the whole file gives.
fn read_segment(folder: &Path, sequence: u64, project: Option<Id>) -> Option<Read1> {
    let mut file = File::open(folder.join(segment_name(sequence))).ok()?;
    let length = file.metadata().ok()?.len();
    let mut bytes = Vec::new();
    let mut wanted = FIRST_READ;
    loop {
        let more = wanted.min(length).saturating_sub(bytes.len() as u64);
        let got = (&mut file).take(more).read_to_end(&mut bytes).ok()?;
        // The file is all read; or it gave less than its length said,
        // and then there is no more to be had.
        let whole = bytes.len() as u64 >= length || (got as u64) < more;
        let header = SegmentHeader::from_bytes(&bytes).ok()?;
        if header.sequence != sequence || project.is_some_and(|project| project != header.project) {
            return None;
        }
        let (records, used, end) = scan(
            &bytes[SEGMENT_HEADER_BYTES..],
            &header.previous,
            header.first_revision,
        );
        let used = SEGMENT_HEADER_BYTES + used;
        // What was read is enough when the reading stopped for a reason
        // that is all in it: a record that is whole and wrong, or the
        // zeros of a header never written. A record that goes beyond
        // what was read may only be one not read yet.
        let decided = match end {
            End::Clean => used + crate::record::RECORD_HEADER_BYTES <= bytes.len(),
            End::Length => false,
            End::Crc | End::Chain | End::Strange => true,
        };
        if whole || decided {
            return Some(Read1 {
                header,
                records,
                used: used as u64,
                end,
            });
        }
        wanted = wanted.saturating_mul(4);
    }
}

/// The bytes of the restore point a segment begins with, if the
/// segment begins with one and its file is the one it names.
fn restore_point(folder: &Path, segment: &Read1) -> Option<Vec<u8>> {
    let first = segment.records.first()?;
    if first.kind != Kind::Checkpoint || first.revision != segment.header.first_revision {
        return None;
    }
    let (hash, length) = read_checkpoint_body(&first.body)?;
    let bytes = fs::read(folder.join(checkpoint_name(first.revision))).ok()?;
    (bytes.len() as u64 == length && chain::hash(&bytes) == hash).then_some(bytes)
}

impl Journal {
    /// Make the folder of a new project, with its first restore point:
    /// `checkpoint` is the project as it is born, at revision zero.
    ///
    /// # Errors
    ///
    /// [`Error::Io`]: among others when the folder is there already.
    pub fn create(
        folder: &Path,
        options: Options,
        project: Id,
        name: &str,
        rate: u32,
        checkpoint: &[u8],
    ) -> Result<Self, Error> {
        if options.segment_bytes < SEGMENT_BYTES_MIN {
            return Err(Error::Refused);
        }
        fs::create_dir(folder)?;
        for inner in ["journal", "journal/checkpoints", "audio", "midi", "cache"] {
            fs::create_dir(folder.join(inner))?;
        }
        let lock = File::create(folder.join(".lock"))?;
        if !lock_exclusive(&lock)? {
            return Err(Error::Busy);
        }
        let mut journal = Self {
            folder: folder.to_owned(),
            options,
            project,
            created: now_text(),
            _lock: lock,
            // Put in its place by the restore point just below.
            segment: File::open(folder)?,
            sequence: 0,
            at: 0,
            link: FIRST,
            revision: 0,
            unsynced: 0,
            broken: false,
        };
        journal.checkpoint(0, checkpoint, name, rate)?;
        sync_folder(folder)?;
        if let Some(parent) = folder
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            sync_folder(parent)?;
        }
        Ok(journal)
    }

    /// Open the project in `folder`: find its last restore point and
    /// the records after it, and stand ready to write after them.
    ///
    /// # Errors
    ///
    /// [`Error::Busy`] when another process has it open;
    /// [`Error::Manifest`] when the manifest says it is of a form this
    /// program does not know; [`Error::NoRestorePoint`]; [`Error::Io`].
    pub fn open(folder: &Path, options: Options) -> Result<(Self, Recovered), Error> {
        let lock = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .open(folder.join(".lock"))?;
        if !lock_exclusive(&lock)? {
            return Err(Error::Busy);
        }
        // The manifest is the door, not the truth: of a later form the
        // project is not opened; if it cannot be read at all, the
        // journal is enough.
        let manifest = match fs::read_to_string(folder.join("manifest.json"))
            .map(|text| Manifest::from_text(&text))
        {
            Ok(Ok(manifest)) => Some(manifest),
            Ok(Err(error @ ManifestError::Version(_))) => return Err(Error::Manifest(error)),
            Ok(Err(ManifestError::Shape(_))) | Err(_) => None,
        };
        let project = manifest.as_ref().map(|manifest| manifest.project);
        // What was left of a restore point being made ahead.
        let _ = fs::remove_file(folder.join(NEXT));
        let all = segments(folder)?;
        let mut discarded = Vec::new();
        for sequence in all.iter().rev().copied() {
            let Some(segment) = read_segment(folder, sequence, project) else {
                discarded.push(sequence);
                continue;
            };
            let Some(checkpoint) = restore_point(folder, &segment) else {
                discarded.push(sequence);
                continue;
            };
            // What comes after this segment had no good restore point.
            // Most likely it is what was left of making one when the
            // machine stopped; but it is not thrown away: it is put
            // aside, and the one who opens is told.
            for later in &discarded {
                put_aside(folder, *later)?;
            }
            let file = OpenOptions::new()
                .read(true)
                .write(true)
                .open(folder.join(segment_name(sequence)))?;
            let last = segment.records.last().ok_or(Error::NoRestorePoint)?;
            let journal = Self {
                folder: folder.to_owned(),
                options,
                project: segment.header.project,
                created: manifest
                    .as_ref()
                    .map_or_else(now_text, |manifest| manifest.created.clone()),
                _lock: lock,
                segment: file,
                sequence,
                at: segment.used,
                link: last.link,
                revision: last.revision,
                unsynced: 0,
                broken: false,
            };
            let mut records = segment.records;
            let first = records.remove(0);
            return Ok((
                journal,
                Recovered {
                    manifest,
                    revision: first.revision,
                    checkpoint,
                    records,
                    end: segment.end,
                    discarded: discarded.len(),
                },
            ));
        }
        Err(Error::NoRestorePoint)
    }

    /// The identifier of the project.
    #[must_use]
    pub const fn project(&self) -> Id {
        self.project
    }

    /// The folder of the project.
    #[must_use]
    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// The number of the segment being written.
    #[must_use]
    pub const fn sequence(&self) -> u64 {
        self.sequence
    }

    /// The revision of the last record.
    #[must_use]
    pub const fn revision(&self) -> u64 {
        self.revision
    }

    /// Bytes written and not yet made safe by [`Journal::sync`].
    #[must_use]
    pub const fn unsynced(&self) -> u64 {
        self.unsynced
    }

    /// Bytes of room left in the segment.
    #[must_use]
    pub const fn room(&self) -> u64 {
        self.options.segment_bytes.saturating_sub(self.at)
    }

    /// Write a record after the last. It is in the file when this
    /// returns, and safe from a loss of power only after
    /// [`Journal::sync`].
    ///
    /// # Errors
    ///
    /// [`Error::Full`] when the segment has no room for it: make a
    /// restore point and write it again. [`Error::Refused`],
    /// [`Error::Broken`], [`Error::Io`].
    pub fn append(&mut self, kind: Kind, revision: u64, body: &[u8]) -> Result<(), Error> {
        if self.broken {
            return Err(Error::Broken);
        }
        if body.len() > BODY_BYTES_MAX || revision < self.revision {
            return Err(Error::Refused);
        }
        if record_bytes(body.len()) as u64 > self.room() {
            return Err(Error::Full);
        }
        let mut bytes = Vec::with_capacity(record_bytes(body.len()));
        let link = encode(kind, revision, &self.link, body, &mut bytes);
        if let Err(error) = self.segment.write_all_at(&bytes, self.at) {
            self.broken = true;
            return Err(Error::Io(error));
        }
        self.at += bytes.len() as u64;
        self.unsynced += bytes.len() as u64;
        self.link = link;
        self.revision = revision;
        Ok(())
    }

    /// Make safe what was written: when this returns, the records are
    /// on the disk. Nothing is asked of the disk when nothing was
    /// written since the last time.
    ///
    /// # Errors
    ///
    /// [`Error::Io`], and from then on [`Error::Broken`]: after a
    /// failure the kernel may have thrown away what it held, and what
    /// is on the disk is known only by reading it again.
    pub fn sync(&mut self) -> Result<(), Error> {
        if self.broken {
            return Err(Error::Broken);
        }
        if self.unsynced == 0 {
            return Ok(());
        }
        if let Err(error) = self.segment.sync_data() {
            self.broken = true;
            return Err(Error::Io(error));
        }
        self.unsynced = 0;
        Ok(())
    }

    /// Make a restore point: `checkpoint` is the whole project at
    /// `revision`, the revision of the last record or later. A new
    /// segment begins with it; the one before is cut to what it holds;
    /// the manifest is written again. All of it is safe on return.
    ///
    /// It takes the spare segment if [`prepare_spare`] made one, and
    /// makes the segment itself, slowly, if not.
    ///
    /// # Errors
    ///
    /// As [`Journal::append`] and [`Journal::sync`].
    pub fn checkpoint(
        &mut self,
        revision: u64,
        checkpoint: &[u8],
        name: &str,
        rate: u32,
    ) -> Result<(), Error> {
        if self.broken {
            return Err(Error::Broken);
        }
        if revision < self.revision {
            return Err(Error::Refused);
        }
        let done = self.restore_point(revision, checkpoint, name, rate);
        if done.is_err() {
            self.broken = true;
        }
        done
    }

    fn restore_point(
        &mut self,
        revision: u64,
        checkpoint: &[u8],
        name: &str,
        rate: u32,
    ) -> Result<(), Error> {
        let journal = self.folder.join("journal");
        // 1. The file of the project, whole and safe under its name.
        write_whole(&self.folder.join(checkpoint_name(revision)), checkpoint)?;
        // 2. What the old segment holds, safe.
        if self.sequence > 0 {
            self.sync()?;
        }
        // 3. The new segment, with its header and its first record.
        let sequence = self.sequence + 1;
        let path = self.folder.join(segment_name(sequence));
        let spare = self.folder.join(SPARE);
        let segment =
            if fs::metadata(&spare).is_ok_and(|found| found.len() == self.options.segment_bytes) {
                fs::rename(&spare, &path)?;
                OpenOptions::new().read(true).write(true).open(&path)?
            } else {
                write_zeros(&path, self.options.segment_bytes)?
            };
        let header = SegmentHeader {
            project: self.project,
            sequence,
            first_revision: revision,
            previous: self.link,
        };
        let mut bytes = header.to_bytes().to_vec();
        let link = encode(
            Kind::Checkpoint,
            revision,
            &self.link,
            &checkpoint_body(checkpoint),
            &mut bytes,
        );
        segment.write_all_at(&bytes, 0)?;
        segment.sync_data()?;
        sync_folder(&journal)?;
        // From here the new segment is the one a reader opens.
        // 4. The old segment is cut to what it holds.
        if self.sequence > 0 {
            self.segment.set_len(self.at)?;
            self.segment.sync_all()?;
        }
        // 5. The manifest.
        let manifest = Manifest {
            project: self.project,
            name: name.to_owned(),
            created: self.created.clone(),
            written_by: self.options.written_by.clone(),
            rate,
            revision,
            segment: segment_name(sequence),
            checkpoint: checkpoint_name(revision),
        };
        write_whole(
            &self.folder.join("manifest.json"),
            manifest.to_text().as_bytes(),
        )?;
        self.segment = segment;
        self.sequence = sequence;
        self.at = bytes.len() as u64;
        self.link = link;
        self.revision = revision;
        self.unsynced = 0;
        Ok(())
    }

    /// What [`make_ahead`] needs to make, on another thread, a restore
    /// point of the project at `revision`, which is the project as it
    /// is now: the journal goes on writing meanwhile.
    ///
    /// # Errors
    ///
    /// [`Error::Broken`]; [`Error::Refused`] for a revision before the
    /// last record.
    pub fn ahead(&self, revision: u64) -> Result<Ahead, Error> {
        if self.broken {
            return Err(Error::Broken);
        }
        if revision < self.revision || self.sequence == 0 {
            return Err(Error::Refused);
        }
        Ok(Ahead {
            folder: self.folder.clone(),
            segment_bytes: self.options.segment_bytes,
            project: self.project,
            sequence: self.sequence + 1,
            revision,
            previous: self.link,
            cut: self.at,
        })
    }

    /// Go on in the segment made ahead. `later` are the records
    /// written since [`Journal::ahead`], in order: they are written
    /// again in the new segment, after its restore point. Nothing is
    /// asked of the disk. What is left to do is in the [`Handover`];
    /// until its [`Handover::publish`] returns, the records written
    /// from now on are not safe.
    ///
    /// # Errors
    ///
    /// [`Error::Refused`] when the segment was not made for this state
    /// of the journal; [`Error::Full`] when `later` does not fit: in
    /// both cases nothing changed, and a restore point can be made the
    /// slow way. [`Error::Io`], and from then on [`Error::Broken`].
    pub fn take(
        &mut self,
        made: Made,
        later: &[(Kind, u64, Vec<u8>)],
        name: &str,
        rate: u32,
    ) -> Result<Handover, Error> {
        if self.broken {
            return Err(Error::Broken);
        }
        let ahead = &made.ahead;
        if ahead.sequence != self.sequence + 1 || ahead.project != self.project {
            return Err(Error::Refused);
        }
        let mut bytes = Vec::new();
        let mut link = made.link;
        let mut revision = ahead.revision;
        for (kind, at, body) in later {
            if body.len() > BODY_BYTES_MAX || *at < revision {
                return Err(Error::Refused);
            }
            link = encode(*kind, *at, &link, body, &mut bytes);
            revision = *at;
        }
        if made.at + bytes.len() as u64 > self.options.segment_bytes {
            return Err(Error::Full);
        }
        let done = made
            .file
            .write_all_at(&bytes, made.at)
            .and_then(|()| made.file.try_clone());
        let new = match done {
            Ok(new) => new,
            Err(error) => {
                self.broken = true;
                return Err(Error::Io(error));
            }
        };
        let manifest = Manifest {
            project: self.project,
            name: name.to_owned(),
            created: self.created.clone(),
            written_by: self.options.written_by.clone(),
            rate,
            revision: ahead.revision,
            segment: segment_name(ahead.sequence),
            checkpoint: checkpoint_name(ahead.revision),
        };
        let old = std::mem::replace(&mut self.segment, made.file);
        self.sequence = ahead.sequence;
        self.at = made.at + bytes.len() as u64;
        self.link = link;
        self.revision = revision;
        self.unsynced = self.unsynced.max(1);
        Ok(Handover {
            folder: self.folder.clone(),
            old,
            new,
            cut: ahead.cut,
            sequence: ahead.sequence,
            manifest,
        })
    }

    /// The records of an earlier segment, for the history: its first
    /// record is its restore point. `None` when the segment is not
    /// there or is not of this project.
    #[must_use]
    pub fn history(&self, sequence: u64) -> Option<Vec<Record>> {
        read_segment(&self.folder, sequence, Some(self.project)).map(|segment| segment.records)
    }
}
