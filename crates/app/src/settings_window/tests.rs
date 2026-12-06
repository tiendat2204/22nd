//! The window's chrome through a whole pass: the sheet host draws it inside the main pass, so
//! the shapes and the input are the test's.

use eframe::egui::{self, pos2, vec2, Context, Event, FullOutput, PointerButton, RawInput, Rect};
use twenty2nd_ui::theme::t;

use super::host::Host;
use super::rows::Rows;
use super::{DaemonRow, DaemonState, Page, PageCx, PageView, SettingsWindow};
use crate::accounts_panel::AccountsPanel;
use crate::settings::Settings;
use crate::shortcuts::Platform;
use crate::theme_store::ThemeStore;
use crate::workspace_view::notify_glue::NotifyGlue;

/// What a page borrows.
struct Fx {
    settings: Settings,
    rows: Rows,
    accounts: AccountsPanel,
    notify: NotifyGlue,
    root: tempfile::TempDir,
    updates: crate::update_check::UpdateChecker,
    themes: ThemeStore,
}

impl Fx {
    fn new() -> Fx {
        let root = crate::test_env::tempdir();
        Fx {
            settings: Settings::default(),
            rows: Rows::default(),
            accounts: AccountsPanel::disabled(),
            notify: NotifyGlue::inert(),
            updates: crate::update_check::UpdateChecker::new(std::sync::Arc::new(
                crate::update_check::NoSource,
            )),
            themes: ThemeStore::new(root.path()),
            root,
        }
    }

    fn cx(&mut self, platform: Platform) -> PageCx<'_> {
        PageCx {
            settings: &mut self.settings,
            rows: &mut self.rows,
            accounts: &mut self.accounts,
            notify: &mut self.notify,
            data_root: self.root.path(),
            platform,
            updates: &self.updates,
            themes: &self.themes,
        }
    }
}

const DAEMON: DaemonRow = DaemonRow {
    state: DaemonState::Running,
    terminals: 3,
};

fn screen() -> Rect {
    Rect::from_min_size(egui::Pos2::ZERO, vec2(1280.0, 800.0))
}

/// The sheet's panel: 860×620, centred.
fn panel() -> Rect {
    Rect::from_center_size(screen().center(), vec2(860.0, 620.0))
}

fn frame_on(
    ctx: &Context,
    win: &mut SettingsWindow,
    fx: &mut Fx,
    daemon: DaemonRow,
    events: Vec<Event>,
) -> FullOutput {
    let mut pass = |events| {
        let input = RawInput {
            screen_rect: Some(screen()),
            events,
            ..Default::default()
        };
        let mut out = ctx.run_ui(input, |ui| {
            let mut cx = fx.cx(Platform::Mac);
            win.show(ui.ctx(), daemon, &mut cx);
        });
        out.textures_delta.clear();
        out
    };
    // A new area is laid out unseen on its first pass: run one before the first real one.
    if ctx.cumulative_pass_nr() == 0 {
        pass(vec![]);
    }
    pass(events)
}

fn frame(ctx: &Context, win: &mut SettingsWindow, fx: &mut Fx, events: Vec<Event>) -> FullOutput {
    frame_on(ctx, win, fx, DAEMON, events)
}

