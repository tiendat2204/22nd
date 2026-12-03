//! SCM_RIGHTS file descriptor passing over a Unix stream, for handing PTY masters to a new
//! daemon. Frames use the proto layout (u32 little-endian length, then the payload); the fds
//! ride on the first `sendmsg` of a frame.

use std::io;
use std::os::fd::{AsRawFd, BorrowedFd, FromRawFd, OwnedFd, RawFd};
use std::os::unix::net::UnixStream;
use std::time::Instant;

/// Most descriptors one frame can carry.
pub const MAX_FDS: usize = 253;

const FD_SIZE: usize = std::mem::size_of::<RawFd>();

/// Control buffer for up to `MAX_FDS` descriptors, aligned for `cmsghdr`.
fn control_buf() -> Vec<u64> {
    // SAFETY: CMSG_SPACE is pure arithmetic.
    let space = unsafe { libc::CMSG_SPACE((MAX_FDS * FD_SIZE) as u32) } as usize;
    vec![0u64; space.div_ceil(8)]
}

/// While alive, `sock` is non-blocking (when `deadline` is set), so [`wait`] is what blocks,
/// and only until the deadline. `MSG_DONTWAIT` is not enough: macOS still blocks in `sendmsg`
/// on a Unix stream whose buffer is full. The flag lives on the open file description, so
/// nothing else may use a copy of `sock` meanwhile; the previous flags come back on drop.
struct NonBlocking<'a> {
    sock: &'a UnixStream,
    old_flags: Option<libc::c_int>,
}

impl<'a> NonBlocking<'a> {
    fn set(sock: &'a UnixStream, deadline: Option<Instant>) -> io::Result<Self> {
        let mut guard = NonBlocking {
            sock,
            old_flags: None,
        };
        if deadline.is_some() {
            // SAFETY: fcntl on a valid descriptor.
            let flags = unsafe { libc::fcntl(sock.as_raw_fd(), libc::F_GETFL) };
            if flags < 0 {
                return Err(io::Error::last_os_error());
            }
            if flags & libc::O_NONBLOCK == 0 {
                // SAFETY: as above.
                if unsafe { libc::fcntl(sock.as_raw_fd(), libc::F_SETFL, flags | libc::O_NONBLOCK) }
                    < 0
                {
                    return Err(io::Error::last_os_error());
                }
                guard.old_flags = Some(flags);
            }
        }
        Ok(guard)
    }
}

impl Drop for NonBlocking<'_> {
    fn drop(&mut self) {
        if let Some(flags) = self.old_flags {
            // SAFETY: fcntl on a valid descriptor.
            unsafe { libc::fcntl(self.sock.as_raw_fd(), libc::F_SETFL, flags) };
        }
    }
}

/// Wait for `events` on `sock`; `TimedOut` once `deadline` has passed.
fn wait(sock: &UnixStream, events: libc::c_short, deadline: Option<Instant>) -> io::Result<()> {
    loop {
        let ms = match deadline {
            None => -1,
            Some(d) => {
                let left = d.saturating_duration_since(Instant::now());
                if left.is_zero() {
                    return Err(io::ErrorKind::TimedOut.into());
                }
                // Round up, so a wait never ends just short of the deadline and spins.
                i32::try_from(left.as_millis() + 1).unwrap_or(i32::MAX)
            }
        };
        let mut p = libc::pollfd {
            fd: sock.as_raw_fd(),
            events,
            revents: 0,
        };
        // SAFETY: one valid pollfd.
        let n = unsafe { libc::poll(&mut p, 1, ms) };
        if n > 0 {
            return Ok(());
        }
        if n < 0 {
            let e = io::Error::last_os_error();
            if e.kind() != io::ErrorKind::Interrupted {
                return Err(e);
            }
        }
    }
}

/// Send `frame` (from `encode_frame`, length prefix included) with `fds` attached via
/// `SCM_RIGHTS` to its first `sendmsg`. Blocks until the whole frame is written, or fails with
/// `TimedOut` once `deadline` has passed (part of the frame may then have been sent: the
/// stream is out of sync).
pub fn send_with_fds(
    sock: &UnixStream,
    frame: &[u8],
    fds: &[BorrowedFd<'_>],
    deadline: Option<Instant>,
) -> io::Result<()> {
    if fds.len() > MAX_FDS {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("at most {MAX_FDS} fds per frame"),
        ));
    }
    if frame.is_empty() && !fds.is_empty() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "fds need at least one byte to ride on",
        ));
    }
    let _nb = NonBlocking::set(sock, deadline)?;
    let mut control = control_buf();
    let mut off = 0;
    let mut pending_fds = !fds.is_empty();
    while off < frame.len() {
        let mut iov = libc::iovec {
            iov_base: frame[off..].as_ptr() as *mut libc::c_void,
            iov_len: frame.len() - off,
        };
        // SAFETY: msghdr is plain data; zeroed is a valid empty header.
        let mut msg: libc::msghdr = unsafe { std::mem::zeroed() };
        msg.msg_iov = &mut iov;
        msg.msg_iovlen = 1;
        if pending_fds {
            let data_len = (fds.len() * FD_SIZE) as u32;
            // SAFETY: `control` holds CMSG_SPACE(MAX_FDS fds) bytes, enough for one header
            // with `fds.len()` descriptors; CMSG_FIRSTHDR is non-null for that length.
            unsafe {
                msg.msg_control = control.as_mut_ptr().cast();
                msg.msg_controllen = libc::CMSG_SPACE(data_len) as _;
                let cmsg = libc::CMSG_FIRSTHDR(&msg);
                (*cmsg).cmsg_level = libc::SOL_SOCKET;
                (*cmsg).cmsg_type = libc::SCM_RIGHTS;
                (*cmsg).cmsg_len = libc::CMSG_LEN(data_len) as _;
                let data = libc::CMSG_DATA(cmsg).cast::<RawFd>();
                for (i, fd) in fds.iter().enumerate() {
                    data.add(i).write_unaligned(fd.as_raw_fd());
                }
            }
        }
        // SAFETY: `msg` points at live buffers for the duration of the call.
        let n = unsafe { libc::sendmsg(sock.as_raw_fd(), &msg, 0) };
        if n < 0 {
            let e = io::Error::last_os_error();
            match e.kind() {
                io::ErrorKind::Interrupted => continue,
                io::ErrorKind::WouldBlock => {
                    wait(sock, libc::POLLOUT, deadline)?;
                    continue;
                }
                _ => return Err(e),
            }
        }
        if n == 0 {
            return Err(io::ErrorKind::WriteZero.into());
        }
        pending_fds = false;
        off += n as usize;
    }
    Ok(())
}

