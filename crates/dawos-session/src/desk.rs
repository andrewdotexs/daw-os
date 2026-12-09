//! The open project: what is in memory, its journal and its history,
//! kept together.
//!
//! A command comes in ([`Desk::command`]): the book changes the
//! project and says what to write, the journal writes it, and the
//! answer goes back at once. The record is made safe a little later
//! ([`Desk::tick`]), so that commands that come close together share
//! one wait for the disk (decision D-35: at most 100 ms).
//!
//! A restore point is made every so many revisions, when the segment
//! of the journal is nearly full, and when the project is closed. The
//! file the next one will take is written ahead by another thread: it
//! is the slow part.

use std::fmt;
use std::fs::File;
use std::io;
use std::path::Path;
use std::thread::JoinHandle;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use dawos_codec::cbor::{self, Map};
use dawos_codec::id::{Id, Source};
use dawos_command::book::{Book, Record, ReplayError, HISTORY_MAX};
use dawos_command::envelope::{Author, Envelope, Refusal, Reply};
use dawos_journal::journal::{self, prepare_spare, Journal, Options, SEGMENT_BYTES};
use dawos_journal::record::{record_bytes, End, Kind, BODY_BYTES_MAX};
use dawos_model::codec::DecodeError;
use dawos_model::project::Project;
use dawos_model::time::{MeterMap, TempoMap};

use crate::wire::Status;

/// How a session keeps a project.
#[derive(Clone, Debug)]
pub struct Settings {
    /// The size the segments of the journal are made of.
    pub segment_bytes: u64,
    /// The longest a record waits to be made safe, in milliseconds.
    /// Zero: every command is safe before its answer is given.
    pub sync_ms: u64,
    /// A restore point is made when the project is this many revisions
    /// past the last one.
    pub checkpoint_every: u64,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            segment_bytes: SEGMENT_BYTES,
            sync_ms: 100,
            checkpoint_every: 1000,
        }
    }
}

/// Why a project could not be made, opened or closed.
#[derive(Debug)]
pub enum Error {
    /// The journal or the disk.
    Journal(journal::Error),
    /// The restore point is not a project this program can read.
    Project(DecodeError),
    /// A record after the restore point cannot be done again.
    Replay(u64, ReplayError),
    /// What was asked for the new project cannot be.
    New(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Journal(error) => write!(f, "{error}"),
            Self::Project(error) => write!(f, "the restore point: {error}"),
            Self::Replay(revision, error) => write!(f, "revision {revision}: {error}"),
            Self::New(why) => write!(f, "{why}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<journal::Error> for Error {
    fn from(error: journal::Error) -> Self {
        Self::Journal(error)
    }
}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Self::Journal(journal::Error::Io(error))
    }
}

/// What was found on opening a project.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Found {
    /// The project had been closed by a session that ended as it
    /// should. When not, nothing that was safe is lost all the same.
    pub clean: bool,
    /// The revision of the restore point it was opened from.
    pub restore: u64,
    /// How many records after the restore point were done again.
    pub replayed: usize,
    /// How the reading of the journal ended.
    pub end: End,
    /// Segments put aside because they had no good restore point.
    pub discarded: usize,
}

/// A `SESSION` record: the project was opened or closed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mark {
    /// Closed, not opened.
    pub closed: bool,
    /// The program that wrote it.
    pub by: String,
    /// The clock of the machine, in milliseconds since 1970.
    pub at_ms: u64,
}

impl Mark {
    /// The body of the record: 1 what (1 opened, 2 closed), 2 the
    /// program, 3 the clock.
    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut map = Map::new();
        map.u64(1, if self.closed { 2 } else { 1 })
            .text(2, &self.by)
            .u64(3, self.at_ms);
        map.finish()
    }

    /// A mark from the body of a record.
    ///
    /// # Errors
    ///
    /// Bytes that are not one.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, cbor::Error> {
        cbor::read_whole(bytes, |decoder| {
            let (mut what, mut by, mut at_ms) = (None, String::new(), 0);
            cbor::read_map(decoder, |key, decoder| {
                match key {
                    1 => what = Some(decoder.u64()?),
                    2 => decoder.str()?.clone_into(&mut by),
                    3 => at_ms = decoder.u64()?,
                    _ => return Ok(false),
                }
                Ok(true)
            })?;
            match what {
                Some(1) => Ok(false),
                Some(2) => Ok(true),
                _ => Err(cbor::Error::message("neither opened nor closed")),
            }
            .map(|closed| Self { closed, by, at_ms })
        })
    }
}

