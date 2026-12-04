//! Owned by Track F: `AccountsHome`, the one facade the app talks to.
//!
//! Never logs `AccountStatus` or `mcpServers` content, never reads credentials.

use std::ffi::{OsStr, OsString};
#[cfg(unix)]
use std::path::Path;
use std::path::PathBuf;
use std::sync::{Mutex, MutexGuard};
#[cfg(unix)]
use std::time::Duration;

#[cfg(unix)]
use crate::link::{relink, sync_links};
#[cfg(unix)]
use crate::mcp::sync_mcp_servers;
#[cfg(unix)]
use crate::shim::install_shims;
#[cfg(unix)]
use crate::status::{check_status, sign_out};
use crate::store::{
    create_account_dir, load_registry, make_id, read_selection, remove_account_dir, save_registry,
    validate_label, write_selection,
};
#[cfg(unix)]
use crate::zsh::{install_zsh, SHIM_DIR_ENV, USER_ZDOTDIR_ENV};
use crate::{
    Account, AccountError, AccountId, AccountStatus, Layout, Selection, SharedDirs, SyncReport,
    Tool,
};

#[cfg(unix)]
const STATUS_TIMEOUT: Duration = Duration::from_secs(10);
#[cfg(unix)]
const SIGN_OUT_TIMEOUT: Duration = Duration::from_secs(15);

/// What every account operation that would touch a profile returns on Windows (until W3).
fn windows_unsupported() -> AccountError {
    AccountError::Unsupported("accounts on Windows arrive in W3")
}

/// Env edits for a spawned shell.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ShellEnv {
    pub set: Vec<(String, String)>,
    pub remove: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RemoveOutcome {
    pub signed_out: bool,
}

/// Per-account result of [`AccountsHome::sync_all`].
pub type SyncOutcome = (Tool, AccountId, Result<SyncReport, AccountError>);

pub struct AccountsHome {
    layout: Layout,
    /// Unused on Windows until W3 (accounts there link nothing from the shared dirs yet).
    #[cfg_attr(windows, allow(dead_code))]
    shared: SharedDirs,
    lock: Mutex<()>,
}

impl AccountsHome {
    pub fn new(root: PathBuf, shared: SharedDirs) -> AccountsHome {
        AccountsHome {
            layout: Layout::new(root),
            shared,
            lock: Mutex::new(()),
        }
    }

    pub fn layout(&self) -> &Layout {
        &self.layout
    }

    /// The tool's shared config directory exists (it is set up on this machine).
    #[cfg(unix)]
    pub fn tool_present(&self, tool: Tool) -> bool {
        self.shared.dir(tool).exists()
    }

    /// Windows: the tool is on `PATH` (honouring `PATHEXT`). Never looks at `~/.claude` or
    /// `~/.codex`.
    #[cfg(windows)]
    pub fn tool_present(&self, tool: Tool) -> bool {
        struct FsProbe;
        impl twenty2nd_os::which::FileProbe for FsProbe {
            fn file_len(&self, path: &str) -> Option<u64> {
                std::fs::metadata(path)
                    .ok()
                    .filter(|m| m.is_file())
                    .map(|m| m.len())
            }
        }
        let path = std::env::var("PATH").unwrap_or_default();
        let pathext = std::env::var("PATHEXT").ok();
        twenty2nd_os::which::which_windows(tool.name(), &path, pathext.as_deref(), None, &FsProbe)
            .is_some()
    }

    fn guard(&self) -> MutexGuard<'_, ()> {
        self.lock.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// `accounts/` (0700), the shims and the zsh wrapper.
    #[cfg(unix)]
    pub fn install(&self) -> Result<(), AccountError> {
        let dir = self.layout.accounts_dir();
        std::fs::create_dir_all(&dir)?;
        twenty2nd_os::perms::set_mode(&dir, 0o700)?;
        install_shims(&self.layout)?;
        install_zsh(&self.layout)
    }

