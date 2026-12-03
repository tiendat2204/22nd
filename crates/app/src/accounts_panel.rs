//! Runs every `AccountsHome` call on its own job thread (never the UI thread: a remove can
//! hold the accounts lock for up to 15 s while the account signs out) and keeps what the
//! picker shows. Statuses and e-mails live only in memory and are never logged.

use std::ffi::OsString;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use eframe::egui;
use twenty2nd_accounts::runner::login_shell_path;
use twenty2nd_accounts::AccountsHome;

use crate::jobs::{JobHandle, Jobs};
use crate::wiring::ShellEnvSource;

/// How long reading the owner's login-shell `PATH` may take.
const LOGIN_PATH_TIMEOUT: Duration = Duration::from_secs(5);

/// Finds the owner's real `PATH` (blocking; runs on the accounts job thread).
pub type PathProbe = Arc<dyn Fn() -> Option<OsString> + Send + Sync>;

/// `$SHELL -l -i -c` with a 5 s timeout.
pub fn login_path_probe() -> PathProbe {
    Arc::new(|| {
        let shell = std::env::var_os("SHELL")
            .filter(|s| !s.is_empty())
            .unwrap_or_else(|| "/bin/zsh".into());
        login_shell_path(Path::new(&shell), LOGIN_PATH_TIMEOUT)
    })
}

/// Prefix of the status-line banner when the shims cannot be installed.
pub const UNAVAILABLE: &str = "accounts unavailable";

/// Result of the startup job: `install` failed (message), or per-account sync problems.
type Startup = Result<Vec<String>, String>;

pub struct AccountsPanel {
    source: ShellEnvSource,
    jobs: Option<Jobs>,
    probe: PathProbe,
    startup: Option<JobHandle<Startup>>,
    banner: Option<String>,
    /// One-line problems for the status line, taken by the view.
    messages: Vec<String>,
}

impl AccountsPanel {
    /// No accounts: shells are plain login shells, nothing runs.
    pub fn disabled() -> AccountsPanel {
        AccountsPanel {
            source: ShellEnvSource::default(),
            jobs: None,
            probe: Arc::new(|| None),
            startup: None,
            banner: None,
            messages: Vec::new(),
        }
    }

    /// Starts `install` + `sync_all` on a job thread of its own, then reads the login `PATH`.
    pub fn start(ctx: &egui::Context, home: Arc<AccountsHome>, probe: PathProbe) -> Self {
        let jobs = Jobs::new(ctx.clone());
        let source = ShellEnvSource::new(Arc::clone(&home));
        let s = source.clone();
        let startup = jobs.spawn(move || -> Startup {
            home.install().map_err(|e| format!("{UNAVAILABLE}: {e}"))?;
            s.mark_installed();
            let outcomes = home.sync_all().map_err(|e| format!("accounts: {e}"))?;
            Ok(outcomes
                .into_iter()
                .filter_map(|(tool, id, r)| {
                    r.err()
                        .map(|e| format!("{} account {id}: {e}", tool.name()))
                })
                .collect())
        });
        let mut panel = AccountsPanel {
            source,
            jobs: Some(jobs),
            probe,
            startup: Some(startup),
            banner: None,
            messages: Vec::new(),
        };
        panel.probe_path();
        panel
    }

    /// The login `PATH`, read once per run, after install (queued behind it).
    fn probe_path(&mut self) {
        let (Some(jobs), Some(_)) = (&self.jobs, self.source.home()) else {
            return;
        };
        let s = self.source.clone();
        let probe = Arc::clone(&self.probe);
        drop(jobs.spawn(move || {
            s.probe_user_path(|| probe());
        }));
    }

    pub fn source(&self) -> &ShellEnvSource {
        &self.source
    }

    /// Install has finished (either way); shells spawned from now on get the right env.
    pub fn settled(&self) -> bool {
        self.startup.is_none()
    }

    /// `accounts unavailable: <error>` when the shims could not be installed.
    pub fn banner(&self) -> Option<&str> {
        self.banner.as_deref()
    }

    pub fn take_messages(&mut self) -> Vec<String> {
        std::mem::take(&mut self.messages)
    }

    /// Collect finished jobs; call once per frame.
    pub fn poll(&mut self) {
        if let Some(h) = &mut self.startup {
            if let Some(result) = h.try_take() {
                self.startup = None;
                match result {
                    Ok(problems) => self.messages.extend(problems),
                    Err(banner) => self.banner = Some(banner),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;
    use twenty2nd_accounts::SharedDirs;

    pub(crate) fn settle(panel: &mut AccountsPanel) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while !panel.settled() && Instant::now() < deadline {
            panel.poll();
            std::thread::sleep(Duration::from_millis(2));
        }
        assert!(panel.settled(), "accounts startup never finished");
    }

    fn has_shims(panel: &AccountsPanel, cwd: &Path) -> bool {
        panel
            .source()
            .spec(cwd)
            .env
            .iter()
            .any(|(k, _)| k == "ZDOTDIR" || k == "TWENTY2ND_SHIM_DIR")
    }

    #[test]
    fn startup_installs_then_shells_get_shims() {
        let dir = tempfile::tempdir_in("/tmp").unwrap();
        let root = dir.path().join("root");
        let home = Arc::new(AccountsHome::new(
            root.clone(),
            SharedDirs::from_home(&dir.path().join("home")),
        ));
        let mut panel = AccountsPanel::start(
            &egui::Context::default(),
            home,
            Arc::new(|| Some("/fake/bin".into())),
        );
        settle(&mut panel);
        assert_eq!(panel.banner(), None);
        assert!(root.join("bin").join("claude").is_file());
        assert!(root.join("shell").join("zsh").join(".zshenv").is_file());
        assert!(has_shims(&panel, dir.path()));
    }

    #[test]
    fn failed_install_shows_banner_and_plain_shells() {
        let dir = tempfile::tempdir_in("/tmp").unwrap();
        // The data root is a file: nothing can be created under it.
        let root = dir.path().join("root");
        std::fs::write(&root, b"").unwrap();
        let home = Arc::new(AccountsHome::new(
            root,
            SharedDirs::from_home(&dir.path().join("home")),
        ));
        let mut panel = AccountsPanel::start(&egui::Context::default(), home, Arc::new(|| None));
        settle(&mut panel);
        let banner = panel.banner().unwrap();
        assert!(banner.starts_with("accounts unavailable: "), "{banner}");
        assert!(!has_shims(&panel, dir.path()));
    }

    #[test]
    fn disabled_panel_is_settled_and_plain() {
        let panel = AccountsPanel::disabled();
        assert!(panel.settled());
        assert!(!has_shims(&panel, Path::new("/tmp")));
    }
}
