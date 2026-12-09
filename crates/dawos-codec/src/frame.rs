//! The frame of the control plane: what goes in one packet of a socket
//! between two processes of dawOS (specification 2.3).
//!
//! ```text
//! offset  size  field
//! 0       4     "DWIP"
//! 4       1     major version of the protocol
//! 5       1     type: 1 HELLO, 2 REQ, 3 RES, 4 EVT, 5 ERR, 6 CANCEL
//! 6       2     flags, little endian
//! 8       8     correlation, little endian: chosen by who asks, said
//!               again by who answers
//! 16      ..    the body: one CBOR item
//! ```
//!
//! A frame is at most [`FRAME_BYTES_MAX`] bytes. An answer longer than
//! that goes in several frames, all but the last with the flag
//! [`MORE`]: their bodies, one after the other, are the item.

/// The four bytes a frame begins with.
pub const MAGIC: [u8; 4] = *b"DWIP";

/// The major version of the protocol this program speaks.
pub const MAJOR: u8 = 1;

/// The bytes before the body.
pub const HEADER_BYTES: usize = 16;

/// The most bytes of a frame, header and body.
pub const FRAME_BYTES_MAX: usize = 64 << 10;

/// The most bytes of the body of a frame.
pub const BODY_BYTES_MAX: usize = FRAME_BYTES_MAX - HEADER_BYTES;

/// Flag, bit 0: descriptors are attached (`SCM_RIGHTS`). Not used yet.
pub const ATTACHED: u16 = 1 << 0;

/// Flag, bit 1: the body is in the first descriptor attached. Not used
/// yet.
pub const BODY_ATTACHED: u16 = 1 << 1;

/// Flag, bit 2: the body goes on in the next frame of the same
/// correlation.
pub const MORE: u16 = 1 << 2;

/// What a frame is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Type {
    /// Who one is and which versions one speaks: the first frame of
    /// each side.
    Hello = 1,
    /// A request.
    Request = 2,
    /// The answer to a request.
    Response = 3,
    /// Something that happened, told to who did not ask.
    Event = 4,
    /// The request could not be understood or served.
    Error = 5,
    /// Give up the request of this correlation.
    Cancel = 6,
}

impl Type {
    const fn of(byte: u8) -> Option<Self> {
        Some(match byte {
            1 => Self::Hello,
            2 => Self::Request,
            3 => Self::Response,
            4 => Self::Event,
            5 => Self::Error,
            6 => Self::Cancel,
            _ => return None,
        })
    }
}

/// Why bytes are not a frame.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FrameError {
    /// Fewer bytes than a header.
    Short,
    /// They do not begin with "DWIP".
    Magic,
    /// A major version this program does not speak.
    Version(u8),
    /// A type this program does not know.
    Type(u8),
    /// More bytes than a frame may have.
    Long,
}

impl std::fmt::Display for FrameError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Short => write!(f, "fewer bytes than the header of a frame"),
            Self::Magic => write!(f, "not a frame of dawOS"),
            Self::Version(major) => write!(f, "a frame of major version {major}"),
            Self::Type(kind) => write!(f, "a frame of type {kind}"),
            Self::Long => write!(f, "more bytes than a frame may have"),
        }
    }
}

impl std::error::Error for FrameError {}

/// One frame.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    /// What it is.
    pub kind: Type,
    /// Its flags.
    pub flags: u16,
    /// The number that ties an answer to its request.
    pub correlation: u64,
    /// Its body.
    pub body: Vec<u8>,
}

impl Frame {
    /// A frame without flags.
    #[must_use]
    pub const fn new(kind: Type, correlation: u64, body: Vec<u8>) -> Self {
        Self {
            kind,
            flags: 0,
            correlation,
            body,
        }
    }

    /// The bytes of the packet.
    ///
    /// # Errors
    ///
    /// [`FrameError::Long`] when the body is longer than
    /// [`BODY_BYTES_MAX`].
    pub fn to_bytes(&self) -> Result<Vec<u8>, FrameError> {
        if self.body.len() > BODY_BYTES_MAX {
            return Err(FrameError::Long);
        }
        let mut bytes = Vec::with_capacity(HEADER_BYTES + self.body.len());
        bytes.extend_from_slice(&MAGIC);
        bytes.push(MAJOR);
        bytes.push(self.kind as u8);
        bytes.extend_from_slice(&self.flags.to_le_bytes());
        bytes.extend_from_slice(&self.correlation.to_le_bytes());
        bytes.extend_from_slice(&self.body);
        Ok(bytes)
    }

