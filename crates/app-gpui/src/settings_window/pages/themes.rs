//! The Themes page (egui's `settings_window/themes.rs`, mockup `#p-themes`): a Dark mode and a
//! Light mode row of theme cards (built-ins, then imported themes), the list in use marked, and
//! the Ghostty / iTerm import through the system file prompt (`SettingsView::pick_theme_file`)
//! or a file dropped on the window (`SettingsView::import_theme`).
//!
//! Debug selectors (tests): a card is `theme-card-{id}`, the import's result
//! `themes-import-status`.

use std::path::Path;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, px, AnyElement, App, Context, ElementId, Entity, FontWeight, InteractiveElement as _,
    IntoElement, MouseButton, ParentElement as _, SharedString, StatefulInteractiveElement as _,
    Styled as _, Window,
};
use twenty2nd_core::prefs::settings::Settings;
use twenty2nd_core::prefs::theme_store::{choose, ThemeStore};
use twenty2nd_core::settings_nav::{
    THEMES_DARK as DARK, THEMES_IMPORT as IMPORT, THEMES_LIGHT as LIGHT,
};
use twenty2nd_design::theme::{dark, Theme};
use twenty2nd_design::themes::{builtins, find, imported, ThemeDef};
use twenty2nd_design::Rgba;

use super::super::rows::{self, button_row, card, section, section_marked, ButtonKind};
use super::super::SettingsView;
use super::PageCx;
use crate::color::hsla;
use crate::fonts::MONO;
use crate::settings_store::SettingsStore;

/// After the title of the section whose list is in use.
pub const IN_USE: &str = " · in use";
/// The import row's note.
pub const IMPORT_SUB: &str = "Goes to Light or Dark by its background colour";

/// A card's preview and radius; the chosen card's outline radius and width.
const PREVIEW_W: f32 = 112.0;
const PREVIEW_H: f32 = 72.0;
const PREVIEW_RADIUS: f32 = 8.0;
const OUTLINE_RADIUS: f32 = 10.0;
const OUTLINE_W: f32 = 2.0;
/// Inside the preview: padding, the `~/` pill's radius, the accent pill, the palette dots.
const PREVIEW_PAD: f32 = 10.0;
const PILL_RADIUS: f32 = 4.0;
const ACCENT_PILL: (f32, f32) = (12.0, 6.0);
const DOT: f32 = 7.0;
const DOT_GAP: f32 = 2.0;
/// The row of cards: padding (mockup `.trow` 12/14), the gap between cards, the name below.
const ROW_PAD_X: f32 = 14.0;
const ROW_PAD_Y: f32 = 12.0;
const CARD_GAP: f32 = 12.0;
const NAME_GAP: f32 = 6.0;
const NAME_SIZE: f32 = 12.0;

/// How the last import went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum StatusKind {
    Done,
    /// Imported, but the copy could not be written.
    Unsaved,
    Failed,
}

/// What the last frame drew (the tests' view of the page).
#[derive(Debug, Clone)]
pub struct ThemesDrawn {
    /// Each list's cards in order: (id, name, chosen).
    pub dark: Vec<(String, String, bool)>,
    pub light: Vec<(String, String, bool)>,
    /// The Dark list is the one in use (the mark is after its title).
    pub in_use_dark: bool,
    pub mark_color: Rgba,
    /// The last import's result under the import row: text, kind, colour.
    pub status: Option<(String, StatusKind, Rgba)>,
    /// The theme the page was drawn in.
    pub theme: &'static Theme,
}

impl Default for ThemesDrawn {
    fn default() -> Self {
        ThemesDrawn {
            dark: Vec::new(),
            light: Vec::new(),
            in_use_dark: true,
            mark_color: dark().accent_text,
            status: None,
            theme: dark(),
        }
    }
}

/// The page's state between frames: the open file prompt and the last import's result.
#[derive(Debug, Default)]
pub struct ThemesPage {
    /// The file prompt is open (a second "Import…" waits for it).
    pub picking: bool,
    status: Option<(String, StatusKind)>,
    pub drawn: ThemesDrawn,
}

impl ThemesPage {
    /// Import `path` into the data root's theme store and keep how it went.
    pub fn import(&mut self, data_root: &Path, path: &Path) {
        self.status = Some(import(&ThemeStore::new(data_root), path));
    }
}

