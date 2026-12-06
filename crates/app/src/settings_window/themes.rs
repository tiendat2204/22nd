//! The Themes page (mockup `#p-themes`): a Dark mode and a Light mode row of theme cards
//! (built-ins, then imported themes), the list in use marked, and the Ghostty / iTerm import
//! through the system file dialog or a file dropped on the page.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, TryRecvError};
use std::sync::{Arc, Mutex};

use eframe::egui::{
    self, pos2, text::LayoutJob, vec2, Align2, CursorIcon, Id, Rect, Sense, Stroke, StrokeKind, Ui,
    Vec2,
};
use twenty2nd_ui::fonts;
use twenty2nd_ui::theme::{egui_of, resolve_with, t, Theme};
use twenty2nd_ui::themes::{builtins, find, imported, ThemeDef, ThemePair};

use super::rows::{self, button_row, card, section, section_marked, ButtonKind};
use super::PageCx;
use crate::draw::mono;
use crate::settings::Scheme;
use crate::theme_store::{choose, ThemeStore};

use twenty2nd_core::settings_nav::{
    THEMES_DARK as DARK, THEMES_IMPORT as IMPORT, THEMES_LIGHT as LIGHT,
};

/// Every row label this page draws (the search index).
#[cfg(test)]
pub const LABELS: &[&str] = twenty2nd_core::settings_nav::THEMES_LABELS;

/// After the title of the section whose list is in use.
const IN_USE: &str = " · in use";

/// A theme card's preview, and its radius; the chosen card's outline radius and width.
const PREVIEW: Vec2 = vec2(112.0, 72.0);
const PREVIEW_RADIUS: u8 = 8;
const OUTLINE_RADIUS: u8 = 10;
const OUTLINE_W: f32 = 2.0;
/// Padding inside the preview; the `~/` pill's radius; the accent pill; the palette dots.
const PREVIEW_PAD: f32 = 10.0;
const PILL_RADIUS: u8 = 4;
const ACCENT_PILL: Vec2 = vec2(12.0, 6.0);
const DOT: f32 = 7.0;
const DOT_GAP: f32 = 2.0;
/// The row of cards: padding (mockup `.trow` 12/14), the gap between cards, the name below.
const ROW_PAD_X: f32 = 14.0;
const ROW_PAD_Y: f32 = 12.0;
const CARD_GAP: f32 = 12.0;
const NAME_GAP: f32 = 6.0;
const NAME_SIZE: f32 = 12.0;
const NAME_H: f32 = 16.0;

/// What the last import did, shown under the import row.
#[derive(Debug, Clone, PartialEq)]
enum Status {
    Done(String),
    /// Imported, but the copy could not be written.
    Unsaved(String),
    Failed(String),
}

/// The page's state between passes: the open file dialog and the last import's result.
#[derive(Debug, Default)]
struct PageState {
    picking: Option<Receiver<Option<PathBuf>>>,
    status: Option<Status>,
}

/// The state, kept in `ctx`'s temporary data (the page is a free function).
fn state(ctx: &egui::Context) -> Arc<Mutex<PageState>> {
    ctx.data_mut(|d| {
        d.get_temp_mut_or_default::<Arc<Mutex<PageState>>>(Id::unique("22nd-settings-themes"))
            .clone()
    })
}

/// "Dark mode" or "Light mode".
fn list_name(dark: bool) -> &'static str {
    if dark {
        DARK
    } else {
        LIGHT
    }
}

/// Import `path` into `store` and say how it went.
fn import(store: &ThemeStore, path: &Path) -> Status {
    match store.import(path) {
        Ok(got) if got.stored => Status::Done(format!(
            "Imported “{}” into {}.",
            got.name,
            list_name(got.dark)
        )),
        Ok(got) => Status::Unsaved(format!(
            "Imported “{}” into {} for this session only: it couldn't be saved.",
            got.name,
            list_name(got.dark)
        )),
        Err(e) => Status::Failed(e.to_string()),
    }
}

