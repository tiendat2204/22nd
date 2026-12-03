//! Terminal core for 22nd: PTY session and screen snapshot.

mod input;
mod screen;
mod search;
mod session;
pub mod state;

pub use input::{encode_key, encode_paste, encode_text, Key, Mods};
pub use screen::{palette, Cell, Rgb, Screen, Size};
pub use search::{Match, SearchOpts};
pub use session::{CommandSpec, Exit, Frozen, Session, TermEvent};
