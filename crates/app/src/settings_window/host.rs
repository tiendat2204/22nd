//! Where the Settings window is drawn (spike, phase 3 task 1): a second native window (an
//! egui immediate viewport) or, as the fallback, a sheet over the main window. Pages call
//! [`show`] with their body and never know which.
//!
//! Immediate, not deferred: the body borrows the workspace's state (`&mut AccountsPanel`,
//! `&mut NotifyGlue`), which a `'static + Send + Sync` deferred callback cannot.

use eframe::egui::{
    self, Align2, Id, Key, Modifiers, Order, Rect, Sense, UiBuilder, ViewportBuilder,
    ViewportClass, ViewportCommand, ViewportId,
};
use twenty2nd_ui::theme::t;

/// Which host draws the Settings window.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Host {
    /// A second native window.
    Viewport,
    /// A full-height sheet over the main window.
    #[cfg_attr(
        not(test),
        allow(dead_code, reason = "the fallback host; no platform uses it today")
    )]
    Sheet,
}

/// The spike's result: a native second window on macOS and Windows.
pub const HOST: Host = Host::Viewport;

/// Source of the settings window's `ViewportId::from_hash_of`.
pub const VIEWPORT: &str = "22nd-settings";

/// Window size (both hosts) and the native window's minimum (shared with the gpui window).
const SIZE: egui::Vec2 = egui::vec2(
    twenty2nd_core::settings_nav::WINDOW_SIZE.0,
    twenty2nd_core::settings_nav::WINDOW_SIZE.1,
);
const MIN_SIZE: egui::Vec2 = egui::vec2(
    twenty2nd_core::settings_nav::MIN_SIZE.0,
    twenty2nd_core::settings_nav::MIN_SIZE.1,
);
/// The sheet keeps this much of the main window around it.
const SHEET_MARGIN: f32 = 24.0;
/// The sheet's scrim: `t().bg` at this opacity.
const SCRIM: f32 = 0.6;
/// Settings card corner radius (the rounded language).
const SHEET_RADIUS: u8 = 10;

/// One open Settings window's host state.
#[derive(Debug)]
pub struct HostState {
    host: Host,
    /// Raise the window on the next pass (it was opened again while open).
    focus: bool,
    /// Opened at launch: the main window comes up over a window created in the first pass,
    /// so raise it on the second (review A5).
    focus_after_first: bool,
}

impl HostState {
    pub fn new(host: Host) -> Self {
        HostState {
            host,
            focus: false,
            focus_after_first: false,
        }
    }

    /// Opened at launch: raise the window on the pass after the one that creates it.
    pub fn focus_after_first_pass(&mut self) {
        self.focus_after_first = true;
    }

    /// Bring the open window to the front on the next pass (once).
    pub fn request_focus(&mut self) {
        self.focus = true;
    }

    #[cfg(test)]
    pub fn focus_requested(&self) -> bool {
        self.focus
    }
}

/// What the host saw this pass.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct HostOut {
    /// The owner closed the window (close button, ⌘W / Ctrl+W).
    pub close: bool,
}

/// Draw the Settings window around `body`. Call it every pass while it is open: an
/// immediate viewport not shown in a pass is closed by egui.
pub fn show(
    ctx: &egui::Context,
    state: &mut HostState,
    body: impl FnMut(&mut egui::Ui),
) -> HostOut {
    match state.host {
        Host::Viewport => show_viewport(ctx, state, body),
        Host::Sheet => show_sheet(ctx, body),
    }
}

fn viewport_id() -> ViewportId {
    ViewportId::from_hash_of(VIEWPORT)
}

fn builder() -> ViewportBuilder {
    let builder = ViewportBuilder::default()
        .with_title("Settings")
        .with_inner_size(SIZE)
        .with_min_inner_size(MIN_SIZE);
    // Mac: the traffic lights sit over the left column, as in the mockup. Windows keeps the
    // native frame, as the main window does.
    #[cfg(target_os = "macos")]
    let builder = builder
        .with_fullsize_content_view(true)
        .with_titlebar_shown(false)
        .with_title_shown(false);
    builder
}