/// "Dark mode" or "Light mode".
pub fn list_name(dark: bool) -> &'static str {
    if dark {
        DARK
    } else {
        LIGHT
    }
}

/// Import `path` into `store` and say how it went (egui's texts).
pub fn import(store: &ThemeStore, path: &Path) -> (String, StatusKind) {
    match store.import(path) {
        Ok(got) if got.stored => (
            format!("Imported “{}” into {}.", got.name, list_name(got.dark)),
            StatusKind::Done,
        ),
        Ok(got) => (
            format!(
                "Imported “{}” into {} for this session only: it couldn't be saved.",
                got.name,
                list_name(got.dark)
            ),
            StatusKind::Unsaved,
        ),
        Err(e) => (e.to_string(), StatusKind::Failed),
    }
}

/// The themes of one list: built-ins first, then imported themes by name.
pub fn list(dark: bool) -> Vec<ThemeDef> {
    builtins()
        .iter()
        .copied()
        .chain(imported())
        .filter(|d| d.theme.dark == dark)
        .collect()
}

/// The chosen id of one list, as the theme pair reads it: an unknown id or one from the other
/// list stands for that list's default.
pub fn chosen(stored: &str, dark: bool) -> &str {
    match find(stored) {
        Some(theme) if theme.dark == dark => stored,
        _ if dark => "22nd-dark",
        _ => "22nd-light",
    }
}

/// The status line's colour: `dim`, `waiting` (not saved) or `error`.
pub fn status_color(kind: StatusKind, theme: &Theme) -> Rgba {
    match kind {
        StatusKind::Done => theme.dim,
        StatusKind::Unsaved => theme.waiting,
        StatusKind::Failed => theme.error,
    }
}

pub fn show(p: &mut PageCx, cx: &mut Context<SettingsView>) {
    let theme = p.theme;
    // The list in use is the one the window resolved (`TWENTY2ND_SCHEME` and Auto included).
    let in_use_dark = theme.dark;
    let mut drawn = ThemesDrawn {
        in_use_dark,
        mark_color: theme.accent_text,
        theme,
        ..ThemesDrawn::default()
    };
    for dark in [true, false] {
        let mark = (dark == in_use_dark).then_some(IN_USE);
        section_marked(p.rows, list_name(dark), mark);
        let stored = if dark {
            p.settings.dark_theme.clone()
        } else {
            p.settings.light_theme.clone()
        };
        let on = chosen(&stored, dark).to_owned();
        let themes = list(dark);
        let cards: Vec<(String, String, bool)> = themes
            .iter()
            .map(|d| (d.id.to_owned(), d.theme.name.to_owned(), d.id == on))
            .collect();
        let store = p.store.clone();
        card(p.rows, |rows, c| {
            c.push(rows::block(rows, list_name(dark), || {
                theme_row(&themes, &on, &store, theme)
            }));
        });
        if dark {
            drawn.dark = cards;
        } else {
            drawn.light = cards;
        }
    }

    section(p.rows, "Import");
    let status = p.themes.status.clone();
    let picking = p.themes.picking;
    let view = cx.entity().downgrade();
    card(p.rows, |rows, c| {
        let shown = rows::matches(&rows.query, IMPORT);
        let kind = if picking {
            ButtonKind::Disabled
        } else {
            ButtonKind::Plain
        };
        c.push(button_row(
            rows,
            IMPORT,
            IMPORT,
            Some(IMPORT_SUB),
            &[("Import…", kind)],
            move |_, _, cx| {
                view.update(cx, |v, cx| v.pick_theme_file(cx)).ok();
            },
        ));
        if let (true, Some((text, kind))) = (shown, &status) {
            c.push(Some(status_line(text, status_color(*kind, theme))));
        }
    });
    drawn.status = status.map(|(text, kind)| {
        let color = status_color(kind, theme);
        (text, kind, color)
    });
    p.themes.drawn = drawn;
}

/// The wrapping row of theme cards; a click on one chooses it in its list.
fn theme_row(
    themes: &[ThemeDef],
    on: &str,
    store: &Entity<SettingsStore>,
    ui: &'static Theme,
) -> AnyElement {
    div()
        .px(px(ROW_PAD_X - rows::PAD_X))
        .py(px(ROW_PAD_Y - rows::PAD_Y))
        .flex()
        .flex_wrap()
        .gap(px(CARD_GAP))
        .children(
            themes
                .iter()
                .map(|d| theme_card(*d, d.id == on, store.clone(), ui)),
        )
        .into_any_element()
}

