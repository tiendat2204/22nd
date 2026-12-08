//! The small widget kit the gpui views are built from (gpui has no stock controls, and gpui-kit
//! is on another gpui rev): icon glyphs, icon buttons, the status mark and its spinner, the text
//! field over [`text_buffer::TextBuffer`], a dropdown, a segmented control, a toggle, a popover,
//! and [`measure::GpuiMeasure`] for core's view-models.
//!
//! Colours come from the current theme (`design::theme::t()`), except where a function takes a
//! theme. Colour only where it carries meaning (design decision 11): status marks, the toggle's
//! "on" accent and the selection; everything else is neutral.

pub mod button;
pub mod dropdown;
pub mod icon;
pub mod logo;
pub mod measure;
pub mod menu;
pub mod popover;
pub mod radius;
pub mod segmented;
pub mod spinner;
pub mod status_mark;
pub mod text_buffer;
pub mod text_field;
pub mod toggle;

use gpui::App;

pub use button::{icon_button, icon_button_toggled};
pub use icon::icon;
pub use segmented::segmented;
pub use status_mark::status_mark;
pub use toggle::toggle;

/// The kit's key bindings: the `TextField`, `Dropdown` and `Popover` contexts.
pub fn bind_keys(cx: &mut App) {
    text_field::bind_keys(cx);
    dropdown::bind_keys(cx);
    popover::bind_keys(cx);
    menu::bind_keys(cx);
}
