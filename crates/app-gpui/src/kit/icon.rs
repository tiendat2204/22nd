//! One Lucide glyph from the bundled subset.

use gpui::{div, px, Div, Hsla, ParentElement as _, SharedString, Styled as _};
use twenty2nd_design::icons::Icon;

use crate::fonts::ICON;

/// `icon` at `size` points (one em square) in `color`.
pub fn icon(icon: Icon, size: f32, color: Hsla) -> Div {
    div()
        .flex_none()
        .font_family(ICON)
        .text_size(px(size))
        .line_height(px(size))
        .text_color(color)
        .child(SharedString::from(icon.char().to_string()))
}
