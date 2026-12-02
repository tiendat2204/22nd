//! `22nd-daemon`: owns every PTY session and serves them to the app over a Unix socket.

pub mod agent_probe;
pub mod conn;
pub mod fdpass;
pub mod handoff;
pub mod kill;
pub mod lockfile;
pub mod registry;
pub mod server;
