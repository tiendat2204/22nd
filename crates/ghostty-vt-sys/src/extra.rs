//! Hand-written counterparts of what bindgen skips in the libghostty-vt 1.0.2 headers: cast
//! macros (`((T)(expr))`), function-like macros and `static inline` helpers. Values are copied
//! from the named header; later tasks append here.

use crate::bindings::{GhosttyColorPaletteMask, GhosttyMode, GhosttyStyle, GhosttyStyleFlags};

// --- style.h ------------------------------------------------------------------------------------

pub const GHOSTTY_STYLE_FLAG_BOLD: GhosttyStyleFlags = 1 << 0;
pub const GHOSTTY_STYLE_FLAG_ITALIC: GhosttyStyleFlags = 1 << 1;
pub const GHOSTTY_STYLE_FLAG_FAINT: GhosttyStyleFlags = 1 << 2;
pub const GHOSTTY_STYLE_FLAG_BLINK: GhosttyStyleFlags = 1 << 3;
pub const GHOSTTY_STYLE_FLAG_INVERSE: GhosttyStyleFlags = 1 << 4;
pub const GHOSTTY_STYLE_FLAG_INVISIBLE: GhosttyStyleFlags = 1 << 5;
pub const GHOSTTY_STYLE_FLAG_STRIKETHROUGH: GhosttyStyleFlags = 1 << 6;
pub const GHOSTTY_STYLE_FLAG_OVERLINE: GhosttyStyleFlags = 1 << 7;
/// `GHOSTTY_STYLE_UNDERLINE_MASK`: the 3-bit underline style above `GHOSTTY_STYLE_UNDERLINE_SHIFT`.
pub const GHOSTTY_STYLE_UNDERLINE_MASK: GhosttyStyleFlags =
    0x7 << crate::bindings::GHOSTTY_STYLE_UNDERLINE_SHIFT;

/// `GHOSTTY_STYLE_UNDERLINE(style)`: the underline style as an int.
pub const fn ghostty_style_underline(style: &GhosttyStyle) -> i32 {
    ((style.flags & GHOSTTY_STYLE_UNDERLINE_MASK) >> crate::bindings::GHOSTTY_STYLE_UNDERLINE_SHIFT)
        as i32
}

// --- modes.h ------------------------------------------------------------------------------------

/// `ghostty_mode_new`: mode value in bits 0–14, ANSI flag in bit 15.
pub const fn ghostty_mode_new(value: u16, ansi: bool) -> GhosttyMode {
    (value & 0x7FFF) | ((ansi as u16) << 15)
}
pub const fn ghostty_mode_value(mode: GhosttyMode) -> u16 {
    mode & 0x7FFF
}
pub const fn ghostty_mode_ansi(mode: GhosttyMode) -> bool {
    (mode >> 15) != 0
}

