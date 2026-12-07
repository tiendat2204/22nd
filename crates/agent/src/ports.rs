//! TCP ports a session's processes listen on, for the pane header's ports chip (Rex
//! `terminal.ports_changed`). Read from the kernel's process table (`proc_pidinfo` /
//! `proc_pidfdinfo`, macOS), never by running `lsof`: no child process, no timeout to manage,
//! and a poll costs one `getsid` per process plus one call per socket of the session's
//! processes.
//!
//! A session's processes are those whose session id is the session leader's pid (the leader is
//! a session leader), the rule the kill path uses: everything the shell started that did not
//! call `setsid`. Callers pass only leaders that have not exited, so the id still names the
//! terminal's session. Other systems report nothing (Linux: later).

use std::collections::HashMap;

/// Most ports kept per session (the lowest ones).
pub const MAX_PORTS: usize = 32;

/// Sorted, without duplicates (a dual-stack listener shows on IPv4 and IPv6) or port 0, at
/// most [`MAX_PORTS`].
pub fn normalize(ports: impl IntoIterator<Item = u16>) -> Vec<u16> {
    let mut v: Vec<u16> = ports.into_iter().filter(|&p| p != 0).collect();
    v.sort_unstable();
    v.dedup();
    v.truncate(MAX_PORTS);
    v
}

/// `in_sockinfo.insi_lport` as a port: the int holds the `in_port_t` in network byte order.
pub fn port_from_lport(lport: i32) -> u16 {
    u16::from_be(lport as u16)
}

/// The listening TCP ports of each session in `leaders` (session leader pids, whose session id
/// is their pid), keyed by leader. A session with none is absent.
pub fn listening_ports(leaders: &[i32]) -> HashMap<i32, Vec<u16>> {
    imp::listening_ports(leaders)
}

/// XNU `sys/proc_info.h` layouts, as far as `socket_fdinfo` needs (not in the `libc` crate).
/// Checked against `PROC_PIDFDSOCKETINFO_SIZE` (792) below.
#[cfg(any(target_os = "macos", test))]
#[allow(dead_code)]
mod xnu {
    #[repr(C)]
    pub struct ProcFileInfo {
        pub fi_openflags: u32,
        pub fi_status: u32,
        pub fi_offset: i64,
        pub fi_type: i32,
        pub fi_guardflags: u32,
    }

    #[repr(C)]
    pub struct VinfoStat {
        pub vst_dev: u32,
        pub vst_mode: u16,
        pub vst_nlink: u16,
        pub vst_ino: u64,
        pub vst_uid: u32,
        pub vst_gid: u32,
        pub vst_times: [i64; 8],
        pub vst_size: i64,
        pub vst_blocks: i64,
        pub vst_blksize: i32,
        pub vst_flags: u32,
        pub vst_gen: u32,
        pub vst_rdev: u32,
        pub vst_qspare: [i64; 2],
    }

    #[repr(C)]
    pub struct SockbufInfo {
        pub sbi_cc: u32,
        pub sbi_hiwat: u32,
        pub sbi_mbcnt: u32,
        pub sbi_mbmax: u32,
        pub sbi_lowat: u32,
        pub sbi_flags: i16,
        pub sbi_timeo: i16,
    }

    #[repr(C)]
    pub struct In6Part {
        pub in6_hlim: u8,
        pub in6_cksum: i32,
        pub in6_ifindex: u16,
        pub in6_hops: i16,
    }

    #[repr(C)]
    pub struct InSockinfo {
        pub insi_fport: i32,
        pub insi_lport: i32,
        pub insi_gencnt: u64,
        pub insi_flags: u32,
        pub insi_flow: u32,
        pub insi_vflag: u8,
        pub insi_ip_ttl: u8,
        pub rfu_1: u32,
        /// `union { in4in6_addr; in6_addr }`: 16 bytes, 4-aligned.
        pub insi_faddr: [u32; 4],
        pub insi_laddr: [u32; 4],
        pub insi_v4: u8,
        pub insi_v6: In6Part,
    }

    #[repr(C)]
    pub struct TcpSockinfo {
        pub tcpsi_ini: InSockinfo,
        pub tcpsi_state: i32,
        pub tcpsi_timer: [i32; 4],
        pub tcpsi_mss: i32,
        pub tcpsi_flags: u32,
        pub rfu_1: u32,
        pub tcpsi_tp: u64,
    }

