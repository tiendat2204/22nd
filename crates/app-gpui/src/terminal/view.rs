//! The terminal pane entity: draws one session of a `Backend` through [`TerminalElement`]. It
//! owns no session logic: until G5a it keeps the session's [`TerminalState`]; G5a moves that
//! into `WorkspaceCore` and the view reads and writes it there.
//!
//! Per frame (the element's prepaint calls [`TerminalView::prepare`]): measure the cell once per
//! font size, fit the grid to the pane and resize the session only when the grid changes
//! (spike 1's rule), snapshot the screen, plan the rows and the cursor ([`super::paint`]).
//! Nothing repaints while idle: frames come from the parser wakeup, input, and the cursor
//! blink, whose timer runs only while the pane and the window are focused and `cursor_blink`
//! is on.

use std::sync::Arc;
use std::time::{Duration, Instant};

use gpui::{
    point, px, App, Bounds, Context, FocusHandle, Focusable, InteractiveElement as _, IntoElement,
    ParentElement as _, Pixels, Render, ScrollDelta, ScrollEvent, Styled as _, Subscription, Task,
    Window,
};
use twenty2nd_client::Backend;
use twenty2nd_core::commands::Platform;
use twenty2nd_core::geom::vec2;
use twenty2nd_core::input::{InputEvent, WheelUnit};
use twenty2nd_core::terminal::colors::{match_tint, Dim, TermLook};
use twenty2nd_core::terminal::find::{spans, FindBar};
use twenty2nd_core::terminal::input::translate;
use twenty2nd_core::terminal::{blink_visible, exit_message, grid_size, TerminalState};
use twenty2nd_core::waker::Waker;
use twenty2nd_design::theme::t;
use twenty2nd_design::tokens::CURSOR_BLINK_MS;
use twenty2nd_design::Rgba;
use twenty2nd_proto::SessionId;
use twenty2nd_term::Size;

use super::element::TerminalElement;
use super::metrics::{measure_cell, CellMetrics};
use super::paint::{plan_cursor, plan_rows, CursorPaint, RowPaint};
use crate::color::hsla;
use crate::keymap::TERMINAL;
use crate::waker::waker_for;

/// Shown while the session has no screen yet (connecting, or it just vanished).
pub const PLACEHOLDER: &str = "connecting…";

/// What the last frame showed, for tests and callers (never pixels).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct FrameInfo {
    /// The placeholder, for want of a screen.
    pub placeholder: bool,
    /// The exit line, once the process has ended.
    pub exit: Option<String>,
    /// The cursor was drawn.
    pub cursor: bool,
}

/// The colours a frame paints besides the cells'.
#[derive(Debug, Clone, Copy)]
pub struct SceneColors {
    pub selection: Rgba,
    pub current_match: Rgba,
    pub match_tint: Rgba,
    pub term_fg: Rgba,
    pub term_bg: Rgba,
    pub dim: Rgba,
    pub faint: Rgba,
}

/// One frame's plan, for the element to shape and paint.
pub enum Scene {
    Placeholder {
        text: &'static str,
        font_size: f32,
        colors: SceneColors,
    },
    Grid(Box<GridScene>),
}

pub struct GridScene {
    /// Top-left of cell (0, 0), in window coordinates.
    pub origin: gpui::Point<Pixels>,
    pub cell: CellMetrics,
    pub font_size: f32,
    pub rows: Vec<RowPaint>,
    pub cursor: Option<CursorPaint>,
    /// The IME composition, drawn at the cursor (G3 fills it).
    pub preedit: Option<(String, gpui::Point<Pixels>)>,
    /// The exit line and where its row starts.
    pub exit: Option<(String, gpui::Point<Pixels>)>,
    pub colors: SceneColors,
}