/// Every text shape: text, rect, colour.
fn texts(out: &FullOutput) -> Vec<(String, Rect, egui::Color32)> {
    fn walk(s: &egui::Shape, out: &mut Vec<(String, Rect, egui::Color32)>) {
        match s {
            egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
            egui::Shape::Text(t) => {
                let color = t
                    .galley
                    .job
                    .sections
                    .first()
                    .map_or(t.fallback_color, |s| s.format.color);
                let color = if color == egui::Color32::PLACEHOLDER {
                    t.fallback_color
                } else {
                    color
                };
                out.push((
                    t.galley.job.text.clone(),
                    t.galley.rect.translate(t.pos.to_vec2()),
                    color,
                ))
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

/// The left column's text `text`.
fn nav_text(out: &FullOutput, text: &str) -> Option<(Rect, egui::Color32)> {
    let left = panel().min.x + 220.0;
    texts(out)
        .into_iter()
        .find(|(t, r, _)| t == text && r.max.x <= left)
        .map(|(_, r, c)| (r, c))
}

fn has_text(out: &FullOutput, text: &str) -> bool {
    texts(out).iter().any(|(t, ..)| t == text)
}

fn click(ctx: &Context, win: &mut SettingsWindow, fx: &mut Fx, at: egui::Pos2) {
    let button = |pressed| Event::PointerButton {
        pos: at,
        button: PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    frame(ctx, win, fx, vec![Event::PointerMoved(at)]);
    frame(ctx, win, fx, vec![button(true)]);
    frame(ctx, win, fx, vec![button(false)]);
}

fn esc() -> Event {
    Event::Key {
        key: egui::Key::Escape,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    }
}

fn sheet() -> SettingsWindow {
    let mut win = SettingsWindow::with_host(Host::Sheet);
    win.open(None);
    win
}

#[test]
fn page_list_shows_themes() {
    let titles: Vec<&str> = Page::ALL.iter().map(|p| p.title()).collect();
    assert_eq!(
        titles,
        [
            "Accounts",
            "General",
            "Interface",
            "Themes",
            "Terminal",
            "Shortcuts",
            "Notifications"
        ]
    );
    let ctx = Context::default();
    let mut fx = Fx::new();
    let mut win = sheet();
    let out = frame(&ctx, &mut win, &mut fx, vec![]);
    let y = |p: Page| {
        nav_text(&out, p.title())
            .unwrap_or_else(|| panic!("{p:?} in the list"))
            .0
            .center()
            .y
    };
    for p in &Page::ALL {
        y(*p);
    }
    // 30 px rows 2 px apart; 10 more at a group break (after General, after Themes).
    let step = y(Page::General) - y(Page::Accounts);
    assert_eq!(step, 32.0);
    assert_eq!(y(Page::Interface) - y(Page::General), step + 10.0);
    assert_eq!(y(Page::Themes) - y(Page::Interface), step);
    assert_eq!(y(Page::Terminal) - y(Page::Themes), step + 10.0);
    assert_eq!(y(Page::Shortcuts) - y(Page::Terminal), step);
    // The page title in the header; search placeholder and daemon row in the column.
    assert!(has_text(&out, "Search settings"));
    assert!(has_text(&out, "Daemon"));
}

#[test]
fn back_and_forward_follow_history() {
    let mut win = SettingsWindow::with_host(Host::Sheet);
    assert_eq!(win.page(), Page::Accounts, "the first page");
    win.open(Some(Page::General));
    win.open(Some(Page::Terminal));
    assert_eq!(win.page(), Page::Terminal);
    win.back();
    assert_eq!(win.page(), Page::General);
    win.back();
    win.back();
    assert_eq!(win.page(), Page::Accounts, "stops at the start");
    win.forward();
    win.forward();
    win.forward();
    assert_eq!(win.page(), Page::Terminal, "stops at the end");
    win.back();
    win.open(Some(Page::Shortcuts));
    win.forward();
    assert_eq!(
        win.page(),
        Page::Shortcuts,
        "a new page drops the forward history"
    );
    win.back();
    assert_eq!(win.page(), Page::General);

    // Through the window: a page row, then the pill's back half.
    let ctx = Context::default();
    let mut fx = Fx::new();
    let out = frame(&ctx, &mut win, &mut fx, vec![]);
    let (r, _) = nav_text(&out, "Notifications").expect("the row");
    click(&ctx, &mut win, &mut fx, r.center());
    assert_eq!(win.page(), Page::Notifications);
    let out = frame(&ctx, &mut win, &mut fx, vec![]);
    let title = texts(&out)
        .into_iter()
        .find(|(t, r, _)| t == "Notifications" && r.min.x > panel().min.x + 220.0);
    assert!(title.is_some(), "the page title");
    let back = pos2(panel().min.x + 220.0 + 18.0 + 15.0, panel().min.y + 26.0);
    click(&ctx, &mut win, &mut fx, back);
    assert_eq!(win.page(), Page::General);
    let forward = pos2(back.x + 30.0, back.y);
    click(&ctx, &mut win, &mut fx, forward);
    assert_eq!(win.page(), Page::Notifications);
    // At the end of the history the forward half is disabled.
    click(&ctx, &mut win, &mut fx, forward);
    assert_eq!(win.page(), Page::Notifications);
}

/// Review Focus 3 at the window: opening again keeps the one window and asks to focus it;
/// a page switches it.
#[test]
fn open_with_page_switches_and_focuses() {
    let ctx = Context::default();
    let mut fx = Fx::new();
    let mut win = SettingsWindow::with_host(Host::Viewport);
    win.open(None);
    assert!(win.is_open());
    assert!(!win.focus_requested(), "a new window is focused by the OS");
    frame(&ctx, &mut win, &mut fx, vec![]);
    win.open(None);
    assert!(win.is_open());
    assert!(win.focus_requested());
    assert_eq!(win.page(), Page::Accounts);
    frame(&ctx, &mut win, &mut fx, vec![]);
    assert!(!win.focus_requested(), "sent once");
    win.open(Some(Page::Shortcuts));
    assert!(win.focus_requested());
    assert_eq!(win.page(), Page::Shortcuts);
    // Closed and opened again: the page it showed.
    win.close();
    assert!(!win.is_open());
    win.open(None);
    assert_eq!(win.page(), Page::Shortcuts);
}

#[test]
fn search_filters_rows_and_jumps_to_first_hit() {
    let ctx = Context::default();
    let mut fx = Fx::new();
    let mut win = sheet();
    win.open(Some(Page::Accounts));
    let out = frame(&ctx, &mut win, &mut fx, vec![]);
    // Type into the field.
    let (field, _) = nav_text(&out, "Search settings").expect("the field");
    click(&ctx, &mut win, &mut fx, field.center());
    frame(&ctx, &mut win, &mut fx, vec![Event::Text("SPLIT".into())]);
    assert_eq!(win.query(), "SPLIT");
    assert_eq!(
        win.page(),
        Page::Shortcuts,
        "Accounts has no hit: the first page with one opens"
    );
    let out = frame(&ctx, &mut win, &mut fx, vec![]);
    for shown in ["Split pane right", "Split pane down", "Split group right"] {
        assert!(has_text(&out, shown), "{shown}");
    }
    for hidden in ["Close tab", "Find"] {
        assert!(!has_text(&out, hidden), "{hidden}");
    }
    // Pages without a hit are dimmed; the one with hits is not.
    let faint = t().faint;
    assert_eq!(nav_text(&out, "General").unwrap().1, faint);
    assert_eq!(nav_text(&out, "Accounts").unwrap().1, faint);
    assert_ne!(nav_text(&out, "Shortcuts").unwrap().1, faint);
    assert!(!has_text(&out, "No results"));
    // A query the shown page answers keeps it.
    win.set_query("next");
    assert_eq!(win.page(), Page::Shortcuts);
    // Every page with a hit is searched, drawn or not: the first in list order wins.
    for q in ["tab", "worktree", "terminal text"] {
        win.open(Some(Page::General));
        win.set_query(q);
        let want = Page::ALL
            .into_iter()
            .find(|p| p.hit(&super::rows::normalize(q)))
            .expect("a hit");
        assert_eq!(win.page(), want, "{q}");
        win.set_query("");
    }
}

/// "outline" is a row of the Interface page, and nowhere earlier in the list.
#[test]
fn search_outline_opens_interface() {
    let mut win = sheet();
    win.open(Some(Page::Accounts));
    win.set_query("outline");
    assert_eq!(win.page(), Page::Interface);
}

/// "Import" is a row of the Themes page only.
#[test]
fn search_finds_import_row() {
    let ctx = Context::default();
    let mut fx = Fx::new();
    let mut win = sheet();
    win.open(Some(Page::Accounts));
    win.set_query("Import");
    assert_eq!(win.page(), Page::Themes);
    let out = frame(&ctx, &mut win, &mut fx, vec![]);
    assert!(has_text(&out, "Import a Ghostty or iTerm theme"));
    assert!(!has_text(&out, "Moss"), "the theme rows are filtered out");
    assert_ne!(nav_text(&out, "Themes").unwrap().1, t().faint);
}

/// Review Focus 5.
#[test]
fn search_without_hits_keeps_page() {
    let ctx = Context::default();
    let mut fx = Fx::new();
    let mut win = sheet();
    for q in ["zzz", "Cỡ chữ", "🙂"] {
        win.open(Some(Page::Shortcuts));
        win.set_query(q);
        let out = frame(&ctx, &mut win, &mut fx, vec![]);
        assert_eq!(win.page(), Page::Shortcuts, "{q}");
        assert!(has_text(&out, "No results"), "{q}");
        assert!(!has_text(&out, "Close tab"), "{q}: rows filtered");
        assert_eq!(fx.rows.hits, 0, "{q}");
        win.set_query("");
        let out = frame(&ctx, &mut win, &mut fx, vec![]);
        assert!(!has_text(&out, "No results"));
        assert!(
            has_text(&out, "Close tab"),
            "{q}: clearing restores the rows"
        );
        assert_eq!(fx.rows.hits, super::shortcuts::LABELS.len());
    }
}

/// Review A3: a search whose only hits are labels the page does not draw in its current state
/// (here the Keychain row, drawn only with a usage service) says so in the page body instead
/// of leaving it blank.
#[test]
fn search_with_no_drawn_hit_says_no_results_in_the_page() {
    let ctx = Context::default();
    let mut fx = Fx::new();
    let mut win = sheet();
    win.open(Some(Page::Accounts));
    win.set_query("keychain");
    let out = frame(&ctx, &mut win, &mut fx, vec![]);
    assert_eq!(win.page(), Page::Accounts);
    assert_eq!(fx.rows.hits, 0, "the row is not drawn here");
    let body = panel().min.x + 220.0;
    assert!(
        texts(&out)
            .iter()
            .any(|(t, r, _)| t == "No results" && r.min.x > body),
        "the page body says No results"
    );
    // A search with drawn hits has no such line.
    win.set_query("cursor");
    let out = frame(&ctx, &mut win, &mut fx, vec![]);
    assert!(fx.rows.hits > 0);
    assert!(!has_text(&out, "No results"));
}

/// Review A4: the search field's text (and its hint) sits on the field's vertical centre.
#[test]
fn search_text_is_vertically_centred() {
    let ctx = Context::default();
    let mut fx = Fx::new();
    let mut win = sheet();
    // Mac: 12 px padding plus 28 for the traffic lights, then a 30 px field.
    let field_centre = panel().min.y + 12.0 + 28.0 + 15.0;
    let out = frame(&ctx, &mut win, &mut fx, vec![]);
    let (hint, _) = nav_text(&out, "Search settings").expect("the hint");
    assert!(
        (hint.center().y - field_centre).abs() <= 1.0,
        "hint centre {} vs field {}",
        hint.center().y,
        field_centre
    );
    win.set_query("tab");
    let out = frame(&ctx, &mut win, &mut fx, vec![]);
    let (typed, _) = nav_text(&out, "tab").expect("the query");
    assert!((typed.center().y - field_centre).abs() <= 1.0);
}

#[test]
fn every_drawn_label_is_searchable() {
    let ctx = Context::default();
    for page in Page::ALL {
        let mut seen = std::collections::BTreeSet::new();
        for platform in [Platform::Mac, Platform::Windows] {
            let mut fx = Fx::new();
            let input = RawInput {
                screen_rect: Some(screen()),
                ..Default::default()
            };
            ctx.run_ui(input, |ui| {
                let mut cx = fx.cx(platform);
                *cx.rows = Rows::new("");
                page.show(ui, &mut cx);
            })
            .textures_delta
            .clear();
            for label in &fx.rows.recorded {
                assert!(
                    page.labels().contains(label),
                    "{page:?} draws {label:?}, not in its LABELS"
                );
                seen.insert(*label);
            }
        }
        // The Accounts page's rows follow the accounts' state (tools, notices, the usage
        // service), which this fixture's disabled panel has none of:
        // `accounts_screen_tests::every_accounts_label_is_drawn` covers that direction.
        if page == Page::Accounts {
            continue;
        }
        for label in page.labels() {
            // Drawn only where the Glass spike passed (`glass::supported`).
            if page == Page::Interface
                && *label == "Interface style"
                && !super::interface::glass_supported()
            {
                continue;
            }
            assert!(
                seen.contains(label),
                "{page:?} lists {label:?} but never draws it"
            );
        }
    }
}

#[test]
fn esc_closes_search_then_window() {
    let ctx = Context::default();
    let mut fx = Fx::new();
    let mut win = sheet();
    win.set_query("tab");
    frame(&ctx, &mut win, &mut fx, vec![esc()]);
    assert_eq!(win.query(), "", "the first Esc clears the search");
    assert!(win.is_open());
    frame(&ctx, &mut win, &mut fx, vec![esc()]);
    assert!(!win.is_open(), "the next closes the window");
    // Closing clears the search too.
    win.open(None);
    win.set_query("tab");
    win.close();
    assert_eq!(win.query(), "");
}

/// Review A2: Esc that closes an open dropdown list closes only the list, not the window.
#[test]
fn esc_on_an_open_dropdown_keeps_settings_open() {
    let ctx = Context::default();
    let mut fx = Fx::new();
    let mut win = sheet();
    win.open(Some(Page::Terminal));
    let out = frame(&ctx, &mut win, &mut fx, vec![]);
    let (_, block, _) = texts(&out)
        .into_iter()
        .find(|(t, ..)| t == "Block")
        .expect("the cursor style dropdown");
    click(&ctx, &mut win, &mut fx, block.center());
    frame(&ctx, &mut win, &mut fx, vec![]);
    assert!(egui::Popup::is_any_open(&ctx), "the list is open");
    frame(&ctx, &mut win, &mut fx, vec![esc()]);
    frame(&ctx, &mut win, &mut fx, vec![]);
    assert!(!egui::Popup::is_any_open(&ctx), "Esc closed the list");
    assert!(win.is_open(), "and left the window open");
    frame(&ctx, &mut win, &mut fx, vec![esc()]);
    assert!(!win.is_open(), "the next Esc closes the window");
}

#[test]
fn daemon_row_text() {
    let row = |state, terminals| DaemonRow { state, terminals };
    assert_eq!(row(DaemonState::Running, 3).text(), "Running · 3 terminals");
    assert_eq!(row(DaemonState::Running, 1).text(), "Running · 1 terminal");
    assert_eq!(
        row(DaemonState::InProcess, 3).text(),
        "In-app · 3 terminals"
    );
    assert_eq!(row(DaemonState::Reconnecting, 3).text(), "Reconnecting…");
    assert_eq!(
        row(DaemonState::Running, 0).color(),
        twenty2nd_ui::color::rgba(t().running)
    );
    assert_eq!(
        row(DaemonState::InProcess, 0).color(),
        twenty2nd_ui::color::rgba(t().dim)
    );
    assert_eq!(
        row(DaemonState::Reconnecting, 0).color(),
        twenty2nd_ui::color::rgba(t().waiting)
    );
    let ctx = Context::default();
    let mut fx = Fx::new();
    let mut win = sheet();
    for state in [
        DaemonState::Running,
        DaemonState::InProcess,
        DaemonState::Reconnecting,
    ] {
        let d = row(state, 2);
        let out = frame_on(&ctx, &mut win, &mut fx, d, vec![]);
        let (_, color) = nav_text(&out, &d.text()).expect("drawn in the column");
        assert_eq!(color, twenty2nd_ui::color::c32(d.color()));
    }
}

/// The column's text reads at 4.5:1 on `window`, the selected row's and the field's on
/// `surface` (R6).
#[test]
fn column_text_contrast() {
    use twenty2nd_ui::theme::{contrast, dark, light};
    for th in [dark(), light()] {
        for (name, c, bg) in [
            ("fg on window", th.fg, th.window),
            ("faint on window", th.faint, th.window),
            ("running on window", th.running, th.window),
            ("waiting on window", th.waiting, th.window),
            ("dim on window", th.dim, th.window),
            ("fg on surface", th.fg, th.surface),
            ("faint on surface", th.faint, th.surface),
            ("fg on bg", th.fg, th.bg),
        ] {
            let r = contrast(c, bg);
            assert!(r >= 4.5, "{} {name}: {r:.2}", th.name);
        }
    }
}
