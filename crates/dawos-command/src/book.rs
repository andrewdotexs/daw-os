//! The project at its last revision, the open transaction, and what
//! can be undone and redone (ADR 0031).
//!
//! A [`Book`] is given commands one at a time, by one thread: their
//! order is total. For each it gives the answer and, when the project
//! changed, the body of the record to add to the journal. It opens no
//! file: the session writes the record and decides when it is made
//! safe.
//!
//! The history is one line. To undo is to write a new record that
//! names the one undone and carries its changes turned round; nothing
//! is ever rewritten, and so what can be undone is found again by
//! reading the records, after the project was closed, after a fall.
//! A new change made after an undo closes what could be redone.

use std::collections::BTreeMap;

use dawos_codec::id::{Id, Kind};
use dawos_model::delta::{apply, check_after, diff, invert, Change};
use dawos_model::project::Project;

use crate::commit::{mark_to_bytes, Commit};
use crate::envelope::{Author, Envelope, Refusal, Reply};
use crate::run::{run, Made};

/// Milliseconds of silence after which an open transaction is given up.
pub const TXN_SILENCE_MS: u64 = 5000;

/// How many answers are kept to answer again a command sent twice.
pub const SEEN_MAX: usize = 4096;

/// How many revisions can be undone, at least: the oldest are
/// forgotten beyond this (and up to [`HISTORY_SLACK`] more are kept,
/// so that forgetting is done now and then and not at every command).
pub const HISTORY_MAX: usize = 10_000;

/// See [`HISTORY_MAX`].
pub const HISTORY_SLACK: usize = 1000;

/// What goes in the journal for a command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Record {
    /// A `COMMIT`: the project is at this revision after it.
    Commit {
        /// The revision.
        revision: u64,
        /// The body.
        body: Vec<u8>,
    },
    /// A `MARK`: the revision does not change.
    Mark {
        /// The revision the project is at.
        revision: u64,
        /// The body.
        body: Vec<u8>,
    },
}

/// What came of a command.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Outcome {
    /// The answer to who asked.
    pub reply: Reply,
    /// What to add to the journal, if anything.
    pub record: Option<Record>,
    /// The command had been done already: this is the answer of then.
    pub again: bool,
}

struct Trial {
    id: Id,
    author: Author,
    project: Project,
    envelopes: Vec<Envelope>,
    /// The answers given to its commands, to give them again.
    replies: Vec<(Id, Reply)>,
    heard_ms: u64,
}

/// Why a record of the journal cannot be taken in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ReplayError {
    /// Its body is not one this program can read.
    Body(String),
    /// It is not the record that comes after the last one.
    Revision {
        /// The revision the record says.
        found: u64,
        /// The revision that was expected.
        wanted: u64,
    },
    /// Its changes are not of the project as it is.
    Diverged(&'static str),
}

impl std::fmt::Display for ReplayError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Body(why) => write!(f, "a record that cannot be read: {why}"),
            Self::Revision { found, wanted } => {
                write!(
                    f,
                    "a record of revision {found} where {wanted} was expected"
                )
            }
            Self::Diverged(what) => write!(f, "a record that is not of this project: {what}"),
        }
    }
}

impl std::error::Error for ReplayError {}

/// The project and its history.
pub struct Book {
    project: Project,
    revision: u64,
    /// The changes of the revisions that can be undone or redone.
    changes: BTreeMap<u64, Vec<Change>>,
    /// The revisions that can be undone, the last one last.
    done: Vec<u64>,
    /// The revisions that can be redone, the next one last.
    undone: Vec<u64>,
    trial: Option<Trial>,
    seen: BTreeMap<Id, Reply>,
}

impl Book {
    /// A book of `project`, which is at `revision`: as a restore point
    /// gives it.
    #[must_use]
    pub const fn new(project: Project, revision: u64) -> Self {
        Self {
            project,
            revision,
            changes: BTreeMap::new(),
            done: Vec::new(),
            undone: Vec::new(),
            trial: None,
            seen: BTreeMap::new(),
        }
    }

    /// The project as it is.
    #[must_use]
    pub const fn project(&self) -> &Project {
        &self.project
    }

    /// Its revision.
    #[must_use]
    pub const fn revision(&self) -> u64 {
        self.revision
    }

    /// The revisions that can be undone, the last one last.
    #[must_use]
    pub fn undoable(&self) -> &[u64] {
        &self.done
    }

    /// The revisions that can be redone, the next one last.
    #[must_use]
    pub fn redoable(&self) -> &[u64] {
        &self.undone
    }

    /// The transaction that is open.
    #[must_use]
    pub fn transaction(&self) -> Option<Id> {
        self.trial.as_ref().map(|trial| trial.id)
    }

