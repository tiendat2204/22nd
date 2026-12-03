//! Agent notifications and keep-awake: pure policy, macOS delivery, power assertion.
//!
//! Everything here is event-driven: the app feeds events in and calls [`Policy::poll`] at the
//! deadline from [`Policy::next_deadline`]; no thread is spawned.

pub mod config;
pub mod keepawake;
pub mod notifier;
pub mod policy;

pub use config::NotifyConfig;
pub use keepawake::{KeepAwake, PowerBackend};
pub use notifier::{FakeNotifier, Notifier, OsascriptNotifier};
pub use policy::{Context, Event, Notification, Policy, Reason};