pub struct TerminalView {
    backend: Arc<dyn Backend>,
    state: TerminalState,
    focus: FocusHandle,
    /// The caller's pane focus.
    focused: bool,
    /// The window is the key window.
    window_active: bool,
    /// The cell, and the font size it was measured at.
    metrics: Option<(f32, CellMetrics)>,
    /// Grid origin from the last frame (window coordinates).
    origin: gpui::Point<Pixels>,
    /// The blink clock's zero (`TerminalState::blink_since` counts seconds from it).
    clock_zero: Instant,
    /// Repaints at each blink phase change, while blinking.
    blink: Option<Task<()>>,
    /// The find bar, while open (G7 mounts its field; the view draws its matches).
    find: Option<FindBar>,
    renders: u64,
    frame: FrameInfo,
    waker: Waker,
    activation: Option<Subscription>,
}

impl TerminalView {
    /// The view of session `id`, drawn from `backend.screen(id)` each frame. It does not touch
    /// the backend's wakeup (one slot, the owner's): the owner routes screen and info changes
    /// to [`waker`](Self::waker), which repaints this view.
    pub fn new(
        backend: Arc<dyn Backend>,
        id: SessionId,
        platform: Platform,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut state = TerminalState::new(id);
        state.set_platform(platform);
        let waker = waker_for(cx, |_: &mut TerminalView, cx| cx.notify());
        TerminalView {
            backend,
            state,
            focus: cx.focus_handle(),
            focused: false,
            window_active: true,
            metrics: None,
            origin: gpui::Point::default(),
            clock_zero: cx.background_executor().now(),
            blink: None,
            find: None,
            renders: 0,
            frame: FrameInfo::default(),
            waker,
            activation: None,
        }
    }

    pub fn state(&self) -> &TerminalState {
        &self.state
    }

    pub fn state_mut(&mut self) -> &mut TerminalState {
        &mut self.state
    }

    /// The waker that repaints this view (the parser wakeup goes here).
    pub fn waker(&self) -> Waker {
        self.waker.clone()
    }

    /// The find bar, while open.
    pub fn find(&self) -> Option<&FindBar> {
        self.find.as_ref()
    }

    pub fn find_mut(&mut self) -> Option<&mut FindBar> {
        self.find.as_mut()
    }

    /// Open (`Some`) or close (`None`) the find bar; its matches are highlighted.
    pub fn set_find(&mut self, find: Option<FindBar>) {
        self.find = find;
    }

    /// The caller focused or unfocused this pane.
    pub fn set_focused(&mut self, focused: bool, cx: &mut Context<Self>) {
        if self.focused != focused {
            self.focused = focused;
            self.sync_blink(cx);
            cx.notify();
        }
    }

    pub fn is_focused(&self) -> bool {
        self.focused
    }

    /// See [`TerminalState::set_pane`].
    pub fn set_pane(&mut self, surface: Rgba, level: f32, pad: f32) {
        self.state.set_pane(surface, level, pad);
    }

    /// Font size, contrast and cursor from the settings. The caller notifies (`cx.notify()`):
    /// the next frame applies it, and starts or stops the blink timer.
    pub fn set_look(&mut self, look: TermLook) {
        self.state.set_look(look);
    }

    /// The font size (clamped to the settings' range); the grid follows on the next frame,
    /// which the caller asks for (`cx.notify()`).
    pub fn set_font_size(&mut self, pt: f32) {
        let look = TermLook {
            font_size: pt,
            ..self.state.look
        };
        self.state.set_look(look);
    }

    /// The cell last measured.
    pub fn cell(&self) -> Option<CellMetrics> {
        self.metrics.map(|(_, m)| m)
    }

    /// Grid origin (top-left of cell (0, 0)) in the last frame.
    pub fn origin(&self) -> gpui::Point<Pixels> {
        self.origin
    }

    /// Frames rendered (flat while idle).
    pub fn render_count(&self) -> u64 {
        self.renders
    }

    /// What the last frame showed.
    pub fn frame(&self) -> &FrameInfo {
        &self.frame
    }

    fn blink_on(&self) -> bool {
        self.state.look.blink && self.focused && self.window_active
    }

