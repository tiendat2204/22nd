//! `22nd-daemon`: owns every PTY session and serves them to the app over a Unix socket.
//! Unix only for now: the Windows daemon (named pipes) arrives in W2; until then this library
//! is empty there and the binary exits with a message.

#[cfg(unix)]
pub mod agent_probe;
#[cfg(unix)]
pub mod conn;
#[cfg(unix)]
pub mod fdpass;
#[cfg(unix)]
pub mod handoff;
#[cfg(unix)]
pub mod hook;
#[cfg(unix)]
pub mod kill;
#[cfg(unix)]
pub mod lockfile;
#[cfg(unix)]
pub mod park;
#[cfg(unix)]
pub mod registry;
#[cfg(unix)]
pub mod report;
#[cfg(unix)]
pub mod server;