fn show_viewport(
    ctx: &egui::Context,
    state: &mut HostState,
    mut body: impl FnMut(&mut egui::Ui),
) -> HostOut {
    let id = viewport_id();
    if std::mem::take(&mut state.focus) {
        ctx.send_viewport_cmd_to(id, ViewportCommand::Focus);
    }
    let (close, refocus) = ctx.show_viewport_immediate(id, builder(), |ui, class| {
        // Embedded (no native windows: headless tests) the input is the main window's: its
        // close request and shortcuts are not ours.
        let native = class == ViewportClass::Immediate;
        let (close_requested, close_key, quit_key, settings_key) = if native {
            ui.input_mut(|i| {
                (
                    i.viewport().close_requested(),
                    i.consume_key(Modifiers::COMMAND, Key::W),
                    i.consume_key(Modifiers::MAC_CMD, Key::Q),
                    // ⌘, / Ctrl+, here is the one window already open: keep it in front.
                    i.consume_key(Modifiers::COMMAND, Key::Comma),
                )
            })
        } else {
            (false, false, false, false)
        };

        if quit_key {
            // Quit through the main window's close request, so the quit guard still asks.
            // The main window comes forward too: the guard's prompt is drawn there, and
            // would sit hidden behind this window.
            ui.ctx()
                .send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Focus);
            ui.ctx()
                .send_viewport_cmd_to(ViewportId::ROOT, ViewportCommand::Close);
        }
        ui.painter().rect_filled(ui.max_rect(), 0.0, t().bg);
        body(ui);
        (close_requested || close_key, settings_key)
    });
    if refocus {
        // Sent from the main pass, as an `open` while open does.
        ctx.send_viewport_cmd_to(id, ViewportCommand::Focus);
    }
    if std::mem::take(&mut state.focus_after_first) {
        state.focus = true;
        ctx.request_repaint();
    }
    HostOut { close }
}

/// The sheet's areas: `"scrim"` and `"panel"`.
fn sheet_id(part: &str) -> Id {
    Id::unique((VIEWPORT, part))
}

