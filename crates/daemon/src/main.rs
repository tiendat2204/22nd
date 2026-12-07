//! `22nd-daemon` entry point: no arguments = serve on `$TWENTY2ND_HOME/daemon.sock`;
//! `--takeover` = first take over every session of the daemon running there (upgrade);
//! `hook <claude|codex> [event]` = report one agent hook event to the daemon and exit (see
//! `hook_cmd`).

#[cfg(windows)]
fn main() {
    // Agent hooks must stay silent and never fail the agent, even where there is no daemon.
    if std::env::args_os().nth(1).is_some_and(|a| a == "hook") {
        std::process::exit(0)
    }
    eprintln!("22nd-daemon: the Windows daemon arrives in W2");
    std::process::exit(2)
}

#[cfg(unix)]
fn main() {
    if std::env::args_os().nth(1).is_some_and(|a| a == "hook") {
        let args: Vec<std::ffi::OsString> = std::env::args_os().skip(2).collect();
        hook_cmd::run(&args)
    }
    unix::main()
}

/// `22nd-daemon hook <claude|codex> [event]`, run by an agent's hook machinery inside a 22nd
/// session.
///
/// Claude Code passes the event as JSON on stdin; Codex `notify` passes it as the last argument.
/// The event becomes an OSC 7501 body (`twenty2nd_agent::hook::report_for`) sent as one
/// `HookReport` frame to `$TWENTY2ND_HOOK_SOCKET` with the token from `$TWENTY2ND_HOOK_TOKEN`.
/// The agent must never notice: nothing is printed (Claude adds some hooks' stdout to the
/// conversation), nothing is logged, the whole run is bounded by one second (stdin 700 ms, the
/// rest for the send), stdin is always read or drained to its end (an agent still writing a large
/// event must not get a broken pipe; only the first 64 KiB are parsed), and the exit status
/// is 0 in every case: missing env, bad token, bad input, daemon down, even a panic. The token is
/// read from the environment only, never from argv.
#[cfg(unix)]
mod hook_cmd {
    use std::ffi::OsString;
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;
    use std::time::{Duration, Instant};

    use twenty2nd_agent::hook::{drain, read_bounded, report_for, HookTool, MAX_STDIN};
    use twenty2nd_client::hook::{send_report, MAX_TIMEOUT};
    use twenty2nd_proto::hook::{HOOK_SOCKET_ENV, HOOK_TOKEN_ENV};
    use twenty2nd_proto::HookToken;

    pub(super) fn run(args: &[OsString]) -> ! {
        // A panic message would land on stderr; swallow it and still exit 0.
        std::panic::set_hook(Box::new(|_| {}));
        let _ = std::panic::catch_unwind(|| report(args));
        std::process::exit(0)
    }

    /// Stdin gets at most this; the rest of [`MAX_TIMEOUT`] is left for the send.
    const STDIN_BUDGET: Duration = Duration::from_millis(700);

    fn report(args: &[OsString]) {
        let start = Instant::now();
        let mut stdin_read = false;
        let target = prepare(args, start + STDIN_BUDGET, &mut stdin_read);
        if !stdin_read {
            // Claude may still be writing the event: never leave it a broken pipe.
            drain(libc::STDIN_FILENO, start + STDIN_BUDGET);
        }
        let Some((socket, token, body)) = target else {
            return;
        };
        let left = (start + MAX_TIMEOUT).saturating_duration_since(Instant::now());
        let _ = send_report(Path::new(&socket), &token, &body, left);
    }

    /// Where to send what, or `None` when nothing is reported. Sets `stdin_read` once stdin
    /// has been read to its end (or the deadline).
    fn prepare(
        args: &[OsString],
        stdin_deadline: Instant,
        stdin_read: &mut bool,
    ) -> Option<(OsString, HookToken, String)> {
        let tool = HookTool::from_arg(args.first()?.to_str()?)?;
        let socket = std::env::var_os(HOOK_SOCKET_ENV).filter(|s| !s.is_empty())?;
        let token = HookToken::from_hex(&std::env::var(HOOK_TOKEN_ENV).ok()?)?;
        let rest = &args[1..];
        let body = match tool {
            HookTool::Claude => {
                let event = match rest {
                    [] => None,
                    [event] => Some(event.to_str()?),
                    _ => return None,
                };
                *stdin_read = true;
                let payload = read_bounded(libc::STDIN_FILENO, MAX_STDIN, stdin_deadline)?;
                report_for(tool, event, &payload)?
            }
            HookTool::Codex => {
                // `notify` appends the JSON as the last argument; an optional event before it.
                let (event, payload) = match rest {
                    [payload] => (None, payload),
                    [event, payload] => (Some(event.to_str()?), payload),
                    _ => return None,
                };
                report_for(tool, event, payload.as_bytes())?
            }
        };
        Some((socket, token, body))
    }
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
