//! `22nd-daemon` entry point: no arguments = serve on `$TWENTY2ND_HOME/daemon.sock`;
//! `--takeover` = first take over every session of the daemon running there (upgrade).

#[cfg(windows)]
fn main() {
    eprintln!("22nd-daemon: the Windows daemon arrives in W2");
    std::process::exit(2)
}

#[cfg(unix)]
fn main() {
    unix::main()
}

#[cfg(unix)]
mod unix {
    use std::fs::OpenOptions;
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::OpenOptionsExt;
    use std::path::Path;
    use std::time::Duration;

    use twenty2nd_daemon::agent_probe::tracker_factory;
    use twenty2nd_daemon::handoff;
    use twenty2nd_daemon::server::{self, ServerConfig};
    use twenty2nd_proto::build_id::build_id;
    use twenty2nd_proto::paths::Paths;

    const DEFAULT_IDLE_EXIT_SECS: u64 = 300;

    /// Append stderr to `daemon.log` (the daemon has no terminal).
    fn redirect_stderr(log: &Path) {
        let Ok(file) = OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600)
            .open(log)
        else {
            return;
        };
        // SAFETY: dup2 onto fd 2; `file` stays open until the call returns.
        unsafe { libc::dup2(file.as_raw_fd(), libc::STDERR_FILENO) };
    }

    fn idle_exit() -> Duration {
        let secs = std::env::var("TWENTY2ND_IDLE_EXIT_SECS")
            .ok()
            .and_then(|v| v.trim().parse::<u64>().ok())
            .unwrap_or(DEFAULT_IDLE_EXIT_SECS);
        Duration::from_secs(secs)
    }

    pub(super) fn main() {
        let args: Vec<String> = std::env::args().skip(1).collect();
        let takeover = match args.as_slice() {
            [] => false,
            [flag] if flag == "--takeover" => true,
            _ => {
                eprintln!("usage: 22nd-daemon [--takeover]");
                std::process::exit(2);
            }
        };
        let paths = match Paths::from_env() {
            Ok(paths) => paths,
            Err(e) => {
                eprintln!("22nd-daemon: cannot locate the data folder: {e}");
                std::process::exit(1);
            }
        };
        if let Err(e) = paths.ensure() {
            eprintln!("22nd-daemon: cannot create {}: {e}", paths.root.display());
            std::process::exit(1);
        }
        redirect_stderr(&paths.daemon_log());

        let build = std::env::current_exe()
            .and_then(|exe| build_id(&exe))
            .unwrap_or_else(|_| format!("{}-unknown", env!("CARGO_PKG_VERSION")));
        let config = ServerConfig {
            paths,
            idle_exit: idle_exit(),
            build,
            probe_factory: tracker_factory(),
        };
        let result = if takeover {
            match handoff::take_over(&config.paths, &config.build) {
                Ok(Some(adopted)) => server::run_adopted(config, adopted),
                // Nobody to take over: start like a plain daemon.
                Ok(None) => server::run(config),
                Err(e) => Err(e.context("takeover")),
            }
        } else {
            server::run(config)
        };
        match result {
            Ok(()) => std::process::exit(0),
            Err(e) => {
                server::log(format_args!("fatal: {e:#}"));
                std::process::exit(1);
            }
        }
    }
}
