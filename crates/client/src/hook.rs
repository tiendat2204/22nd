//! Send one agent hook report to the daemon (`ClientMsg::HookReport`), for `22nd-daemon hook`.
//!
//! The hook runs inside the agent's hook machinery, so it must never hang the agent: the
//! whole send (connect and write) is bounded by a deadline of at most [`MAX_TIMEOUT`], no reply
//! is awaited, and errors are returned, never printed.

use std::io::{self, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::time::{Duration, Instant};

use anyhow::{anyhow, Context};
use twenty2nd_proto::frame::encode_frame;
use twenty2nd_proto::hook::MAX_HOOK_REPORT;
use twenty2nd_proto::{ClientMsg, HookReportBody, HookToken};

/// The longest a send may take, whatever `timeout` the caller asks for.
pub const MAX_TIMEOUT: Duration = Duration::from_secs(1);

/// Connect to `socket_path`, send one `HookReport { token, report }` frame and close. Returns
/// within `min(timeout, MAX_TIMEOUT)` (plus scheduling slack): a daemon that is down, busy or
/// not reading is an error, not a wait. `report` is the OSC 7501 body (the text after
/// `7501;`); over [`MAX_HOOK_REPORT`] bytes it is refused before connecting.
pub fn send_report(
    socket_path: &Path,
    token: &HookToken,
    report: &str,
    timeout: Duration,
) -> anyhow::Result<()> {
    let deadline = Instant::now() + timeout.min(MAX_TIMEOUT);
    let report = HookReportBody::new(report)
        .ok_or_else(|| anyhow!("hook report over {MAX_HOOK_REPORT} bytes"))?;
    let frame = encode_frame(&ClientMsg::HookReport {
        token: *token,
        report,
    })
    .map_err(|e| anyhow!("{e}"))?;
    let mut stream = connect_by(socket_path, deadline).context("connect to the daemon")?;
    write_by(&mut stream, &frame, deadline).context("send the hook report")?;
    Ok(())
}

fn timed_out() -> io::Error {
    io::Error::new(io::ErrorKind::TimedOut, "hook report deadline passed")
}

/// Wait until `fd` is writable or `deadline` passes.
fn wait_writable(fd: RawFd, deadline: Instant) -> io::Result<()> {
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(timed_out());
        }
        // Round up so a sub-millisecond remainder still waits.
        let ms = i32::try_from(left.as_millis() + 1).unwrap_or(i32::MAX);
        let mut pfd = libc::pollfd {
            fd,
            events: libc::POLLOUT,
            revents: 0,
        };
        // SAFETY: one valid pollfd for the duration of the call.
        let rc = unsafe { libc::poll(&mut pfd, 1, ms) };
        match rc {
            0 => continue,
            n if n > 0 => return Ok(()),
            _ => {
                let e = io::Error::last_os_error();
                if e.kind() != io::ErrorKind::Interrupted {
                    return Err(e);
                }
            }
        }
    }
}

/// A non-blocking connection to `path`, connected before `deadline`.
fn connect_by(path: &Path, deadline: Instant) -> io::Result<UnixStream> {
    // SAFETY: zeroed sockaddr_un is a valid (empty) address.
    let mut addr: libc::sockaddr_un = unsafe { std::mem::zeroed() };
    let bytes = path.as_os_str().as_bytes();
    if bytes.is_empty() || bytes.len() >= addr.sun_path.len() || bytes.contains(&0) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "bad socket path",
        ));
    }
    addr.sun_family = libc::AF_UNIX as libc::sa_family_t;
    for (dst, src) in addr.sun_path.iter_mut().zip(bytes) {
        *dst = *src as libc::c_char;
    }
    // SAFETY: plain syscall.
    let raw = unsafe { libc::socket(libc::AF_UNIX, libc::SOCK_STREAM, 0) };
    if raw < 0 {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `raw` is a fresh fd we own.
    let fd = unsafe { OwnedFd::from_raw_fd(raw) };
    // SAFETY: fcntl on our own fd.
    unsafe {
        if libc::fcntl(raw, libc::F_SETFD, libc::FD_CLOEXEC) < 0
            || libc::fcntl(raw, libc::F_SETFL, libc::O_NONBLOCK) < 0
        {
            return Err(io::Error::last_os_error());
        }
    }
    #[cfg(target_vendor = "apple")]
    {
        // A daemon that closes early must give an EPIPE error, not a SIGPIPE.
        let on: libc::c_int = 1;
        // SAFETY: setsockopt with a valid c_int.
        let rc = unsafe {
            libc::setsockopt(
                raw,
                libc::SOL_SOCKET,
                libc::SO_NOSIGPIPE,
                (&on as *const libc::c_int).cast(),
                std::mem::size_of::<libc::c_int>() as libc::socklen_t,
            )
        };
        if rc < 0 {
            return Err(io::Error::last_os_error());
        }
    }
    let len = std::mem::size_of::<libc::sockaddr_un>() as libc::socklen_t;
    // SAFETY: `addr` is a valid sockaddr_un of `len` bytes.
    let rc = unsafe { libc::connect(raw, (&addr as *const libc::sockaddr_un).cast(), len) };
    if rc < 0 {
        let e = io::Error::last_os_error();
        match e.raw_os_error() {
            Some(libc::EINPROGRESS) | Some(libc::EINTR) => {
                wait_writable(raw, deadline)?;
                let mut err: libc::c_int = 0;
                let mut err_len = std::mem::size_of::<libc::c_int>() as libc::socklen_t;
                // SAFETY: getsockopt into a valid c_int.
                let rc = unsafe {
                    libc::getsockopt(
                        raw,
                        libc::SOL_SOCKET,
                        libc::SO_ERROR,
                        (&mut err as *mut libc::c_int).cast(),
                        &mut err_len,
                    )
                };
                if rc < 0 {
                    return Err(io::Error::last_os_error());
                }
                if err != 0 {
                    return Err(io::Error::from_raw_os_error(err));
                }
            }
            // Refused, missing, or a full backlog (EAGAIN): the daemon is down or busy.
            _ => return Err(e),
        }
    }
    Ok(UnixStream::from(fd))
}