/// One card: the preview in the theme's own colours ("Aa", `~/`, accent pill, eight palette
/// dots), the accent outline when chosen, and the name below.
fn theme_card(
    def: ThemeDef,
    on: bool,
    store: Entity<SettingsStore>,
    ui: &'static Theme,
) -> AnyElement {
    let th = def.theme;
    let id = def.id;
    let selector = format!("theme-card-{id}");
    let preview = div()
        .relative()
        .w(px(PREVIEW_W))
        .h(px(PREVIEW_H))
        .rounded(px(PREVIEW_RADIUS))
        .bg(hsla(th.bg))
        .border_1()
        .border_color(hsla(ui.rule2))
        .p(px(PREVIEW_PAD))
        .flex()
        .flex_col()
        .justify_between()
        .font_family(MONO)
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(div().text_size(px(15.)).text_color(hsla(th.fg)).child("Aa"))
                .child(
                    div()
                        .px(px(4.))
                        .rounded(px(PILL_RADIUS))
                        .bg(hsla(th.fg))
                        .text_size(px(12.))
                        .text_color(hsla(th.bg))
                        .child("~/"),
                )
                .child(
                    div()
                        .w(px(ACCENT_PILL.0))
                        .h(px(ACCENT_PILL.1))
                        .rounded(px(ACCENT_PILL.1 / 2.0))
                        .bg(hsla(th.accent)),
                ),
        )
        .child(
            div().flex().gap(px(DOT_GAP)).children(
                th.ansi[..8]
                    .iter()
                    .map(|c| div().size(px(DOT)).rounded(px(DOT / 2.0)).bg(hsla(*c))),
            ),
        );
    // The outline sits outside the preview, as egui's `expand(OUTLINE_W + 1)`.
    let ring = div()
        .p(px(1.0))
        .rounded(px(OUTLINE_RADIUS))
        .border(px(OUTLINE_W))
        .border_color(if on {
            hsla(ui.accent)
        } else {
            gpui::transparent_black()
        })
        .child(preview);
    let name = div()
        .w(px(PREVIEW_W + 2.0 * (OUTLINE_W + 1.0)))
        .overflow_hidden()
        .whitespace_nowrap()
        .text_ellipsis()
        .flex()
        .justify_center()
        .text_size(px(NAME_SIZE))
        .text_color(hsla(if on { ui.fg } else { ui.dim }))
        .when(on, |d| d.font_weight(FontWeight::SEMIBOLD))
        .child(SharedString::from(th.name.to_owned()));
    div()
        .id(ElementId::Name(selector.clone().into()))
        .debug_selector(move || selector)
        .flex()
        .flex_col()
        .items_center()
        .gap(px(NAME_GAP - (OUTLINE_W + 1.0)))
        .cursor_pointer()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |_, window: &mut Window, cx: &mut App| {
            if !on {
                store.update(cx, |s, cx| s.update(cx, |st: &mut Settings| choose(st, id)));
                window.refresh();
            }
        })
        .child(ring)
        .child(name)
        .into_any_element()
}

/// The last import's result under the import row, wrapped.
fn status_line(text: &str, color: Rgba) -> AnyElement {
    div()
        .debug_selector(|| "themes-import-status".into())
        .px(px(rows::PAD_X))
        .pb(px(rows::PAD_Y))
        .text_size(px(rows::SUB_SIZE))
        .text_color(hsla(color))
        .child(SharedString::from(text.to_owned()))
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use twenty2nd_design::theme::{contrast, light};

    #[test]
    fn chosen_falls_back_like_pair() {
        assert_eq!(chosen("moss", true), "moss");
        assert_eq!(chosen("moss", false), "22nd-light");
        assert_eq!(chosen("imported-gone", true), "22nd-dark");
        assert_eq!(chosen("paper", false), "paper");
    }

    /// The page's own text colours read at 4.5:1 on the card and the page, in every built-in.
    #[test]
    fn page_text_contrast() {
        for def in builtins() {
            let th = def.theme;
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
        assert_eq!(status_color(StatusKind::Failed, light()), light().error);
    }
}
