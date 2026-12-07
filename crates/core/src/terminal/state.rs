//! A terminal pane's per-session state (what a frontend's terminal view keeps between frames)
//! and the grid geometry it is drawn on.

use twenty2nd_design::tokens::LAYOUT_PANE_PAD;
use twenty2nd_design::Rgba;
use twenty2nd_proto::SessionId;
use twenty2nd_term::Size;

use super::colors::{ContrastCache, TermLook};
use super::copy_mode::CopyMode;
use super::find::FindBar;
use super::input::EditKeys;
use super::selection::{Anchored, Point};
use crate::commands::Platform;
use crate::geom::{Pos2, Vec2};
use crate::input::Modifiers;
use crate::prefs::settings::{LinksOpenApps, FONT_MAX, FONT_MIN};

/// Inset between the pane edge and the grid, in points.
pub const PADDING_X: f32 = LAYOUT_PANE_PAD;

/// Grid that fits in `available` points with cells of `cell` points (floored, at least 2x1).
pub fn grid_size(available: Vec2, cell: Vec2) -> Size {
    let fit = |avail: f32, cell: f32, min: u16| -> u16 {
        if cell <= 0.0 || !avail.is_finite() {
            return min;
        }
        ((avail / cell).floor().clamp(0.0, u16::MAX as f32) as u16).max(min)
    };
    Size {
        cols: fit(available.x, cell.x, 2),
        rows: fit(available.y, cell.y, 1),
    }
}

/// The viewport cell under `pos`, clamped to the grid.
pub fn cell_at(pos: Pos2, origin: Pos2, cell: Vec2, size: Size) -> Point {
    let axis = |p: f32, o: f32, c: f32, n: u16| -> u16 {
        let i = if c > 0.0 { ((p - o) / c).floor() } else { 0.0 };
        i.clamp(0.0, n.saturating_sub(1) as f32) as u16
    };
    (
        axis(pos.x, origin.x, cell.x, size.cols),
        axis(pos.y, origin.y, cell.y, size.rows),
    )
}

/// Text shown once the session's process has ended.
pub fn exit_message(code: Option<i32>) -> String {
    match code {
        Some(code) => format!("process exited (code {code})"),
        None => "process exited".to_owned(),
    }
}

/// What a terminal view keeps about its session between frames, whatever draws it. The
/// frontend reads and updates the fields as it lays out, takes input and paints.
pub struct TerminalState {
    pub id: SessionId,
    /// Grid size last sent to the backend.
    pub last_size: Option<Size>,
    /// Uncommitted IME composition, drawn at the cursor; never sent to the PTY.
    pub preedit: String,
    /// Fractional wheel lines not yet applied to the scrollback.
    pub scroll_acc: f32,
    /// Mouse selection, anchored to the text under it; cleared by typing, a click, a resize,
    /// or once that text can no longer be followed.
    pub selection: Option<Anchored>,
    /// The bar was pressed on the last frame.
    pub bar_pressed: bool,
    /// Whose key conventions apply (always `Platform::CURRENT` outside tests).
    pub platform: Platform,
    /// The modifiers held when the last frame ended: this frame starts from them.
    pub held: Modifiers,
    /// The pane fill the caller painted under the grid (`None`: the view paints `term_bg`).
    pub surface: Option<Rgba>,
    /// How strongly the text shows (1.0: as is); an inactive pane's body is dimmed.
    pub text_level: f32,
    /// The grid inset inside the pane (the pane style sets it).
    pub pad: f32,
    /// Font size, contrast and cursor from the settings.
    pub look: TermLook,
    pub contrast: ContrastCache,
    /// When the cursor's blink cycle last started, in the frontend's monotonic seconds (the
    /// clock it gives [`super::find::FindFrame::now`]; `None` while it is not blinking).
    pub blink_since: Option<f64>,
    /// The Cmd+F find bar, while open.
    pub find: Option<FindBar>,
    /// Finishing a mouse selection copies it (`Settings::copy_on_select`; gpui only).
    pub copy_on_select: bool,
    /// Copy mode (F3; gpui only), while on: keys move its cursor and never reach the session.
    pub copy: Option<CopyMode>,
    /// G1: the text-editing chords this terminal types (`translate_with`); the core keeps
    /// them in step with its features and keymap.
    pub edit_keys: EditKeys,
    /// G3: what ⌘-click on a `file://` or `mailto:` link does (`Settings::links_open_apps`;
    /// gpui only).
    pub links_open_apps: LinksOpenApps,
}