fn written_by() -> String {
    format!("dawos-session {}", env!("CARGO_PKG_VERSION"))
}

fn clock_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
        })
}

/// The room a segment must have left for the project to go on without
/// a restore point: the largest record there can be, or a quarter of a
/// small segment.
fn room_wanted(segment_bytes: u64) -> u64 {
    (record_bytes(BODY_BYTES_MAX) as u64).min(segment_bytes / 4)
}

/// The open project.
pub struct Desk {
    journal: Journal,
    book: Book,
    ids: Source<File>,
    settings: Settings,
    started: Instant,
    /// The revision that is safe on the disk.
    safe: u64,
    /// The revision of the last restore point.
    restore: u64,
    /// Since when a record waits to be made safe.
    waiting: Option<Instant>,
    /// The thread that writes the spare segment.
    spare: Option<JoinHandle<io::Result<()>>>,
    /// Why nothing more can be written.
    broken: Option<&'static str>,
}

impl Desk {
    fn options(settings: &Settings) -> Options {
        Options {
            segment_bytes: settings.segment_bytes,
            written_by: (env!("CARGO_PKG_VERSION").to_owned(), "dev".to_owned()),
        }
    }

    /// Make a new project in `folder`, which must not be there, and
    /// open it: empty, at 120 quarters a minute, four quarters a bar.
    ///
    /// # Errors
    ///
    /// [`Error::New`] for a name or a rate that cannot be;
    /// [`Error::Journal`].
    pub fn create(folder: &Path, name: &str, rate: u32, settings: Settings) -> Result<Self, Error> {
        let mut ids = Source::open()?;
        let tempo = TempoMap::constant(rate, 500_000_000)
            .map_err(|error| Error::New(format!("rate {rate}: {error}")))?;
        let meter = MeterMap::constant(4, 4).map_err(|error| Error::New(error.to_string()))?;
        let project = Project::new(ids.make()?, name, tempo, meter);
        project
            .check()
            .map_err(|fault| Error::New(fault.to_string()))?;
        let journal = Journal::create(
            folder,
            Self::options(&settings),
            project.id,
            name,
            rate,
            &project.to_bytes(),
        )?;
        let mut desk = Self {
            journal,
            book: Book::new(project, 0),
            ids,
            settings,
            started: Instant::now(),
            safe: 0,
            restore: 0,
            waiting: None,
            spare: None,
            broken: None,
        };
        desk.opened()?;
        Ok(desk)
    }

    /// Open the project in `folder`: its last restore point, then the
    /// records after it done again; and from the segments before, what
    /// can be undone.
    ///
    /// # Errors
    ///
    /// [`Error::Journal`] (among others `Busy`: another session has it
    /// open), [`Error::Project`], [`Error::Replay`].
    pub fn open(folder: &Path, settings: Settings) -> Result<(Self, Found), Error> {
        let (journal, found) = Journal::open(folder, Self::options(&settings))?;
        let project = Project::from_bytes(&found.checkpoint).map_err(Error::Project)?;
        let mut book = Book::new(project, found.revision);
        // What can be undone of before the restore point: the segments
        // before, from the last back, as far as the book remembers. A
        // segment that is not there, or a record that cannot be read,
        // makes the history shorter and nothing else: the project does
        // not need them.
        let (mut earlier, mut commits) = (Vec::new(), 0);
        for sequence in (1..journal.sequence()).rev() {
            if commits >= HISTORY_MAX {
                break;
            }
            let records = journal.history(sequence).unwrap_or_default();
            commits += records
                .iter()
                .filter(|record| record.kind == Kind::Commit)
                .count();
            earlier.push(records);
        }
        for record in earlier.iter().rev().flatten() {
            if record.kind == Kind::Commit {
                let _ = book.replay(record.revision, &record.body, true);
            }
        }
        let mut replayed = 0;
        for record in &found.records {
            if record.kind != Kind::Commit {
                continue;
            }
            // A record of the revision of the restore point itself is
            // the command the segment before had no room for: it is in
            // the project already.
            let applied = record.revision <= found.revision;
            book.replay(record.revision, &record.body, applied)
                .map_err(|error| Error::Replay(record.revision, error))?;
            replayed += usize::from(!applied);
        }
        let clean = found.records.last().is_none_or(|last| {
            last.kind == Kind::Session && Mark::from_bytes(&last.body).is_ok_and(|mark| mark.closed)
        });
        let report = Found {
            clean,
            restore: found.revision,
            replayed,
            end: found.end,
            discarded: found.discarded,
        };
        let mut desk = Self {
            safe: book.revision(),
            restore: found.revision,
            journal,
            book,
            ids: Source::open()?,
            settings,
            started: Instant::now(),
            waiting: None,
            spare: None,
            broken: None,
        };
        desk.opened()?;
        Ok((desk, report))
    }

