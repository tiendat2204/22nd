//! The terminal pane entity: draws one session of a `Backend` through [`TerminalElement`]. It
//! owns no session logic. In the workspace its [`TerminalState`] lives in `WorkspaceCore`
//! (`core.terminal(id)`, made by the shell with `terminal_or_insert`): the view reads and writes
//! it there, so the core's epoch and close logic (which drop states) and the shell (which drops
//! the views of dropped states) agree. Standalone (tests) the view keeps its own state.
//!
//! Per frame (the element's prepaint calls [`TerminalView::prepare`]): measure the cell once per
//! font size, fit the grid to the pane and resize the session only when the grid changes
//! (spike 1's rule), snapshot the screen, plan the rows and the cursor ([`super::paint`]).
//! Nothing repaints while idle: frames come from the parser wakeup, input, and the cursor
//! blink, whose timer runs only while the pane and the window are focused and `cursor_blink`
//! is on.
//!
//! Input (G3): key presses ([`super::input::key_events`]), the input handler's text and
//! composition ([`super::ime`]), the clipboard actions and the wheel become core
//! `InputEvent`s; each batch goes through core's `translate_with` (G1: with the state's
//! text-editing keys) and its bytes to `backend.write`. Only the caller's focused pane types;
//! the wheel scrolls any hovered pane. A composition ends
//! (committed where it was typed) on blur, on window deactivation, when the pane loses the
//! caller's focus, before a key that types, before a paste and on a mouse press: gpui cannot
//! tell macOS to discard it, so the model commits rather than leave it open.
//!
//! Copy mode (F3, ⇧⌘X): while `TerminalState::copy` is on, every key press goes to core's
//! `CopyMode` and none reaches the session (⌘ chords stay the app's; ⌘V pastes nothing; the
//! element registers no input handler, so no text or composition arrives either). Each frame
//! feeds it the screen with the rows-scrolled count read on both sides of it; its cursor is
//! drawn as a block and its selection through the mouse selection's overlay. A press in the
//! pane, the pane losing the focus, a resize or the session ending leaves it; `/` and `?`
//! leave it for the find bar. The owner hears `CopyMode` and redraws the pane header's mark.
//! A yank that could not read every line under its selection copies nothing: the owner hears
//! `CopyCancelled` and warns. A frame skipped (the count moved while the screen was read)
//! still gives copy mode the clock, so a yank's wait runs out under any output.
//!
//! Files or folders dropped from Finder (E4, Rex's Insert File) type their backslash-escaped
//! paths (core's `dropped_paths_text`) into the pane under the pointer as one paste, and that
//! pane takes the keys as on a click; the owner hears `Dropped`. Only gpui's `ExternalPaths`
//! drops land here: a tab drag is a `DraggedTab`, which the shell's root takes.
//!
//! ⌘V (G2) goes through core's `paste_plan`: files copied in Finder type their escaped paths
//! as a drop does (gpui gives them before the pasteboard string, which is only their names);
//! an image alone (a screenshot copied with ⌃⇧⌘4) is saved under `$TMPDIR/22nd-paste` and its
//! path typed; anything else pastes its text. A refused name or image: the owner hears
//! `PasteRefused` and warns.
//!
//! Links (G3, Rex's clickable links; core's `links`): while ⌘ is held over an `http(s)://`,
//! `file://` or `mailto:` link in the grid, the frame underlines it and the element shows the
//! pointing-hand cursor over its cells. ⌘-click opens it (`cx.open_url`) for web links; a
//! `file` or `mailto` link follows `links_open_apps`: Always opens, Ask has the owner show the
//! dialog band (`AskOpenLink`), Never has it warn (`LinkRefused`). A ⌘-click on a link takes
//! the keys like any press but starts no selection and sends nothing to the session; a plain
//! click, or a ⌘-click off a link, selects as before. 22nd never reports the mouse to the
//! program (no mouse-reporting modes in `Screen`), so a program's mouse mode changes nothing.

use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

use std::ops::Range;

use gpui::{
    point, px, size, AnyElement, App, Bounds, ClipboardEntry, ClipboardItem, Context, Entity,
    EntityInputHandler, EventEmitter, ExternalPaths, FocusHandle, Focusable, HoverListenerMode,
    InteractiveElement as _, IntoElement, KeyDownEvent, ModifiersChangedEvent, MouseButton,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, ParentElement as _, Pixels, Render, ScrollDelta,
    ScrollEvent, StatefulInteractiveElement as _, Styled as _, Subscription, Task, UTF16Selection,
    Window,
};
use twenty2nd_client::Backend;
use twenty2nd_core::commands::Platform;
use twenty2nd_core::geom::{vec2, Pos2};
use twenty2nd_core::input::{ImeEvent, InputEvent, WheelUnit};
use twenty2nd_core::terminal::colors::{match_tint, Dim, TermLook};
use twenty2nd_core::terminal::copy_mode::{
    Cancelled, CopyFrame, CopyKey, CopyMode, CopyOut, ViewScroll,
};
use twenty2nd_core::terminal::find::{spans, FindBar};
use twenty2nd_core::terminal::input::{dropped_paths_text, translate, translate_with};
use twenty2nd_core::terminal::links::{link_at, open_decision, Link, LinkOpen};
use twenty2nd_core::terminal::paste::{
    paste_dir, paste_plan, resolve_paste, ClipEntry, PastePlan, PasteRefusal,
};
use twenty2nd_core::terminal::selection::{row_span, Anchored, Point, Unit};
use twenty2nd_core::terminal::{blink_visible, cell_at, exit_message, grid_size, TerminalState};
use twenty2nd_core::waker::Waker;
use twenty2nd_design::theme::t;
use twenty2nd_design::tokens::CURSOR_BLINK_MS;
use twenty2nd_design::Rgba;
use twenty2nd_proto::SessionId;
use twenty2nd_term::{Screen, Size};
use unicode_segmentation::UnicodeSegmentation as _;

use super::element::TerminalElement;
use super::ime::{strip_c0, ImeModel};
use super::input::{copy_key, key_events, modifiers};
use super::metrics::{measure_cell, CellMetrics};
use super::paint::{plan_copy_cursor, plan_cursor, plan_rows, CursorPaint, RowPaint};
use crate::color::hsla;
use crate::find_bar::{self, BarLook, FindField, FindInputs};
use crate::keymap::{Copy, CopySelection, Find, FindNext, FindPrev, Paste, Quit, TERMINAL};
use crate::kit::text_field::{FieldEvent, NavKey, TextField};
use crate::waker::waker_for;

/// gpui's clipboard entry as core's (G2's `paste_plan`).
fn clip_entry(entry: ClipboardEntry) -> ClipEntry {
    match entry {
        ClipboardEntry::String(s) => ClipEntry::Text(s.into_text()),
        ClipboardEntry::ExternalPaths(p) => ClipEntry::Paths(p.paths().to_vec()),
        ClipboardEntry::Image(image) => ClipEntry::Image {
            ext: image.format.extension(),
            bytes: image.bytes,
        },
    }
}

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
    /// Copy mode's cursor cell, when copy mode is on and its cursor is in view (F3).
    pub copy_cursor: Option<Point>,
}

