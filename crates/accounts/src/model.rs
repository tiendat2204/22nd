//! Core account types shared by every M3 track (Track S, frozen).

use std::fmt;
use std::path::PathBuf;

use serde::{Deserialize, Serialize};

/// The coding-agent CLI an account belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Tool {
    Claude,
    Codex,
}

impl Tool {
    pub const ALL: [Tool; 2] = [Tool::Claude, Tool::Codex];

    /// Binary and directory name: `claude` | `codex`.
    pub fn name(self) -> &'static str {
        match self {
            Tool::Claude => "claude",
            Tool::Codex => "codex",
        }
    }

    /// Env var that moves the tool's config dir.
    pub fn config_env(self) -> &'static str {
        match self {
            Tool::Claude => "CLAUDE_CONFIG_DIR",
            Tool::Codex => "CODEX_HOME",
        }
    }

    /// One-shot per-command account override read by the shim.
    pub fn override_env(self) -> &'static str {
        match self {
            Tool::Claude => "TWENTY2ND_CLAUDE_ACCOUNT",
            Tool::Codex => "TWENTY2ND_CODEX_ACCOUNT",
        }
    }

    /// Env var names (never values) the shim unsets in account mode so the
    /// account's stored login wins.
    pub fn auth_env_unset(self) -> &'static [&'static str] {
        match self {
            Tool::Claude => &[
                "ANTHROPIC_API_KEY",
                "ANTHROPIC_AUTH_TOKEN",
                "CLAUDE_CODE_OAUTH_TOKEN",
            ],
            Tool::Codex => &[],
        }
    }

    pub fn login_args(self) -> &'static [&'static str] {
        match self {
            Tool::Claude => &["auth", "login"],
            Tool::Codex => &["login"],
        }
    }

    pub fn logout_args(self) -> &'static [&'static str] {
        match self {
            Tool::Claude => &["auth", "logout"],
            Tool::Codex => &["logout"],
        }
    }

    pub fn status_args(self) -> &'static [&'static str] {
        match self {
            Tool::Claude => &["auth", "status", "--json"],
            Tool::Codex => &["login", "status"],
        }
    }

    /// How the shared config dir is shown to the owner.
    pub fn shared_display(self) -> &'static str {
        match self {
            Tool::Claude => "~/.claude",
            Tool::Codex => "~/.codex",
        }
    }
}

/// Account slug, fixed at creation: 1..=32 chars of `[a-z0-9-]`, first char
/// `[a-z0-9]`. Safe to use as a single path component.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct AccountId(String);

impl AccountId {
    pub const MAX_LEN: usize = 32;

    pub fn parse(s: &str) -> Result<AccountId, AccountError> {
        let valid_char = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-';
        let ok = !s.is_empty()
            && s.len() <= Self::MAX_LEN
            && s.chars().all(valid_char)
            && !s.starts_with('-');
        if ok {
            Ok(AccountId(s.to_string()))
        } else {
            Err(AccountError::InvalidId(s.to_string()))
        }
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for AccountId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl TryFrom<String> for AccountId {
    type Error = AccountError;

    fn try_from(s: String) -> Result<Self, Self::Error> {
        AccountId::parse(&s)
    }
}

impl From<AccountId> for String {
    fn from(id: AccountId) -> String {
        id.0
    }
}

/// One registry entry (`accounts/accounts.json`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    pub id: AccountId,
    pub tool: Tool,
    pub label: String,
    pub created_unix: u64,
}

/// Per-tool selection: the owner's own login (`System`) or a 22nd account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Selection {
    System,
    Account(AccountId),
}

/// Login state of one account. Kept in memory only, never persisted or logged.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AccountStatus {
    Unknown,
    Checking,
    SignedOut,
    SignedIn {
        email: Option<String>,
        org: Option<String>,
        plan: Option<String>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AccountError {
    InvalidId(String),
    InvalidLabel(&'static str),
    NotFound(AccountId),
    UnsafePath(PathBuf),
    Io(String),
    Command(String),
    /// Accounts are not available on this platform (Windows until W3).
    Unsupported(&'static str),
}

impl fmt::Display for AccountError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            AccountError::InvalidId(s) => write!(f, "invalid account id {s:?}"),
            AccountError::InvalidLabel(why) => write!(f, "invalid label: {why}"),
            AccountError::NotFound(id) => write!(f, "account {id} not found"),
            AccountError::UnsafePath(p) => write!(f, "refusing unsafe path {}", p.display()),
            AccountError::Io(e) => write!(f, "i/o error: {e}"),
            AccountError::Command(e) => write!(f, "command failed: {e}"),
            AccountError::Unsupported(why) => f.write_str(why),
        }
    }
}

impl std::error::Error for AccountError {}

impl From<std::io::Error> for AccountError {
    fn from(e: std::io::Error) -> Self {
        AccountError::Io(e.to_string())
    }
}

/// What one `sync_links` run did. Names are entry names in the account dir.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SyncReport {
    /// Links created or re-pointed.
    pub linked: Vec<String>,
    /// Links already pointing at the right shared entry.
    pub unchanged: usize,
    /// Links into the shared dir whose target no longer exists, removed.
    pub pruned: Vec<String>,
    /// Entries that should be links but are something else (regular file,
    /// real dir, foreign symlink). Left as they are.
    pub diverged: Vec<String>,
    /// The shared dir is not a directory; nothing was changed.
    pub shared_missing: bool,
}
