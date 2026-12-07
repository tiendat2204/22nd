//! Claude Code / Codex accounts for 22nd (M3): registry, per-account config
//! dirs sharing `~/.claude` / `~/.codex`, `claude`/`codex` shims and the zsh
//! `ZDOTDIR` wrapper. This file is frozen after Track S (F adds the
//! `home` re-exports).

pub mod home;
#[cfg(unix)]
pub mod hooks;
pub mod layout;
#[cfg(unix)]
pub mod link;
pub mod mcp;
pub mod model;
#[cfg(unix)]
pub mod runner;
#[cfg(unix)]
pub mod shim;
pub mod status;
pub mod store;
#[cfg(unix)]
pub mod zsh;

pub use home::{AccountsHome, RemoveOutcome, ShellEnv};
pub use layout::{Layout, SharedDirs};
pub use model::*;