/// The colours a frame paints besides the cells'.
#[derive(Debug, Clone, Copy)]
pub struct SceneColors {
    pub selection: Rgba,
    pub current_match: Rgba,
    pub match_tint: Rgba,
    pub term_fg: Rgba,
    pub term_bg: Rgba,
    /// Under the IME preedit: the pane surface when the caller set one, else `term_bg`.
    pub preedit_bg: Rgba,
    pub dim: Rgba,
    pub faint: Rgba,
}

/// What the view tells its owner.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TerminalEvent {
    /// A mouse press in the pane (it took the keyboard focus; the owner focuses the pane).
    Pressed,
    /// Files were dropped on the pane (E4): `typed` when their paths went in (after a
    /// `Pressed`; the owner closes what an outside press closes), `skipped` names refused.
    Dropped { typed: bool, skipped: usize },
    /// Copy mode began or ended in this pane (F3): the owner redraws the header's mark.
    CopyMode,
    /// A copy-mode yank was cancelled (F3): the clipboard is untouched; the owner warns
    /// (`copy_mode::cancel_notice`).
    CopyCancelled(Cancelled),
    /// ⌘V typed less than the clipboard held (G2): refused file names, or an image too large
    /// or not saved. The owner warns (`PasteRefusal::notice`).
    PasteRefused(PasteRefusal),
    /// G3: ⌘-click on a `file://` or `mailto:` link with `links_open_apps` at Ask: the owner
    /// asks in the dialog band (`core.ask_open_link`) and opens it when confirmed.
    AskOpenLink(String),
    /// G3: the same with `links_open_apps` at Never: nothing opened; the owner warns
    /// (`links::REFUSED_NOTICE`).
    LinkRefused,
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
    /// G3: the cells of the link under the pointer while ⌘ is held, as (row, start, end)
    /// column ranges (end exclusive): the element shows the pointing hand over them.
    pub link: Vec<(u16, u16, u16)>,
}

pub use crate::shared_core::SharedCore;

/// Where a view's [`TerminalState`] lives.
enum Home {
    /// Its own (standalone views); `None` only while a method has it out.
    Own(Option<Box<TerminalState>>),
    /// `core.terminal(id)`; gone once the core drops the session.
    Core(SharedCore),
}

/// A read of the view's state: its own, or the core's (tests).
#[cfg(any(test, feature = "test-support"))]
pub enum StateRef<'a> {
    Own(&'a TerminalState),
    Core(std::cell::Ref<'a, TerminalState>),
}

#[cfg(any(test, feature = "test-support"))]
impl std::ops::Deref for StateRef<'_> {
    type Target = TerminalState;
    fn deref(&self) -> &TerminalState {
        match self {
            StateRef::Own(s) => s,
            StateRef::Core(r) => r,
        }
    }
}

pub struct TerminalView {
    backend: Arc<dyn Backend>,
    id: SessionId,
    home: Home,
    /// What [`Self::state`] shows once the core has dropped the session (its view goes next).
    gone: TerminalState,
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
    renders: u64,
    frame: FrameInfo,
    waker: Waker,
    activation: Option<Subscription>,
    blur: Option<Subscription>,
    /// The input method's composition (the preedit core draws is `state.preedit`).
    ime: ImeModel,
    /// The cell a left press started on, while the button is down, and the unit a double- or
    /// triple-click selects (G4; `None` for a single click).
    press: Option<(Point, Option<Unit>)>,
    /// The pane, last frame (window coordinates): what "hovered" means for the wheel.
    bounds: Option<Bounds<Pixels>>,
    /// The cursor cell, last frame (where the candidate window goes).
    cursor_cell: Option<Point>,
    /// G7: the find bar's field while the bar is open, what reached the bar since its last
    /// update, and the timer for its next due frame (debounce, lost-search retry).
    find_ui: Option<FindField>,
    find_in: FindInputs,
    find_timer: Option<Task<()>>,
    /// F3: wakes copy mode while a yank waits for rows to scroll into view.
    copy_timer: Option<Task<()>>,
    /// G2: where a pasted image is saved (`paste_dir()`; tests set a temp dir).
    paste_dir: PathBuf,
    /// The pointer is over the pane (gpui's hover, so a band or popover over it counts as
    /// off it).
    hovered: bool,
    /// G3: the link under the pointer while ⌘ is held, as the last frame drew it.
    link: Option<Link>,
    /// G3: the last press was a ⌘-click on a link (its double-click opens nothing more).
    link_opened: bool,
}

