//! Claude Code / Codex accounts for 22nd (M3): registry, per-account config
//! dirs sharing `~/.claude` / `~/.codex`, `claude`/`codex` shims and the zsh
//! `ZDOTDIR` wrapper. This file is frozen after Track S (F adds the
//! `home` re-exports).

pub mod home;
pub mod layout;
pub mod link;
pub mod mcp;
pub mod model;
pub mod runner;
pub mod shim;
pub mod status;
pub mod store;
pub mod zsh;

pub use home::{AccountsHome, RemoveOutcome, ShellEnv};
pub use layout::{Layout, SharedDirs};
pub use model::*;