    /// Windows: accounts arrive in W3; creates nothing.
    #[cfg(windows)]
    pub fn install(&self) -> Result<(), AccountError> {
        Err(windows_unsupported())
    }

    pub fn accounts(&self, tool: Tool) -> Result<Vec<Account>, AccountError> {
        Ok(load_registry(&self.layout)?
            .accounts
            .into_iter()
            .filter(|a| a.tool == tool)
            .collect())
    }

    pub fn selection(&self, tool: Tool) -> Selection {
        read_selection(&self.layout, tool)
    }

    #[cfg(windows)]
    fn sync_one(&self, _tool: Tool, _id: &AccountId) -> Result<SyncReport, AccountError> {
        Err(windows_unsupported())
    }

    #[cfg(unix)]
    fn sync_one(&self, tool: Tool, id: &AccountId) -> Result<SyncReport, AccountError> {
        validate_account_path(&self.layout, tool, id)?;
        let dir = self.layout.account_dir(tool, id);
        let report = sync_links(tool, self.shared.dir(tool), &dir)?;
        if tool == Tool::Claude {
            sync_mcp_servers(&self.shared.claude_json, &dir.join(".claude.json"))?;
        }
        Ok(report)
    }

    fn select_locked(&self, tool: Tool, sel: &Selection) -> Result<SyncReport, AccountError> {
        let report = match sel {
            Selection::System => SyncReport::default(),
            Selection::Account(id) => {
                // Windows: refuse before touching the registry (a load may rename a bad file).
                if cfg!(windows) {
                    return Err(windows_unsupported());
                }
                if !self.accounts(tool)?.iter().any(|a| &a.id == id) {
                    return Err(AccountError::NotFound(id.clone()));
                }
                self.sync_one(tool, id)?
            }
        };
        write_selection(&self.layout, tool, sel)?;
        Ok(report)
    }

    pub fn select(&self, tool: Tool, sel: &Selection) -> Result<SyncReport, AccountError> {
        let _g = self.guard();
        self.select_locked(tool, sel)
    }

    pub fn add(&self, tool: Tool, label: &str, now_unix: u64) -> Result<Account, AccountError> {
        if cfg!(windows) {
            return Err(windows_unsupported());
        }
        let _g = self.guard();
        let label = validate_label(label)?;
        let mut reg = load_registry(&self.layout)?;
        let id = make_id(&label, &reg.accounts);
        create_account_dir(&self.layout, tool, &id)?;
        let account = Account {
            id: id.clone(),
            tool,
            label,
            created_unix: now_unix,
        };
        reg.accounts.push(account.clone());
        if let Err(e) = save_registry(&self.layout, &reg) {
            let _ = remove_account_dir(&self.layout, tool, &id);
            return Err(e);
        }
        if let Err(e) = self.select_locked(tool, &Selection::Account(id.clone())) {
            // Roll back so a retry gets the same id and nothing is left half-made.
            reg.accounts.retain(|a| !(a.tool == tool && a.id == id));
            let _ = save_registry(&self.layout, &reg);
            let _ = remove_account_dir(&self.layout, tool, &id);
            return Err(e);
        }
        Ok(account)
    }

    /// App start: re-sync links (and MCP servers) of every account.
    pub fn sync_all(&self) -> Result<Vec<SyncOutcome>, AccountError> {
        let _g = self.guard();
        Ok(load_registry(&self.layout)?
            .accounts
            .into_iter()
            .map(|a| {
                let r = self.sync_one(a.tool, &a.id);
                (a.tool, a.id, r)
            })
            .collect())
    }