fn show_sheet(ctx: &egui::Context, mut body: impl FnMut(&mut egui::Ui)) -> HostOut {
    let screen = ctx.content_rect();
    egui::Area::new(sheet_id("scrim"))
        .order(Order::Foreground)
        .fixed_pos(screen.min)
        .show(ctx, |ui| {
            // Takes the clicks the panes would get.
            ui.allocate_rect(screen, Sense::click());
            ui.painter()
                .rect_filled(screen, 0.0, t().bg.gamma_multiply(SCRIM));
        });
    let size =
        SIZE.min((screen.size() - egui::Vec2::splat(2.0 * SHEET_MARGIN)).max(egui::Vec2::ZERO));
    let panel = Rect::from_center_size(screen.center(), size);
    egui::Area::new(sheet_id("panel"))
        .order(Order::Foreground)
        .pivot(Align2::LEFT_TOP)
        .fixed_pos(panel.min)
        .show(ctx, |ui| {
            ui.set_min_size(size);
            ui.set_max_size(size);
            ui.painter().rect_filled(panel, SHEET_RADIUS, t().bg);
            ui.painter().rect_stroke(
                panel,
                SHEET_RADIUS,
                egui::Stroke::new(1.0, t().rule),
                egui::StrokeKind::Inside,
            );
            ui.scope_builder(UiBuilder::new().max_rect(panel), |ui| {
                ui.set_clip_rect(panel);
                body(ui);
            });
        });
    let close = ctx.input_mut(|i| i.consume_key(Modifiers::COMMAND, Key::W));
    HostOut { close }
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::time::Duration;

    use eframe::egui::{
        self, Context, FullOutput, Key, Modifiers, RawInput, Rect, ViewportCommand, ViewportEvent,
        ViewportId, ViewportInfo,
    };

    use super::{Host, VIEWPORT};
    use crate::settings_window::SettingsWindow;

    thread_local! {
        /// The settings viewport's input for its next pass (what a native window would deliver).
        static CHILD: RefCell<RawInput> = RefCell::new(RawInput::default());
        /// Settings passes run so far on this thread.
        static CHILD_PASSES: Cell<usize> = const { Cell::new(0) };
    }

    fn screen() -> Rect {
        Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1280.0, 800.0))
    }

    /// A context that opens real (not embedded) viewports, with a stand-in for eframe's
    /// immediate renderer: it runs the settings pass on `CHILD`'s input, as eframe does with
    /// the second window's events.
    fn native_ctx() -> Context {
        let ctx = Context::default();
        ctx.set_embed_viewports(false);
        Context::set_immediate_viewport_renderer(|ctx, viewport| {
            let mut input = CHILD.with(|c| std::mem::take(&mut *c.borrow_mut()));
            input.viewport_id = viewport.ids.this;
            input.screen_rect = Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(860.0, 620.0),
            ));
            input.viewports.entry(viewport.ids.this).or_default();
            let mut cb = viewport.viewport_ui_cb;
            CHILD_PASSES.with(|n| n.set(n.get() + 1));
            ctx.run_ui(input, |ui| cb(ui)).textures_delta.clear();
        });
        ctx
    }

    fn settings_id() -> ViewportId {
        ViewportId::from_hash_of(VIEWPORT)
    }

    fn key(key: Key, modifiers: Modifiers) -> egui::Event {
        egui::Event::Key {
            key,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers,
        }
    }

    /// The settings window's next pass gets these events (and a close request when `close`).
    fn child_input(events: Vec<egui::Event>, close: bool) {
        CHILD.with(|c| {
            let mut input = RawInput {
                events,
                ..Default::default()
            };
            if close {
                input.viewports.insert(
                    settings_id(),
                    ViewportInfo {
                        events: vec![ViewportEvent::Close],
                        ..Default::default()
                    },
                );
            }
            *c.borrow_mut() = input;
        });
    }

    /// One main-window pass; `drawn` counts the body's calls.
    fn frame_with(
        ctx: &Context,
        win: &mut SettingsWindow,
        events: Vec<egui::Event>,
        drawn: &Cell<usize>,
    ) -> FullOutput {
        let input = RawInput {
            screen_rect: Some(screen()),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            win.show_with(ui.ctx(), |ui| {
                drawn.set(drawn.get() + 1);
                ui.label("Settings body");
            });
        });
        out.textures_delta.clear();
        out
    }

    fn frame(ctx: &Context, win: &mut SettingsWindow) -> FullOutput {
        frame_with(ctx, win, vec![], &Cell::new(0))
    }

    fn commands(out: &FullOutput, id: ViewportId) -> Vec<ViewportCommand> {
        out.viewport_output
            .get(&id)
            .map(|v| v.commands.clone())
            .unwrap_or_default()
    }

    fn focus_count(out: &FullOutput) -> usize {
        commands(out, settings_id())
            .iter()
            .filter(|c| **c == ViewportCommand::Focus)
            .count()
    }

    #[test]
    fn open_twice_keeps_one_viewport_and_focuses_it() {
        let ctx = native_ctx();
        let mut win = SettingsWindow::with_host(Host::Viewport);
        win.open(None);
        let first = frame(&ctx, &mut win);
        assert!(first.viewport_output.contains_key(&settings_id()));
        assert_eq!(first.viewport_output.len(), 2, "root and Settings only");
        assert_eq!(focus_count(&first), 0, "a new window is focused by the OS");
        win.open(None);
        assert!(win.is_open());
        let second = frame(&ctx, &mut win);
        let ids: Vec<ViewportId> = second.viewport_output.keys().copied().collect();
        assert_eq!(ids.len(), 2, "one Settings window: {ids:?}");
        assert_eq!(
            ids.iter().filter(|id| **id == settings_id()).count(),
            1,
            "{ids:?}"
        );
        let settings = &second.viewport_output[&settings_id()];
        assert_eq!(settings.parent, ViewportId::ROOT);
        assert_eq!(settings.builder.title.as_deref(), Some("Settings"));
        assert_eq!(focus_count(&second), 1, "the open window is focused once");
        let third = frame(&ctx, &mut win);
        assert_eq!(focus_count(&third), 0, "focus is sent once per request");
        assert!(third.viewport_output.contains_key(&settings_id()));
    }

    #[test]
    fn the_viewport_is_860_by_620_at_least_640_by_420() {
        let ctx = native_ctx();
        let mut win = SettingsWindow::with_host(Host::Viewport);
        win.open(None);
        let out = frame(&ctx, &mut win);
        let builder = &out.viewport_output[&settings_id()].builder;
        assert_eq!(builder.inner_size, Some(egui::vec2(860.0, 620.0)));
        assert_eq!(builder.min_inner_size, Some(egui::vec2(640.0, 420.0)));
        if cfg!(target_os = "macos") {
            assert_eq!(builder.fullsize_content_view, Some(true));
            assert_eq!(builder.titlebar_shown, Some(false));
            assert_eq!(builder.title_shown, Some(false));
        } else {
            assert_eq!(builder.fullsize_content_view, None, "native frame");
            assert_eq!(builder.titlebar_shown, None, "native frame");
        }
    }

    #[test]
    fn close_request_closes_settings_only() {
        let ctx = native_ctx();
        let mut win = SettingsWindow::with_host(Host::Viewport);
        win.open(None);
        frame(&ctx, &mut win);
        child_input(vec![], true);
        let out = frame(&ctx, &mut win);
        assert!(!win.is_open());
        assert!(
            !commands(&out, ViewportId::ROOT).contains(&ViewportCommand::Close),
            "the main window stays"
        );
        let after = frame(&ctx, &mut win);
        assert!(!after.viewport_output.contains_key(&settings_id()));
    }

    #[test]
    fn cmd_w_in_settings_closes_settings_only() {
        let ctx = native_ctx();
        let mut win = SettingsWindow::with_host(Host::Viewport);
        win.open(None);
        frame(&ctx, &mut win);
        child_input(vec![key(Key::W, Modifiers::COMMAND)], false);
        let out = frame(&ctx, &mut win);
        assert!(!win.is_open());
        assert!(!commands(&out, ViewportId::ROOT).contains(&ViewportCommand::Close));
    }

    #[test]
    fn cmd_q_in_settings_asks_the_main_window_to_close() {
        let ctx = native_ctx();
        let mut win = SettingsWindow::with_host(Host::Viewport);
        win.open(None);
        frame(&ctx, &mut win);
        child_input(vec![key(Key::Q, Modifiers::MAC_CMD)], false);
        let out = frame(&ctx, &mut win);
        // Through the main window's close request, so the quit guard still asks.
        assert!(commands(&out, ViewportId::ROOT).contains(&ViewportCommand::Close));
        // And brings it forward: the guard's prompt is drawn there, not behind Settings.
        assert!(commands(&out, ViewportId::ROOT).contains(&ViewportCommand::Focus));
        assert!(win.is_open(), "Settings goes when the app goes");
    }

    /// ⌘, pressed in the Settings window keeps the one window, in front; nothing new opens.
    #[test]
    fn cmd_comma_in_settings_focuses_it() {
        let ctx = native_ctx();
        let mut win = SettingsWindow::with_host(Host::Viewport);
        win.open(None);
        frame(&ctx, &mut win);
        child_input(vec![key(Key::Comma, Modifiers::COMMAND)], false);
        let out = frame(&ctx, &mut win);
        assert!(win.is_open());
        let ids: Vec<ViewportId> = out.viewport_output.keys().copied().collect();
        assert_eq!(ids.len(), 2, "root and Settings only: {ids:?}");
        assert_eq!(focus_count(&out), 1, "the Settings window is focused");
        assert!(
            !commands(&out, ViewportId::ROOT).contains(&ViewportCommand::Focus),
            "the main window stays behind"
        );
    }

    #[test]
    fn closed_window_draws_nothing() {
        let ctx = native_ctx();
        let mut win = SettingsWindow::with_host(Host::Viewport);
        let drawn = Cell::new(0);
        let passes = CHILD_PASSES.with(Cell::get);
        let mut out = frame_with(&ctx, &mut win, vec![], &drawn);
        for _ in 0..3 {
            out = frame_with(&ctx, &mut win, vec![], &drawn);
        }
        assert_eq!(drawn.get(), 0);
        assert_eq!(CHILD_PASSES.with(Cell::get), passes);
        let ids: Vec<ViewportId> = out.viewport_output.keys().copied().collect();
        assert_eq!(ids, vec![ViewportId::ROOT]);
        assert_eq!(
            out.viewport_output[&ViewportId::ROOT].repaint_delay,
            Duration::MAX,
            "no repaint requested"
        );
        // Opened and closed again: the same.
        win.open(None);
        frame_with(&ctx, &mut win, vec![], &drawn);
        win.close();
        let drawn_open = drawn.get();
        frame_with(&ctx, &mut win, vec![], &drawn);
        let out = frame_with(&ctx, &mut win, vec![], &drawn);
        assert_eq!(drawn.get(), drawn_open);
        assert!(!out.viewport_output.contains_key(&settings_id()));
    }

    #[test]
    fn sheet_host_draws_inside_the_main_viewport() {
        let ctx = native_ctx();
        let mut win = SettingsWindow::with_host(Host::Sheet);
        win.open(None);
        let drawn = Cell::new(0);
        let passes = CHILD_PASSES.with(Cell::get);
        let out = frame_with(&ctx, &mut win, vec![], &drawn);
        assert_eq!(drawn.get(), 1, "the body is drawn in the main pass");
        assert_eq!(CHILD_PASSES.with(Cell::get), passes, "no second window");
        let ids: Vec<ViewportId> = out.viewport_output.keys().copied().collect();
        assert_eq!(ids, vec![ViewportId::ROOT]);
        assert!(!out.shapes.is_empty());
        // The panel is centred, 860×620, on the scrim.
        let panel = ctx.memory(|m| m.area_rect(super::sheet_id("panel")));
        let panel = panel.expect("the sheet panel is an area");
        assert_eq!(panel.size(), egui::vec2(860.0, 620.0));
        assert_eq!(panel.center(), screen().center());
        // ⌘W closes it.
        frame_with(
            &ctx,
            &mut win,
            vec![key(Key::W, Modifiers::COMMAND)],
            &drawn,
        );
        assert!(!win.is_open());
    }

    #[test]
    fn the_sheet_fits_a_small_window() {
        let ctx = native_ctx();
        let mut win = SettingsWindow::with_host(Host::Sheet);
        win.open(None);
        let input = RawInput {
            screen_rect: Some(Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(800.0, 500.0),
            )),
            ..Default::default()
        };
        ctx.run_ui(input, |ui| win.show_with(ui.ctx(), |_| {}))
            .textures_delta
            .clear();
        let panel = ctx
            .memory(|m| m.area_rect(super::sheet_id("panel")))
            .expect("the sheet panel is an area");
        assert_eq!(panel.size(), egui::vec2(752.0, 452.0), "window minus 24 px");
    }
}
