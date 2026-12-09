//! The other end of the socket of the session: what `dawos-ctl` is
//! made of, and what the tests talk to a session with.

use std::fmt;
use std::io;
use std::path::Path;

use dawos_codec::cbor;
use dawos_codec::frame::{Frame, FrameError, Type, FRAME_BYTES_MAX, MORE};
use dawos_command::envelope::{Envelope, Heard};
use dawos_rt::socket::Connection;

use crate::wire::{self, Event, Fault, Hello, Request, Status};

/// Why talking to the session failed.
#[derive(Debug)]
pub enum Error {
    /// The socket.
    Io(io::Error),
    /// The session went away.
    Gone,
    /// What arrived is not a frame.
    Frame(FrameError),
    /// What arrived is not what was expected.
    Body(String),
    /// The session refused to serve the request.
    Fault(Fault),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => write!(f, "{error}"),
            Self::Gone => write!(f, "the session went away"),
            Self::Frame(error) => write!(f, "{error}"),
            Self::Body(why) => write!(f, "{why}"),
            Self::Fault(fault) => write!(f, "{fault}"),
        }
    }
}

impl std::error::Error for Error {}

impl From<io::Error> for Error {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

impl From<cbor::Error> for Error {
    fn from(error: cbor::Error) -> Self {
        Self::Body(error.to_string())
    }
}

/// A connection to a session, after the hellos.
pub struct Client {
    connection: Connection,
    buffer: Vec<u8>,
    next: u64,
    /// The events that arrived while an answer was waited for.
    events: Vec<Event>,
    /// What the session said of itself.
    pub session: Hello,
}

impl Client {
    /// Connect to the session that listens at `path` and say hello in
    /// the role given.
    ///
    /// # Errors
    ///
    /// [`Error::Io`] when nobody listens there; [`Error::Fault`] when
    /// the session speaks no version of the protocol this program
    /// does.
    pub fn connect(path: &Path, role: &str) -> Result<Self, Error> {
        let connection = Connection::to(path)?;
        let mut client = Self {
            connection,
            buffer: vec![0_u8; FRAME_BYTES_MAX],
            next: 1,
            events: Vec::new(),
            session: Hello::of("session"),
        };
        client.send(Type::Hello, 0, Hello::of(role).write())?;
        let frame = client.receive()?;
        match frame.kind {
            Type::Hello => client.session = Hello::read(&frame.body)?,
            Type::Error => return Err(Error::Fault(Fault::read(&frame.body)?)),
            _ => return Err(Error::Body("not a hello".to_owned())),
        }
        Ok(client)
    }

    fn send(&self, kind: Type, correlation: u64, body: Vec<u8>) -> Result<(), Error> {
        let bytes = Frame::new(kind, correlation, body)
            .to_bytes()
            .map_err(Error::Frame)?;
        Ok(self.connection.send(&bytes)?)
    }

    fn receive(&mut self) -> Result<Frame, Error> {
        match self.connection.receive(&mut self.buffer)? {
            0 => Err(Error::Gone),
            length => Frame::from_bytes(&self.buffer[..length]).map_err(Error::Frame),
        }
    }

    /// Ask, and wait for the body of the answer. The events that
    /// arrive meanwhile are kept for [`Client::event`].
    ///
    /// # Errors
    ///
    /// An [`Error`].
    pub fn ask(&mut self, request: &Request) -> Result<Vec<u8>, Error> {
        let correlation = self.next;
        self.next += 1;
        self.send(Type::Request, correlation, request.write())?;
        let mut body = Vec::new();
        loop {
            let frame = self.receive()?;
            match frame.kind {
                Type::Event => self.events.extend(Event::read(&frame.body)?),
                Type::Response if frame.correlation == correlation => {
                    body.extend_from_slice(&frame.body);
                    if frame.flags & MORE == 0 {
                        return Ok(body);
                    }
                }
                Type::Error if frame.correlation == correlation => {
                    return Err(Error::Fault(Fault::read(&frame.body)?));
                }
                _ => return Err(Error::Body("an answer to something not asked".to_owned())),
            }
        }
    }

    /// Have a command done.
    ///
    /// # Errors
    ///
    /// An [`Error`]: the command did not reach the session, or its
    /// answer did not come back. A command that was refused is an
    /// answer, not an error.
    pub fn command(&mut self, envelope: Envelope) -> Result<Heard, Error> {
        let body = self.ask(&Request::Command(Box::new(envelope)))?;
        Ok(cbor::read_whole(&body, Heard::read)?)
    }

    /// How the session is.
    ///
    /// # Errors
    ///
    /// An [`Error`].
    pub fn status(&mut self) -> Result<Status, Error> {
        Ok(Status::read(&self.ask(&Request::Status)?)?)
    }

    /// The revision of the project and the bytes of its file.
    ///
    /// # Errors
    ///
    /// An [`Error`].
    pub fn project(&mut self) -> Result<(u64, Vec<u8>), Error> {
        Ok(wire::read_project(&self.ask(&Request::Project)?)?)
    }

    /// Ask the session to close the project and end; the revision it
    /// was closed at.
    ///
    /// # Errors
    ///
    /// An [`Error`].
    pub fn close(&mut self) -> Result<u64, Error> {
        Ok(wire::read_closed(&self.ask(&Request::Close)?)?)
    }

    /// The next event: one that arrived already, or the next to
    /// arrive, waited for.
    ///
    /// # Errors
    ///
    /// An [`Error`].
    pub fn event(&mut self) -> Result<Event, Error> {
        loop {
            if !self.events.is_empty() {
                return Ok(self.events.remove(0));
            }
            let frame = self.receive()?;
            match frame.kind {
                Type::Event => self.events.extend(Event::read(&frame.body)?),
                _ => return Err(Error::Body("not an event".to_owned())),
            }
        }
    }

    /// Wait until everything up to `revision` is safe on the disk.
    ///
    /// # Errors
    ///
    /// An [`Error`].
    pub fn safe(&mut self, revision: u64) -> Result<(), Error> {
        // What became safe before this was asked is in the status; what
        // becomes safe after it arrives as an event, in order.
        self.events.clear();
        if self.status()?.safe >= revision {
            return Ok(());
        }
        loop {
            if matches!(self.event()?, Event::Safe(safe) if safe >= revision) {
                return Ok(());
            }
        }
    }

    /// Send bytes as they are: for the tests of what the session does
    /// with what is not a frame.
    ///
    /// # Errors
    ///
    /// The error of the socket.
    pub fn send_raw(&self, bytes: &[u8]) -> io::Result<()> {
        self.connection.send(bytes)
    }

    /// The next frame, whatever it is: for the same tests.
    ///
    /// # Errors
    ///
    /// An [`Error`].
    pub fn receive_raw(&mut self) -> Result<Frame, Error> {
        self.receive()
    }
}