/// True when `scheme` resolves to a dark theme in `ctx` (Auto follows the OS).
fn in_use_is_dark(ctx: &egui::Context, scheme: Scheme) -> bool {
    resolve_with(ctx, scheme, ThemePair::default()).dark
}

/// The themes of one list: built-ins first, then imported themes by name.
fn list(dark: bool) -> Vec<ThemeDef> {
    builtins()
        .iter()
        .copied()
        .chain(imported())
        .filter(|d| d.theme.dark == dark)
        .collect()
}

/// The chosen id of one list, as `pair` reads it: an unknown id or one from the other list
/// stands for that list's default.
fn chosen(stored: &str, dark: bool) -> &str {
    match find(stored) {
        Some(theme) if theme.dark == dark => stored,
        _ if dark => "22nd-dark",
        _ => "22nd-light",
    }
}

pub fn show(ui: &mut Ui, cx: &mut PageCx) {
    let ctx = ui.ctx().clone();
    let state = state(&ctx);
    let mut state = state.lock().unwrap_or_else(|e| e.into_inner());

    // A file the dialog returned, or one dropped on the page.
    if let Some(rx) = &state.picking {
        match rx.try_recv() {
            Ok(Some(path)) => {
                state.status = Some(import(cx.themes, &path));
                state.picking = None;
            }
            Ok(None) | Err(TryRecvError::Disconnected) => state.picking = None,
            Err(TryRecvError::Empty) => {}
        }
    }
    let dropped: Vec<PathBuf> = ctx.input(|i| {
        i.raw
            .dropped_files
            .iter()
            .map(|f| f.path().to_owned())
            .filter(|p| !p.as_os_str().is_empty())
            .collect()
    });
    for path in dropped {
        state.status = Some(import(cx.themes, &path));
    }

    let scheme = crate::theme::scheme_override().unwrap_or(cx.settings.scheme);
    let dark_in_use = in_use_is_dark(&ctx, scheme);
    for dark in [true, false] {
        let mark = (dark == dark_in_use).then_some(IN_USE);
        section_marked(ui, cx.rows, list_name(dark), mark);
        let settings = &mut *cx.settings;
        card(ui, cx.rows, |ui, rows| {
            if !rows.shows(list_name(dark)) {
                return;
            }
            let stored = if dark {
                settings.dark_theme.clone()
            } else {
                settings.light_theme.clone()
            };
            if let Some(id) = theme_row(ui, &list(dark), chosen(&stored, dark)) {
                choose(settings, id);
            }
        });
    }

    section(ui, cx.rows, "Import");
    let status = state.status.clone();
    let picking = state.picking.is_some();
    let mut start = false;
    card(ui, cx.rows, |ui, rows| {
        let shown = rows::matches(&rows.query, IMPORT);
        let clicked = button_row(
            ui,
            rows,
            IMPORT,
            Some("Goes to Light or Dark by its background colour"),
            &[("Import…", ButtonKind::Plain)],
        );
        start = clicked.is_some() && !picking;
        if shown {
            if let Some(status) = &status {
                status_line(ui, status);
            }
        }
    });
    if start {
        state.picking = Some(crate::file_pick::pick_theme_file(&ctx));
    }
}

