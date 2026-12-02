//! One client connection: handshake, then a reader (the connection thread).

use std::os::unix::net::UnixStream;
use std::time::Duration;

use twenty2nd_proto::frame::{read_frame, write_frame, FrameError, MAX_FRAME};
use twenty2nd_proto::{ClientMsg, DaemonMsg, PROTOCOL_VERSION};

/// A peer must send `Hello` this soon after connecting.
const HELLO_TIMEOUT: Duration = Duration::from_secs(5);

fn reject(stream: &mut UnixStream, message: String) {
    let _ = write_frame(stream, &DaemonMsg::Error { req: None, message });
}

/// Read `Hello` and answer `Welcome`; `false` (after an `Error`) when the peer is not a
/// compatible client.
fn handshake(stream: &mut UnixStream, build: &str) -> Result<bool, FrameError> {
    stream.set_read_timeout(Some(HELLO_TIMEOUT))?;
    let first: ClientMsg = read_frame(stream, MAX_FRAME)?;
    match first {
        ClientMsg::Hello { protocol, .. } if protocol == PROTOCOL_VERSION => {}
        ClientMsg::Hello { protocol, .. } => {
            reject(
                stream,
                format!("protocol mismatch: daemon {PROTOCOL_VERSION}, client {protocol}"),
            );
            return Ok(false);
        }
        ClientMsg::Takeover { .. } => {
            reject(stream, "takeover is not supported by this daemon".into());
            return Ok(false);
        }
        _ => {
            reject(stream, "expected Hello".into());
            return Ok(false);
        }
    }
    stream.set_read_timeout(None)?;
    write_frame(
        stream,
        &DaemonMsg::Welcome {
            protocol: PROTOCOL_VERSION,
            build: build.to_owned(),
            pid: std::process::id(),
        },
    )?;
    Ok(true)
}

/// Serve one connection until the peer goes away.
pub fn serve(mut stream: UnixStream, build: &str) {
    if !matches!(handshake(&mut stream, build), Ok(true)) {
        return;
    }
    while read_frame::<ClientMsg>(&mut stream, MAX_FRAME).is_ok() {}
}