impl EventEmitter<TerminalEvent> for TerminalView {}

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
        Self::with_home(backend, id, Home::Own(Some(Box::new(state))), cx)
    }

    /// The view of session `id` whose state is `core.terminal(id)` (the shell makes it first).
    pub fn in_core(
        core: SharedCore,
        backend: Arc<dyn Backend>,
        id: SessionId,
        cx: &mut Context<Self>,
    ) -> Self {
        // The view's clock is the core's (`WorkspaceCore::clock`): the find bar's frames and
        // the cursor blink run on the one clock the core's frames use.
        let now = cx.background_executor().now();
        let since = Duration::from_secs_f64(core.with(|c| c.clock(now)));
        let mut view = Self::with_home(backend, id, Home::Core(core), cx);
        view.clock_zero = now.checked_sub(since).unwrap_or(now);
        view
    }

    fn with_home(
        backend: Arc<dyn Backend>,
        id: SessionId,
        home: Home,
        cx: &mut Context<Self>,
    ) -> Self {
        let waker = waker_for(cx, |_: &mut TerminalView, cx| cx.notify());
        TerminalView {
            backend,
            id,
            home,
            gone: TerminalState::new(id),
            focus: cx.focus_handle(),
            focused: false,
            window_active: true,
            metrics: None,
            origin: gpui::Point::default(),
            clock_zero: cx.background_executor().now(),
            blink: None,
            renders: 0,
            frame: FrameInfo::default(),
            waker,
            activation: None,
            blur: None,
            ime: ImeModel::default(),
            press: None,
            bounds: None,
            cursor_cell: None,
            find_ui: None,
            find_in: FindInputs::default(),
            find_timer: None,
            copy_timer: None,
            paste_dir: paste_dir(),
            hovered: false,
            link: None,
            link_opened: false,
        }
    }

    /// Save pasted images in `dir` instead of `$TMPDIR/22nd-paste` (tests).
    #[cfg(any(test, feature = "test-support"))]
    pub fn set_paste_dir(&mut self, dir: PathBuf) {
        self.paste_dir = dir;
    }

    /// The session can take a paste: it has a screen, the pane has been laid out, and the
    /// process has not ended.
    fn takes_input(&self) -> bool {
        self.backend.screen(self.id).is_some()
            && self.cell().is_some()
            && !self.backend.info(self.id).is_some_and(|i| i.exit.is_some())
    }

    /// The input method's model (the open composition, if any).
    pub fn ime(&self) -> &ImeModel {
        &self.ime
    }

    /// The session this view draws.
    pub fn session(&self) -> SessionId {
        self.id
    }

    /// The session's state held for reading (tests; the view itself reads through
    /// [`Self::read_state`]).
    #[cfg(any(test, feature = "test-support"))]
    pub fn state(&self) -> StateRef<'_> {
        match &self.home {
            Home::Own(Some(s)) => StateRef::Own(s),
            Home::Own(None) => StateRef::Own(&self.gone),
            Home::Core(core) => std::cell::Ref::filter_map(core.peek(), |c| c.terminal(self.id))
                .map_or(StateRef::Own(&self.gone), StateRef::Core),
        }
    }

    /// Read the session's state for one step (the stale `gone` one once the core dropped it).
    pub fn read_state<R>(&self, f: impl FnOnce(&TerminalState) -> R) -> R {
        match &self.home {
            Home::Own(Some(s)) => f(s),
            Home::Own(None) => f(&self.gone),
            Home::Core(core) => core.with(|c| f(c.terminal(self.id).unwrap_or(&self.gone))),
        }
    }

    /// Run `f` with the view and its state (`None` once the core dropped the session). Never
    /// nested: the helpers it calls take the state as a parameter.
    fn with_state<R>(&mut self, f: impl FnOnce(&mut Self, &mut TerminalState) -> R) -> Option<R> {
        match &mut self.home {
            Home::Own(slot) => {
                let mut st = slot.take()?;
                let r = f(self, &mut st);
                if let Home::Own(slot) = &mut self.home {
                    *slot = Some(st);
                }
                Some(r)
            }
            Home::Core(core) => {
                // The SharedCore rule: `f` never reaches the core or another view.
                let core = core.clone();
                let id = self.id;
                core.with_mut(|c| c.terminal_mut(id).map(|st| f(self, st)))
            }
        }
    }

    /// The waker that repaints this view (the parser wakeup goes here).
    pub fn waker(&self) -> Waker {
        self.waker.clone()
    }

    /// Open (`Some`) or close (`None`) the find bar (`state.find`); its matches are
    /// highlighted.
    pub fn set_find(&mut self, find: Option<FindBar>) {
        self.with_state(|_, st| st.find = find);
    }

    /// The find bar is open.
    pub fn has_find(&self) -> bool {
        self.read_state(|s| s.find.is_some())
    }

    /// The caller focused or unfocused this pane.
    pub fn set_focused(&mut self, focused: bool, cx: &mut Context<Self>) {
        if self.focused != focused {
            if !focused {
                self.end_composition(cx);
                self.leave_copy_mode(cx);
            }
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
        self.with_state(|_, st| st.set_pane(surface, level, pad));
    }

    /// Font size, contrast and cursor from the settings. The caller notifies (`cx.notify()`):
    /// the next frame applies it, and starts or stops the blink timer.
    pub fn set_look(&mut self, look: TermLook) {
        self.with_state(|_, st| st.set_look(look));
    }

    /// The font size (clamped to the settings' range); the grid follows on the next frame,
    /// which the caller asks for (`cx.notify()`).
    pub fn set_font_size(&mut self, pt: f32) {
        self.with_state(|_, st| {
            let look = TermLook {
                font_size: pt,
                ..st.look
            };
            st.set_look(look);
        });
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
        self.blink_allowed(self.read_state(|s| s.look.blink))
    }

    /// The cursor blinks: the setting, the caller's focus and a key window.
    fn blink_allowed(&self, blink: bool) -> bool {
        blink && self.focused && self.window_active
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
            if self.read_state(|s| s.blink_since.is_some()) {
                self.with_state(|_, st| st.blink_since = None);
            }
        } else if self.blink.is_none() {
            self.restart_blink(cx);
        }
    }

    /// Start the blink cycle over in its visible phase (typing does this).
    pub fn restart_blink(&mut self, cx: &mut Context<Self>) {
        self.with_state(|this, st| this.restart_blink_with(st, cx));
    }

    fn restart_blink_with(&mut self, st: &mut TerminalState, cx: &mut Context<Self>) {
        if !self.blink_allowed(st.look.blink) {
            return;
        }
        st.blink_since = Some(self.clock(cx));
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
        let since = self.read_state(|s| s.blink_since)?;
        let period = Self::period();
        let elapsed = ((self.clock(cx) - since).max(0.0) * 1000.0).round() as u64;
        Some(Duration::from_millis(period - elapsed % period))
    }

    /// The cursor's blink phase is the visible one (always, while not blinking). The caller
    /// checks that the cursor blinks.
    fn blink_phase_visible(&self, since: Option<f64>, cx: &App) -> bool {
        match since {
            Some(since) => {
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
        let font_size = self.read_state(|s| s.look.font_size);
        let fallback = Scene::Placeholder {
            text: PLACEHOLDER,
            font_size,
            colors: Self::colors(None),
        };
        self.with_state(|this, st| this.prepare_with(st, bounds, window, cx))
            .unwrap_or(fallback)
    }

    fn colors(surface: Option<Rgba>) -> SceneColors {
        let theme = t();
        SceneColors {
            selection: theme.selection,
            current_match: theme.waiting,
            match_tint: match_tint(theme),
            term_fg: theme.term_fg,
            term_bg: theme.term_bg,
            preedit_bg: surface.unwrap_or(theme.term_bg),
            dim: theme.dim,
            faint: theme.faint,
        }
    }

    fn prepare_with(
        &mut self,
        st: &mut TerminalState,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Scene {
        let theme = t();
        let colors = Self::colors(st.surface);
        let font_size = st.look.font_size;
        let cell = match self.metrics {
            Some((size, m)) if size == font_size => m,
            _ => {
                let m = measure_cell(window, font_size);
                self.metrics = Some((font_size, m));
                m
            }
        };
        let pad = st.pad;
        self.bounds = Some(bounds);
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
        let id = self.id;
        let size = grid_size(inner, vec2(cell.w, cell.h));
        self.resize_to(st, size);

        let copying = st.copy.is_some();
        let counted = if copying {
            self.backend.scrolled_rows(id)
        } else {
            None
        };
        let Some(screen) = self.backend.screen(id) else {
            self.cursor_cell = None;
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
        if st.selection.as_mut().is_some_and(|s| !s.follow(&screen)) {
            st.selection = None;
        }
        if copying {
            self.copy_frame(st, &screen, counted, window, cx);
        }
        // G3: the link under the pointer, read against this frame's screen (output may have
        // moved it since the pointer last moved).
        self.link = self.link_under(
            window.mouse_position(),
            window.modifiers().platform,
            &screen,
        );
        // The pane's own fill (or the terminal background) is what default-background text sits
        // on; a level of 1.0 leaves the text as it is.
        let dim = (st.surface.is_some() || st.text_level < 1.0).then(|| Dim {
            level: st.text_level,
            surface: st.surface.unwrap_or(theme.term_bg),
        });
        let spans = st.find.as_ref().map(|f| {
            spans(
                f.matches(),
                f.current(),
                screen.display_offset,
                screen.size.rows,
                screen.size.cols,
            )
        });
        let find = spans.as_deref();
        let copy_cursor = st.copy.as_ref().and_then(CopyMode::cursor_point);
        let selected = match &st.copy {
            Some(copy) => copy.selection_points(),
            None => st.selection.as_ref().and_then(Anchored::visible),
        };
        let mut rows = plan_rows(
            &screen,
            theme,
            &st.look,
            dim,
            selected,
            find,
            &mut st.contrast,
        );
        let mut link = Vec::new();
        if let Some(l) = &self.link {
            for row in l.start.1..=l.end.1 {
                let Some(span) = row_span(l.start, l.end, row, screen.size.cols) else {
                    continue;
                };
                if let Some(r) = rows.get_mut(row as usize) {
                    r.underlines.push((span.start, span.end, theme.term_fg));
                }
                link.push((row, span.start, span.end));
            }
        }
        let composing = !st.preedit.is_empty();
        let active = self.focused && self.window_active;
        let blinking = st.look.blink && active;
        let visible = !composing && (!blinking || self.blink_phase_visible(st.blink_since, cx));
        let cursor = match (&st.copy, copy_cursor) {
            (Some(_), Some(at)) => plan_copy_cursor(&screen, theme, at),
            (Some(_), None) => None,
            (None, _) => plan_cursor(&screen, theme, st.look.cursor, active, visible),
        };
        self.cursor_cell = Some(screen.cursor);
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
            copy_cursor,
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
            preedit: composing.then(|| (st.preedit.clone(), at_cursor)),
            exit: exit.map(|e| (e, exit_at)),
            colors,
            link,
        }))
    }

    /// Tell the session the grid size, only when it changed (a pixel-level resize that keeps
    /// the grid sends nothing). A resize ends the selection.
    fn resize_to(&mut self, st: &mut TerminalState, size: Size) {
        if st.last_size == Some(size) {
            return;
        }
        if let Err(e) = self.backend.resize(self.id, size) {
            eprintln!("22nd: terminal resize failed: {e:#}");
        }
        st.last_size = Some(size);
        st.selection = None;
    }

    /// The wheel scrolls the scrollback (core's translation; fractions carry over). Any
    /// hovered pane scrolls, focused or not.
    fn on_scroll(&mut self, ev: &ScrollEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.with_state(|this, st| this.scroll_with(st, ev, cx));
    }

    fn scroll_with(&mut self, st: &mut TerminalState, ev: &ScrollEvent, cx: &mut Context<Self>) {
        let id = self.id;
        let (Some(screen), Some(cell)) = (self.backend.screen(id), self.cell()) else {
            return;
        };
        let hovered = self.bounds.is_some_and(|b| b.contains(&ev.position));
        let (unit, delta_y) = match ev.delta {
            ScrollDelta::Pixels(p) => (WheelUnit::Point, f32::from(p.y)),
            ScrollDelta::Lines(l) => (WheelUnit::Line, l.y),
        };
        let input = translate(
            st.platform,
            &[InputEvent::MouseWheel { unit, delta_y }],
            st.held,
            &screen,
            st.selection.is_some(),
            hovered,
            cell.h,
        );
        if st.find.is_some() && hovered {
            self.find_in.user_input = true;
        }
        if let Some(copy) = &mut st.copy {
            copy.user_scrolled();
        }
        st.scroll_acc += input.wheel_lines;
        let whole = st.scroll_acc.trunc();
        if whole != 0.0 {
            let _ = self.backend.scroll(id, whole as i32);
            st.scroll_acc -= whole;
            cx.notify();
        }
        if hovered {
            cx.stop_propagation();
        }
    }

    /// One batch of input events through core's `translate`, as egui's `handle_input`: only
    /// while the caller has this pane focused. Bytes go to the session (ending a selection,
    /// restarting the blink, and jumping back to the live output when scrolled back).
    fn feed(&mut self, events: &[InputEvent], cx: &mut Context<Self>) {
        self.with_state(|this, st| this.feed_with(st, events, cx));
    }

    fn feed_with(&mut self, st: &mut TerminalState, events: &[InputEvent], cx: &mut Context<Self>) {
        if self.focused {
            self.send_with(st, events, cx);
        }
    }

    /// `feed_with` without the focus check: for a drop, whose pane takes the keys only once the
    /// shell has handled its `Pressed`.
    fn send_with(&mut self, st: &mut TerminalState, events: &[InputEvent], cx: &mut Context<Self>) {
        if events.is_empty() {
            return;
        }
        if st.find.is_some() {
            self.find_in.user_input = true;
        }
        let id = self.id;
        let (Some(screen), Some(cell)) = (self.backend.screen(id), self.cell()) else {
            return;
        };
        let input = translate_with(
            st.platform,
            &st.edit_keys,
            events,
            st.held,
            &screen,
            st.selection.is_some(),
            false,
            cell.h,
        );
        if input.quit {
            cx.defer(|cx| cx.dispatch_action(&Quit));
        }
        if let Some(preedit) = input.preedit {
            st.preedit = preedit;
        }
        if input.copy {
            copy_selection(st, cx);
            // Windows Terminal dismisses the selection on copy (egui does the same there).
            if st.platform == Platform::Windows {
                st.selection = None;
            }
        }
        if !input.bytes.is_empty() {
            st.selection = None;
            self.restart_blink_with(st, cx);
            if screen.display_offset > 0 {
                let _ = self.backend.scroll(id, -(screen.display_offset as i32));
            }
            // Fails only once the session has gone; nothing useful to do with the bytes then.
            let _ = self.backend.write(id, &input.bytes);
        }
        cx.notify();
    }

    /// The open composition as a commit event (C0 controls dropped), and the model emptied.
    fn take_composition(&mut self) -> Option<InputEvent> {
        if !self.ime.is_composing() {
            return None;
        }
        let commit = self.ime.unmark().commit;
        Some(InputEvent::Ime(ImeEvent::Commit(
            strip_c0(&commit).into_owned(),
        )))
    }

    /// End an open composition, committed where it was typed (blur, window deactivation, the
    /// pane losing focus, a mouse press, a paste).
    pub fn end_composition(&mut self, cx: &mut Context<Self>) {
        if let Some(commit) = self.take_composition() {
            self.with_state(|this, st| {
                this.feed_with(st, &[commit], cx);
                // Unfocused, `feed` drops it: the preedit must still go.
                st.preedit.clear();
            });
            cx.notify();
        }
    }

    /// A key press: its `Key` event through `translate`. A key that types ends the composition
    /// first (its word goes out before the key's bytes) and is consumed; anything else (plain
    /// text keys, ⌘ chords the menus may want) propagates, and its text, if any, comes from
    /// the input handler.
    fn on_key_down(&mut self, ev: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.find_field_has_keys(window, cx) {
            // The find bar's field has the keyboard: its keys never reach the PTY.
            let held = modifiers(&ev.keystroke.modifiers);
            self.with_state(|_, st| st.held = held);
            return;
        }
        if self.in_copy_mode() {
            // F3: copy mode takes every key; ⌘ chords stay the app's.
            let held = modifiers(&ev.keystroke.modifiers);
            let key = copy_key(&ev.keystroke);
            self.with_state(|this, st| {
                st.held = held;
                if let (true, Some(key)) = (this.focused, key) {
                    this.copy_key_with(st, key, cx);
                }
            });
            if !ev.keystroke.modifiers.platform {
                cx.stop_propagation();
            }
            return;
        }
        self.with_state(|this, st| this.key_down_with(st, ev, cx));
    }

    fn key_down_with(&mut self, st: &mut TerminalState, ev: &KeyDownEvent, cx: &mut Context<Self>) {
        st.held = modifiers(&ev.keystroke.modifiers);
        if !self.focused {
            return;
        }
        let events = key_events(ev);
        let Some(screen) = self.backend.screen(self.id) else {
            return;
        };
        // G1: the text-editing chords (⌘← ⌘→ ⌘⌫ ⌥← ⌥→) type here when free; a chord bound to
        // a command never arrives (its action stops the key first). A mode that owns the keys
        // (copy mode, F3) must take them above this point, before any `translate_with`.
        let probe = translate_with(
            st.platform,
            &st.edit_keys,
            &events,
            st.held,
            &screen,
            st.selection.is_some(),
            false,
            0.0,
        );
        if probe.bytes.is_empty() {
            // ⌘Q without a handler on the way (the Quit binding normally takes it first).
            if probe.quit {
                self.feed_with(st, &events, cx);
            }
            return;
        }
        let mut batch: Vec<InputEvent> = self.take_composition().into_iter().collect();
        batch.extend(events);
        if st.find.is_some() {
            self.find_in.user_input = true;
        }
        self.feed_with(st, &batch, cx);
        cx.stop_propagation();
    }

    fn on_modifiers_changed(
        &mut self,
        ev: &ModifiersChangedEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let held = modifiers(&ev.modifiers);
        self.with_state(|_, st| st.held = held);
        // G3: pressing or releasing ⌘ over a link shows or hides its underline.
        self.refresh_link(window.mouse_position(), ev.modifiers.platform, cx);
    }

    fn on_copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if !self.focused {
            cx.propagate();
            return;
        }
        if self.in_copy_mode() {
            // ⌘C in copy mode yanks, as `y`.
            self.with_state(|this, st| this.copy_key_with(st, CopyKey::Char('y'), cx));
            return;
        }
        self.feed(&[InputEvent::Copy], cx);
    }

    fn on_copy_selection(&mut self, _: &CopySelection, w: &mut Window, cx: &mut Context<Self>) {
        self.on_copy(&Copy, w, cx);
    }

    fn on_paste(&mut self, _: &Paste, _: &mut Window, cx: &mut Context<Self>) {
        if !self.focused {
            cx.propagate();
            return;
        }
        if self.in_copy_mode() {
            // Nothing reaches the session in copy mode.
            return;
        }
        let Some(item) = cx.read_from_clipboard() else {
            return;
        };
        let entries = item.into_entries().map(clip_entry).collect();
        let Some(plan) = paste_plan(entries) else {
            return;
        };
        // An image is saved only for a session that will receive its path (review M3).
        if matches!(plan, PastePlan::Image { .. }) && !self.takes_input() {
            return;
        }
        let out = resolve_paste(plan, &self.paste_dir, std::time::SystemTime::now());
        if let Some(refused) = out.refused {
            cx.emit(TerminalEvent::PasteRefused(refused));
        }
        if out.text.is_empty() {
            return;
        }
        let mut batch: Vec<InputEvent> = self.take_composition().into_iter().collect();
        batch.push(InputEvent::Paste(out.text));
        self.feed(&batch, cx);
    }

    /// The viewport cell under `pos` (window coordinates) of `screen`.
    fn cell_under(&self, pos: gpui::Point<Pixels>, screen: &Screen) -> Option<Point> {
        let cell = self.cell()?;
        Some(cell_at(
            Pos2::new(f32::from(pos.x), f32::from(pos.y)),
            Pos2::new(f32::from(self.origin.x), f32::from(self.origin.y)),
            vec2(cell.w, cell.h),
            screen.size,
        ))
    }

    /// G3: the viewport cell under `pos` (window coordinates), only inside the grid (no
    /// clamping, so the padding is on no cell).
    fn cell_exact(&self, pos: gpui::Point<Pixels>, screen: &Screen) -> Option<Point> {
        let cell = self.cell()?;
        if cell.w <= 0.0 || cell.h <= 0.0 {
            return None;
        }
        let x = (f32::from(pos.x) - f32::from(self.origin.x)) / cell.w;
        let y = (f32::from(pos.y) - f32::from(self.origin.y)) / cell.h;
        let inside = x >= 0.0
            && y >= 0.0
            && x < f32::from(screen.size.cols)
            && y < f32::from(screen.size.rows);
        inside.then_some((x as u16, y as u16))
    }

    /// G3: the link under `pos` while ⌘ (`cmd`) is held and the pointer is over the pane;
    /// none during a drag.
    fn link_under(&self, pos: gpui::Point<Pixels>, cmd: bool, screen: &Screen) -> Option<Link> {
        if !cmd || !self.hovered || self.press.is_some() {
            return None;
        }
        link_at(screen, self.cell_exact(pos, screen)?)
    }

    /// G3: redraw when the link under the pointer changed (it appears, goes, or is another).
    /// Without ⌘, off the pane or during a drag nothing is looked up: no screen is fetched
    /// (review M5: this runs on every pointer move over every pane). The shell calls it on
    /// every modifiers change too, since a key event reaches only the focused pane.
    pub fn refresh_link(&mut self, pos: gpui::Point<Pixels>, cmd: bool, cx: &mut Context<Self>) {
        let link = if !cmd || !self.hovered || self.press.is_some() {
            None
        } else {
            self.backend
                .screen(self.id)
                .and_then(|s| self.link_under(pos, cmd, &s))
        };
        if link != self.link {
            self.link = link;
            cx.notify();
        }
    }

    /// The pointer moved over the pane (G3: the ⌘ underline follows it).
    fn on_pointer_move(&mut self, ev: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.refresh_link(ev.position, ev.modifiers.platform, cx);
    }

    /// The pointer entered or left the pane (G3: leaving drops the underline).
    fn on_pane_hover(&mut self, hovered: &bool, window: &mut Window, cx: &mut Context<Self>) {
        self.hovered = *hovered;
        self.refresh_link(window.mouse_position(), window.modifiers().platform, cx);
    }

    /// G3: the link a ⌘-click on cell `at` opens: the underlined one when it covers `at`
    /// (what the user saw, even if output moved since the frame; review M2), none when
    /// another link is underlined, else a fresh lookup on `screen`.
    fn link_to_click(&self, screen: &Screen, at: Point) -> Option<Link> {
        match &self.link {
            Some(l) => l.contains(at).then(|| l.clone()),
            None => link_at(screen, at),
        }
    }

    /// G3: open `url` as `links_open_apps` says: web links at once; a `file` or `mailto` link
    /// at once (Always), after the owner's band (Ask), or not at all (Never).
    fn open_link(&mut self, url: String, cx: &mut Context<Self>) {
        let policy = self.read_state(|s| s.links_open_apps);
        match open_decision(&url, policy) {
            LinkOpen::Open => cx.open_url(&url),
            LinkOpen::Ask => cx.emit(TerminalEvent::AskOpenLink(url)),
            LinkOpen::Refuse => cx.emit(TerminalEvent::LinkRefused),
        }
    }

    /// G3: `links_open_apps` for a view with its own state (the shell sets it from the
    /// settings).
    pub fn set_links_open_apps(&mut self, policy: twenty2nd_core::prefs::settings::LinksOpenApps) {
        self.with_state(|_, st| st.links_open_apps = policy);
    }

    /// G3: the link the last frame underlined (tests).
    pub fn hovered_link(&self) -> Option<&Link> {
        self.link.as_ref()
    }

    /// A left press takes the keyboard, ends a composition and the selection; a drag from it
    /// selects (egui's press-drag-release). G4: a double-click selects the word under the
    /// pointer and a triple-click its line, and a drag from either extends by words or lines;
    /// Copy on selection copies it on release (`on_mouse_up`).
    ///
    /// G3: ⌘-click on a link takes the keys too, but selects nothing and opens the link
    /// ([`Self::open_link`]; the first click of a multi-click only).
    fn on_mouse_down(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let screen = self.backend.screen(self.id);
        let link = screen
            .as_ref()
            .filter(|_| ev.modifiers.platform)
            .and_then(|s| self.link_to_click(s, self.cell_exact(ev.position, s)?));
        let opened_before = std::mem::take(&mut self.link_opened);
        self.take_keys(window, cx);
        if let Some(link) = link {
            self.press = None;
            // A second click on the link just opened (AppKit counts a ⌘ double-click) opens
            // nothing more; a ⌘-click AppKit counts as a double-click after a plain click
            // still opens (review M4).
            if ev.click_count <= 1 || !opened_before {
                self.open_link(link.url, cx);
            }
            self.link_opened = true;
            cx.notify();
            return;
        }
        let unit = match ev.click_count {
            2 => Some(Unit::Word),
            n if n >= 3 => Some(Unit::Line),
            _ => None,
        };
        let at = screen
            .as_ref()
            .and_then(|s| self.cell_under(ev.position, s));
        self.press = at.map(|at| (at, unit));
        if let (Some(screen), Some(at), Some(unit)) = (screen, at, unit) {
            self.with_state(|_, st| st.selection = Anchored::by_unit(&screen, at, unit));
        }
        cx.notify();
    }

    /// The pane takes the keyboard, as on a press (the owner focuses it on `Pressed`): a
    /// composition ends, the selection goes, and an open find bar hands the keys back.
    fn take_keys(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.end_composition(cx);
        self.leave_copy_mode(cx);
        window.focus(&self.focus, cx);
        cx.emit(TerminalEvent::Pressed);
        let find_open = self
            .with_state(|_, st| {
                st.selection = None;
                // A click in the terminal gives it the keys back; the bar stays.
                st.find.as_mut().map(FindBar::terminal_clicked).is_some()
            })
            .unwrap_or(false);
        if find_open {
            self.find_in.user_input = true;
        }
    }

    /// Files or folders dropped from Finder: the pane takes the keys and their escaped paths
    /// go in as one paste (bracketed paste applies), as Terminal.app and Rex's Insert File.
    /// The pane may not be focused yet (the shell focuses it on `Pressed`), so this skips the
    /// focus check `feed` makes. `Dropped` then tells the owner, which closes the launcher,
    /// popover and menus (a drop has no mouse-down, so their outside-press handlers never
    /// run) and shows a notice for refused names.
    fn on_drop_paths(
        &mut self,
        paths: &ExternalPaths,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let dropped = dropped_paths_text(paths.paths());
        let typed = !dropped.text.is_empty();
        if typed {
            self.take_keys(window, cx);
            let paste = [InputEvent::Paste(dropped.text)];
            self.with_state(|this, st| this.send_with(st, &paste, cx));
        }
        if typed || dropped.skipped > 0 {
            cx.emit(TerminalEvent::Dropped {
                typed,
                skipped: dropped.skipped,
            });
        }
        cx.notify();
    }

    /// A left drag is under way (the element then follows the pointer window-wide).
    pub fn dragging(&self) -> bool {
        self.press.is_some()
    }

    /// The pointer moved during a left drag, anywhere in the window: the element routes every
    /// move here while [`dragging`](Self::dragging), so the selection keeps following outside
    /// the pane, clamped to the grid by `cell_at` (as egui). A drag that never leaves its press
    /// cell selects nothing (egui's click), so a one-cell selection cannot be made by mouse.
    /// A double- or triple-click selection already exists here, and `drag_to` extends it by
    /// words or lines; if it was dropped mid-drag, it is rebuilt by the same unit from the
    /// press cell, never as a character selection.
    ///
    /// The screen read here can be newer than the last frame's (the daemon mirror moves
    /// between frames), so the selection first follows it, as `prepare` does, and is dropped
    /// when the move cannot be matched; otherwise the pointer's cell would be read against
    /// the old frame's lines.
    pub fn drag_move(&mut self, ev: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some((press, unit)) = self.press else {
            return;
        };
        if ev.pressed_button != Some(MouseButton::Left) {
            return;
        }
        let Some(screen) = self.backend.screen(self.id) else {
            return;
        };
        let Some(at) = self.cell_under(ev.position, &screen) else {
            return;
        };
        let changed = self.with_state(|_, st| {
            if st.selection.as_mut().is_some_and(|s| !s.follow(&screen)) {
                st.selection = None;
            }
            if st.selection.is_none() {
                st.selection = match unit {
                    Some(unit) => Anchored::by_unit(&screen, press, unit),
                    None => (at != press).then(|| Anchored::start(&screen, press)),
                };
            }
            match &mut st.selection {
                Some(sel) => {
                    sel.drag_to(&screen, at);
                    true
                }
                None => false,
            }
        });
        if changed == Some(true) {
            cx.notify();
        }
    }

    /// The left button went up, in the pane or out of it: the drag ends. With Copy on
    /// selection on, a drag, double-click or triple-click that selected copies it as ⌘C does;
    /// the selection stays. A click only cleared the selection (on press), so it copies nothing.
    fn on_mouse_up(&mut self, _: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.press.take().is_none() {
            return;
        }
        self.with_state(|_, st| {
            if st.copy_on_select {
                copy_selection(st, cx);
            }
        });
    }

    /// Copy on selection for a view with its own state (the shell sets it from the settings).
    pub fn set_copy_on_select(&mut self, on: bool) {
        self.with_state(|_, st| st.copy_on_select = on);
    }
}

