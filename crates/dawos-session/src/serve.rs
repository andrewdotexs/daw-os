//! The socket of the session, and the one thread that serves it.
//!
//! One thread takes the packets of every client in the order they
//! arrive: a command is done whole before the next is looked at, so
//! there is one order of the commands and it is the order of the
//! journal. The session waits for no client: an answer that does not
//! fit in the socket of a client that is not reading ends that client,
//! not the session.

use std::fs;
use std::io;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::Path;
use std::time::Duration;

use dawos_codec::frame::{Frame, Type, FRAME_BYTES_MAX};
use dawos_command::envelope::{Author, Reply};
use dawos_rt::socket::{self, Connection, Listener};

use crate::desk::{Desk, Error};
use crate::wire::{self, Event, Fault, Hello, Request};

/// How many connections may wait to be taken.
const WAITING: i32 = 16;

/// The most clients served at once.
pub const CLIENTS_MAX: usize = 32;

/// The most packets taken from one client before the others are looked
/// at.
const TURN: usize = 64;

struct Client {
    connection: Connection,
    user: u32,
    /// The version of the protocol agreed on; `None` before the hello.
    version: Option<u64>,
    gone: bool,
}

impl Client {
    fn send(&mut self, frame: &Frame) {
        let Ok(bytes) = frame.to_bytes() else {
            self.gone = true;
            return;
        };
        // A part of a long answer may wait a little for the client to
        // read the parts before; nothing else waits at all.
        let patience = if frame.flags & dawos_codec::frame::MORE != 0 {
            500
        } else {
            0
        };
        for attempt in 0..=patience {
            match self.connection.send_now(&bytes) {
                Ok(()) => return,
                Err(error) if error.kind() == io::ErrorKind::WouldBlock && attempt < patience => {
                    std::thread::sleep(Duration::from_millis(1));
                }
                Err(_) => break,
            }
        }
        self.gone = true;
    }

    fn fault(&mut self, correlation: u64, code: &str, what: &str) {
        self.send(&Frame::new(
            Type::Error,
            correlation,
            Fault::new(code, what).write(),
        ));
    }
}

/// Listen at `path` for the clients of a session. A socket nobody
/// listens at, left by a session that ended badly, is removed; one
/// somebody listens at is an error (`AddrInUse`).
///
/// # Errors
///
/// The error of the kernel.
pub fn listen(path: &Path) -> io::Result<Listener> {
    match Connection::to(path) {
        Ok(_) => return Err(io::Error::from(io::ErrorKind::AddrInUse)),
        Err(error) if error.kind() == io::ErrorKind::ConnectionRefused => fs::remove_file(path)?,
        Err(_) => {}
    }
    let listener = Listener::at(path, WAITING)?;
    // Who may talk to the session is who may write to its socket: its
    // user and its group. The unit of the system will say which.
    fs::set_permissions(path, fs::Permissions::from_mode(0o660))?;
    Ok(listener)
}

/// Serve the clients of `desk` at `listener` until one of them asks to
/// close, or `stop` says so; then close the project. Gives the revision
/// it was closed at.
///
/// `owner` is the user who may ask to close, with the administrator.
///
/// # Errors
///
/// The error of closing the project, or of the socket itself.
pub fn serve(
    mut desk: Desk,
    listener: &Listener,
    owner: u32,
    stop: &dyn Fn() -> bool,
) -> Result<u64, Error> {
    let mut clients: Vec<Client> = Vec::new();
    let mut ready = Vec::new();
    let mut buffer = vec![0_u8; FRAME_BYTES_MAX];
    let mut closing: Option<(usize, u64)> = None;
    while closing.is_none() && !stop() {
        // Never asleep for long: `stop` is looked at, and a transaction
        // nobody speaks of is given up.
        let timeout = desk.wait_ms().unwrap_or(250).min(250);
        let connections: Vec<&Connection> =
            clients.iter().map(|client| &client.connection).collect();
        let knocking = socket::wait(
            listener,
            &connections,
            &mut ready,
            u32::try_from(timeout).unwrap_or(250),
        )?;
        if knocking {
            while let Some(connection) = listener.accept()? {
                let Ok(user) = connection.peer_user() else {
                    continue;
                };
                let mut client = Client {
                    connection,
                    user,
                    version: None,
                    gone: false,
                };
                if clients.len() >= CLIENTS_MAX {
                    client.fault(0, "busy", "too many clients");
                    continue;
                }
                clients.push(client);
            }
        }
        for at in 0..ready.len().min(clients.len()) {
            if !ready[at] {
                continue;
            }
            for _ in 0..TURN {
                if clients[at].gone || closing.is_some() {
                    break;
                }
                let length = match clients[at].connection.receive_now(&mut buffer) {
                    Ok(0) => {
                        clients[at].gone = true;
                        break;
                    }
                    Ok(length) => length,
                    Err(error) if error.kind() == io::ErrorKind::WouldBlock => break,
                    Err(error) if error.kind() == io::ErrorKind::InvalidData => {
                        clients[at].fault(0, "bad_frame", "a packet longer than a frame");
                        clients[at].gone = true;
                        break;
                    }
                    Err(_) => {
                        clients[at].gone = true;
                        break;
                    }
                };
                let before = desk.revision();
                let asked_to_close = take(&mut desk, &mut clients, at, owner, &buffer[..length]);
                if let Some(correlation) = asked_to_close {
                    closing = Some((at, correlation));
                }
                if desk.revision() != before {
                    tell(&mut clients, Some(at), Event::Changed(desk.revision()));
                    if desk.safe() == desk.revision() {
                        tell(&mut clients, None, Event::Safe(desk.safe()));
                    }
                }
            }
        }
        if let Some(safe) = desk.tick() {
            tell(&mut clients, None, Event::Safe(safe));
        }
        for client in clients.iter().filter(|client| client.gone) {
            if client.version.is_some() {
                desk.leave(&Author::User(client.user));
            }
        }
        clients.retain(|client| !client.gone);
    }
    tell(&mut clients, None, Event::Closing(desk.revision()));
    let revision = desk.close()?;
    if let Some((at, correlation)) = closing {
        if let Some(client) = clients.get_mut(at) {
            client.send(&Frame::new(
                Type::Response,
                correlation,
                wire::write_closed(revision),
            ));
        }
    }
    Ok(revision)
}

