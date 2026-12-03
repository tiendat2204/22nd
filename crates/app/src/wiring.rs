//! Chooses the session backend and workspace the app runs on.

use std::path::PathBuf;
use std::sync::Arc;

use twenty2nd_agent::detector::tracker_factory;
use twenty2nd_client::{Backend, InProcessBackend, Workspace};
use twenty2nd_git::git_workspace::GitWorkspace;
use twenty2nd_proto::paths::Paths;

use crate::daemon_link::DaemonLink;
use crate::workspace_view::EpochFn;

/// Shown (in `YELLOW`) when terminals fall back to the app process.
pub const DAEMON_UNAVAILABLE: &str = "daemon unavailable: terminals will close with the app";

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Args {
    /// Keep terminals in the app process instead of the daemon (debugging escape hatch).
    pub in_process: bool,
}

/// Parse the command line (without the program name).
pub fn parse_args(args: impl Iterator<Item = String>) -> Args {
    let mut out = Args::default();
    for arg in args {
        if arg == "--in-process" {
            out.in_process = true;
        }
    }
    out
}

/// `22nd-daemon` next to the running app binary (`target/{debug,release}/`).
/// TODO(M4 B3): inside the .app bundle the daemon path is resolved here.
pub fn daemon_exe() -> std::io::Result<PathBuf> {
    let exe = std::env::current_exe()?;
    let dir = exe
        .parent()
        .ok_or_else(|| std::io::Error::other("app binary has no parent directory"))?;
    Ok(dir.join("22nd-daemon"))
}

/// What the app runs on.
pub struct Wiring {
    pub backend: Arc<dyn Backend>,
    pub ws: Arc<dyn Workspace>,
    pub epoch: EpochFn,
    /// One-line warning for the status line.
    pub banner: Option<String>,
}

fn in_process(ws: Arc<dyn Workspace>, banner: Option<String>) -> Wiring {
    Wiring {
        backend: Arc::new(InProcessBackend::with_probe(tracker_factory())),
        ws,
        // One process, one lineage: ids never change meaning.
        epoch: Arc::new(|| Some(0)),
        banner,
    }
}

/// Default: the daemon (launched on demand) and the git workspace. `--in-process` keeps
/// terminals in the app. If the daemon cannot be reached, falls back to in-process with a
/// banner. Blocks for at most the daemon client's bounded connect/launch timeouts.
pub fn make(args: &Args, paths: &Paths) -> Wiring {
    make_with(args, paths, daemon_exe())
}

fn make_with(args: &Args, paths: &Paths, exe: std::io::Result<PathBuf>) -> Wiring {
    let ws: Arc<dyn Workspace> = Arc::new(GitWorkspace::open(paths.repos()));
    if args.in_process {
        return in_process(ws, None);
    }
    let link = exe
        .map_err(anyhow::Error::from)
        .and_then(|exe| DaemonLink::connect(paths, &exe));
    match link {
        Ok(link) => {
            let epoch_link = link.clone();
            Wiring {
                backend: Arc::new(link),
                ws,
                epoch: Arc::new(move || epoch_link.epoch()),
                banner: None,
            }
        }
        Err(e) => {
            eprintln!("22nd: {DAEMON_UNAVAILABLE} ({e:#})");
            in_process(ws, Some(DAEMON_UNAVAILABLE.to_owned()))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Args {
        parse_args(args.iter().map(|s| s.to_string()))
    }

    #[test]
    fn parse_args_defaults_to_daemon() {
        assert_eq!(parse(&[]), Args { in_process: false });
        assert_eq!(parse(&["--in-process"]), Args { in_process: true });
        assert_eq!(
            parse(&["--other", "--in-process"]),
            Args { in_process: true }
        );
        assert_eq!(parse(&["in-process"]), Args { in_process: false });
    }

    #[test]
    fn daemon_sits_next_to_the_app() {
        let exe = std::env::current_exe().unwrap();
        assert_eq!(
            daemon_exe().unwrap(),
            exe.parent().unwrap().join("22nd-daemon")
        );
    }

    #[test]
    fn unreachable_daemon_falls_back_to_in_process_with_banner() {
        let dir = tempfile::tempdir_in("/tmp").unwrap();
        let paths = Paths {
            root: dir.path().to_owned(),
        };
        // No daemon runs and the binary to launch does not exist.
        let exe = Ok(dir.path().join("no-such-daemon"));
        let w = make_with(&Args::default(), &paths, exe);
        assert_eq!(w.banner.as_deref(), Some(DAEMON_UNAVAILABLE));
        assert_eq!((w.epoch)(), Some(0));
    }
}