/// Put the selection's text on the clipboard (⌘C, and Copy on selection); nothing when there
/// is no selection or its text is empty.
fn copy_selection(st: &TerminalState, cx: &mut App) {
    if let Some(sel) = &st.selection {
        let text = sel.text();
        if !text.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
    }
}

/// F3: copy mode (see the module doc and core's `terminal::copy_mode`).
impl TerminalView {
    /// Copy mode is on in this pane.
    pub fn in_copy_mode(&self) -> bool {
        self.read_state(|s| s.copy.is_some())
    }

    /// Enter (`true`) or leave copy mode, as ⇧⌘X does in the workspace (standalone views,
    /// tests).
    pub fn set_copy_mode(&mut self, on: bool, cx: &mut Context<Self>) {
        let changed = self
            .with_state(|_, st| {
                if on == st.copy.is_some() {
                    return false;
                }
                st.copy = on.then(CopyMode::new);
                if on {
                    st.find = None;
                    st.selection = None;
                }
                true
            })
            .unwrap_or(false);
        if changed {
            if !on {
                self.copy_timer = None;
            }
            cx.emit(TerminalEvent::CopyMode);
            cx.notify();
        }
    }

    /// Leave copy mode, if on (a press in the pane, the pane losing the focus, ⌘F).
    fn leave_copy_mode(&mut self, cx: &mut Context<Self>) {
        if self.in_copy_mode() {
            self.set_copy_mode(false, cx);
        }
    }

