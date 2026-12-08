//! The framework-free core of 22nd: workspace state and logic with no UI-framework dependency.
//! The egui app (`crates/app`) adapts it at the edges; the gpui frontend will do the same.

pub mod accounts;
pub mod commands;
pub mod daemon;
pub mod diagnostics;
#[cfg(any(test, feature = "test-util"))]
pub mod fake_backend;
pub mod features;
pub mod geom;
pub mod glass;
pub mod input;
pub mod instance;
pub mod jobs;
pub mod keybindings;
pub mod launcher;
pub mod models;
pub mod notify;
pub mod prefs;
pub mod quick_terminal;
pub mod settings_nav;
pub mod terminal;
#[cfg(any(test, feature = "test-util"))]
pub mod test_env;
pub mod waker;
pub mod workspace;