    /// Take in the body of a `COMMIT` record of the journal: one before
    /// the restore point the book was made from (`applied`: its changes
    /// are in the project already, and only what can be undone is
    /// learned from it) or one after it (its changes are made).
    ///
    /// The records are given in the order they were written; those
    /// before the restore point first.
    ///
    /// # Errors
    ///
    /// A [`ReplayError`]; the book is as it was.
    pub fn replay(&mut self, revision: u64, body: &[u8], applied: bool) -> Result<(), ReplayError> {
        let commit =
            Commit::from_bytes(body).map_err(|error| ReplayError::Body(error.to_string()))?;
        if !applied {
            if revision != self.revision + 1 {
                return Err(ReplayError::Revision {
                    found: revision,
                    wanted: self.revision + 1,
                });
            }
            self.project = apply(&self.project, &commit.changes)
                .map_err(|diverged| ReplayError::Diverged(diverged.0))?;
            self.revision = revision;
        }
        for envelope in &commit.envelopes {
            let made = Made::new();
            self.remember(envelope.id, &Reply::Applied { revision, made });
        }
        self.turn(revision, commit.changes, commit.undoes, commit.redoes);
        Ok(())
    }

    /// Keep the lists of what can be undone and redone in step with a
    /// record.
    fn turn(
        &mut self,
        revision: u64,
        changes: Vec<Change>,
        undoes: Option<u64>,
        redoes: Option<u64>,
    ) {
        // A record may undo or redo a revision this book never heard
        // of: when the history it was given begins after it. Then there
        // is nothing to put back or to do again.
        if let Some(undone) = undoes {
            self.done.retain(|other| *other != undone);
            if self.changes.contains_key(&undone) {
                self.undone.push(undone);
            }
        } else if let Some(redone) = redoes {
            self.undone.retain(|other| *other != redone);
            if self.changes.contains_key(&redone) {
                self.done.push(redone);
            }
        } else {
            for closed in self.undone.drain(..) {
                self.changes.remove(&closed);
            }
            self.changes.insert(revision, changes);
            self.done.push(revision);
        }
        if self.done.len() > HISTORY_MAX + HISTORY_SLACK {
            let forgotten = self.done.len() - HISTORY_MAX;
            for old in self.done.drain(..forgotten) {
                self.changes.remove(&old);
            }
        }
    }

    fn remember(&mut self, id: Id, reply: &Reply) {
        if self.seen.len() >= SEEN_MAX {
            self.seen.pop_first();
        }
        self.seen.insert(id, reply.clone());
    }

    /// Give up the transaction if nothing of it was heard for
    /// [`TXN_SILENCE_MS`]. `true` when one was given up.
    pub fn tick(&mut self, now_ms: u64) -> bool {
        let silent = self
            .trial
            .as_ref()
            .is_some_and(|trial| now_ms.saturating_sub(trial.heard_ms) >= TXN_SILENCE_MS);
        if silent {
            self.trial = None;
        }
        silent
    }

    /// Give up the transaction of this author: the client went away.
    pub fn leave(&mut self, author: &Author) {
        if self
            .trial
            .as_ref()
            .is_some_and(|trial| trial.author == *author)
        {
            self.trial = None;
        }
    }

    /// Do a command. `now_ms` is the clock of the session; `make` gives
    /// a new identifier each time it is called.
    pub fn submit(
        &mut self,
        envelope: Envelope,
        now_ms: u64,
        make: &mut dyn FnMut() -> Id,
    ) -> Outcome {
        let in_trial = self.trial.as_ref().and_then(|trial| {
            let found = trial.replies.iter().find(|(id, _)| *id == envelope.id);
            found.map(|(_, reply)| reply)
        });
        if let Some(reply) = self.seen.get(&envelope.id).or(in_trial) {
            return Outcome {
                reply: reply.clone(),
                record: None,
                again: true,
            };
        }
        self.tick(now_ms);
        let id = envelope.id;
        let (reply, record) = match self.act(envelope, now_ms, make) {
            Ok((made, record)) => (
                Reply::Applied {
                    revision: self.revision,
                    made,
                },
                record,
            ),
            Err(refusal) => (Reply::Refused(refusal), None),
        };
        if record.is_some() {
            self.remember(id, &reply);
        } else if let (Some(trial), Reply::Applied { .. }) = (&mut self.trial, &reply) {
            trial.replies.push((id, reply.clone()));
        }
        Outcome {
            reply,
            record,
            again: false,
        }
    }