/// Write all of `buf` to a non-blocking stream before `deadline`.
fn write_by(stream: &mut UnixStream, mut buf: &[u8], deadline: Instant) -> io::Result<()> {
    while !buf.is_empty() {
        match stream.write(buf) {
            Ok(0) => return Err(io::Error::from(io::ErrorKind::WriteZero)),
            Ok(n) => buf = &buf[n..],
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                wait_writable(stream.as_raw_fd(), deadline)?
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
        if Instant::now() >= deadline && !buf.is_empty() {
            return Err(timed_out());
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::io::Read;
    use std::os::unix::net::UnixListener;

    use twenty2nd_proto::frame::{read_frame, MAX_FRAME};

    use super::*;

    /// A private temp dir under `/tmp` (short socket paths), removed on drop.
    struct Tmp(std::path::PathBuf);

    impl Tmp {
        fn path(&self) -> &Path {
            &self.0
        }
    }

    impl Drop for Tmp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn tmp() -> Tmp {
        use std::sync::atomic::{AtomicU32, Ordering};
        static N: AtomicU32 = AtomicU32::new(0);
        let dir = Path::new("/tmp").join(format!(
            "22nd-hook-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir(&dir).expect("tempdir");
        Tmp(dir)
    }

    const TOKEN: HookToken = HookToken::from_bytes([0x5a; 16]);

    #[test]
    fn sends_one_hook_report_frame_and_closes() {
        let dir = tmp();
        let sock = dir.path().join("s");
        let listener = UnixListener::bind(&sock).unwrap();
        send_report(&sock, &TOKEN, "state=working:app=claude", MAX_TIMEOUT).unwrap();
        let (mut conn, _) = listener.accept().unwrap();
        match read_frame::<ClientMsg>(&mut conn, MAX_FRAME).unwrap() {
            ClientMsg::HookReport { token, report } => {
                assert_eq!(token, TOKEN);
                assert_eq!(report.as_str(), "state=working:app=claude");
            }
            other => panic!("{other:?}"),
        }
        let mut rest = Vec::new();
        conn.read_to_end(&mut rest).unwrap();
        assert!(rest.is_empty(), "exactly one frame");
    }

    #[test]
    fn missing_socket_is_an_error_at_once() {
        let dir = tmp();
        let start = Instant::now();
        assert!(send_report(&dir.path().join("none"), &TOKEN, "state=done", MAX_TIMEOUT).is_err());
        assert!(start.elapsed() < Duration::from_millis(500));
    }

    #[test]
    fn oversized_report_is_refused_before_connecting() {
        let dir = tmp();
        let sock = dir.path().join("s");
        let listener = UnixListener::bind(&sock).unwrap();
        listener.set_nonblocking(true).unwrap();
        let big = "a".repeat(MAX_HOOK_REPORT + 1);
        let err = send_report(&sock, &TOKEN, &big, MAX_TIMEOUT).unwrap_err();
        assert!(format!("{err:#}").contains("4096"), "{err:#}");
        assert_eq!(
            listener.accept().unwrap_err().kind(),
            io::ErrorKind::WouldBlock,
            "nothing connected"
        );
        send_report(&sock, &TOKEN, &"a".repeat(MAX_HOOK_REPORT), MAX_TIMEOUT).unwrap();
    }

    /// A listener that never accepts or reads: the report still returns within the bound
    /// (it fits the socket buffer, so it succeeds), even when asked for a longer timeout.
    #[test]
    fn never_reading_daemon_returns_within_bound() {
        let dir = tmp();
        let sock = dir.path().join("s");
        let _listener = UnixListener::bind(&sock).unwrap();
        let start = Instant::now();
        let _ = send_report(
            &sock,
            &TOKEN,
            &"a".repeat(MAX_HOOK_REPORT),
            Duration::from_secs(30),
        );
        assert!(start.elapsed() < MAX_TIMEOUT + Duration::from_millis(250));
    }

    /// The write path itself gives up at the deadline when the peer never reads and the
    /// buffers fill (a payload far larger than any socket buffer).
    #[test]
    fn write_to_a_peer_that_never_reads_times_out() {
        let dir = tmp();
        let sock = dir.path().join("s");
        let _listener = UnixListener::bind(&sock).unwrap();
        let bound = Duration::from_millis(200);
        let start = Instant::now();
        let mut stream = connect_by(&sock, start + bound).unwrap();
        let err = write_by(&mut stream, &vec![0u8; 8 << 20], start + bound).unwrap_err();
        let took = start.elapsed();
        assert_eq!(err.kind(), io::ErrorKind::TimedOut, "{err}");
        assert!(took >= bound, "{took:?}");
        assert!(took < bound + Duration::from_millis(250), "{took:?}");
    }
}
