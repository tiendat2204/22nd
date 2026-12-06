//! The notify chip's menu (egui's `status_line::chip_menu`): one switch per setting — keep
//! awake while agents run, notifications, Claude, Codex — from core's
//! [`NotifyChip::menu_items`]. A switch sends its [`StatusAction`]; the owner applies it and
//! the next model shows the new state. The menu stays open so several can be flipped.

use gpui::{
    div, px, App, Bounds, FocusHandle, InteractiveElement as _, ParentElement as _, Pixels,
    Styled as _, Window,
};
use twenty2nd_core::models::measure::TextStyle;
use twenty2nd_core::notify::{NotifyChip, StatusAction};
use twenty2nd_design::theme::t;

use crate::color::hsla;
use crate::kit::measure::font_for;
use crate::kit::popover::{popover, Popover};
use crate::kit::toggle;
use crate::status_line::OnAction;

/// The menu's width and row height.
pub const WIDTH: f32 = 280.0;
pub const ROW_H: f32 = 32.0;

/// The debug selector of each row's switch, top to bottom.
pub const SWITCHES: [&str; 4] = [
    "chip-keep-awake",
    "chip-notifications",
    "chip-claude",
    "chip-codex",
];

/// The menu for `chip` under (or above) `anchor`; it takes the keyboard through `focus`
/// (so Esc closes it). Set the dismiss callback with [`Popover::on_dismiss`].
pub fn chip_menu(
    chip: &NotifyChip,
    anchor: Bounds<Pixels>,
    focus: &FocusHandle,
    on_action: OnAction,
) -> Popover {
    let theme = t();
    let (font, size) = font_for(TextStyle::Body);
    let rows = chip.menu_items().into_iter().zip(SWITCHES);
    let content = div()
        .track_focus(focus)
        .debug_selector(|| "chip-menu".into())
        .w(px(WIDTH))
        .py(px(6.))
        .font_family(font.family)
        .text_size(px(size))
        .children(rows.map(
            |((label, on, action), selector): ((&str, bool, StatusAction), &str)| {
                let send = on_action.clone();
                div()
                    .h(px(ROW_H))
                    .px(px(12.))
                    .flex()
                    .items_center()
                    .justify_between()
                    .text_color(hsla(theme.fg))
                    .child(label)
                    .child(
                        toggle(selector, on, move |_, window: &mut Window, cx: &mut App| {
                            send(action, window, cx)
                        })
                        .debug_selector(move || selector.to_owned()),
                    )
            },
        ));
    popover(anchor, content)
}
