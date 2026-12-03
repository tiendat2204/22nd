//! Chooses the session backend and workspace the app runs on.

use std::sync::Arc;

use twenty2nd_client::{Backend, InProcessBackend, MemoryWorkspace, Workspace};
use twenty2nd_proto::paths::Paths;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Args {
    /// Keep terminals in the app process instead of the daemon.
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

/// Backend and workspace for this run. Until the daemon and git tracks are joined, this is
/// always the in-process backend and the demo workspace.
pub fn make(args: &Args, paths: &Paths) -> (Arc<dyn Backend>, Arc<dyn Workspace>) {
    let _ = (args, paths);
    (
        Arc::new(InProcessBackend::new()),
        Arc::new(MemoryWorkspace::demo()),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(args: &[&str]) -> Args {
        parse_args(args.iter().map(|s| s.to_string()))
    }

    #[test]
    fn parse_args_in_process_flag() {
        assert_eq!(parse(&[]), Args { in_process: false });
        assert_eq!(parse(&["--in-process"]), Args { in_process: true });
        assert_eq!(
            parse(&["--other", "--in-process"]),
            Args { in_process: true }
        );
        assert_eq!(parse(&["in-process"]), Args { in_process: false });
    }
}