/// Tell every client that said hello, but the one at `except`.
fn tell(clients: &mut [Client], except: Option<usize>, event: Event) {
    for (at, client) in clients.iter_mut().enumerate() {
        if Some(at) != except && client.version.is_some() && !client.gone {
            client.send(&Frame::new(Type::Event, 0, event.write()));
        }
    }
}

/// Take one packet of the client at `at`. Gives the correlation of the
/// request when the client asked to close and may.
fn take(
    desk: &mut Desk,
    clients: &mut [Client],
    at: usize,
    owner: u32,
    packet: &[u8],
) -> Option<u64> {
    let count = clients.len() as u64;
    let client = &mut clients[at];
    let frame = match Frame::from_bytes(packet) {
        Ok(frame) => frame,
        Err(error) => {
            client.fault(0, "bad_frame", &error.to_string());
            client.gone = true;
            return None;
        }
    };
    let correlation = frame.correlation;
    match (frame.kind, client.version) {
        (Type::Hello, None) => {
            let mine = Hello::of("session");
            let agreed = Hello::read(&frame.body).map(|theirs| mine.agree(&theirs));
            match agreed {
                Ok(Some(version)) => {
                    client.version = Some(version);
                    let answer = Hello {
                        lowest: version,
                        highest: version,
                        ..mine
                    };
                    client.send(&Frame::new(Type::Hello, correlation, answer.write()));
                }
                Ok(None) => {
                    client.fault(
                        correlation,
                        "version",
                        "no version of the protocol in common",
                    );
                    client.gone = true;
                }
                Err(error) => {
                    client.fault(correlation, "bad_frame", &error.to_string());
                    client.gone = true;
                }
            }
        }
        (Type::Hello, Some(_)) => client.fault(correlation, "bad_request", "hello said twice"),
        (_, None) => {
            client.fault(correlation, "no_hello", "the first frame is a hello");
            client.gone = true;
        }
        (Type::Request, Some(_)) => match Request::read(&frame.body) {
            Ok(Request::Command(mut envelope)) => {
                // Who asks is who the kernel says is there, whatever
                // the envelope said.
                envelope.author = Author::User(client.user);
                let reply: Reply = desk.command(*envelope);
                client.send(&Frame::new(Type::Response, correlation, reply.write()));
            }
            Ok(Request::Status) => {
                let status = desk.status(count);
                client.send(&Frame::new(Type::Response, correlation, status.write()));
            }
            Ok(Request::Project) => {
                let body = wire::write_project(desk.revision(), &desk.project().to_bytes());
                for frame in Frame::split(Type::Response, correlation, &body) {
                    client.send(&frame);
                }
            }
            Ok(Request::Close) => {
                if client.user == owner || client.user == 0 {
                    return Some(correlation);
                }
                client.fault(
                    correlation,
                    "not_allowed",
                    "only the user of the session closes it",
                );
            }
            Err(error) => client.fault(correlation, "bad_request", &error.to_string()),
        },
        // Nothing of the session takes long enough to be given up.
        (Type::Cancel, Some(_)) => {}
        (Type::Response | Type::Event | Type::Error, Some(_)) => {
            client.fault(correlation, "bad_request", "not a frame a client sends");
        }
    }
    None
}

/// The user a socket file belongs to: the user of the process that made
/// it.
///
/// # Errors
///
/// The error of the kernel.
pub fn owner_of(path: &Path) -> io::Result<u32> {
    Ok(fs::metadata(path)?.uid())
}
