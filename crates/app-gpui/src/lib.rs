//! 22nd's gpui frontend (macOS): views over the framework-free `twenty2nd-core` and
//! `twenty2nd-design` crates. A library so the Harness (`tests/support`) can drive the whole app;
//! the binary is `src/main.rs`.

pub mod app;
pub mod badge;
pub mod band;
pub mod color;
pub mod diff_view;
pub mod find_bar;
// Add repo's folder picker (and its test fake).
pub mod folder_picker;
pub mod fonts;
pub mod gate_view;
pub mod ime_probe;
pub mod keymap;
pub mod kit;
pub mod launcher;
pub mod menu;
pub mod palette;
pub mod popover;
// G11: the shot / idle scripts' probes.
pub mod probe;
// F5: the Quick Terminal window and its global hotkey.
pub mod quick;
#[cfg(target_os = "macos")]
pub mod quick_mac;
pub mod running;
pub mod settings_store;
pub mod settings_window;
pub mod shared_core;
pub mod shell;
pub mod sidebar;
// Rex UI G7: sidebar row drag and drop.
pub mod sidebar_dnd;
pub mod stage;
pub mod status_line;
pub mod terminal;
pub mod title_drag;
pub mod waker;
// G11 fix round 1: the wall clock views read (tests inject it).
pub mod wall_clock;
// G10: Glass and the Dock icon.
pub mod app_icon;
pub mod glass;
#[cfg(target_os = "macos")]
pub mod glass_mac;
// Rex adopt (A2 scaffold; G1, G3, G7, G8 fill them).
pub mod activity_view;
pub mod notify_mac;
pub mod sound;
pub mod tab_status;
pub mod title_tools;
