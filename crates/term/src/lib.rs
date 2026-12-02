//! Terminal core for 22nd: PTY session and screen snapshot.

mod screen;
mod session;

pub use screen::{palette, Cell, Rgb, Screen, Size};
pub use session::{CommandSpec, Session};