/// The wrapping row of theme cards; the id of the one clicked.
fn theme_row(ui: &mut Ui, themes: &[ThemeDef], chosen: &str) -> Option<&'static str> {
    let w = ui.available_width();
    let cell = vec2(PREVIEW.x, PREVIEW.y + NAME_GAP + NAME_H);
    let per_row =
        (((w - 2.0 * ROW_PAD_X + CARD_GAP) / (cell.x + CARD_GAP)).floor() as usize).max(1);
    let lines = themes.len().div_ceil(per_row).max(1);
    let h = 2.0 * ROW_PAD_Y + lines as f32 * cell.y + (lines - 1) as f32 * CARD_GAP;
    let (area, _) = ui.allocate_exact_size(vec2(w, h), Sense::hover());
    let mut clicked = None;
    for (i, def) in themes.iter().enumerate() {
        let (line, col) = (i / per_row, i % per_row);
        let min = pos2(
            area.min.x + ROW_PAD_X + col as f32 * (cell.x + CARD_GAP),
            area.min.y + ROW_PAD_Y + line as f32 * (cell.y + CARD_GAP),
        );
        let on = def.id == chosen;
        let tile = Rect::from_min_size(min, cell);
        let resp = ui.interact(
            tile,
            Id::unique(("22nd-theme-card", def.id)),
            Sense::click(),
        );
        resp.widget_info(|| {
            egui::WidgetInfo::selected(egui::Role::RadioButton, true, on, def.theme.name)
        });
        if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() && !on {
            clicked = Some(def.id);
        }
        paint_card(
            ui,
            Rect::from_min_size(min, PREVIEW),
            egui_of(def.theme),
            on,
        );
    }
    clicked
}

/// One theme card: the preview in the theme's own colours ("Aa", `~/`, accent pill, eight
/// palette dots) and the name below it.
fn paint_card(ui: &Ui, preview: Rect, theme: &Theme, on: bool) {
    let painter = ui.painter();
    painter.rect(
        preview,
        PREVIEW_RADIUS,
        theme.bg,
        Stroke::new(1.0, t().rule2),
        StrokeKind::Inside,
    );
    if on {
        painter.rect_stroke(
            preview.expand(OUTLINE_W + 1.0),
            OUTLINE_RADIUS,
            Stroke::new(OUTLINE_W, t().accent),
            StrokeKind::Inside,
        );
    }
    let inner = preview.shrink(PREVIEW_PAD);
    // First line: "Aa", the `~/` pill, the accent pill (mockup `.l1`, space-between).
    let aa = painter.text(
        pos2(inner.min.x, inner.min.y),
        Align2::LEFT_TOP,
        "Aa",
        mono(15.0),
        theme.fg,
    );
    let line_y = aa.center().y;
    let path = painter.layout_no_wrap("~/".to_owned(), mono(12.0), theme.bg);
    let pill = Rect::from_center_size(pos2(inner.center().x, line_y), path.size() + vec2(8.0, 2.0));
    painter.rect_filled(pill, PILL_RADIUS, theme.fg);
    painter.galley(pill.center() - path.size() / 2.0, path, theme.bg);
    let accent = Rect::from_min_size(
        pos2(inner.max.x - ACCENT_PILL.x, line_y - ACCENT_PILL.y / 2.0),
        ACCENT_PILL,
    );
    painter.rect_filled(accent, ACCENT_PILL.y / 2.0, theme.accent);
    // Bottom: ANSI 0–7.
    for (i, c) in theme.ansi[..8].iter().enumerate() {
        let x = inner.min.x + DOT / 2.0 + i as f32 * (DOT + DOT_GAP);
        painter.circle_filled(pos2(x, inner.max.y - DOT / 2.0), DOT / 2.0, *c);
    }
    // The name, cut to the card's width.
    let (font, color) = if on {
        (fonts::strong(NAME_SIZE), t().fg)
    } else {
        (mono(NAME_SIZE), t().dim)
    };
    let mut job = LayoutJob::simple_singleline(theme.name.to_owned(), font, color);
    job.wrap = egui::text::TextWrapping::truncate_at_width(PREVIEW.x);
    let name = painter.layout_job(job);
    let at = pos2(
        preview.center().x - name.size().x / 2.0,
        preview.max.y + NAME_GAP,
    );
    painter.galley(at, name, color);
}