    fn clock(&self, cx: &App) -> f64 {
        let now = cx.background_executor().now();
        now.saturating_duration_since(self.clock_zero).as_secs_f64()
    }

    fn period() -> u64 {
        (CURSOR_BLINK_MS as u64).max(1)
    }

    /// Start or stop the blink timer to match the settings and the focus.
    fn sync_blink(&mut self, cx: &mut Context<Self>) {
        if !self.blink_on() {
            self.blink = None;
            self.state.blink_since = None;
        } else if self.blink.is_none() {
            self.restart_blink(cx);
        }
    }

    /// Start the blink cycle over in its visible phase (typing does this).
    pub fn restart_blink(&mut self, cx: &mut Context<Self>) {
        if !self.blink_on() {
            return;
        }
        self.state.blink_since = Some(self.clock(cx));
        // Each wait runs to the next phase boundary counted from `blink_since`, so the frames
        // stay on the phase changes however late a timer fires.
        self.blink = Some(cx.spawn(async move |this, cx| loop {
            let Ok(Some(wait)) = this.update(cx, |v, cx| v.until_next_phase(cx)) else {
                break;
            };
            cx.background_executor().timer(wait).await;
            if this.update(cx, |_, cx| cx.notify()).is_err() {
                break;
            }
        }));
    }

    /// Time from now to the blink's next phase change (`None` while not blinking).
    fn until_next_phase(&self, cx: &App) -> Option<Duration> {
        let since = self.state.blink_since?;
        let period = Self::period();
        let elapsed = ((self.clock(cx) - since).max(0.0) * 1000.0).round() as u64;
        Some(Duration::from_millis(period - elapsed % period))
    }

    /// The cursor's blink phase is the visible one (always, while not blinking).
    fn blink_phase_visible(&self, cx: &App) -> bool {
        match self.state.blink_since {
            Some(since) if self.blink_on() => {
                let elapsed = Duration::from_secs_f64((self.clock(cx) - since).max(0.0));
                blink_visible(elapsed, Self::period())
            }
            _ => true,
        }
    }

