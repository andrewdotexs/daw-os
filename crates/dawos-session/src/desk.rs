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
//! of the journal is nearly full, and when the project is closed. But
//! for the last, another thread makes it: a restore point asks the
//! disk eight times to make something safe, and the thread that takes
//! the commands waits for none of them. It goes on writing in the
//! segment it has; when the new one is ready it writes in it again
//! what it wrote meanwhile, and goes on there ([`Stage`]).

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
use dawos_journal::journal::{
    self, make_ahead, prepare_spare, Handover, Journal, Made, Options, SEGMENT_BYTES,
};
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

/// How often the thread of the commands looks whether the other one is
/// done with its part of a restore point.
const STAGE_POLL_MS: u64 = 2;

/// A restore point on its way, made by another thread.
pub(crate) enum Stage {
    /// The file of the project and the new segment are being written.
    /// The journal goes on in the old segment, and what it writes is
    /// kept, to be written again in the new one.
    Making {
        thread: JoinHandle<io::Result<Made>>,
        revision: u64,
        name: String,
        rate: u32,
        later: Vec<(Kind, u64, Vec<u8>)>,
    },
    /// The journal writes in the new segment, which is being given its
    /// name: until it has it, nothing written in it is safe.
    Handing {
        thread: JoinHandle<io::Result<()>>,
        revision: u64,
    },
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
    /// The restore point another thread is making.
    pub(crate) stage: Option<Stage>,
    /// What the other thread does with a segment that was taken:
    /// [`Handover::finish`], but in the tests, which stop it half way.
    pub(crate) hand: fn(Handover) -> io::Result<()>,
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
            stage: None,
            hand: Handover::finish,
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
        //
        // A segment may hold records later than the restore point of
        // the one after it: written while that restore point was being
        // made, they are in the later segment too, and the cut that
        // removes them here had not been made when the machine
        // stopped. They are not counted twice.
        let (mut earlier, mut commits) = (Vec::new(), 0);
        let mut limit = found.revision;
        for sequence in (1..journal.sequence()).rev() {
            if commits >= HISTORY_MAX {
                break;
            }
            let mut records = journal.history(sequence).unwrap_or_default();
            records.retain(|record| record.revision <= limit);
            if let Some(first) = records.first() {
                limit = first.revision;
            }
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
            stage: None,
            hand: Handover::finish,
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

    /// Wait until no other thread is at work for this project: the
    /// restore point on its way is made, the spare segment is written.
    /// For the measures, and for who is about to remove the folder.
    pub fn settle(&mut self) {
        let _ = self.finish();
        if let Some(thread) = self.spare.take() {
            let _ = thread.join();
        }
    }

    /// Whether a restore point is on its way.
    #[must_use]
    pub const fn restoring(&self) -> bool {
        self.stage.is_some()
    }

    /// Have another thread begin a restore point of the project as it
    /// is. `false` when it could not be begun: the slow way is left.
    pub(crate) fn begin(&mut self) -> bool {
        let revision = self.book.revision();
        let Ok(ahead) = self.journal.ahead(revision) else {
            return false;
        };
        // A copy of the project costs nothing: it shares all it holds
        // with the one that goes on changing.
        let project = self.book.project().clone();
        let (name, rate) = (project.name.clone(), project.rate());
        let Ok(thread) = std::thread::Builder::new()
            .name("restore".to_owned())
            .spawn(move || make_ahead(ahead, &project.to_bytes()))
        else {
            return false;
        };
        self.stage = Some(Stage::Making {
            thread,
            revision,
            name,
            rate,
            later: Vec::new(),
        });
        true
    }

    /// Take the restore point on its way one step further, if the
    /// other thread is done with the step before. With `wait`, wait
    /// for it. Nothing here asks anything of the disk.
    fn advance(&mut self, wait: bool) -> Result<(), Error> {
        loop {
            match self.stage.take() {
                None => return Ok(()),
                Some(Stage::Making {
                    thread,
                    revision,
                    name,
                    rate,
                    later,
                }) => {
                    if !wait && !thread.is_finished() {
                        self.stage = Some(Stage::Making {
                            thread,
                            revision,
                            name,
                            rate,
                            later,
                        });
                        return Ok(());
                    }
                    let made = thread
                        .join()
                        .map_err(|_| io::Error::other("the thread of the restore point died"))??;
                    match self.journal.take(made, &later, &name, rate) {
                        Ok(handover) => {
                            let hand = self.hand;
                            let thread = std::thread::Builder::new()
                                .name("restore".to_owned())
                                .spawn(move || hand(handover))?;
                            self.stage = Some(Stage::Handing { thread, revision });
                        }
                        // The segment made ahead cannot be used (what
                        // was written meanwhile does not fit in it):
                        // the journal is as it was, and the restore
                        // point is made the slow way when it is due.
                        Err(journal::Error::Full | journal::Error::Refused) => return Ok(()),
                        Err(error) => return Err(error.into()),
                    }
                }
                Some(Stage::Handing { thread, revision }) => {
                    if !wait && !thread.is_finished() {
                        self.stage = Some(Stage::Handing { thread, revision });
                        return Ok(());
                    }
                    thread
                        .join()
                        .map_err(|_| io::Error::other("the thread of the restore point died"))??;
                    self.restore = revision;
                    self.prepare();
                    return Ok(());
                }
            }
        }
    }

    /// Wait for the restore point on its way, if there is one.
    fn finish(&mut self) -> Result<(), Error> {
        self.advance(true)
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
        let mut appended = self.journal.append(kind, revision, body);
        if matches!(appended, Err(journal::Error::Full)) && self.stage.is_some() {
            // The segment filled before the restore point on its way
            // was made: wait for it.
            self.finish()?;
            appended = self.journal.append(kind, revision, body);
        }
        match appended {
            Err(journal::Error::Full) => {
                self.checkpoint()?;
                self.journal.append(kind, revision, body)?;
            }
            other => other?,
        }
        if let Some(Stage::Making { later, .. }) = &mut self.stage {
            later.push((kind, revision, body.to_vec()));
        }
        if self.waiting.is_none() {
            self.waiting = Some(Instant::now());
        }
        Ok(())
    }

    /// Make a restore point of the project as it is, on this thread:
    /// it is made and safe on return.
    ///
    /// # Errors
    ///
    /// [`Error::Journal`]: nothing more can be written.
    pub fn checkpoint(&mut self) -> Result<(), Error> {
        self.finish()?;
        if self.book.revision() == self.restore {
            return Ok(());
        }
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
        if let Err(error) = self.advance(false) {
            return self.fail(self.book.revision(), &error);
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
            && self.stage.is_none()
            && !self.begin()
        {
            written = self.checkpoint();
        }
        if let Err(error) = written {
            return self.fail(before, &error);
        }
        outcome.reply
    }

    /// The project in memory is ahead of what is written: no answer
    /// says "done", and nothing more is taken.
    fn fail(&mut self, revision: u64, error: &Error) -> Reply {
        eprintln!("dawos-session: revision {revision}: the journal failed: {error}");
        self.broken = Some("the journal failed: the project must be opened again");
        Reply::Refused(Refusal::Broken(
            "the journal failed: the project must be opened again",
        ))
    }

    fn sync(&mut self) -> Result<(), Error> {
        // What is written in a segment that has no name yet is not
        // safe, whatever the disk says of its bytes.
        if matches!(self.stage, Some(Stage::Handing { .. })) {
            self.finish()?;
        }
        self.journal.sync()?;
        self.safe = self.book.revision();
        self.waiting = None;
        Ok(())
    }

    /// Milliseconds until [`Desk::tick`] has something to do; `None`
    /// when nothing waits.
    #[must_use]
    pub fn wait_ms(&self) -> Option<u64> {
        let sync = self.waiting.map(|waiting| {
            let waited = u64::try_from(waiting.elapsed().as_millis()).unwrap_or(u64::MAX);
            self.settings.sync_ms.saturating_sub(waited)
        });
        if self.stage.is_some() {
            return Some(sync.map_or(STAGE_POLL_MS, |sync| sync.clamp(1, STAGE_POLL_MS)));
        }
        sync
    }

    /// Milliseconds until the records that wait should be made safe;
    /// `None` when none waits.
    fn sync_due_ms(&self) -> Option<u64> {
        let waited = u64::try_from(self.waiting?.elapsed().as_millis()).unwrap_or(u64::MAX);
        Some(self.settings.sync_ms.saturating_sub(waited))
    }

    /// What time asks for: give up a transaction nobody spoke of, and
    /// make safe the records that waited long enough. Gives the
    /// revision that became safe, if one did.
    pub fn tick(&mut self) -> Option<u64> {
        self.book.tick(self.now_ms());
        if self.broken.is_some() {
            return None;
        }
        if let Err(error) = self.advance(false) {
            let _ = self.fail(self.book.revision(), &error);
            return None;
        }
        // While the new segment is given its name, what is in it
        // cannot be called safe: the news waits for the other thread,
        // and this one waits for nothing.
        if self.sync_due_ms()? > 0 || matches!(self.stage, Some(Stage::Handing { .. })) {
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
        self.finish()?;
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