/// The last import's result under the import row: `dim`, `waiting` (not saved) or `error`.
fn status_line(ui: &mut Ui, status: &Status) {
    let (text, color) = match status {
        Status::Done(s) => (s, t().dim),
        Status::Unsaved(s) => (s, t().waiting),
        Status::Failed(s) => (s, t().error),
    };
    let w = ui.available_width();
    let galley = ui
        .painter()
        .layout(text.clone(), mono(11.5), color, w - 2.0 * ROW_PAD_X);
    let (r, _) = ui.allocate_exact_size(vec2(w, galley.size().y + ROW_PAD_Y), Sense::hover());
    ui.painter()
        .galley(pos2(r.min.x + ROW_PAD_X, r.min.y), galley, color);
}

#[cfg(test)]
mod tests {
    use eframe::egui::{Color32, DroppedFile, FullOutput, RawInput};

    use super::super::interface::tests::Fx;
    use super::*;
    use crate::theme_store::ThemeStore;
    use twenty2nd_ui::theme_import::ImportError;

    fn fx() -> Fx {
        Fx::new(show)
    }

    /// Every text shape: text, rect, colour.
    fn texts(out: &FullOutput) -> Vec<(String, Rect, Color32)> {
        fn walk(s: &egui::Shape, out: &mut Vec<(String, Rect, Color32)>) {
            match s {
                egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
                egui::Shape::Text(t) => {
                    let c = t
                        .galley
                        .job
                        .sections
                        .first()
                        .map_or(t.fallback_color, |s| s.format.color);
                    let c = if c == Color32::PLACEHOLDER {
                        t.fallback_color
                    } else {
                        c
                    };
                    out.push((
                        t.galley.job.text.clone(),
                        t.galley.rect.translate(t.pos.to_vec2()),
                        c,
                    ));
                }
                _ => {}
            }
        }
        let mut v = Vec::new();
        for c in &out.shapes {
            walk(&c.shape, &mut v);
        }
        v
    }

    fn at(all: &[(String, Rect, Color32)], text: &str) -> (Rect, Color32) {
        all.iter()
            .find(|(t, ..)| t == text)
            .map(|(_, r, c)| (*r, *c))
            .unwrap_or_else(|| {
                panic!(
                    "{text:?} in {:?}",
                    all.iter().map(|t| &t.0).collect::<Vec<_>>()
                )
            })
    }

    /// Reading order: line, then left to right.
    fn before(a: Rect, b: Rect) -> bool {
        a.center().y + 20.0 < b.center().y
            || ((a.center().y - b.center().y).abs() <= 20.0 && a.center().x < b.center().x)
    }

    /// A file dropped from the desktop: only its path is read.
    #[derive(Debug)]
    struct Dropped(PathBuf);

    impl DroppedFile for Dropped {
        fn path(&self) -> &Path {
            &self.0
        }

        fn bytes(&self) -> Result<Vec<u8>, String> {
            std::fs::read(&self.0).map_err(|e| e.to_string())
        }
    }

    fn drop_file(fx: &mut Fx, path: &Path) -> FullOutput {
        let input = RawInput {
            dropped_files: vec![Arc::new(Dropped(path.to_owned()))],
            ..Default::default()
        };
        fx.run_input(input);
        fx.run(vec![])
    }

    const DARK_NAMES: [&str; 5] = [
        "22nd Dark",
        "High Contrast",
        "Saigon Night",
        "Moss",
        "Amber",
    ];
    const LIGHT_NAMES: [&str; 4] = ["22nd Light", "Paper", "Mint", "Mist"];

    #[test]
    fn themes_page_is_visible() {
        assert!(super::super::Page::ALL.contains(&super::super::Page::Themes));
        assert_eq!(super::super::Page::Themes.labels(), LABELS);
        assert_eq!(
            LABELS,
            ["Dark mode", "Light mode", "Import a Ghostty or iTerm theme"]
        );
    }