/// Reads exactly `buf.len()` bytes, collecting any descriptors that arrive into `fds`.
fn recv_exact(
    sock: &UnixStream,
    buf: &mut [u8],
    fds: &mut Vec<OwnedFd>,
    deadline: Option<Instant>,
) -> io::Result<()> {
    let mut control = control_buf();
    let mut off = 0;
    while off < buf.len() {
        let mut iov = libc::iovec {
            iov_base: buf[off..].as_mut_ptr().cast(),
            iov_len: buf.len() - off,
        };
        // SAFETY: msghdr is plain data; zeroed is a valid empty header.
        let mut msg: libc::msghdr = unsafe { std::mem::zeroed() };
        msg.msg_iov = &mut iov;
        msg.msg_iovlen = 1;
        msg.msg_control = control.as_mut_ptr().cast();
        msg.msg_controllen = (control.len() * 8) as _;
        // SAFETY: `msg` points at live, writable buffers for the duration of the call.
        let n = unsafe { libc::recvmsg(sock.as_raw_fd(), &mut msg, 0) };
        if n < 0 {
            let e = io::Error::last_os_error();
            match e.kind() {
                io::ErrorKind::Interrupted => continue,
                io::ErrorKind::WouldBlock => {
                    wait(sock, libc::POLLIN, deadline)?;
                    continue;
                }
                _ => return Err(e),
            }
        }
        // Take ownership of every received descriptor first, so none leaks on any error below.
        // SAFETY: the kernel filled `msg_controllen` bytes of `control` with cmsg records;
        // the CMSG_* walk stays inside them.
        unsafe {
            let mut cmsg = libc::CMSG_FIRSTHDR(&msg);
            while !cmsg.is_null() {
                if (*cmsg).cmsg_level == libc::SOL_SOCKET && (*cmsg).cmsg_type == libc::SCM_RIGHTS {
                    let data = libc::CMSG_DATA(cmsg).cast::<RawFd>();
                    let header = data.cast::<u8>().offset_from(cmsg.cast::<u8>()) as usize;
                    let count = ((*cmsg).cmsg_len as usize).saturating_sub(header) / FD_SIZE;
                    for i in 0..count {
                        let fd = OwnedFd::from_raw_fd(data.add(i).read_unaligned());
                        // macOS has no MSG_CMSG_CLOEXEC; set it right away.
                        let flags = libc::fcntl(fd.as_raw_fd(), libc::F_GETFD);
                        if flags >= 0 {
                            libc::fcntl(fd.as_raw_fd(), libc::F_SETFD, flags | libc::FD_CLOEXEC);
                        }
                        fds.push(fd);
                    }
                }
                cmsg = libc::CMSG_NXTHDR(&msg, cmsg);
            }
        }
        if msg.msg_flags & libc::MSG_CTRUNC != 0 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "fd control message truncated",
            ));
        }
        if n == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        off += n as usize;
    }
    Ok(())
}

/// Receive one frame: returns the payload (without the length prefix) and the descriptors
/// sent with it, each with `FD_CLOEXEC` set. A length over `max_len` is `InvalidData` (the
/// payload is not read; the stream is then out of sync and should be dropped). EOF at any
/// point is `UnexpectedEof`; not having the whole frame by `deadline` is `TimedOut` (the
/// stream is then out of sync).
pub fn recv_with_fds(
    sock: &UnixStream,
    max_len: u32,
    deadline: Option<Instant>,
) -> io::Result<(Vec<u8>, Vec<OwnedFd>)> {
    let _nb = NonBlocking::set(sock, deadline)?;
    let mut fds = Vec::new();
    let mut header = [0u8; 4];
    recv_exact(sock, &mut header, &mut fds, deadline)?;
    let len = u32::from_le_bytes(header);
    if len > max_len {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("frame of {len} bytes is over the {max_len}-byte limit"),
        ));
    }
    let mut payload = vec![0u8; len as usize];
    recv_exact(sock, &mut payload, &mut fds, deadline)?;
    Ok((payload, fds))
}