    /// Plan the frame in `bounds` (the whole pane): the element's prepaint.
    pub fn prepare(
        &mut self,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Scene {
        let theme = t();
        let colors = SceneColors {
            selection: theme.selection,
            current_match: theme.waiting,
            match_tint: match_tint(theme),
            term_fg: theme.term_fg,
            term_bg: theme.term_bg,
            dim: theme.dim,
            faint: theme.faint,
        };
        let font_size = self.state.look.font_size;
        let cell = match self.metrics {
            Some((size, m)) if size == font_size => m,
            _ => {
                let m = measure_cell(window, font_size);
                self.metrics = Some((font_size, m));
                m
            }
        };
        let pad = self.state.pad;
        let scale = window.scale_factor();
        let snap = |v: f32| (v * scale).round() / scale;
        let origin = point(
            px(snap(f32::from(bounds.origin.x) + pad)),
            px(snap(f32::from(bounds.origin.y) + pad)),
        );
        self.origin = origin;
        let inner = vec2(
            f32::from(bounds.size.width) - 2.0 * pad,
            f32::from(bounds.size.height) - 2.0 * pad,
        );
        let id = self.state.id;
        let size = grid_size(inner, vec2(cell.w, cell.h));
        self.resize_to(size);

        let Some(screen) = self.backend.screen(id) else {
            self.frame = FrameInfo {
                placeholder: true,
                ..FrameInfo::default()
            };
            return Scene::Placeholder {
                text: PLACEHOLDER,
                font_size,
                colors,
            };
        };
        if self
            .state
            .selection
            .as_mut()
            .is_some_and(|s| !s.follow(&screen))
        {
            self.state.selection = None;
        }
        // The pane's own fill (or the terminal background) is what default-background text sits
        // on; a level of 1.0 leaves the text as it is.
        let dim = (self.state.surface.is_some() || self.state.text_level < 1.0).then(|| Dim {
            level: self.state.text_level,
            surface: self.state.surface.unwrap_or(theme.term_bg),
        });
        let spans = self.find.as_ref().map(|f| {
            spans(
                f.matches(),
                f.current(),
                screen.display_offset,
                screen.size.rows,
                screen.size.cols,
            )
        });
        let find = spans.as_deref();
        let rows = plan_rows(
            &screen,
            theme,
            &self.state.look,
            dim,
            self.state.selection.as_ref(),
            find,
            &mut self.state.contrast,
        );
        let composing = !self.state.preedit.is_empty();
        let active = self.focused && self.window_active;
        let visible = !composing && self.blink_phase_visible(cx);
        let cursor = plan_cursor(&screen, theme, self.state.look.cursor, active, visible);
        let at_cursor = point(
            origin.x + px(cell.w * f32::from(screen.cursor.0)),
            origin.y + px(cell.h * f32::from(screen.cursor.1)),
        );
        let exit = self
            .backend
            .info(id)
            .and_then(|i| i.exit)
            .map(|e| exit_message(e.code));
        self.frame = FrameInfo {
            placeholder: false,
            exit: exit.clone(),
            cursor: cursor.is_some(),
        };
        let exit_at = point(
            px(f32::from(bounds.origin.x) + pad),
            px(f32::from(bounds.origin.y + bounds.size.height) - pad - cell.h),
        );
        Scene::Grid(Box::new(GridScene {
            origin,
            cell,
            font_size,
            rows,
            cursor,
            preedit: composing.then(|| (self.state.preedit.clone(), at_cursor)),
            exit: exit.map(|e| (e, exit_at)),
            colors,
        }))
    }

    /// Tell the session the grid size, only when it changed (a pixel-level resize that keeps
    /// the grid sends nothing). A resize ends the selection.
    fn resize_to(&mut self, size: Size) {
        if self.state.last_size == Some(size) {
            return;
        }
        if let Err(e) = self.backend.resize(self.state.id, size) {
            eprintln!("22nd: terminal resize failed: {e:#}");
        }
        self.state.last_size = Some(size);
        self.state.selection = None;
    }

    /// The wheel scrolls the scrollback (core's translation; fractions carry over).
    fn on_scroll(&mut self, ev: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        let id = self.state.id;
        let (Some(screen), Some(cell)) = (self.backend.screen(id), self.cell()) else {
            return;
        };
        let (unit, delta_y) = match ev.delta {
            ScrollDelta::Pixels(p) => (WheelUnit::Point, f32::from(p.y)),
            ScrollDelta::Lines(l) => (WheelUnit::Line, l.y),
        };
        let input = translate(
            self.state.platform,
            &[InputEvent::MouseWheel { unit, delta_y }],
            self.state.held,
            &screen,
            self.state.selection.is_some(),
            true,
            cell.h,
        );
        self.state.scroll_acc += input.wheel_lines;
        let whole = self.state.scroll_acc.trunc();
        if whole != 0.0 {
            let _ = self.backend.scroll(id, whole as i32);
            self.state.scroll_acc -= whole;
            cx.notify();
        }
        cx.stop_propagation();
    }
}

impl Focusable for TerminalView {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for TerminalView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        self.renders += 1;
        if self.activation.is_none() {
            self.window_active = window.is_window_active();
            self.activation = Some(cx.observe_window_activation(window, |v, window, cx| {
                v.window_active = window.is_window_active();
                v.sync_blink(cx);
                cx.notify();
            }));
        }
        self.sync_blink(cx);
        let mut pane = gpui::div()
            .id(("terminal", self.state.id))
            .track_focus(&self.focus)
            .key_context(TERMINAL)
            .size_full()
            .on_scroll(cx.listener(Self::on_scroll));
        // The caller paints the pane's surface when it set one; else the terminal background.
        if self.state.surface.is_none() {
            pane = pane.bg(hsla(t().term_bg));
        }
        pane.child(TerminalElement::new(cx.entity()))
    }
}