    /// `soi_proto`: a union whose largest member is `un_sockinfo` (528 bytes); only the TCP
    /// member is read, and every member starts at offset 0.
    #[repr(C)]
    pub struct SoiProto {
        pub pri_tcp: TcpSockinfo,
        pub rest: [u8; 528 - std::mem::size_of::<TcpSockinfo>()],
    }

    #[repr(C)]
    pub struct SocketInfo {
        pub soi_stat: VinfoStat,
        pub soi_so: u64,
        pub soi_pcb: u64,
        pub soi_type: i32,
        pub soi_protocol: i32,
        pub soi_family: i32,
        pub soi_options: i16,
        pub soi_linger: i16,
        pub soi_state: i16,
        pub soi_qlen: i16,
        pub soi_incqlen: i16,
        pub soi_qlimit: i16,
        pub soi_timeo: i16,
        pub soi_error: u16,
        pub soi_oobmark: u32,
        pub soi_rcv: SockbufInfo,
        pub soi_snd: SockbufInfo,
        pub soi_kind: i32,
        pub rfu_1: u32,
        pub soi_proto: SoiProto,
    }

    #[repr(C)]
    pub struct SocketFdInfo {
        pub pfi: ProcFileInfo,
        pub psi: SocketInfo,
    }

    /// `proc_pidfdinfo` flavor.
    pub const PROC_PIDFDSOCKETINFO: i32 = 3;
    /// `soi_kind` of a TCP socket (IPv4 or IPv6).
    pub const SOCKINFO_TCP: i32 = 2;
    /// `tcpsi_state` of a listening socket.
    pub const TSI_S_LISTEN: i32 = 1;

    use std::mem::{offset_of, size_of};
    // `PROC_PIDFDSOCKETINFO_SIZE`; the kernel refuses a smaller buffer and fills exactly this.
    const _: () = assert!(size_of::<SocketFdInfo>() == 792);
    const _: () = assert!(size_of::<VinfoStat>() == 136);
    const _: () = assert!(size_of::<InSockinfo>() == 80);
    const _: () = assert!(offset_of!(SocketFdInfo, psi) == 24);
    const _: () = assert!(offset_of!(SocketInfo, soi_kind) == 232);
    const _: () = assert!(offset_of!(SocketInfo, soi_proto) == 240);
    const _: () = assert!(offset_of!(TcpSockinfo, tcpsi_state) == 80);
    const _: () = assert!(offset_of!(InSockinfo, insi_lport) == 4);
}

#[cfg(target_os = "macos")]
mod imp {
    use std::collections::HashMap;
    use std::mem::size_of;

    use super::xnu::{SocketFdInfo, PROC_PIDFDSOCKETINFO, SOCKINFO_TCP, TSI_S_LISTEN};
    use super::{normalize, port_from_lport};

    /// Most fds looked at per process (a busy server's thousands of sockets are skipped past it).
    const MAX_FDS: usize = 4096;

    fn all_pids() -> Vec<i32> {
        // SAFETY: a null buffer asks for the number of pids.
        let n = unsafe { libc::proc_listallpids(std::ptr::null_mut(), 0) };
        if n <= 0 {
            return Vec::new();
        }
        // Room for processes started between the two calls.
        let mut pids = vec![0i32; n as usize + 64];
        let bytes = (pids.len() * size_of::<i32>()) as libc::c_int;
        // SAFETY: the buffer is valid for `bytes` bytes.
        let n = unsafe { libc::proc_listallpids(pids.as_mut_ptr().cast(), bytes) };
        pids.truncate(n.max(0) as usize);
        pids
    }

