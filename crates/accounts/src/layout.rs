//! On-disk layout under the 22nd data root (Track S, frozen).
//!
//! The root is used verbatim and never canonicalized: the Claude Code Keychain
//! item is keyed to the exact `CLAUDE_CONFIG_DIR` string.

use std::path::{Path, PathBuf};

use crate::model::{AccountId, Tool};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Layout {
    pub root: PathBuf,
}

impl Layout {
    pub fn new(root: PathBuf) -> Layout {
        Layout { root }
    }

    /// `<root>/accounts`
    pub fn accounts_dir(&self) -> PathBuf {
        self.root.join("accounts")
    }

    /// `<root>/accounts/accounts.json`
    pub fn registry_file(&self) -> PathBuf {
        self.accounts_dir().join("accounts.json")
    }

    /// `<root>/accounts/selected-<tool>`
    pub fn selected_file(&self, tool: Tool) -> PathBuf {
        self.accounts_dir()
            .join(format!("selected-{}", tool.name()))
    }

    /// `<root>/accounts/<tool>`
    pub fn tool_dir(&self, tool: Tool) -> PathBuf {
        self.accounts_dir().join(tool.name())
    }

    /// `<root>/accounts/<tool>/<id>`: the account's `CLAUDE_CONFIG_DIR` / `CODEX_HOME`.
    pub fn account_dir(&self, tool: Tool, id: &AccountId) -> PathBuf {
        self.tool_dir(tool).join(id.as_str())
    }

    /// `<root>/bin`
    pub fn bin_dir(&self) -> PathBuf {
        self.root.join("bin")
    }

    /// `<root>/bin/<tool>`
    pub fn shim(&self, tool: Tool) -> PathBuf {
        self.bin_dir().join(tool.name())
    }

    /// `<root>/shell/zsh` (the `ZDOTDIR` wrapper dir)
    pub fn zsh_dir(&self) -> PathBuf {
        self.root.join("shell").join("zsh")
    }
}

/// The owner's shared config locations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SharedDirs {
    pub claude: PathBuf,
    pub codex: PathBuf,
    pub claude_json: PathBuf,
}

impl SharedDirs {
    /// `~/.claude`, `~/.codex`, `~/.claude.json` under `home`.
    pub fn from_home(home: &Path) -> SharedDirs {
        SharedDirs {
            claude: home.join(".claude"),
            codex: home.join(".codex"),
            claude_json: home.join(".claude.json"),
        }
    }

    pub fn dir(&self, tool: Tool) -> &Path {
        match tool {
            Tool::Claude => &self.claude,
            Tool::Codex => &self.codex,
        }
    }
}