// ANSI modes.
pub const GHOSTTY_MODE_DISABLE_KEYBOARD: GhosttyMode = ghostty_mode_new(2, true);
pub const GHOSTTY_MODE_INSERT: GhosttyMode = ghostty_mode_new(4, true);
pub const GHOSTTY_MODE_SEND_RECEIVE_MODE: GhosttyMode = ghostty_mode_new(12, true);
pub const GHOSTTY_MODE_LINEFEED: GhosttyMode = ghostty_mode_new(20, true);
// DEC private modes.
pub const GHOSTTY_MODE_CURSOR_KEYS: GhosttyMode = ghostty_mode_new(1, false);
pub const GHOSTTY_MODE_132_COLUMN: GhosttyMode = ghostty_mode_new(3, false);
pub const GHOSTTY_MODE_SLOW_SCROLL: GhosttyMode = ghostty_mode_new(4, false);
pub const GHOSTTY_MODE_REVERSE_COLORS: GhosttyMode = ghostty_mode_new(5, false);
pub const GHOSTTY_MODE_ORIGIN: GhosttyMode = ghostty_mode_new(6, false);
pub const GHOSTTY_MODE_WRAPAROUND: GhosttyMode = ghostty_mode_new(7, false);
pub const GHOSTTY_MODE_AUTOREPEAT: GhosttyMode = ghostty_mode_new(8, false);
pub const GHOSTTY_MODE_MOUSE_EVENT_X10: GhosttyMode = ghostty_mode_new(9, false);
pub const GHOSTTY_MODE_CURSOR_BLINKING: GhosttyMode = ghostty_mode_new(12, false);
pub const GHOSTTY_MODE_CURSOR_VISIBLE: GhosttyMode = ghostty_mode_new(25, false);
pub const GHOSTTY_MODE_ENABLE_MODE_3: GhosttyMode = ghostty_mode_new(40, false);
pub const GHOSTTY_MODE_REVERSE_WRAP: GhosttyMode = ghostty_mode_new(45, false);
pub const GHOSTTY_MODE_ALT_SCREEN_LEGACY: GhosttyMode = ghostty_mode_new(47, false);
pub const GHOSTTY_MODE_KEYPAD_KEYS: GhosttyMode = ghostty_mode_new(66, false);
pub const GHOSTTY_MODE_BACKARROW_KEY_MODE: GhosttyMode = ghostty_mode_new(67, false);
pub const GHOSTTY_MODE_ENABLE_LEFT_AND_RIGHT_MARGIN: GhosttyMode = ghostty_mode_new(69, false);
pub const GHOSTTY_MODE_MOUSE_EVENT_NORMAL: GhosttyMode = ghostty_mode_new(1000, false);
pub const GHOSTTY_MODE_MOUSE_EVENT_BUTTON: GhosttyMode = ghostty_mode_new(1002, false);
pub const GHOSTTY_MODE_MOUSE_EVENT_ANY: GhosttyMode = ghostty_mode_new(1003, false);
pub const GHOSTTY_MODE_FOCUS_EVENT: GhosttyMode = ghostty_mode_new(1004, false);
pub const GHOSTTY_MODE_MOUSE_FORMAT_UTF8: GhosttyMode = ghostty_mode_new(1005, false);
pub const GHOSTTY_MODE_MOUSE_FORMAT_SGR: GhosttyMode = ghostty_mode_new(1006, false);
pub const GHOSTTY_MODE_MOUSE_ALTERNATE_SCROLL: GhosttyMode = ghostty_mode_new(1007, false);
pub const GHOSTTY_MODE_MOUSE_FORMAT_URXVT: GhosttyMode = ghostty_mode_new(1015, false);
pub const GHOSTTY_MODE_MOUSE_FORMAT_SGR_PIXELS: GhosttyMode = ghostty_mode_new(1016, false);
pub const GHOSTTY_MODE_IGNORE_KEYPAD_WITH_NUMLOCK: GhosttyMode = ghostty_mode_new(1035, false);
pub const GHOSTTY_MODE_ALT_ESC_PREFIX: GhosttyMode = ghostty_mode_new(1036, false);
pub const GHOSTTY_MODE_ALT_SENDS_ESCAPE: GhosttyMode = ghostty_mode_new(1039, false);
pub const GHOSTTY_MODE_REVERSE_WRAP_EXTENDED: GhosttyMode = ghostty_mode_new(1045, false);
pub const GHOSTTY_MODE_ALT_SCREEN: GhosttyMode = ghostty_mode_new(1047, false);
pub const GHOSTTY_MODE_SAVE_CURSOR: GhosttyMode = ghostty_mode_new(1048, false);
pub const GHOSTTY_MODE_ALT_SCREEN_SAVE_CURSOR_CLEAR_ENTER: GhosttyMode =
    ghostty_mode_new(1049, false);
pub const GHOSTTY_MODE_BRACKETED_PASTE: GhosttyMode = ghostty_mode_new(2004, false);
pub const GHOSTTY_MODE_SYNCHRONIZED_OUTPUT: GhosttyMode = ghostty_mode_new(2026, false);
pub const GHOSTTY_MODE_GRAPHEME_CLUSTER: GhosttyMode = ghostty_mode_new(2027, false);
pub const GHOSTTY_MODE_REPORT_COLOR_SCHEME: GhosttyMode = ghostty_mode_new(2031, false);
pub const GHOSTTY_MODE_REPORT_VISIBILITY: GhosttyMode = ghostty_mode_new(2033, false);
pub const GHOSTTY_MODE_IN_BAND_SIZE_REPORTS: GhosttyMode = ghostty_mode_new(2048, false);
pub const GHOSTTY_MODE_KITTY_PASTE_EVENTS: GhosttyMode = ghostty_mode_new(5522, false);

// --- color.h ------------------------------------------------------------------------------------

/// `GHOSTTY_COLOR_PALETTE_MASK_SET(mask, index)`.
pub fn ghostty_color_palette_mask_set(mask: &mut GhosttyColorPaletteMask, index: u8) {
    mask.bits[usize::from(index >> 6)] |= 1u64 << (index & 63);
}
/// `GHOSTTY_COLOR_PALETTE_MASK_UNSET(mask, index)`.
pub fn ghostty_color_palette_mask_unset(mask: &mut GhosttyColorPaletteMask, index: u8) {
    mask.bits[usize::from(index >> 6)] &= !(1u64 << (index & 63));
}
/// `GHOSTTY_COLOR_PALETTE_MASK_IS_SET(mask, index)`.
pub fn ghostty_color_palette_mask_is_set(mask: &GhosttyColorPaletteMask, index: u8) -> bool {
    mask.bits[usize::from(index >> 6)] & (1u64 << (index & 63)) != 0
}

// --- types.h ------------------------------------------------------------------------------------

/// `GHOSTTY_INIT_SIZED(type)`: a zeroed sized struct with `.size = sizeof(type)`.
#[macro_export]
macro_rules! ghostty_init_sized {
    ($t:ty) => {{
        // SAFETY: every libghostty-vt sized struct is plain C data for which all-zero is valid,
        // which is what the C macro relies on too.
        let mut v: $t = unsafe { ::core::mem::zeroed() };
        v.size = ::core::mem::size_of::<$t>();
        v
    }};
}
