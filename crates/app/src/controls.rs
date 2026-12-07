//! Function → plate and state → badge, in one place (docs/design/m4/components/README.md,
//! direction A). Every button in the app is a `plate_button` whose variant and icon come from
//! [`spec`]; every status is a `badge` whose kind comes from the mappers below.

use eframe::egui::{self, Align, Layout, Rect, Response, Ui, UiBuilder};

use twenty2nd_ui::plate::PlateButton;

/// The tab bar's icon buttons and tooltips (core's table).
pub use twenty2nd_core::models::controls::{
    bar_tools, new_tab_tool, Tool, CLOSE_TAB_TIP, GROUP_MENU_TIP, NEW_TAB_TIP,
};
/// What a button does, and its plate's variant, icon and label (the table lives in core, so
/// both frontends draw the same buttons).
pub use twenty2nd_core::models::controls::{spec, Action};

/// The plate for `action`, with `label` instead of the default one when given.
pub fn plate(action: Action, label: Option<&str>) -> PlateButton<'_> {
    let (variant, icon, default) = spec(action);
    PlateButton::new(variant, label.unwrap_or(default)).icon(icon)
}

/// Show `action`'s plate (22 px when `small`).
pub fn button(ui: &mut Ui, action: Action, small: bool) -> Response {
    let p = plate(action, None);
    let p = if small { p.small() } else { p };
    p.show(ui).on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// The account status badge (moved to core with the gpui port).
pub use twenty2nd_core::accounts::view::account_badge;

/// Run `add` in a child of `ui` filling `rect`, laid out with `layout` (vertically centred).
pub fn in_rect<R>(
    ui: &mut Ui,
    rect: Rect,
    right_to_left: bool,
    add: impl FnOnce(&mut Ui) -> R,
) -> R {
    let layout = if right_to_left {
        Layout::right_to_left(Align::Center)
    } else {
        Layout::left_to_right(Align::Center)
    };
    let clip = rect.intersect(ui.clip_rect());
    let mut child = ui.new_child(UiBuilder::new().max_rect(rect).layout(layout));
    child.set_clip_rect(clip);
    add(&mut child)
}