    /// Replace a diverged entry by a link, keeping a backup. Pass names from
    /// `SyncReport::diverged`; `link::relink` refuses private names.
    pub fn relink(
        &self,
        tool: Tool,
        id: &AccountId,
        name: &str,
        now_unix: u64,
    ) -> Result<PathBuf, AccountError> {
        // Windows: refuse before touching the registry (a load may rename a bad file).
        #[cfg(windows)]
        #[allow(clippy::needless_return)]
        {
            let _ = (tool, id, name, now_unix);
            return Err(windows_unsupported());
        }
        #[cfg(unix)]
        let _g = self.guard();
        #[cfg(unix)]
        if !self.accounts(tool)?.iter().any(|a| &a.id == id) {
            return Err(AccountError::NotFound(id.clone()));
        }
        #[cfg(unix)]
        {
            validate_account_path(&self.layout, tool, id)?;
            relink(
                tool,
                self.shared.dir(tool),
                &self.layout.account_dir(tool, id),
                name,
                now_unix,
            )
        }
    }

    /// Runs the shim (never the real binary) with the owner's login-shell `PATH`.
    pub fn status(&self, tool: Tool, id: &AccountId, path_env: &OsStr) -> AccountStatus {
        #[cfg(unix)]
        {
            check_status(&self.layout.shim(tool), tool, id, path_env, STATUS_TIMEOUT)
        }
        #[cfg(windows)]
        {
            let _ = (tool, id, path_env);
            AccountStatus::Unknown
        }
    }

    /// Signs the account out (the tool's own logout through the shim) and keeps the account.
    /// Blocks up to the sign-out timeout: run it off the UI thread. `true` when it succeeded.
    ///
    /// Like `remove`, it holds the accounts lock through the sign-out (up to the timeout), so
    /// an `add`, `select` or `remove` waits meanwhile. That is deliberate: the lock keeps the
    /// account's directory from being replaced or deleted under the running logout. It is
    /// not narrowed to the registry check because releasing it earlier could race a `remove`.
    pub fn log_out(
        &self,
        tool: Tool,
        id: &AccountId,
        path_env: &OsStr,
    ) -> Result<bool, AccountError> {
        // Windows: refuse before touching the registry (a load may rename a bad file).
        #[cfg(windows)]
        #[allow(clippy::needless_return)]
        {
            let _ = (tool, id, path_env);
            return Err(windows_unsupported());
        }
        #[cfg(unix)]
        let _g = self.guard();
        #[cfg(unix)]
        let reg = load_registry(&self.layout)?;
        #[cfg(unix)]
        if !reg.accounts.iter().any(|a| a.tool == tool && &a.id == id) {
            return Err(AccountError::NotFound(id.clone()));
        }
        #[cfg(unix)]
        {
            validate_account_path(&self.layout, tool, id)?;
            Ok(sign_out(
                &self.layout.shim(tool),
                tool,
                id,
                path_env,
                SIGN_OUT_TIMEOUT,
            )
            .is_ok())
        }
    }

    /// Windows: no accounts exist before W3, so there is nothing to remove.
    #[cfg(windows)]
    pub fn remove(
        &self,
        _tool: Tool,
        _id: &AccountId,
        _path_env: &OsStr,
    ) -> Result<RemoveOutcome, AccountError> {
        Err(windows_unsupported())
    }

    #[cfg(unix)]
    pub fn remove(
        &self,
        tool: Tool,
        id: &AccountId,
        path_env: &OsStr,
    ) -> Result<RemoveOutcome, AccountError> {
        // Hold the lock through sign-out and deletion so a concurrent add cannot reuse
        // this id in between; sign-out has its own timeout, which bounds the hold.
        let _g = self.guard();
        let mut reg = load_registry(&self.layout)?;
        if !reg.accounts.iter().any(|a| a.tool == tool && &a.id == id) {
            return Err(AccountError::NotFound(id.clone()));
        }
        // Never run the tool's logout through a path that could lead into another profile.
        #[cfg(unix)]
        let signed_out = {
            validate_account_path(&self.layout, tool, id)?;
            sign_out(
                &self.layout.shim(tool),
                tool,
                id,
                path_env,
                SIGN_OUT_TIMEOUT,
            )
            .is_ok()
        };
        // Delete the private dir (credentials) first; on failure keep the registry
        // entry so the owner can retry. A dir that is already gone counts as removed.
        remove_account_dir(&self.layout, tool, id)?;
        if read_selection(&self.layout, tool) == Selection::Account(id.clone()) {
            write_selection(&self.layout, tool, &Selection::System)?;
        }
        reg.accounts.retain(|a| !(a.tool == tool && &a.id == id));
        save_registry(&self.layout, &reg)?;
        Ok(RemoveOutcome { signed_out })
    }

