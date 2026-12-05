//! The Interface page: scheme and text size, the tab bar, and the panes.

use eframe::egui;
use twenty2nd_ui::theme::{contrast, dim_toward, t};

use super::rows::{card, dropdown_row, section, segmented_row, toggle_row};
use super::PageCx;
use crate::settings::{
    InterfaceStyle, Outline, PaneStyle, Scheme, TabBarPosition, TabIcons, UiTextSize, Visibility,
};

/// Every row label this page draws (the search index).
pub const LABELS: &[&str] = &[
    "Interface style",
    "Colour scheme",
    "Tint with theme",
    "UI text size",
    "Tab bar position",
    "Tab bar behaviour",
    "Status on tabs",
    "Coloured tab icons",
    "Pane style",
    "Pane header",
    "Active pane outline",
    "Inactive pane dimming",
];

/// Whether the window material ("Interface style") can be drawn: where the Glass spike passed
/// and applying it has not failed this run.
pub fn glass_supported() -> bool {
    crate::glass::supported()
}

/// The dimming levels offered, in percent (`Default` and `Off` are added around them).
const DIM_LEVELS: [u8; 7] = [30, 40, 50, 60, 70, 80, 90];

/// The dimming percentages that keep inactive text at 4.5:1 in the current theme (R6).
fn readable_levels() -> Vec<u8> {
    let th = t();
    DIM_LEVELS
        .into_iter()
        .filter(|&p| {
            let text = dim_toward(th.term_fg, th.pane_inactive, f32::from(p) / 100.0);
            contrast(text, th.pane_inactive) >= 4.5
        })
        .collect()
}

/// The dimming dropdown's entries: `Default` (None), the readable levels, `Off` (100). A
/// stored level that is not offered (another theme, a hand edit) shows as its own entry.
fn dimming_options(current: Option<u8>) -> Vec<(Option<u8>, String)> {
    let mut levels = readable_levels();
    if let Some(p) = current.filter(|p| *p != 100 && !levels.contains(p)) {
        levels.push(p);
        levels.sort_unstable();
    }
    let mut v = vec![(None, "Default".to_owned())];
    v.extend(levels.into_iter().map(|p| (Some(p), format!("{p} %"))));
    v.push((Some(100), "Off".to_owned()));
    v
}

fn as_refs(options: &[(Option<u8>, String)]) -> Vec<(Option<u8>, &str)> {
    options.iter().map(|(v, s)| (*v, s.as_str())).collect()
}

pub fn show(ui: &mut egui::Ui, cx: &mut PageCx) {
    let s = &mut *cx.settings;
    let rows = &mut *cx.rows;
    card(ui, rows, |ui, rows| {
        if glass_supported() {
            segmented_row(
                ui,
                rows,
                "Interface style",
                Some("Glass: translucent sidebar and title bar"),
                &mut s.interface_style,
                &[
                    (InterfaceStyle::Classic, "Classic"),
                    (InterfaceStyle::Glass, "Glass"),
                ],
            );
        }
        segmented_row(
            ui,
            rows,
            "Colour scheme",
            None,
            &mut s.scheme,
            &[
                (Scheme::Auto, "Auto"),
                (Scheme::Light, "Light"),
                (Scheme::Dark, "Dark"),
            ],
        );
        toggle_row(
            ui,
            rows,
            "Tint with theme",
            Some("Sidebar and tab bar take the theme's colour"),
            &mut s.tint_with_theme,
        );
        segmented_row(
            ui,
            rows,
            "UI text size",
            Some("Sidebar, tabs and status bar"),
            &mut s.ui_text_size,
            &[
                (UiTextSize::Small, "Small"),
                (UiTextSize::Medium, "Medium"),
                (UiTextSize::Large, "Large"),
            ],
        );
    });
    let shown = [
        (Visibility::Always, "Always show"),
        (Visibility::OnHover, "Show on hover"),
        (Visibility::Hidden, "Hidden"),
    ];
    section(ui, rows, "Tab bar");
    card(ui, rows, |ui, rows| {
        segmented_row(
            ui,
            rows,
            "Tab bar position",
            None,
            &mut s.tab_bar_position,
            &[
                (TabBarPosition::Above, "Above"),
                (TabBarPosition::Left, "Left"),
                (TabBarPosition::Right, "Right"),
                (TabBarPosition::Below, "Below"),
            ],
        );
        dropdown_row(
            ui,
            rows,
            "Tab bar behaviour",
            None,
            &mut s.tab_bar_behaviour,
            &shown,
        );
        toggle_row(
            ui,
            rows,
            "Status on tabs",
            Some("Spinner while working, dot when waiting or done"),
            &mut s.status_on_tabs,
        );
        dropdown_row(
            ui,
            rows,
            "Coloured tab icons",
            None,
            &mut s.coloured_tab_icons,
            &[
                (TabIcons::Always, "Always"),
                (TabIcons::ActiveOnly, "Active tab only"),
                (TabIcons::Never, "Never"),
            ],
        );
    });
    section(ui, rows, "Panes");
    card(ui, rows, |ui, rows| {
        segmented_row(
            ui,
            rows,
            "Pane style",
            None,
            &mut s.pane_style,
            &[
                (PaneStyle::Comfortable, "Comfortable"),
                (PaneStyle::Compact, "Compact"),
            ],
        );
        dropdown_row(ui, rows, "Pane header", None, &mut s.pane_header, &shown);
        // The "White" outline is the theme's text colour (dark in Light): named for what it is.
        segmented_row(
            ui,
            rows,
            "Active pane outline",
            None,
            &mut s.active_outline,
            &[
                (Outline::Accent, "Accent"),
                (Outline::White, "Text colour"),
                (Outline::Off, "Off"),
            ],
        );
        let options = dimming_options(s.inactive_dimming);
        dropdown_row(
            ui,
            rows,
            "Inactive pane dimming",
            Some("How strongly other panes' text shows"),
            &mut s.inactive_dimming,
            &as_refs(&options),
        );
    });
}

