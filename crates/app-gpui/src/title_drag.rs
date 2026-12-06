//! The window has a transparent title bar and the app owns the drag (`app_owns_titlebar_drag`):
//! a mouse-down on empty title space moves the window, a double-click runs the system's title
//! bar action (zoom by default). Interactive children call `cx.stop_propagation()` in their own
//! mouse-down handler, so pressing them never drags.

use gpui::{Div, InteractiveElement as _, MouseButton};

pub fn drag_area(d: Div) -> Div {
    d.on_mouse_down(MouseButton::Left, |ev, window, _| {
        if ev.click_count == 2 {
            window.titlebar_double_click();
        } else {
            window.start_window_move();
        }
    })
}
