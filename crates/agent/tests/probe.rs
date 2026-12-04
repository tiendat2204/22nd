#![cfg(unix)]
use std::process::Command;

use twenty2nd_agent::probe::process_info;

// `process_info` reads the process image on macOS only (other platforms report `None`), and
// the fixtures are Unix programs.
#[cfg(target_os = "macos")]
#[test]
fn process_info_reads_child_name_and_argv() {
    let mut child = Command::new("sleep").arg("5").spawn().unwrap();
    let info = process_info(child.id() as i32);
    child.kill().ok();
    child.wait().ok();
    let info = info.expect("child info");
    assert_eq!(info.exe.file_name().unwrap(), "sleep");
    assert_eq!(info.argv, ["sleep", "5"]);
}

#[test]
fn process_info_of_dead_pid_is_none() {
    let mut child = Command::new("true").spawn().unwrap();
    let pid = child.id() as i32;
    child.wait().unwrap();
    assert!(process_info(pid).is_none());
}
