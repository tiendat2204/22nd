//! Process facts for the session detail (pane header, agent info panel): start time and the
//! executable's basename, from the kernel's process table (`proc_pidinfo`, `proc_pidpath`).
//! Never from agent configs, and never argv (it may hold secrets).

#[cfg(target_os = "macos")]
use std::path::Path;

use twenty2nd_proto::SessionDetail;

/// Start time of `pid` in Unix seconds (`proc_pidinfo(PROC_PIDTBSDINFO).pbi_start_tvsec`).
/// `None` if the process is gone or not readable.
#[cfg(target_os = "macos")]
pub fn started_unix(pid: i32) -> Option<u64> {
    if pid <= 0 {
        return None;
    }
    // SAFETY: `info` is plain data, valid for `size` bytes.
    let mut info: libc::proc_bsdinfo = unsafe { std::mem::zeroed() };
    let size = std::mem::size_of::<libc::proc_bsdinfo>() as libc::c_int;
    let n = unsafe {
        libc::proc_pidinfo(
            pid,
            libc::PROC_PIDTBSDINFO,
            0,
            std::ptr::addr_of_mut!(info).cast(),
            size,
        )
    };
    // A dead pid fails with 0; a recycled or zombie slot reports pbi_pid != pid.
    if n != size || info.pbi_pid as i32 != pid {
        return None;
    }
    Some(info.pbi_start_tvsec)
}

#[cfg(not(target_os = "macos"))]
pub fn started_unix(_pid: i32) -> Option<u64> {
    None
}

/// Basename of `pid`'s executable (`proc_pidpath`). `None` if gone or unreadable.
#[cfg(target_os = "macos")]
fn exe_basename(pid: i32) -> Option<String> {
    let mut buf = vec![0u8; 4 * 1024];
    // SAFETY: buffer is valid for its stated length.
    let n = unsafe { libc::proc_pidpath(pid, buf.as_mut_ptr().cast(), buf.len() as u32) };
    if n <= 0 {
        return None;
    }
    buf.truncate(n as usize);
    let path = String::from_utf8_lossy(&buf).into_owned();
    Path::new(&path)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
}

#[cfg(not(target_os = "macos"))]
fn exe_basename(_pid: i32) -> Option<String> {
    None
}

/// Detail of the process leading a session's foreground group. `None` if the process is gone.
pub fn foreground_detail(pgid: i32) -> Option<SessionDetail> {
    if pgid <= 1 {
        return None;
    }
    Some(SessionDetail {
        fg_pid: pgid,
        fg_name: exe_basename(pgid)?,
        fg_started_unix: started_unix(pgid)?,
    })
}

#[cfg(all(test, target_os = "macos"))]
mod tests {
    use super::*;
    use std::process::Command;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn now() -> u64 {
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_secs()
    }

    #[test]
    fn started_unix_of_self_is_recent() {
        let mut child = Command::new("sleep").arg("5").spawn().unwrap();
        let t = started_unix(child.id() as i32).expect("start time");
        let n = now();
        assert!(t <= n + 1 && n - t.min(n) < 60, "t={t} now={n}");
        let d = foreground_detail(child.id() as i32).expect("detail");
        assert_eq!(d.fg_name, "sleep");
        assert_eq!(d.fg_started_unix, t);
        let _ = child.kill();
        let _ = child.wait();
    }

    #[test]
    fn started_unix_dead_pid_is_none() {
        let mut child = Command::new("true").spawn().unwrap();
        let pid = child.id() as i32;
        child.wait().unwrap();
        assert_eq!(started_unix(pid), None);
        assert_eq!(started_unix(0), None);
        assert_eq!(foreground_detail(pid), None);
    }
}