#[cfg(test)]
pub(crate) mod tests {
    use eframe::egui::{
        self, pos2, vec2, Context, Event, FullOutput, PointerButton, RawInput, Rect, UiBuilder,
    };

    use super::super::rows::Rows;
    use super::super::PageCx;
    use super::*;
    use crate::accounts_panel::AccountsPanel;
    use crate::settings::Settings;
    use crate::shortcuts::Platform;
    use crate::theme_store::ThemeStore;
    use crate::workspace_view::notify_glue::NotifyGlue;

    const LEFT: f32 = 20.0;
    const WIDTH: f32 = 560.0;

    /// A page drawn pass by pass in a 560 px column, with the input the test sends.
    pub(crate) struct Fx {
        pub ctx: Context,
        pub settings: Settings,
        pub platform: Platform,
        rows: Rows,
        accounts: AccountsPanel,
        pub(crate) notify: NotifyGlue,
        pub(crate) root: tempfile::TempDir,
        /// The update checker over a fake source: never the network.
        pub(crate) updates: crate::update_check::UpdateChecker,
        pub(crate) source: std::sync::Arc<crate::update_check::fake::FakeSource>,
        draw: fn(&mut egui::Ui, &mut PageCx),
    }

    impl Fx {
        pub(crate) fn new(draw: fn(&mut egui::Ui, &mut PageCx)) -> Fx {
            let ctx = Context::default();
            crate::theme::install_style(&ctx);
            let source = crate::update_check::fake::FakeSource::new(&format!(
                "v{}",
                crate::update_check::RUNNING
            ));
            Fx {
                ctx,
                settings: Settings::default(),
                platform: Platform::Mac,
                rows: Rows::default(),
                accounts: AccountsPanel::disabled(),
                notify: NotifyGlue::inert(),
                root: crate::test_env::tempdir(),
                updates: crate::update_check::UpdateChecker::new(source.clone()),
                source,
                draw,
            }
        }

        /// A glue that saves `notify.json` under this fixture's root.
        pub(crate) fn notify_saves_to_root(&mut self) {
            use twenty2nd_notify::{NotifyConfig, NullNotifier, NullPower};
            self.notify = NotifyGlue::new(
                NotifyConfig::default(),
                Some(self.root.path().to_owned()),
                Box::new(NullNotifier),
                Box::new(NullPower),
            );
        }

