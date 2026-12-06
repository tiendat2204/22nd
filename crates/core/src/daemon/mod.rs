//! Starting up and staying connected: the daemon link, the wiring of backend and workspace, the
//! error gate shown when the daemon cannot be used, the quit guard and the startup stage.

pub mod bundle_paths;
#[cfg(unix)]
pub mod gate;
#[cfg(unix)]
pub mod link;
pub mod quit;
pub mod scope;
pub mod stage;
pub mod wiring;

#[cfg(unix)]
pub use gate::{DaemonGate, GateAction};
pub use quit::QuitGuard;
pub use stage::Stage;
