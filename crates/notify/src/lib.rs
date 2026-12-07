//! Agent notifications and keep-awake: pure policy, macOS delivery, power assertion.
//!
//! Everything here is event-driven: the app feeds events in and calls [`Policy::poll`] at the
//! deadline from [`Policy::next_deadline`]; no thread is spawned.

pub mod config;
pub mod keepawake;
pub mod notifier;
pub mod policy;

pub use config::NotifyConfig;
pub use keepawake::{default_power, KeepAwake, NullPower, PowerBackend};
#[cfg(target_os = "macos")]
pub use notifier::OsascriptNotifier;
pub use notifier::{default_notifier, FakeNotifier, Notifier, NullNotifier};
pub use policy::{Context, Event, Notification, Phase, Policy, Reason};