    /// One key of copy mode's.
    fn copy_key_with(&mut self, st: &mut TerminalState, key: CopyKey, cx: &mut Context<Self>) {
        let Some(copy) = st.copy.as_mut() else {
            return;
        };
        let out = copy.key(key);
        self.copy_apply(st, out, cx);
        cx.notify();
    }

    /// One frame of copy mode. The count is read before (`before`) and after the screen: one
    /// that moved meanwhile cannot be paired with it, so that frame is skipped and another
    /// asked for. The first frame puts the cursor at the terminal cursor.
    fn copy_frame(
        &mut self,
        st: &mut TerminalState,
        screen: &Screen,
        before: Option<u32>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Copy mode takes no text: an open composition is dropped, never typed.
        if self.ime.is_composing() {
            let _ = self.ime.unmark();
        }
        st.preedit.clear();
        let view = cx.entity_id();
        if self.backend.scrolled_rows(self.id) != before {
            // Skipped; the clock still runs (a yank's wait).
            let now = self.clock(cx);
            if let Some(copy) = st.copy.as_mut() {
                let out = copy.tick(now);
                self.copy_apply(st, out, cx);
            }
            window.on_next_frame(move |_, cx| cx.notify(view));
            return;
        }
        let ended = self.backend.info(self.id).is_some_and(|i| i.exit.is_some());
        let now = self.clock(cx);
        let Some(copy) = st.copy.as_mut() else {
            return;
        };
        let out = copy.observe(CopyFrame {
            screen,
            scrolled: before,
            ended,
            now,
        });
        // Drawing now: the scroll or the exit shows on another frame.
        if self.copy_apply(st, out, cx) {
            window.on_next_frame(move |_, cx| cx.notify(view));
        }
    }

