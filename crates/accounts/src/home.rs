//! Owned by Track F: `AccountsHome`, the one facade the app talks to.
//!
//! Never logs `AccountStatus` or `mcpServers` content, never reads credentials.

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::Duration;

use crate::link::{relink, sync_links, SyncReport};
use crate::mcp::sync_mcp_servers;
use crate::shim::install_shims;
use crate::status::{check_status, sign_out};
use crate::store::{
    create_account_dir, load_registry, make_id, read_selection, remove_account_dir, save_registry,
    validate_label, write_selection,
};
use crate::zsh::{install_zsh, SHIM_DIR_ENV, USER_ZDOTDIR_ENV};
use crate::{Account, AccountError, AccountId, AccountStatus, Layout, Selection, SharedDirs, Tool};

const STATUS_TIMEOUT: Duration = Duration::from_secs(10);
const SIGN_OUT_TIMEOUT: Duration = Duration::from_secs(15);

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

pub struct AccountsHome {
    layout: Layout,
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

    fn guard(&self) -> MutexGuard<'_, ()> {
        self.lock.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// `accounts/` (0700), the shims and the zsh wrapper.
    pub fn install(&self) -> Result<(), AccountError> {
        use std::os::unix::fs::PermissionsExt;
        let dir = self.layout.accounts_dir();
        std::fs::create_dir_all(&dir)?;
        std::fs::set_permissions(&dir, std::fs::Permissions::from_mode(0o700))?;
        install_shims(&self.layout)?;
        install_zsh(&self.layout)
    }

    pub fn accounts(&self, tool: Tool) -> Vec<Account> {
        load_registry(&self.layout)
            .accounts
            .into_iter()
            .filter(|a| a.tool == tool)
            .collect()
    }

    pub fn selection(&self, tool: Tool) -> Selection {
        read_selection(&self.layout, tool)
    }

    fn sync_one(&self, tool: Tool, id: &AccountId) -> Result<SyncReport, AccountError> {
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
                if !self.accounts(tool).iter().any(|a| &a.id == id) {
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
        let _g = self.guard();
        let label = validate_label(label)?;
        let mut reg = load_registry(&self.layout);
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
    pub fn sync_all(&self) -> Vec<(Tool, AccountId, Result<SyncReport, AccountError>)> {
        let _g = self.guard();
        load_registry(&self.layout)
            .accounts
            .into_iter()
            .map(|a| {
                let r = self.sync_one(a.tool, &a.id);
                (a.tool, a.id, r)
            })
            .collect()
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
        let _g = self.guard();
        if !self.accounts(tool).iter().any(|a| &a.id == id) {
            return Err(AccountError::NotFound(id.clone()));
        }
        relink(
            tool,
            self.shared.dir(tool),
            &self.layout.account_dir(tool, id),
            name,
            now_unix,
        )
    }

    /// Runs the shim (never the real binary) with the owner's login-shell `PATH`.
    pub fn status(&self, tool: Tool, id: &AccountId, path_env: &OsStr) -> AccountStatus {
        check_status(&self.layout.shim(tool), tool, id, path_env, STATUS_TIMEOUT)
    }

    pub fn remove(
        &self,
        tool: Tool,
        id: &AccountId,
        path_env: &OsStr,
    ) -> Result<RemoveOutcome, AccountError> {
        if !self.accounts(tool).iter().any(|a| &a.id == id) {
            return Err(AccountError::NotFound(id.clone()));
        }
        let signed_out = sign_out(
            &self.layout.shim(tool),
            tool,
            id,
            path_env,
            SIGN_OUT_TIMEOUT,
        )
        .is_ok();
        let _g = self.guard();
        let mut reg = load_registry(&self.layout);
        // Re-check under the lock: a concurrent remove may have won while we signed out.
        if !reg.accounts.iter().any(|a| a.tool == tool && &a.id == id) {
            return Err(AccountError::NotFound(id.clone()));
        }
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

    pub fn path_with_shims(&self, user_path: &OsStr) -> OsString {
        let bin = self.layout.bin_dir();
        let mut parts = vec![bin.clone()];
        parts.extend(std::env::split_paths(user_path).filter(|p| p != &bin));
        std::env::join_paths(parts).unwrap_or_else(|_| bin.into_os_string())
    }
}
