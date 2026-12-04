//! Claude Code / Codex usage quota per account (M5) for the 22nd status bar.
//!
//! - Claude: the account's OAuth access token is read from the macOS Keychain with
//!   `/usr/bin/security`, held only in a zeroize-on-drop buffer for one call, and sent only to
//!   `https://api.anthropic.com/api/oauth/usage` through `/usr/bin/curl`'s stdin (never argv).
//!   This is the owner's scoped exception to the no-credentials rule (spec, "Quota Claude").
//! - Codex: the real `codex app-server` runs through the account's 22nd shim and answers
//!   `account/rateLimits/read`; 22nd never opens `auth.json`.
//!
//! Nothing in this crate logs. Errors are fixed short reasons, never subprocess output.

pub mod claude;
pub mod codex;
mod control;
mod model;
#[cfg(unix)]
mod proc;
#[cfg(unix)]
mod secret;
pub mod service;
mod sha256;
pub mod time;

pub use control::FetchControl;
pub use model::*;
pub use service::{
    Fetcher, LiveFetcher, ServiceConfig, UsageEntry, UsageService, UsageSettings, WINDOWS_PENDING,
};
pub use twenty2nd_accounts::{AccountId, Tool};