    /// Do what copy mode asks: scroll the viewport, fill the clipboard, open the find bar,
    /// leave. True when the pane must be drawn again.
    fn copy_apply(&mut self, st: &mut TerminalState, out: CopyOut, cx: &mut Context<Self>) -> bool {
        let id = self.id;
        let mut again = false;
        if let Some(scroll) = out.scroll {
            match scroll {
                ViewScroll::By(lines) => {
                    let _ = self.backend.scroll(id, lines);
                }
                ViewScroll::To { line, history } => {
                    self.backend.scroll_to(id, line, history);
                }
            }
            again = true;
        }
        if let Some(text) = out.yank.filter(|t| !t.is_empty()) {
            cx.write_to_clipboard(ClipboardItem::new_string(text));
        }
        if let Some(why) = out.cancelled {
            cx.emit(TerminalEvent::CopyCancelled(why));
        }
        if let Some(after) = out.repaint_after {
            self.copy_timer = find_bar::repaint_timer(Some(Duration::from_secs_f64(after)), cx);
        }
        if out.exit {
            st.copy = None;
            self.copy_timer = None;
            if out.find {
                let platform = st.platform;
                st.find
                    .get_or_insert_with(|| FindBar::on(platform))
                    .focus_field();
            }
            cx.emit(TerminalEvent::CopyMode);
            again = true;
        }
        again
    }
}