    /// The frame a packet holds.
    ///
    /// # Errors
    ///
    /// A [`FrameError`].
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, FrameError> {
        if bytes.len() < HEADER_BYTES {
            return Err(FrameError::Short);
        }
        if bytes.len() > FRAME_BYTES_MAX {
            return Err(FrameError::Long);
        }
        if bytes[..4] != MAGIC {
            return Err(FrameError::Magic);
        }
        if bytes[4] != MAJOR {
            return Err(FrameError::Version(bytes[4]));
        }
        let kind = Type::of(bytes[5]).ok_or(FrameError::Type(bytes[5]))?;
        let mut correlation = [0_u8; 8];
        correlation.copy_from_slice(&bytes[8..16]);
        Ok(Self {
            kind,
            flags: u16::from_le_bytes([bytes[6], bytes[7]]),
            correlation: u64::from_le_bytes(correlation),
            body: bytes[HEADER_BYTES..].to_vec(),
        })
    }

    /// The frames that carry `body`, however long it is: one, or
    /// several with the flag [`MORE`] on all but the last.
    #[must_use]
    pub fn split(kind: Type, correlation: u64, body: &[u8]) -> Vec<Self> {
        if body.is_empty() {
            return vec![Self::new(kind, correlation, Vec::new())];
        }
        let pieces = body.len().div_ceil(BODY_BYTES_MAX);
        body.chunks(BODY_BYTES_MAX)
            .enumerate()
            .map(|(at, piece)| Self {
                kind,
                flags: if at + 1 < pieces { MORE } else { 0 },
                correlation,
                body: piece.to_vec(),
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_frame_comes_back_from_its_bytes() {
        let frame = Frame {
            kind: Type::Request,
            flags: MORE,
            correlation: 0x0102_0304_0506_0708,
            body: vec![0xa1, 0x01, 0x02],
        };
        let bytes = frame.to_bytes().expect("bytes");
        assert_eq!(&bytes[..6], b"DWIP\x01\x02");
        assert_eq!(bytes[6..8], [4, 0]);
        assert_eq!(bytes[8], 8);
        assert_eq!(bytes.len(), 19);
        assert_eq!(Frame::from_bytes(&bytes), Ok(frame));
    }

    #[test]
    fn what_is_not_a_frame_is_refused_with_its_reason() {
        let good = Frame::new(Type::Hello, 1, vec![0xa0])
            .to_bytes()
            .expect("bytes");
        assert_eq!(Frame::from_bytes(&good[..15]), Err(FrameError::Short));
        let mut other = good.clone();
        other[0] = b'X';
        assert_eq!(Frame::from_bytes(&other), Err(FrameError::Magic));
        let mut other = good.clone();
        other[4] = 2;
        assert_eq!(Frame::from_bytes(&other), Err(FrameError::Version(2)));
        let mut other = good;
        other[5] = 7;
        assert_eq!(Frame::from_bytes(&other), Err(FrameError::Type(7)));
        let long = vec![0_u8; FRAME_BYTES_MAX + 1];
        assert_eq!(Frame::from_bytes(&long), Err(FrameError::Long));
        let frame = Frame::new(Type::Response, 1, vec![0; BODY_BYTES_MAX + 1]);
        assert_eq!(frame.to_bytes(), Err(FrameError::Long));
    }

    #[test]
    fn a_long_body_goes_in_several_frames_and_comes_back_whole() {
        let body: Vec<u8> = (0..(BODY_BYTES_MAX * 2 + 100))
            .map(|at| (at % 251) as u8)
            .collect();
        let frames = Frame::split(Type::Response, 9, &body);
        assert_eq!(frames.len(), 3);
        assert_eq!(
            frames.iter().map(|frame| frame.flags).collect::<Vec<_>>(),
            [MORE, MORE, 0]
        );
        let mut whole = Vec::new();
        for frame in &frames {
            assert!(frame.to_bytes().expect("bytes").len() <= FRAME_BYTES_MAX);
            whole.extend_from_slice(&frame.body);
        }
        assert_eq!(whole, body);
        assert_eq!(Frame::split(Type::Response, 9, &[]).len(), 1);
        assert_eq!(
            Frame::split(Type::Response, 9, &body[..BODY_BYTES_MAX]).len(),
            1
        );
    }
}