        /// `notify.json` as saved: drops the glue (that flushes the write) and waits for it.
        pub(crate) fn saved_notify(
            &mut self,
            until: impl Fn(&twenty2nd_notify::NotifyConfig) -> bool,
        ) -> twenty2nd_notify::NotifyConfig {
            self.notify = NotifyGlue::inert();
            let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
            loop {
                let c = twenty2nd_notify::NotifyConfig::load(self.root.path());
                if until(&c) || std::time::Instant::now() > end {
                    return c;
                }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
        }

        pub(crate) fn recorded(&self) -> &[&'static str] {
            &self.rows.recorded
        }

        pub(crate) fn run(&mut self, events: Vec<Event>) -> FullOutput {
            self.run_input(RawInput {
                events,
                ..Default::default()
            })
        }

        /// One pass with `input` (its screen is always the fixture's).
        pub(crate) fn run_input(&mut self, mut input: RawInput) -> FullOutput {
            input.screen_rect = Some(Rect::from_min_size(egui::Pos2::ZERO, vec2(700.0, 1400.0)));
            let draw = self.draw;
            let themes = ThemeStore::new(self.root.path());
            let mut cx = PageCx {
                settings: &mut self.settings,
                rows: &mut self.rows,
                accounts: &mut self.accounts,
                notify: &mut self.notify,
                data_root: self.root.path(),
                platform: self.platform,
                updates: &self.updates,
                themes: &themes,
            };
            let mut out = self.ctx.run_ui(input, |ui| {
                ui.scope_builder(
                    UiBuilder::new()
                        .max_rect(Rect::from_min_size(pos2(LEFT, 20.0), vec2(WIDTH, 1300.0))),
                    |ui| {
                        *cx.rows = Rows::new("");
                        draw(ui, &mut cx);
                    },
                );
            });
            out.textures_delta.clear();
            out
        }

        /// Click at `at`; the output of the pass that saw the release.
        pub(crate) fn click_at(&mut self, at: egui::Pos2) -> FullOutput {
            let button = |pressed| Event::PointerButton {
                pos: at,
                button: PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            };
            self.run(vec![Event::PointerMoved(at)]);
            self.run(vec![button(true)]);
            let released = self.run(vec![button(false)]);
            self.run(vec![]);
            released
        }

        /// The labelled row's text `text`, left to right order of drawing.
        pub(crate) fn find(&mut self, text: &str) -> Option<Rect> {
            texts(&self.run(vec![]))
                .into_iter()
                .find(|(t, _)| t == text)
                .map(|(_, r)| r)
        }

        /// Click the segment `option` in the row `label`.
        pub(crate) fn seg(&mut self, label: &str, option: &str) {
            let out = self.run(vec![]);
            let all = texts(&out);
            let y = all
                .iter()
                .find(|(t, _)| t == label)
                .expect(label)
                .1
                .center()
                .y;
            let hit = all
                .iter()
                .find(|(t, r)| t == option && (r.center().y - y).abs() < 20.0)
                .unwrap_or_else(|| panic!("{option} in the row {label}"));
            self.click_at(hit.1.center());
        }

        /// Open the dropdown of row `label` and pick `option`.
        pub(crate) fn pick(&mut self, label: &str, option: &str) {
            let y = self.find(label).expect(label).center().y;
            self.click_at(pos2(LEFT + WIDTH - 14.0 - 20.0, y));
            let out = self.run(vec![]);
            let at = texts(&out)
                .into_iter()
                .find(|(t, r)| t == option && r.center().y > y + 8.0)
                .unwrap_or_else(|| panic!("{option} in the open list of {label}"));
            self.click_at(at.1.center());
        }

        /// Click the toggle of row `label`.
        pub(crate) fn toggle(&mut self, label: &str) {
            let y = self.find(label).expect(label).center().y;
            self.click_at(pos2(LEFT + WIDTH - 14.0 - 10.0, y));
        }
    }

    /// Every text shape: text and rect.
    pub(crate) fn texts(out: &FullOutput) -> Vec<(String, Rect)> {
        fn walk(s: &egui::Shape, out: &mut Vec<(String, Rect)>) {
            match s {
                egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
                egui::Shape::Text(t) => out.push((
                    t.galley.job.text.clone(),
                    t.galley.rect.translate(t.pos.to_vec2()),
                )),
                _ => {}
            }
        }
        let mut v = Vec::new();
        for c in &out.shapes {
            walk(&c.shape, &mut v);
        }
        v
    }

    fn fx() -> Fx {
        Fx::new(show)
    }

    #[test]
    fn interface_rows_write_settings() {
        let mut fx = fx();
        fx.seg("Colour scheme", "Light");
        assert_eq!(fx.settings.scheme, Scheme::Light);
        fx.seg("UI text size", "Large");
        assert_eq!(fx.settings.ui_text_size, UiTextSize::Large);
        fx.seg("Tab bar position", "Left");
        assert_eq!(fx.settings.tab_bar_position, TabBarPosition::Left);
        fx.pick("Tab bar behaviour", "Show on hover");
        assert_eq!(fx.settings.tab_bar_behaviour, Visibility::OnHover);
        fx.toggle("Status on tabs");
        assert!(!fx.settings.status_on_tabs);
        fx.pick("Coloured tab icons", "Active tab only");
        assert_eq!(fx.settings.coloured_tab_icons, TabIcons::ActiveOnly);
        fx.seg("Pane style", "Compact");
        assert_eq!(fx.settings.pane_style, PaneStyle::Compact);
        fx.pick("Pane header", "Hidden");
        assert_eq!(fx.settings.pane_header, Visibility::Hidden);
        fx.seg("Active pane outline", "Text colour");
        assert_eq!(fx.settings.active_outline, Outline::White);
        fx.pick("Inactive pane dimming", "Off");
        assert_eq!(fx.settings.inactive_dimming, Some(100));
    }