/// G7: the find bar (see [`crate::find_bar`]).
impl TerminalView {
    /// The find bar's field, while the bar is open (tests type into it, the bar draws it).
    pub fn find_field(&self) -> Option<Entity<TextField>> {
        self.find_ui.as_ref().map(|f| f.field.clone())
    }

    /// The find bar's field holds the window's keyboard.
    fn find_field_has_keys(&self, window: &Window, cx: &App) -> bool {
        self.find_ui
            .as_ref()
            .is_some_and(|f| f.field.read(cx).focus_handle().is_focused(window))
    }

    /// ⌘F: open the bar (or put the cursor back in its field).
    fn on_find(&mut self, _: &Find, _: &mut Window, cx: &mut Context<Self>) {
        if !self.focused {
            cx.propagate();
            return;
        }
        self.leave_copy_mode(cx);
        self.with_state(|_, st| {
            let platform = st.platform;
            st.find
                .get_or_insert_with(|| FindBar::on(platform))
                .focus_field();
        });
        cx.notify();
    }

    fn on_find_next(&mut self, _: &FindNext, _: &mut Window, cx: &mut Context<Self>) {
        self.find_nav(true, cx);
    }

    fn on_find_prev(&mut self, _: &FindPrev, _: &mut Window, cx: &mut Context<Self>) {
        self.find_nav(false, cx);
    }

    /// ⌘G / ⇧⌘G: next / previous match on the next update (only with the bar open).
    fn find_nav(&mut self, forward: bool, cx: &mut Context<Self>) {
        if !self.focused || !self.has_find() {
            cx.propagate();
            return;
        }
        self.find_in.nav = Some(forward);
        cx.notify();
    }

    /// What the bar's field reports: the query, Enter / Shift-Enter (next / previous), Esc.
    pub(crate) fn find_field_event(&mut self, ev: &FieldEvent, cx: &mut Context<Self>) {
        match ev {
            FieldEvent::Changed(q) => {
                self.with_state(|_, st| {
                    if let Some(f) = &mut st.find {
                        q.clone_into(f.query_mut());
                    }
                });
                self.find_in.user_input = true;
            }
            FieldEvent::Submitted { shift } => self.find_in.nav = Some(!shift),
            FieldEvent::Escaped => self.find_in.close = true,
            // A one-line field (egui's): ↑ goes to the start, ↓ to the end.
            FieldEvent::Nav(k @ (NavKey::Up | NavKey::Down)) => {
                let end = *k == NavKey::Down;
                if let Some(f) = &self.find_ui {
                    f.field.update(cx, |f, cx| f.caret_to(end, cx));
                }
                return;
            }
            FieldEvent::Nav(_) => return,
        }
        cx.notify();
    }

    /// The bar's `Aa`.
    pub(crate) fn find_toggle_case(&mut self, cx: &mut Context<Self>) {
        self.with_state(|_, st| {
            if let Some(f) = &mut st.find {
                let case = f.case_sensitive_mut();
                *case = !*case;
            }
        });
        cx.notify();
    }

    /// The bar's ↑ / ↓: step at once (as egui's buttons).
    pub(crate) fn find_step(&mut self, forward: bool, cx: &mut Context<Self>) {
        let (backend, id) = (Arc::clone(&self.backend), self.id);
        let Some(screen) = backend.screen(id) else {
            return;
        };
        self.with_state(|_, st| {
            if let Some(f) = &mut st.find {
                f.navigate(forward, backend.as_ref(), id, &screen);
            }
        });
        cx.notify();
    }

    /// The bar's ×: closes on the next update.
    pub(crate) fn find_close(&mut self, cx: &mut Context<Self>) {
        self.find_in.close = true;
        cx.notify();
    }

    /// A press on the bar stays off the terminal. On a pane without the keyboard it takes
    /// the pane (the owner focuses it on `Pressed`) and gives the field the cursor.
    pub(crate) fn find_bar_pressed(
        &mut self,
        _: &MouseDownEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.stop_propagation();
    }

    /// Any press on the bar (its field, `Aa`, ↑ ↓ ×; the capture phase, before the buttons
    /// stop it): on a pane without the keyboard it takes the pane (the owner focuses it on
    /// `Pressed`) and gives the field the cursor, as egui's bar does.
    pub(crate) fn find_bar_takes_pane(
        &mut self,
        _: &MouseDownEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.focused {
            self.with_state(|_, st| {
                if let Some(f) = &mut st.find {
                    f.focus_field();
                }
            });
            cx.emit(TerminalEvent::Pressed);
        }
        cx.notify();
    }

