use std::io::{ErrorKind, Read, Write};
use std::os::fd::{AsFd, AsRawFd};
use std::os::unix::net::UnixStream;

use twenty2nd_daemon::fdpass::{recv_with_fds, send_with_fds};

/// A frame as `twenty2nd_proto::encode_frame` lays it out: u32 LE length, then the payload.
fn frame(payload: &[u8]) -> Vec<u8> {
    let mut f = (payload.len() as u32).to_le_bytes().to_vec();
    f.extend_from_slice(payload);
    f
}

fn is_cloexec(fd: &impl AsRawFd) -> bool {
    // SAFETY: F_GETFD on a valid descriptor.
    let flags = unsafe { libc::fcntl(fd.as_raw_fd(), libc::F_GETFD) };
    flags >= 0 && flags & libc::FD_CLOEXEC != 0
}

#[test]
fn fd_round_trip() {
    let (a, b) = UnixStream::pair().expect("pair");
    let (mut pipe_r, pipe_w) = std::io::pipe().expect("pipe");
    send_with_fds(&a, &frame(b"hello"), &[pipe_w.as_fd()]).expect("send");
    drop(pipe_w);

    let (payload, fds) = recv_with_fds(&b, 1024).expect("recv");
    assert_eq!(payload, b"hello");
    assert_eq!(fds.len(), 1);
    assert!(is_cloexec(&fds[0]));

    let mut w = std::fs::File::from(fds.into_iter().next().unwrap());
    w.write_all(b"through").expect("write");
    drop(w);
    let mut got = String::new();
    pipe_r.read_to_string(&mut got).expect("read");
    assert_eq!(got, "through");
}

#[test]
fn frame_without_fd_returns_empty_vec() {
    let (a, b) = UnixStream::pair().expect("pair");
    send_with_fds(&a, &frame(b"one"), &[]).expect("send");
    send_with_fds(&a, &frame(b""), &[]).expect("send");
    let (p1, f1) = recv_with_fds(&b, 1024).expect("recv");
    let (p2, f2) = recv_with_fds(&b, 1024).expect("recv");
    assert_eq!((p1.as_slice(), f1.len()), (&b"one"[..], 0));
    assert_eq!((p2.as_slice(), f2.len()), (&b""[..], 0));
}

#[test]
fn payload_larger_than_one_recvmsg() {
    let (a, b) = UnixStream::pair().expect("pair");
    let payload: Vec<u8> = (0..4 << 20).map(|i: u32| (i * 7 % 251) as u8).collect();
    let (pipe_r, pipe_w) = std::io::pipe().expect("pipe");
    let sent = payload.clone();
    let sender = std::thread::spawn(move || {
        send_with_fds(&a, &frame(&sent), &[pipe_w.as_fd(), pipe_r.as_fd()]).expect("send");
        // A second frame right behind must not be swallowed by the first.
        send_with_fds(&a, &frame(b"next"), &[]).expect("send");
    });
    let (got, fds) = recv_with_fds(&b, 8 << 20).expect("recv");
    assert_eq!(got.len(), payload.len());
    assert!(got == payload, "payload corrupted");
    assert_eq!(fds.len(), 2);
    let (next, none) = recv_with_fds(&b, 1024).expect("recv next");
    assert_eq!(next, b"next");
    assert!(none.is_empty());
    sender.join().expect("sender");
}

#[test]
fn oversize_frame_is_error() {
    let (a, b) = UnixStream::pair().expect("pair");
    let (_pipe_r, pipe_w) = std::io::pipe().expect("pipe");
    send_with_fds(&a, &frame(&[0u8; 100]), &[pipe_w.as_fd()]).expect("send");
    let err = recv_with_fds(&b, 99).expect_err("must refuse");
    assert_eq!(err.kind(), ErrorKind::InvalidData);
}

#[test]
fn eof_is_unexpected_eof() {
    let (a, b) = UnixStream::pair().expect("pair");
    let mut a = a;
    a.write_all(&10u32.to_le_bytes()).expect("write");
    a.write_all(b"abc").expect("write");
    drop(a);
    let err = recv_with_fds(&b, 1024).expect_err("must fail");
    assert_eq!(err.kind(), ErrorKind::UnexpectedEof);
}