    #[test]
    fn themes_page_lists_all_builtins() {
        let mut fx = fx();
        let out = fx.run(vec![]);
        let all = texts(&out);
        let dark = at(&all, "Dark mode").0;
        let light = at(&all, "Light mode").0;
        assert!(dark.center().y < light.center().y, "Dark section first");
        for name in DARK_NAMES {
            let r = at(&all, name).0;
            assert!(
                dark.center().y < r.center().y && r.center().y < light.center().y,
                "{name}"
            );
        }
        let import = at(&all, IMPORT).0;
        for name in LIGHT_NAMES {
            let r = at(&all, name).0;
            assert!(
                light.center().y < r.center().y && r.center().y < import.center().y,
                "{name}"
            );
        }
        // Built-ins in registry order.
        for w in DARK_NAMES.windows(2).chain(LIGHT_NAMES.windows(2)) {
            assert!(before(at(&all, w[0]).0, at(&all, w[1]).0), "{w:?}");
        }
        assert_eq!(fx.recorded(), LABELS);
        // The chosen cards' names in `fg`, the rest in `dim`.
        assert_eq!(at(&all, "22nd Dark").1, t().fg);
        assert_eq!(at(&all, "22nd Light").1, t().fg);
        assert_eq!(at(&all, "Moss").1, t().dim);
        assert!(all.iter().any(|(s, ..)| s == "Import…"));
    }

    #[test]
    fn clicking_a_card_selects_it_in_its_list() {
        let mut fx = fx();
        let out = fx.run(vec![]);
        let moss = at(&texts(&out), "Moss").0;
        // The preview, above the name.
        fx.click_at(pos2(
            moss.center().x,
            moss.min.y - NAME_GAP - PREVIEW.y / 2.0,
        ));
        assert_eq!(fx.settings.dark_theme, "moss");
        assert_eq!(fx.settings.light_theme, "22nd-light", "light unchanged");
        let all = texts(&fx.run(vec![]));
        assert_eq!(at(&all, "Moss").1, t().fg);
        assert_eq!(at(&all, "22nd Dark").1, t().dim);
        // The name is part of the card too.
        let paper = at(&all, "Paper").0;
        fx.click_at(paper.center());
        assert_eq!(fx.settings.light_theme, "paper");
        assert_eq!(fx.settings.dark_theme, "moss");
    }

    #[test]
    fn in_use_marker_follows_the_resolved_scheme() {
        let ctx = egui::Context::default();
        assert!(in_use_is_dark(&ctx, Scheme::Dark));
        assert!(!in_use_is_dark(&ctx, Scheme::Light));
        // The OS theme is unknown in tests: Auto takes the fallback (dark).
        assert!(in_use_is_dark(&ctx, Scheme::Auto));
        for scheme in [Scheme::Dark, Scheme::Light] {
            let mut fx = fx();
            fx.settings.scheme = scheme;
            let all = texts(&fx.run(vec![]));
            let marks: Vec<_> = all.iter().filter(|(s, ..)| s == IN_USE).collect();
            assert_eq!(marks.len(), 1, "{scheme:?}");
            let (_, mark, color) = marks[0];
            assert_eq!(*color, t().accent_text);
            let resolved = crate::theme::scheme_override().unwrap_or(scheme);
            let title = at(&all, list_name(resolved == Scheme::Dark)).0;
            assert!(
                (mark.center().y - title.center().y).abs() < 2.0,
                "{scheme:?}"
            );
            assert!(mark.min.x >= title.max.x - 0.5, "after the title");
        }
    }