    /// One frame of the bar (the top of `render`): build the [`FindFrame`] from what arrived
    /// since the last one, run the model's update, move the keyboard to the field when the
    /// model asks, close the bar on Esc / ×, and draw it.
    fn find_frame(&mut self, window: &mut Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        if !self.has_find() {
            // Closed elsewhere (⇧⌘X enters copy mode and drops it): a field that had the
            // keyboard gives it back to the pane, as the bar's own close does.
            let had_keys = self.find_field_has_keys(window, cx);
            self.find_ui = None;
            self.find_timer = None;
            self.find_in = FindInputs::default();
            if had_keys && self.focused {
                window.focus(&self.focus, cx);
            } else if had_keys {
                window.blur(cx);
            }
            return None;
        }
        if self.find_ui.is_none() {
            let query = self.read_state(|s| {
                s.find
                    .as_ref()
                    .map(|f| f.query().to_owned())
                    .unwrap_or_default()
            });
            self.find_ui = Some(FindField::new(&query, cx));
        }
        let field = self.find_ui.as_ref()?.field.clone();
        let field_focused = field.read(cx).focus_handle().is_focused(window);
        let focused = self.focused;
        let frame = self.find_in.take(self.clock(cx), focused);
        let (backend, id) = (Arc::clone(&self.backend), self.id);
        let screen = backend.screen(id);
        // (closed, take the keyboard, next frame due, look)
        let step = self.with_state(|_, st| {
            let find = st.find.as_mut()?;
            let up = match &screen {
                Some(s) => find_bar::update(find, frame, backend.as_ref(), id, s),
                // No screen yet: only Esc / × act.
                None => twenty2nd_core::terminal::find::FindUpdate {
                    outcome: twenty2nd_core::terminal::find::Outcome {
                        close: frame.close,
                        ..Default::default()
                    },
                    repaint_after: None,
                },
            };
            if up.outcome.close {
                st.find = None;
                return Some((true, false, None, None));
            }
            let take = focused && find.want_focus_take();
            if take || field_focused {
                find.field_gained_focus();
            }
            let look = BarLook {
                counter: find.counter(),
                found_nothing: find.found_nothing(),
                case_sensitive: find.case_sensitive(),
                pane_w: None,
            };
            Some((false, take, up.repaint_after, Some(look)))
        });
        let Some(Some((closed, take, after, look))) = step else {
            return None;
        };
        if closed {
            self.find_ui = None;
            self.find_timer = None;
            self.find_in = FindInputs::default();
            if focused {
                window.focus(&self.focus, cx);
            }
            return None;
        }
        if take {
            find_bar::focus_field(&field, window, cx);
        } else if !focused && field_focused {
            // Another pane has the keyboard: this field must not keep it.
            window.blur(cx);
        }
        self.find_timer = find_bar::repaint_timer(after, cx);
        let mut look = look?;
        look.pane_w = self.bounds.map(|b| f32::from(b.size.width));
        Some(find_bar::find_bar(self, &field, look, cx))
    }
}

/// The input method's calls (through [`super::ime::TermInputHandler`], or the Harness). The
/// "document" is the preedit alone; see `ImeModel`.
impl EntityInputHandler for TerminalView {
    fn text_for_range(
        &mut self,
        range: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let (text, r) = self.ime.text_for_range(range);
        *adjusted = Some(r);
        Some(text)
    }

    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.ime.selected_range(),
            reversed: false,
        })
    }

    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        self.ime.marked_range()
    }

    fn unmark_text(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        self.end_composition(cx);
    }

    /// `insertText`: a commit when marked text existed, else typed text.
    fn replace_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.focused || self.in_copy_mode() {
            return;
        }
        let composing = self.ime.is_composing();
        let commit = self.ime.insert_text(range, text).commit;
        let event = if composing {
            InputEvent::Ime(ImeEvent::Commit(strip_c0(&commit).into_owned()))
        } else {
            InputEvent::Text(commit)
        };
        self.feed(&[event], cx);
    }

    /// `setMarkedText`: the preedit (never sent).
    fn replace_and_mark_text_in_range(
        &mut self,
        range: Option<Range<usize>>,
        text: &str,
        selected: Option<Range<usize>>,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.focused || self.in_copy_mode() {
            return;
        }
        self.ime.set_marked_text(range, text, selected);
        let preedit = self.ime.marked().to_owned();
        self.feed(&[InputEvent::Ime(ImeEvent::Preedit(preedit))], cx);
    }

    /// The cursor cell, moved right by the preedit before `range` (one cell per grapheme): the
    /// candidate window opens under it.
    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let cell = self.cell()?;
        let (col, row) = self.cursor_cell?;
        let (prefix, _) = self.ime.text_for_range(0..range.start);
        let cols = f32::from(col) + prefix.graphemes(true).count() as f32;
        Some(Bounds::new(
            point(
                self.origin.x + px(cell.w * cols),
                self.origin.y + px(cell.h * f32::from(row)),
            ),
            size(px(cell.w), px(cell.h)),
        ))
    }

    fn character_index_for_point(
        &mut self,
        _: gpui::Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        None
    }

    fn set_selected_text_range(
        &mut self,
        range: Range<usize>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) {
        self.ime.set_selected_range(range);
    }

    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.ime.text_len())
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
        crate::probe::count(crate::probe::Site::Terminal);
        if self.activation.is_none() {
            self.window_active = window.is_window_active();
            self.activation = Some(cx.observe_window_activation(window, |v, window, cx| {
                v.window_active = window.is_window_active();
                // The input method resets itself on deactivation without telling us.
                if !v.window_active {
                    v.end_composition(cx);
                }
                v.sync_blink(cx);
                cx.notify();
            }));
        }
        if self.blur.is_none() {
            let focus = self.focus.clone();
            self.blur = Some(cx.on_blur(&focus, window, |v, _, cx| v.end_composition(cx)));
        }
        self.sync_blink(cx);
        let bar = self.find_frame(window, cx);
        let mut pane = gpui::div()
            .id(("terminal", self.id))
            .track_focus(&self.focus)
            .key_context(TERMINAL)
            .size_full()
            .on_scroll(cx.listener(Self::on_scroll))
            .on_key_down(cx.listener(Self::on_key_down))
            .on_modifiers_changed(cx.listener(Self::on_modifiers_changed))
            .on_action(cx.listener(Self::on_copy))
            .on_action(cx.listener(Self::on_copy_selection))
            .on_action(cx.listener(Self::on_paste))
            .on_action(cx.listener(Self::on_find))
            .on_action(cx.listener(Self::on_find_next))
            .on_action(cx.listener(Self::on_find_prev))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_move(cx.listener(Self::on_pointer_move))
            .on_hover(cx.listener(Self::on_pane_hover))
            // Typing must not end the hover (gpui's default does until the mouse moves), or ⌘
            // after a command shows no underline over the link it printed (review M1).
            .hover_listener_mode(HoverListenerMode::InputModalityIndependent)
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_drop(cx.listener(Self::on_drop_paths));
        // The caller paints the pane's surface when it set one; else the terminal background.
        if self.read_state(|s| s.surface.is_none()) {
            pane = pane.bg(hsla(t().term_bg));
        }
        pane.child(TerminalElement::new(cx.entity())).children(bar)
    }
}
