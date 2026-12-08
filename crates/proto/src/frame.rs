//! Frames: a `u32` little-endian payload length followed by a postcard payload.

use std::fmt;
use std::io::{self, Read, Write};

use serde::de::DeserializeOwned;
use serde::Serialize;

/// Largest frame accepted on a client connection.
pub const MAX_FRAME: u32 = 16 << 20;
/// Largest frame accepted during a takeover (serialized grids with scrollback).
pub const MAX_HANDOFF_FRAME: u32 = 512 << 20;

/// Any `FrameError` from reading leaves the stream at an unknown position (callers must close
/// the connection) except `Decode`: [`read_frame`] decodes only a payload it read whole, so
/// after a `Decode` error the next frame can still be read. A reader that may meet variants
/// appended after it was built reads with [`read_payload`] and skips what it cannot decode.
#[derive(Debug)]
pub enum FrameError {
    Io(io::Error),
    /// Clean end of stream at a frame boundary.
    Closed,
    /// Announced payload length over the reader's limit.
    TooLarge(u32),
    /// Postcard could not encode or decode the payload.
    Decode(String),
}

impl fmt::Display for FrameError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            FrameError::Io(e) => write!(f, "frame i/o: {e}"),
            FrameError::Closed => f.write_str("connection closed"),
            FrameError::TooLarge(n) => write!(f, "frame too large: {n} bytes"),
            FrameError::Decode(e) => write!(f, "frame encode/decode: {e}"),
        }
    }
}

impl std::error::Error for FrameError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            FrameError::Io(e) => Some(e),
            _ => None,
        }
    }
}

impl From<io::Error> for FrameError {
    fn from(e: io::Error) -> Self {
        FrameError::Io(e)
    }
}

/// Serialize `msg` into a complete frame (length prefix included).
pub fn encode_frame<T: Serialize>(msg: &T) -> Result<Vec<u8>, FrameError> {
    let mut buf =
        postcard::to_extend(msg, vec![0u8; 4]).map_err(|e| FrameError::Decode(e.to_string()))?;
    let len = buf.len() - 4;
    let len = u32::try_from(len).map_err(|_| FrameError::TooLarge(u32::MAX))?;
    buf[..4].copy_from_slice(&len.to_le_bytes());
    Ok(buf)
}

/// Decode a payload (without the length prefix). Bytes left over after the message are a
/// `Decode` error: a frame holds exactly one message.
pub fn decode_payload<T: DeserializeOwned>(payload: &[u8]) -> Result<T, FrameError> {
    let (msg, rest) =
        postcard::take_from_bytes(payload).map_err(|e| FrameError::Decode(e.to_string()))?;
    if !rest.is_empty() {
        return Err(FrameError::Decode(format!(
            "{} trailing bytes after message",
            rest.len()
        )));
    }
    Ok(msg)
}

/// Write one frame and flush.
pub fn write_frame<T: Serialize>(w: &mut impl Write, msg: &T) -> Result<(), FrameError> {
    let buf = encode_frame(msg)?;
    w.write_all(&buf)?;
    w.flush()?;
    Ok(())
}

/// Read one frame and decode it. EOF before any header byte is `Closed`; EOF inside a frame is
/// `Io(UnexpectedEof)`; a length over `max_len` is `TooLarge` (nothing is allocated). A
/// `Decode` error comes only after the whole payload was read: the stream is still framed.
pub fn read_frame<T: DeserializeOwned>(r: &mut impl Read, max_len: u32) -> Result<T, FrameError> {
    decode_payload(&read_payload(r, max_len)?)
}

/// Read one frame's payload, undecoded (errors as [`read_frame`], never `Decode`).
pub fn read_payload(r: &mut impl Read, max_len: u32) -> Result<Vec<u8>, FrameError> {
    let mut header = [0u8; 4];
    let mut got = 0;
    while got < header.len() {
        match r.read(&mut header[got..]) {
            Ok(0) if got == 0 => return Err(FrameError::Closed),
            Ok(0) => return Err(io::Error::from(io::ErrorKind::UnexpectedEof).into()),
            Ok(n) => got += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e.into()),
        }
    }
    let len = u32::from_le_bytes(header);
    if len > max_len {
        return Err(FrameError::TooLarge(len));
    }
    let mut payload = vec![0u8; len as usize];
    r.read_exact(&mut payload)?;
    Ok(payload)
}
