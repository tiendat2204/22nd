//! Wire protocol between the 22nd app and `22nd-daemon`: messages, length-prefixed postcard
//! frames, screen row diffs, the app data paths and the daemon build id.

pub mod build_id;
pub mod diff;
pub mod frame;
pub mod hook;
pub mod msg;
pub mod paths;
pub mod resume;

pub use diff::{apply, diff, DiffError, ScreenUpdate, MAX_CELLS};
pub use msg::*;
pub use resume::{ResumeId, ResumeRef};