    fn act(
        &mut self,
        envelope: Envelope,
        now_ms: u64,
        make: &mut dyn FnMut() -> Id,
    ) -> Result<(Made, Option<Record>), Refusal> {
        let spec = envelope
            .spec()
            .ok_or_else(|| Refusal::UnknownCommand(envelope.name.clone()))?;
        // What came from a socket was read from bytes: of the right
        // types, and not yet known to be all there.
        envelope.args.check(spec)?;
        if let Some(base) = envelope.base.filter(|base| *base != self.revision) {
            return Err(Refusal::Stale {
                base,
                revision: self.revision,
            });
        }
        // A command of the open transaction, or one outside when none is
        // open: anything else waits or is wrong.
        let open = self.trial.as_ref().map(|trial| trial.id);
        let theirs = self
            .trial
            .as_ref()
            .is_some_and(|trial| trial.author == envelope.author);
        match (envelope.txn, open) {
            (Some(named), Some(open)) if named == open && theirs => {}
            (Some(_), _) => return Err(Refusal::NoTransaction),
            (None, Some(_)) => return Err(Refusal::Busy),
            (None, None) => {}
        }
        match spec.name {
            "txn.begin" => {
                if open.is_some() {
                    return Err(Refusal::Busy);
                }
                let id = make();
                self.trial = Some(Trial {
                    id,
                    author: envelope.author,
                    project: self.project.clone(),
                    envelopes: Vec::new(),
                    replies: Vec::new(),
                    heard_ms: now_ms,
                });
                Ok((vec![(Kind::Transaction, id)], None))
            }
            "txn.abort" => {
                self.trial.take().ok_or(Refusal::NoTransaction)?;
                Ok((Made::new(), None))
            }
            "txn.commit" => {
                let trial = self.trial.take().ok_or(Refusal::NoTransaction)?;
                let changes = diff(&self.project, &trial.project);
                if changes.is_empty() {
                    return Ok((Made::new(), None));
                }
                let mut envelopes = trial.envelopes;
                envelopes.push(envelope);
                for (id, reply) in &trial.replies {
                    self.remember(*id, reply);
                }
                let record = self.commit(trial.project, envelopes, changes, None, None);
                Ok((Made::new(), Some(record)))
            }
            "history.undo" | "history.redo" | "history.mark" if open.is_some() => {
                Err(Refusal::Busy)
            }
            "history.undo" => {
                let undone = *self.done.last().ok_or(Refusal::NothingToUndo)?;
                let changes = invert(self.changes_of(undone)?);
                let next =
                    apply(&self.project, &changes).map_err(|error| Refusal::Broken(error.0))?;
                let record = self.commit(next, vec![envelope], changes, Some(undone), None);
                Ok((Made::new(), Some(record)))
            }
            "history.redo" => {
                let redone = *self.undone.last().ok_or(Refusal::NothingToRedo)?;
                let changes = self.changes_of(redone)?.to_vec();
                let next =
                    apply(&self.project, &changes).map_err(|error| Refusal::Broken(error.0))?;
                let record = self.commit(next, vec![envelope], changes, None, Some(redone));
                Ok((Made::new(), Some(record)))
            }
            "history.mark" => {
                let record = Record::Mark {
                    revision: self.revision,
                    body: mark_to_bytes(&envelope),
                };
                Ok((Made::new(), Some(record)))
            }
            _ => {
                let before = self
                    .trial
                    .as_ref()
                    .map_or(&self.project, |trial| &trial.project);
                let mut next = before.clone();
                let made = run(spec, &envelope.args, &mut next, make)?;
                let changes = diff(before, &next);
                check_after(&next, &changes).map_err(Refusal::Fault)?;
                if let Some(trial) = &mut self.trial {
                    trial.project = next;
                    trial.envelopes.push(envelope);
                    trial.heard_ms = now_ms;
                    return Ok((made, None));
                }
                if changes.is_empty() {
                    return Ok((made, None));
                }
                let record = self.commit(next, vec![envelope], changes, None, None);
                Ok((made, Some(record)))
            }
        }
    }

    fn changes_of(&self, revision: u64) -> Result<&[Change], Refusal> {
        self.changes
            .get(&revision)
            .map(Vec::as_slice)
            .ok_or(Refusal::Broken("the changes of a revision are not at hand"))
    }

    fn commit(
        &mut self,
        next: Project,
        envelopes: Vec<Envelope>,
        changes: Vec<Change>,
        undoes: Option<u64>,
        redoes: Option<u64>,
    ) -> Record {
        self.project = next;
        self.revision += 1;
        let revision = self.revision;
        let commit = Commit {
            envelopes,
            changes,
            undoes,
            redoes,
        };
        let body = commit.to_bytes();
        self.turn(revision, commit.changes, undoes, redoes);
        Record::Commit { revision, body }
    }
}