    /// The TCP ports `pid` listens on (unsorted, may repeat). Empty when it is gone or not
    /// readable.
    pub(super) fn pid_listen_ports(pid: i32) -> Vec<u16> {
        let rec = size_of::<libc::proc_fdinfo>();
        // SAFETY: a null buffer asks for the size the fd list needs (with some slack).
        let need =
            unsafe { libc::proc_pidinfo(pid, libc::PROC_PIDLISTFDS, 0, std::ptr::null_mut(), 0) };
        if need <= 0 {
            return Vec::new();
        }
        let n = (need as usize / rec).min(MAX_FDS);
        let mut fds = vec![
            libc::proc_fdinfo {
                proc_fd: 0,
                proc_fdtype: 0,
            };
            n
        ];
        // SAFETY: the buffer is valid for `n * rec` bytes.
        let got = unsafe {
            libc::proc_pidinfo(
                pid,
                libc::PROC_PIDLISTFDS,
                0,
                fds.as_mut_ptr().cast(),
                (n * rec) as libc::c_int,
            )
        };
        if got <= 0 {
            return Vec::new();
        }
        fds.truncate(got as usize / rec);
        let mut ports = Vec::new();
        for fd in fds {
            if fd.proc_fdtype != libc::PROX_FDTYPE_SOCKET as u32 {
                continue;
            }
            // SAFETY: plain data; all-zero is a valid value.
            let mut info: SocketFdInfo = unsafe { std::mem::zeroed() };
            let size = size_of::<SocketFdInfo>() as libc::c_int;
            // SAFETY: `info` is valid for `size` bytes.
            let n = unsafe {
                libc::proc_pidfdinfo(
                    pid,
                    fd.proc_fd,
                    PROC_PIDFDSOCKETINFO,
                    std::ptr::addr_of_mut!(info).cast(),
                    size,
                )
            };
            if n != size || info.psi.soi_kind != SOCKINFO_TCP {
                continue;
            }
            let tcp = &info.psi.soi_proto.pri_tcp;
            if tcp.tcpsi_state == TSI_S_LISTEN {
                ports.push(port_from_lport(tcp.tcpsi_ini.insi_lport));
            }
        }
        ports
    }

    pub(super) fn listening_ports(leaders: &[i32]) -> HashMap<i32, Vec<u16>> {
        let mut found: HashMap<i32, Vec<u16>> = HashMap::new();
        if leaders.is_empty() {
            return found;
        }
        for pid in all_pids() {
            if pid <= 1 {
                continue;
            }
            // SAFETY: plain syscall; -1 for a pid that is gone.
            let sid = unsafe { libc::getsid(pid) };
            if sid <= 1 || !leaders.contains(&sid) {
                continue;
            }
            let ports = pid_listen_ports(pid);
            if !ports.is_empty() {
                found.entry(sid).or_default().extend(ports);
            }
        }
        found
            .into_iter()
            .map(|(sid, ports)| (sid, normalize(ports)))
            .collect()
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    use std::collections::HashMap;

    pub(super) fn listening_ports(_leaders: &[i32]) -> HashMap<i32, Vec<u16>> {
        HashMap::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalize_sorts_dedups_drops_zero_and_caps() {
        assert_eq!(normalize([5173, 80, 5173, 0, 3000]), vec![80, 3000, 5173]);
        assert_eq!(normalize([]), Vec::<u16>::new());
        let many = normalize((1..=100u16).rev());
        assert_eq!(many.len(), MAX_PORTS);
        assert_eq!(many.first(), Some(&1));
        assert_eq!(many.last(), Some(&(MAX_PORTS as u16)));
    }

    #[test]
    fn lport_is_network_byte_order() {
        for port in [80u16, 5173, 8080, u16::MAX] {
            // What the kernel stores: the in_port_t's bytes (big endian) in an int.
            let lport = i32::from(u16::from_ne_bytes(port.to_be_bytes()));
            assert_eq!(port_from_lport(lport), port);
        }
    }

    #[test]
    fn no_leaders_no_ports() {
        assert!(listening_ports(&[]).is_empty());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn own_listener_is_found_and_a_connection_is_not() {
        use std::net::{TcpListener, TcpStream};
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        // An outgoing connection's local port is not a listening one.
        let out = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let out_port = out.local_addr().unwrap().port();
        let me = std::process::id() as i32;
        let mine = imp::pid_listen_ports(me);
        assert!(mine.contains(&port), "{mine:?} lacks {port}");
        assert!(!mine.contains(&out_port), "{mine:?} has {out_port}");
        // SAFETY: plain syscall.
        let sid = unsafe { libc::getsid(0) };
        let by_session = listening_ports(&[sid]);
        assert!(
            by_session.get(&sid).is_some_and(|p| p.contains(&port)),
            "{by_session:?} lacks {port}"
        );
        drop(listener);
        assert!(!imp::pid_listen_ports(me).contains(&port));
    }
}