    #[test]
    fn dimming_default_and_off_map_to_none_and_100() {
        let mut fx = fx();
        fx.settings.inactive_dimming = Some(70);
        fx.pick("Inactive pane dimming", "Default");
        assert_eq!(fx.settings.inactive_dimming, None);
        fx.pick("Inactive pane dimming", "Off");
        assert_eq!(fx.settings.inactive_dimming, Some(100));
        let opts = dimming_options(None);
        assert_eq!(opts.first(), Some(&(None, "Default".to_owned())));
        assert_eq!(opts.last(), Some(&(Some(100), "Off".to_owned())));
    }

    /// No level offered may make inactive text fail 4.5:1 in the theme in force; a stored
    /// level outside the list still shows.
    #[test]
    fn dimming_levels_stay_readable() {
        for th in [twenty2nd_ui::theme::dark(), twenty2nd_ui::theme::light()] {
            for p in DIM_LEVELS {
                let text = dim_toward(th.term_fg, th.pane_inactive, f32::from(p) / 100.0);
                let ok = contrast(text, th.pane_inactive) >= 4.5;
                if !ok {
                    assert!(p < 100, "{} {p}", th.name);
                }
            }
            assert!(
                contrast(
                    dim_toward(th.term_fg, th.pane_inactive, 1.0),
                    th.pane_inactive
                ) >= 4.5
            );
        }
        let offered = dimming_options(None);
        for (v, _) in &offered {
            if let Some(p) = v {
                let th = t();
                let text = dim_toward(th.term_fg, th.pane_inactive, f32::from(*p) / 100.0);
                assert!(contrast(text, th.pane_inactive) >= 4.5, "{p}");
            }
        }
        let stored = dimming_options(Some(30));
        assert!(stored.iter().any(|(v, _)| *v == Some(30)));
    }

    #[test]
    fn tint_row_toggles_setting() {
        let mut fx = fx();
        assert!(fx.settings.tint_with_theme, "on by default");
        let out = fx.run(vec![]);
        let all = texts(&out);
        let y = |t: &str| all.iter().find(|(s, _)| s == t).expect(t).1.center().y;
        assert!(y("Colour scheme") < y("Tint with theme"));
        assert!(y("Tint with theme") < y("UI text size"));
        assert!(all
            .iter()
            .any(|(s, _)| s == "Sidebar and tab bar take the theme's colour"));
        fx.toggle("Tint with theme");
        assert!(!fx.settings.tint_with_theme);
        fx.toggle("Tint with theme");
        assert!(fx.settings.tint_with_theme);
    }

    /// Where the spike passed (macOS), "Interface style" is the first row of the first
    /// card and writes the setting; elsewhere it is not drawn. Its label is always searchable.
    #[test]
    fn glass_row_where_supported() {
        assert!(LABELS.contains(&"Interface style"));
        let mut fx = fx();
        let out = fx.run(vec![]);
        let all = texts(&out);
        let drawn = all.iter().any(|(t, _)| t == "Interface style");
        assert_eq!(drawn, glass_supported());
        assert_eq!(glass_supported(), crate::glass::supported());
        if !drawn {
            return;
        }
        let y = |t: &str| all.iter().find(|(s, _)| s == t).expect(t).1.center().y;
        assert!(y("Interface style") < y("Colour scheme"), "first in card 1");
        assert!(all
            .iter()
            .any(|(s, _)| s == "Glass: translucent sidebar and title bar"));
        assert_eq!(fx.settings.interface_style, InterfaceStyle::Classic);
        fx.seg("Interface style", "Glass");
        assert_eq!(fx.settings.interface_style, InterfaceStyle::Glass);
        fx.seg("Interface style", "Classic");
        assert_eq!(fx.settings.interface_style, InterfaceStyle::Classic);
    }

    #[test]
    fn every_label_is_drawn_and_searchable() {
        let mut fx = fx();
        let out = fx.run(vec![]);
        let drawn = texts(&out);
        // "Interface style" is drawn only where Glass is supported.
        let expected: Vec<&str> = LABELS
            .iter()
            .copied()
            .filter(|l| *l != "Interface style" || glass_supported())
            .collect();
        for label in &expected {
            assert!(drawn.iter().any(|(t, _)| t == label), "{label}");
        }
        assert_eq!(fx.recorded(), expected);
    }
}