    /// Write that the project was opened, safe, and start making the
    /// spare segment.
    fn opened(&mut self) -> Result<(), Error> {
        self.mark(false)?;
        self.journal.sync()?;
        self.safe = self.book.revision();
        self.prepare();
        Ok(())
    }

    fn mark(&mut self, closed: bool) -> Result<(), Error> {
        let mark = Mark {
            closed,
            by: written_by(),
            at_ms: clock_ms(),
        };
        self.write(Kind::Session, self.book.revision(), &mark.to_bytes())
    }

    /// Have another thread write the spare segment, if none is doing
    /// it.
    fn prepare(&mut self) {
        if self
            .spare
            .as_ref()
            .is_some_and(|thread| !thread.is_finished())
        {
            return;
        }
        let folder = self.journal.folder().to_owned();
        let bytes = self.settings.segment_bytes;
        self.spare = std::thread::Builder::new()
            .name("spare".to_owned())
            .spawn(move || prepare_spare(&folder, bytes))
            .ok();
    }

    /// Milliseconds since the session started: the clock commands and
    /// transactions are timed with.
    #[must_use]
    pub fn now_ms(&self) -> u64 {
        u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    /// The project as it is.
    #[must_use]
    pub const fn project(&self) -> &Project {
        self.book.project()
    }

    /// The revision the project is at.
    #[must_use]
    pub const fn revision(&self) -> u64 {
        self.book.revision()
    }

    /// The revision that is safe on the disk.
    #[must_use]
    pub const fn safe(&self) -> u64 {
        self.safe
    }

    /// The revision of the last restore point.
    #[must_use]
    pub const fn restore(&self) -> u64 {
        self.restore
    }

    /// Bytes of room left in the segment of the journal.
    #[must_use]
    pub const fn room(&self) -> u64 {
        self.journal.room()
    }

    /// Wait until the spare segment is written, if a thread is writing
    /// it: for the measures, and for who is about to remove the folder.
    pub fn settle(&mut self) {
        if let Some(thread) = self.spare.take() {
            let _ = thread.join();
        }
    }

    /// The book, to read.
    #[must_use]
    pub const fn book(&self) -> &Book {
        &self.book
    }

    /// How the session is, for `clients` connected.
    #[must_use]
    pub fn status(&self, clients: u64) -> Status {
        let project = self.book.project();
        Status {
            project: project.id,
            name: project.name.clone(),
            rate: project.rate(),
            revision: self.book.revision(),
            safe: self.safe,
            undoable: self.book.undoable().len() as u64,
            redoable: self.book.redoable().len() as u64,
            transaction: self.book.transaction(),
            segment: self.journal.sequence(),
            clients,
        }
    }

    /// Write a record; when the segment has no room, after a restore
    /// point.
    fn write(&mut self, kind: Kind, revision: u64, body: &[u8]) -> Result<(), Error> {
        match self.journal.append(kind, revision, body) {
            Err(journal::Error::Full) => {
                self.checkpoint()?;
                self.journal.append(kind, revision, body)?;
            }
            other => other?,
        }
        if self.waiting.is_none() {
            self.waiting = Some(Instant::now());
        }
        Ok(())
    }

    /// Make a restore point of the project as it is.
    ///
    /// # Errors
    ///
    /// [`Error::Journal`]: nothing more can be written.
    pub fn checkpoint(&mut self) -> Result<(), Error> {
        self.restore_point()?;
        self.prepare();
        Ok(())
    }

    fn restore_point(&mut self) -> Result<(), Error> {
        let revision = self.book.revision();
        let project = self.book.project();
        self.journal
            .checkpoint(revision, &project.to_bytes(), &project.name, project.rate())?;
        self.restore = revision;
        self.safe = revision;
        self.waiting = None;
        Ok(())
    }

    /// Do a command. The answer is given when the project is changed
    /// and the record is written: it is safe on the disk after the
    /// next [`Desk::tick`] that says so (at once when `sync_ms` is
    /// zero).
    pub fn command(&mut self, envelope: Envelope) -> Reply {
        if let Some(why) = self.broken {
            return Reply::Refused(Refusal::Broken(why));
        }
        let now_ms = self.now_ms();
        let ids = &mut self.ids;
        let mut failed = false;
        let mut make = || {
            ids.make().unwrap_or_else(|_| {
                failed = true;
                Id::from_parts(0, 0, 0)
            })
        };
        let before = self.book.revision();
        let outcome = self.book.submit(envelope, now_ms, &mut make);
        if failed {
            // No chance to be had from the kernel: what was made has an
            // identifier that is not one. Not a thing that happens;
            // nothing of it is written.
            self.broken = Some("the kernel gave no random bytes");
            return Reply::Refused(Refusal::Broken("the kernel gave no random bytes"));
        }
        let Some(record) = outcome.record else {
            return outcome.reply;
        };
        let (kind, revision, body) = match &record {
            Record::Commit { revision, body } => (Kind::Commit, *revision, body),
            Record::Mark { revision, body } => (Kind::Mark, *revision, body),
        };
        let mut written = self.write(kind, revision, body);
        if written.is_ok() && self.settings.sync_ms == 0 {
            written = self.sync();
        }
        if written.is_ok()
            && (revision.saturating_sub(self.restore) >= self.settings.checkpoint_every
                || self.journal.room() < room_wanted(self.settings.segment_bytes))
            && revision > self.restore
        {
            written = self.checkpoint();
        }
        if let Err(error) = written {
            // The project in memory is ahead of what is written: no
            // answer says "done", and nothing more is taken.
            eprintln!("dawos-session: revision {before}: the journal failed: {error}");
            self.broken = Some("the journal failed: the project must be opened again");
            return Reply::Refused(Refusal::Broken(
                "the journal failed: the project must be opened again",
            ));
        }
        outcome.reply
    }

    fn sync(&mut self) -> Result<(), Error> {
        self.journal.sync()?;
        self.safe = self.book.revision();
        self.waiting = None;
        Ok(())
    }

    /// Milliseconds until [`Desk::tick`] has something to do; `None`
    /// when nothing waits.
    #[must_use]
    pub fn wait_ms(&self) -> Option<u64> {
        let waiting = self.waiting?;
        let waited = u64::try_from(waiting.elapsed().as_millis()).unwrap_or(u64::MAX);
        Some(self.settings.sync_ms.saturating_sub(waited))
    }

    /// What time asks for: give up a transaction nobody spoke of, and
    /// make safe the records that waited long enough. Gives the
    /// revision that became safe, if one did.
    pub fn tick(&mut self) -> Option<u64> {
        self.book.tick(self.now_ms());
        if self.broken.is_some() || self.wait_ms()? > 0 {
            return None;
        }
        let before = self.safe;
        match self.sync() {
            Ok(()) => (self.safe > before).then_some(self.safe),
            Err(error) => {
                eprintln!("dawos-session: making the journal safe failed: {error}");
                self.broken = Some("the journal failed: the project must be opened again");
                None
            }
        }
    }

    /// A client went away: its transaction is given up.
    pub fn leave(&mut self, author: &Author) {
        self.book.leave(author);
    }

    /// Close the project: a restore point if it changed since the last
    /// one, and the record that says it was closed, all safe. Gives the
    /// revision it was closed at.
    ///
    /// # Errors
    ///
    /// [`Error::Journal`]. What was safe before stays so.
    pub fn close(mut self) -> Result<u64, Error> {
        if self.broken.is_some() {
            return Err(Error::Journal(journal::Error::Broken));
        }
        // The spare segment first: its thread must not be writing it
        // while the restore point looks for it.
        if let Some(thread) = self.spare.take() {
            let _ = thread.join();
        }
        // No spare segment is made for after it: the session that opens
        // the project next makes one, while it works.
        if self.book.revision() > self.restore {
            self.restore_point()?;
        }
        self.mark(true)?;
        self.journal.sync()?;
        Ok(self.book.revision())
    }
}