impl TerminalState {
    /// State for session `id`, before its first frame.
    pub fn new(id: SessionId) -> Self {
        Self {
            id,
            last_size: None,
            preedit: String::new(),
            scroll_acc: 0.0,
            selection: None,
            bar_pressed: false,
            platform: Platform::CURRENT,
            held: Modifiers::NONE,
            surface: None,
            text_level: 1.0,
            pad: PADDING_X,
            look: TermLook::default(),
            contrast: ContrastCache::default(),
            blink_since: None,
            find: None,
            copy_on_select: false,
            copy: None,
            edit_keys: EditKeys::NONE,
            links_open_apps: LinksOpenApps::Ask,
        }
    }

    /// Show the text and cursor as `look` says; a font size change resizes the grid on the
    /// next frame.
    pub fn set_look(&mut self, mut look: TermLook) {
        look.font_size = look.font_size.clamp(FONT_MIN, FONT_MAX);
        self.look = look;
    }

    /// Draw on a pane `surface` the caller has already painted (rounded), with the cells'
    /// text at `level` (1.0: as is; less dims it toward the background it sits on), the grid
    /// inset `pad` from the pane's edges.
    pub fn set_pane(&mut self, surface: Rgba, level: f32, pad: f32) {
        self.surface = Some(surface);
        self.text_level = level;
        self.pad = pad;
    }

    /// Grid size last sent to the backend.
    pub fn last_size(&self) -> Option<Size> {
        self.last_size
    }

    /// How strongly the text shows (1.0: as is).
    pub fn text_level(&self) -> f32 {
        self.text_level
    }

    /// Use `p`'s key conventions (tests pin one so they run the same on any host).
    pub fn set_platform(&mut self, p: Platform) {
        self.platform = p;
    }

    /// The find bar was pressed on the last frame (the pane should take the focus).
    pub fn bar_pressed(&self) -> bool {
        self.bar_pressed
    }

    pub fn session(&self) -> SessionId {
        self.id
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geom::vec2;

    #[test]
    fn exit_message_includes_code() {
        assert_eq!(exit_message(Some(0)), "process exited (code 0)");
        assert_eq!(exit_message(Some(130)), "process exited (code 130)");
        assert_eq!(exit_message(None), "process exited");
    }

    #[test]
    fn grid_size_exact_fit() {
        assert_eq!(
            grid_size(vec2(800.0, 480.0), vec2(8.0, 16.0)),
            Size {
                cols: 100,
                rows: 30
            }
        );
    }

    #[test]
    fn grid_size_floors() {
        assert_eq!(
            grid_size(vec2(803.0, 479.0), vec2(8.0, 16.0)),
            Size {
                cols: 100,
                rows: 29
            }
        );
    }

    #[test]
    fn grid_size_has_minimum() {
        assert_eq!(
            grid_size(vec2(5.0, 5.0), vec2(8.0, 16.0)),
            Size { cols: 2, rows: 1 }
        );
    }

    #[test]
    fn cell_at_clamps_to_grid() {
        let origin = Pos2::new(10.0, 20.0);
        let cell = vec2(8.0, 16.0);
        let size = Size { cols: 80, rows: 24 };
        assert_eq!(cell_at(Pos2::new(10.0, 20.0), origin, cell, size), (0, 0));
        assert_eq!(cell_at(Pos2::new(27.9, 52.0), origin, cell, size), (2, 2));
        assert_eq!(cell_at(Pos2::new(0.0, 0.0), origin, cell, size), (0, 0));
        assert_eq!(
            cell_at(Pos2::new(5000.0, 5000.0), origin, cell, size),
            (79, 23)
        );
    }

    #[test]
    fn terminal_state_defaults_match_view() {
        let s = TerminalState::new(7);
        assert_eq!(s.session(), 7);
        assert_eq!(s.last_size(), None);
        assert_eq!(s.text_level(), 1.0);
        assert!(s.selection.is_none());
        assert_eq!(s.look, TermLook::default());
        assert!(!s.bar_pressed());
        assert_eq!(s.surface, None);
        assert_eq!(s.pad, PADDING_X);
        assert!(s.preedit.is_empty());
        assert_eq!(s.blink_since, None);
        assert!(s.copy.is_none());
    }
}
