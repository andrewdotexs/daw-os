//! Sockets that carry whole packets between the processes of dawOS
//! (`SOCK_SEQPACKET` of the Unix family): the control plane.
//!
//! Not for a live thread: these calls enter the kernel and may wait.
//! A packet arrives whole or not at all, in the order it was sent, and
//! the kernel says who is at the other end.

use std::io;
use std::os::fd::{AsRawFd, OwnedFd};
use std::path::Path;

use crate::sys;

/// A socket that listens at a path.
#[derive(Debug)]
pub struct Listener(OwnedFd);

/// One end of a connection.
#[derive(Debug)]
pub struct Connection(OwnedFd);

impl Listener {
    /// Listen at `path`, which must not be there. `waiting` is how
    /// many connections may wait to be taken.
    ///
    /// # Errors
    ///
    /// The error of the kernel: `AddrInUse` when the path is there.
    pub fn at(path: &Path, waiting: i32) -> io::Result<Self> {
        sys::packet_listen(path, waiting).map(Self)
    }

    /// The next connection that waits, or `None`: never waits itself.
    ///
    /// # Errors
    ///
    /// The error of the kernel.
    pub fn accept(&self) -> io::Result<Option<Connection>> {
        Ok(sys::packet_accept(self.0.as_raw_fd())?.map(Connection))
    }
}

impl Connection {
    /// Connect to who listens at `path`.
    ///
    /// # Errors
    ///
    /// The error of the kernel: `NotFound`, `ConnectionRefused`.
    pub fn to(path: &Path) -> io::Result<Self> {
        sys::packet_connect(path).map(Self)
    }

    /// Send one packet, waiting for room if there is none.
    ///
    /// # Errors
    ///
    /// The error of the kernel: `BrokenPipe` when the peer went away.
    pub fn send(&self, bytes: &[u8]) -> io::Result<()> {
        sys::packet_send(self.0.as_raw_fd(), bytes, true)
    }

    /// Send one packet if there is room for it now: `WouldBlock` if
    /// not. For who serves many and waits for none.
    ///
    /// # Errors
    ///
    /// The error of the kernel.
    pub fn send_now(&self, bytes: &[u8]) -> io::Result<()> {
        sys::packet_send(self.0.as_raw_fd(), bytes, false)
    }

    /// Wait for one packet: its length in `buffer`, zero when the peer
    /// closed.
    ///
    /// # Errors
    ///
    /// The error of the kernel; `InvalidData` for a packet longer than
    /// `buffer`, which is lost.
    pub fn receive(&self, buffer: &mut [u8]) -> io::Result<usize> {
        sys::packet_receive(self.0.as_raw_fd(), buffer, true)
    }

    /// As [`Connection::receive`], without waiting: `WouldBlock` when
    /// there is no packet.
    ///
    /// # Errors
    ///
    /// As [`Connection::receive`].
    pub fn receive_now(&self, buffer: &mut [u8]) -> io::Result<usize> {
        sys::packet_receive(self.0.as_raw_fd(), buffer, false)
    }

    /// The user of the process at the other end, as the kernel
    /// recorded it when the connection was made.
    ///
    /// # Errors
    ///
    /// The error of the kernel.
    pub fn peer_user(&self) -> io::Result<u32> {
        sys::peer_user(self.0.as_raw_fd())
    }
}

/// Wait until the listener or one of the connections has something to
/// read, for at most `timeout_ms`. Returns whether the listener has,
/// and fills `ready` for the connections, in order. Nothing is ready
/// when the time ran out or a signal came.
///
/// # Errors
///
/// The error of the kernel.
pub fn wait(
    listener: &Listener,
    connections: &[&Connection],
    ready: &mut Vec<bool>,
    timeout_ms: u32,
) -> io::Result<bool> {
    let mut sockets = vec![listener.0.as_raw_fd()];
    sockets.extend(connections.iter().map(|one| one.0.as_raw_fd()));
    let mut all = vec![false; sockets.len()];
    sys::wait_any_readable(
        &sockets,
        &mut all,
        i32::try_from(timeout_ms).unwrap_or(i32::MAX),
    )?;
    ready.clear();
    ready.extend_from_slice(&all[1..]);
    Ok(all[0])
}

/// From now on SIGTERM and SIGINT do not end the process: they are
/// remembered, and [`end_asked`] tells. A wait is cut short by them.
///
/// # Errors
///
/// The error of the kernel.
pub fn watch_end() -> io::Result<()> {
    sys::watch_end()
}

/// Whether the process was asked to end since [`watch_end`].
#[must_use]
pub fn end_asked() -> bool {
    sys::end_asked()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn path(name: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!("dawos-rt-{name}-{}.sock", std::process::id()))
    }

    #[test]
    fn packets_arrive_whole_in_order_and_the_kernel_says_who_sent_them() {
        let path = path("packets");
        let listener = Listener::at(&path, 4).expect("a listener");
        assert!(listener.accept().expect("an answer").is_none());
        let client = Connection::to(&path).expect("connected");
        let mut ready = Vec::new();
        assert!(wait(&listener, &[], &mut ready, 1000).expect("waited"));
        let served = listener.accept().expect("an answer").expect("a connection");
        // Who is at the other end: this very process.
        let me = std::fs::metadata("/proc/self")
            .map(|found| std::os::unix::fs::MetadataExt::uid(&found))
            .expect("the user of this process");
        assert_eq!(served.peer_user().expect("a user"), me);

        client.send(b"one").expect("sent");
        client.send(&[7_u8; 60_000]).expect("sent");
        client.send(b"").expect("sent");
        let mut buffer = vec![0_u8; 65_536];
        assert!(!wait(&listener, &[&served], &mut ready, 1000).expect("waited"));
        assert_eq!(ready, [true]);
        assert_eq!(served.receive(&mut buffer).expect("a packet"), 3);
        assert_eq!(&buffer[..3], b"one");
        assert_eq!(served.receive(&mut buffer).expect("a packet"), 60_000);
        // An empty packet cannot be told from the end: none is sent by
        // the protocol, whose frames have a header.
        assert_eq!(served.receive(&mut buffer).expect("a packet"), 0);
        assert_eq!(
            served
                .receive_now(&mut buffer)
                .map_err(|error| error.kind()),
            Err(io::ErrorKind::WouldBlock)
        );

        // A packet longer than the buffer is refused, not cut.
        client.send(&[1_u8; 100]).expect("sent");
        let mut small = [0_u8; 10];
        assert_eq!(
            served.receive(&mut small).map_err(|error| error.kind()),
            Err(io::ErrorKind::InvalidData)
        );

        // The peer goes away: the end is read, and a send is an error,
        // not a signal that ends the process.
        drop(client);
        assert_eq!(served.receive(&mut buffer).expect("the end"), 0);
        assert!(served.send(b"late").is_err());
        std::fs::remove_file(&path).expect("removed");
    }

    #[test]
    fn a_path_in_use_or_absent_is_refused() {
        let path = path("in-use");
        assert_eq!(
            Connection::to(&path).map_err(|error| error.kind()).err(),
            Some(io::ErrorKind::NotFound)
        );
        let _listener = Listener::at(&path, 1).expect("a listener");
        assert_eq!(
            Listener::at(&path, 1).map_err(|error| error.kind()).err(),
            Some(io::ErrorKind::AddrInUse)
        );
        std::fs::remove_file(&path).expect("removed");
    }
}