    pub fn login_command(&self, tool: Tool, id: &AccountId) -> String {
        format!(
            "{}={} {} {}",
            tool.override_env(),
            id,
            tool.name(),
            tool.login_args().join(" ")
        )
    }

    /// Windows: no shims and no zsh wrapper until W3, so the shell env is left as inherited.
    #[cfg(windows)]
    pub fn shell_env(
        &self,
        _shell_program: &str,
        _inherited_path: &OsStr,
        _user_zdotdir: Option<&OsStr>,
    ) -> ShellEnv {
        ShellEnv {
            set: Vec::new(),
            remove: Vec::new(),
        }
    }

    #[cfg(unix)]
    pub fn shell_env(
        &self,
        shell_program: &str,
        inherited_path: &OsStr,
        user_zdotdir: Option<&OsStr>,
    ) -> ShellEnv {
        let lossy = |s: &OsStr| s.to_string_lossy().into_owned();
        let mut set = vec![
            (
                "PATH".to_owned(),
                lossy(&self.path_with_shims(inherited_path)),
            ),
            (
                SHIM_DIR_ENV.to_owned(),
                lossy(self.layout.bin_dir().as_os_str()),
            ),
        ];
        let mut remove: Vec<String> = [
            Tool::Claude.config_env(),
            Tool::Codex.config_env(),
            Tool::Claude.override_env(),
            Tool::Codex.override_env(),
        ]
        .iter()
        .map(|s| (*s).to_owned())
        .collect();
        let is_zsh = Path::new(shell_program)
            .file_name()
            .is_some_and(|n| n == "zsh");
        if is_zsh {
            set.push((
                "ZDOTDIR".to_owned(),
                lossy(self.layout.zsh_dir().as_os_str()),
            ));
            match user_zdotdir {
                Some(z) => set.push((USER_ZDOTDIR_ENV.to_owned(), lossy(z))),
                None => remove.push(USER_ZDOTDIR_ENV.to_owned()),
            }
        } else {
            remove.push(USER_ZDOTDIR_ENV.to_owned());
        }
        ShellEnv { set, remove }
    }

    #[cfg(windows)]
    pub fn path_with_shims(&self, user_path: &OsStr) -> OsString {
        user_path.to_os_string()
    }

    #[cfg(unix)]
    pub fn path_with_shims(&self, user_path: &OsStr) -> OsString {
        let bin = self.layout.bin_dir();
        let mut parts = vec![bin.clone()];
        parts.extend(std::env::split_paths(user_path).filter(|p| p != &bin));
        std::env::join_paths(parts).unwrap_or_else(|_| bin.into_os_string())
    }
}

/// `accounts/` and `accounts/<tool>/` must be real directories and the account dir, when
/// present, a real directory: never a symlink into another profile tree.
#[cfg(unix)]
fn validate_account_path(layout: &Layout, tool: Tool, id: &AccountId) -> Result<(), AccountError> {
    let real_dir = |p: &Path| std::fs::symlink_metadata(p).is_ok_and(|m| m.file_type().is_dir());
    let dir = layout.account_dir(tool, id);
    if !real_dir(&layout.accounts_dir()) || !real_dir(&layout.tool_dir(tool)) {
        return Err(AccountError::UnsafePath(dir));
    }
    match std::fs::symlink_metadata(&dir) {
        Ok(m) if m.file_type().is_dir() => Ok(()),
        Ok(_) => Err(AccountError::UnsafePath(dir)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.into()),
    }
}