    #[test]
    fn imported_themes_appear_after_builtins() {
        let src = crate::test_env::tempdir();
        let mut fx = fx();
        let store = ThemeStore::new(fx.root.path());
        let d = src.path().join("Page Listed Dark");
        std::fs::write(&d, "background = #101418\n").unwrap();
        let l = src.path().join("Page Listed Light");
        std::fs::write(&l, "background = #fafaf0\n").unwrap();
        assert!(store.import(&d).unwrap().dark);
        assert!(!store.import(&l).unwrap().dark);
        let all = texts(&fx.run(vec![]));
        let dark_card = at(&all, "Page Listed Dark").0;
        let light_card = at(&all, "Page Listed Light").0;
        assert!(before(at(&all, "Amber").0, dark_card));
        assert!(before(dark_card, at(&all, "Light mode").0));
        assert!(before(at(&all, "Mist").0, light_card));
        assert!(before(light_card, at(&all, IMPORT).0));
        // Choosing it sets the matching list (by id: other tests import into the shared
        // registry in parallel, so card positions can move between passes).
        choose(&mut fx.settings, "imported-page-listed-dark");
        assert_eq!(fx.settings.dark_theme, "imported-page-listed-dark");
        let all = texts(&fx.run(vec![]));
        assert_eq!(at(&all, "Page Listed Dark").1, t().fg, "drawn as chosen");
    }

    #[test]
    fn import_error_is_shown_in_error_colour() {
        let src = crate::test_env::tempdir();
        let mut fx = fx();
        let bad = src.path().join("Page Not A Theme.theme");
        std::fs::write(&bad, "font-size = 13\n").unwrap();
        let all = texts(&drop_file(&mut fx, &bad));
        let (r, color) = at(&all, &ImportError::NotATheme.to_string());
        assert_eq!(color, t().error);
        assert!(r.min.y > at(&all, IMPORT).0.max.y, "below the row");
        assert!(!fx.root.path().join("themes").exists());
    }

    #[test]
    fn dropped_file_is_imported() {
        let src = crate::test_env::tempdir();
        let mut fx = fx();
        let path = src.path().join("Page Dropped.theme");
        std::fs::write(&path, "background = #0c0d0e\nforeground = #e0e0e0\n").unwrap();
        let all = texts(&drop_file(&mut fx, &path));
        let (_, color) = at(&all, "Imported “Page Dropped” into Dark mode.");
        assert_eq!(color, t().dim);
        assert!(find("imported-page-dropped").is_some());
        assert!(fx.root.path().join("themes/page-dropped.theme").is_file());
        // The new card is listed in the Dark row; nothing was chosen.
        assert!(all.iter().any(|(s, ..)| s == "Page Dropped"));
        assert_eq!(fx.settings.dark_theme, "22nd-dark");
    }

    #[test]
    fn unsaved_import_is_flagged() {
        let src = crate::test_env::tempdir();
        let mut fx = fx();
        std::fs::write(fx.root.path().join("themes"), "").unwrap();
        let path = src.path().join("Page Unsaved");
        std::fs::write(&path, "background = #fafafa\n").unwrap();
        let all = texts(&drop_file(&mut fx, &path));
        let (_, color) = at(
            &all,
            "Imported “Page Unsaved” into Light mode for this session only: it couldn't be saved.",
        );
        assert_eq!(color, t().waiting);
    }

    #[test]
    fn chosen_falls_back_like_pair() {
        assert_eq!(chosen("moss", true), "moss");
        assert_eq!(chosen("moss", false), "22nd-light");
        assert_eq!(chosen("imported-gone", true), "22nd-dark");
        assert_eq!(chosen("paper", false), "paper");
    }

    /// The page's own text colours read at 4.5:1 on the card and the page (R6).
    #[test]
    fn page_text_contrast() {
        use twenty2nd_ui::theme::contrast;
        for def in builtins() {
            let th = egui_of(def.theme);
            for (name, c, bg) in [
                ("dim name on card", th.dim, th.card),
                ("fg name on card", th.fg, th.card),
                ("in use on bg", th.accent_text, th.bg),
                ("error on card", th.error, th.card),
                ("waiting on card", th.waiting, th.card),
            ] {
                let r = contrast(c, bg);
                assert!(r >= 4.5, "{} {name}: {r:.2}", th.name);
            }
        }
    }
}
