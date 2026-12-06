//! The Settings window (spec section 8): one instance, drawn last in the main window's pass
//! by whichever host the spike chose (`host::HOST`).
//!
//! Left column (mockup `.snav`): search, the daemon row, the page list. Right: back/forward,
//! the page title and the page, drawn with [`rows`]. Search filters rows on every page by
//! label; each page's `LABELS` is its search index, so pages not on screen are searched too.

pub mod accounts;
pub mod general;
pub mod host;
pub mod interface;
pub mod notifications;
pub mod rows;
pub mod shortcuts;
pub mod terminal;
pub mod themes;

use std::path::Path;

use eframe::egui::{
    self, pos2, vec2, Align2, Color32, CursorIcon, Id, Key, Modifiers, Rect, Sense, Stroke, Ui,
    UiBuilder,
};
use host::{Host, HostState, HOST};
use rows::Rows;
use twenty2nd_ui::fonts;
use twenty2nd_ui::icons::Icon;
use twenty2nd_ui::theme::t;

use crate::accounts_panel::AccountsPanel;
use crate::draw::mono;
use crate::settings::Settings;
use crate::shortcuts::Platform;
use crate::theme_store::ThemeStore;
use crate::update_check::UpdateChecker;
use crate::workspace_view::notify_glue::NotifyGlue;

/// The left column's width.
const LEFT_W: f32 = 220.0;
/// Room above the search field for the Mac traffic lights.
const TRAFFIC_LIGHTS: f32 = 28.0;
const LEFT_PAD_X: f32 = 10.0;
const LEFT_PAD_TOP: f32 = 12.0;
const SEARCH_H: f32 = 30.0;
/// Rounded language: search field 8, nav rows 7, page plates 6, back/forward pill 16.
const SEARCH_RADIUS: u8 = 8;
const NAV_RADIUS: u8 = 7;
const PLATE_RADIUS: u8 = 6;
const PILL_RADIUS: u8 = 16;
const NAV_ROW_H: f32 = 30.0;
const PLATE: f32 = 22.0;
/// Space between page rows, and at a group break.
const NAV_GAP: f32 = 2.0;
const GROUP_GAP: f32 = 10.0;
/// The header strip over the page: pill and title.
const HEAD_H: f32 = 52.0;
/// The page content's side padding.
const CONTENT_PAD: i8 = 18;
const PILL: egui::Vec2 = vec2(60.0, 26.0);

/// One page of the window, in list order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Page {
    Accounts,
    General,
    Interface,
    Themes,
    Terminal,
    Shortcuts,
    Notifications,
}

impl Page {
    /// List order; groups break after General and after Themes.
    pub const ALL: [Page; 7] = [
        Page::Accounts,
        Page::General,
        Page::Interface,
        Page::Themes,
        Page::Terminal,
        Page::Shortcuts,
        Page::Notifications,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Page::Accounts => "Accounts",
            Page::General => "General",
            Page::Interface => "Interface",
            Page::Themes => "Themes",
            Page::Terminal => "Terminal",
            Page::Shortcuts => "Shortcuts",
            Page::Notifications => "Notifications",
        }
    }

    /// The page's search index: every row label it draws.
    pub fn labels(self) -> &'static [&'static str] {
        match self {
            Page::Accounts => accounts::LABELS,
            Page::General => general::LABELS,
            Page::Interface => interface::LABELS,
            Page::Themes => themes::LABELS,
            Page::Terminal => terminal::LABELS,
            Page::Shortcuts => shortcuts::LABELS,
            Page::Notifications => notifications::LABELS,
        }
    }

    /// A gap follows this page in the list.
    fn group_break(self) -> bool {
        matches!(self, Page::General | Page::Themes)
    }

    /// Some row label matches the normalised `query`.
    fn hit(self, query: &str) -> bool {
        self.labels().iter().any(|l| rows::matches(query, l))
    }

    /// The plate's fill, its rule when it needs one, and the icon.
    fn plate(self) -> (Color32, Option<Color32>, Icon) {
        let th = t();
        match self {
            Page::Accounts => (th.claude, None, Icon::UserRound),
            Page::General => (th.faint, None, Icon::Settings),
            Page::Interface => (th.accent, None, Icon::PanelLeft),
            Page::Themes => (th.accent, None, Icon::Eye),
            Page::Terminal => (th.term_bg, Some(th.rule), Icon::Terminal),
            // The subset has no keyboard glyph: `command` is the closest.
            Page::Shortcuts => (th.dim, None, Icon::Command),
            Page::Notifications => (th.error, None, Icon::BellDot),
        }
    }

    fn show(self, ui: &mut Ui, cx: &mut PageCx) {
        match self {
            Page::Accounts => accounts::show(ui, cx),
            Page::General => general::show(ui, cx),
            Page::Interface => interface::show(ui, cx),
            Page::Themes => themes::show(ui, cx),
            Page::Terminal => terminal::show(ui, cx),
            Page::Shortcuts => shortcuts::show(ui, cx),
            Page::Notifications => notifications::show(ui, cx),
        }
    }
}

/// What a page draws with and writes to.
pub struct PageCx<'a> {
    pub settings: &'a mut Settings,
    pub rows: &'a mut Rows,
    pub accounts: &'a mut AccountsPanel,
    pub notify: &'a mut NotifyGlue,
    /// The data folder (General shows it).
    pub data_root: &'a Path,
    pub platform: Platform,
    /// The update checker (General's update card reads and starts it).
    pub updates: &'a UpdateChecker,
    /// The imported-theme folder (the Themes page imports into it).
    pub themes: &'a ThemeStore,
}

/// Where the terminals live.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DaemonState {
    /// A daemon the app is connected to.
    Running,
    /// In the app's own process (`--in-process`, Windows today).
    InProcess,
    /// The daemon's epoch is unknown: reconnecting.
    Reconnecting,
}

/// The left column's daemon row.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DaemonRow {
    pub state: DaemonState,
    pub terminals: usize,
}

impl DaemonRow {
    /// "Running · 3 terminals", "In-app · 3 terminals" or "Reconnecting…".
    pub fn text(&self) -> String {
        let n = match self.terminals {
            1 => "1 terminal".to_owned(),
            n => format!("{n} terminals"),
        };
        match self.state {
            DaemonState::Running => format!("Running · {n}"),
            DaemonState::InProcess => format!("In-app · {n}"),
            DaemonState::Reconnecting => "Reconnecting…".to_owned(),
        }
    }

    pub fn color(&self) -> Color32 {
        match self.state {
            DaemonState::Running => t().running,
            DaemonState::InProcess => t().dim,
            DaemonState::Reconnecting => t().waiting,
        }
    }

    fn icon(&self) -> Icon {
        match self.state {
            DaemonState::Running => Icon::Activity,
            DaemonState::InProcess => Icon::SquareTerminal,
            DaemonState::Reconnecting => Icon::Unplug,
        }
    }
}

/// The page history and the search; kept while the window is closed (it reopens on the
/// page it showed), the search cleared on close.
#[derive(Debug)]
struct Nav {
    history: Vec<Page>,
    at: usize,
    /// The search as typed.
    query: String,
}

impl Default for Nav {
    fn default() -> Self {
        Nav {
            history: vec![Page::Accounts],
            at: 0,
            query: String::new(),
        }
    }
}

/// What a pass of the window asks for.
#[derive(Debug, Default, Clone, Copy)]
struct NavOut {
    /// A setting changed.
    changed: bool,
    /// Esc with nothing left to clear.
    close: bool,
}

impl Nav {
    fn page(&self) -> Page {
        self.history[self.at]
    }

    /// Show `page`, dropping the forward history (as a browser does).
    fn go(&mut self, page: Page) {
        if page == self.page() {
            return;
        }
        self.history.truncate(self.at + 1);
        self.history.push(page);
        self.at += 1;
    }

    fn back(&mut self) {
        self.at = self.at.saturating_sub(1);
    }

    fn forward(&mut self) {
        if self.at + 1 < self.history.len() {
            self.at += 1;
        }
    }

    /// Set the search; when the shown page has no hit, open the first page that has one.
    fn set_query(&mut self, q: &str) {
        self.query = q.to_owned();
        let query = rows::normalize(q);
        if query.is_empty() || self.page().hit(&query) {
            return;
        }
        if let Some(first) = Page::ALL.into_iter().find(|p| p.hit(&query)) {
            self.go(first);
        }
    }

    fn ui(&mut self, ui: &mut Ui, daemon: DaemonRow, cx: &mut PageCx) -> NavOut {
        // An open dropdown list closes on Esc without consuming it: that Esc is the list's
        // (review A2). Read before the pages draw, while the list is still open.
        let popup_open = egui::Popup::is_any_open(ui.ctx());
        let mut full = ui.max_rect();
        if !full.is_finite() {
            full = Rect::from_min_size(full.min, vec2(860.0, 620.0));
        }
        let left = Rect::from_min_size(full.min, vec2(LEFT_W.min(full.width()), full.height()));
        let right = Rect::from_min_max(pos2(left.max.x, full.min.y), full.max);
        let painter = ui.painter().clone();
        painter.rect_filled(left, 0.0, t().window);
        painter.vline(
            left.max.x - 0.5,
            left.y_range(),
            Stroke::new(1.0, t().rule2),
        );
        self.left_ui(ui, left, daemon, cx.platform);
        let changed = self.page_ui(ui, right, cx);
        // A page with an open band (accounts) took its Esc already.
        let mut close = false;
        if !popup_open && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
            if self.query.is_empty() {
                close = true;
            } else {
                self.set_query("");
            }
        }
        ui.advance_cursor_after_rect(full);
        NavOut { changed, close }
    }

    fn left_ui(&mut self, ui: &mut Ui, left: Rect, daemon: DaemonRow, platform: Platform) {
        let painter = ui.painter().clone();
        let x0 = left.min.x + LEFT_PAD_X;
        let w = left.width() - 2.0 * LEFT_PAD_X;
        let lights = if platform == Platform::Mac {
            TRAFFIC_LIGHTS
        } else {
            0.0
        };
        let mut y = left.min.y + LEFT_PAD_TOP + lights;

        // Search field.
        let field = Rect::from_min_size(pos2(x0, y), vec2(w, SEARCH_H));
        painter.rect_filled(field, SEARCH_RADIUS, t().surface);
        painter.text(
            pos2(field.min.x + 17.0, field.center().y),
            Align2::CENTER_CENTER,
            Icon::Search.to_string(),
            fonts::icon(13.0),
            t().faint,
        );
        let text_rect = Rect::from_min_max(
            pos2(field.min.x + 32.0, field.min.y),
            pos2(field.max.x - 8.0, field.max.y),
        );
        let mut query = self.query.clone();
        let edit = egui::TextEdit::singleline(&mut query)
            .id_salt("22nd-settings-search")
            .frame(egui::Frame::NONE)
            .margin(egui::Margin::ZERO)
            // The field's full height, text on its centre line (review A4).
            .min_size(text_rect.size())
            .align(Align2::LEFT_CENTER)
            .font(mono(13.0))
            .text_color(t().fg)
            .hint_text(
                egui::RichText::new("Search settings")
                    .font(mono(13.0))
                    .color(t().faint),
            )
            .desired_width(text_rect.width());
        if ui.put(text_rect, edit).changed() {
            self.set_query(&query);
        }
        y = field.max.y + 10.0;

        let q = rows::normalize(&self.query);
        if !q.is_empty() && !Page::ALL.iter().any(|p| p.hit(&q)) {
            painter.text(
                pos2(x0 + 4.0, y),
                Align2::LEFT_TOP,
                "No results",
                mono(12.0),
                t().faint,
            );
            y += 22.0;
        }

        // Daemon row (mockup `.daemon`).
        let av_c = pos2(x0 + 8.0 + 15.0, y + 6.0 + 15.0);
        let fill = daemon.color();
        painter.circle_filled(av_c, 15.0, fill);
        painter.text(
            av_c,
            Align2::CENTER_CENTER,
            daemon.icon().to_string(),
            fonts::icon(14.0),
            t().ink_on(fill),
        );
        let tx = av_c.x + 15.0 + 10.0;
        painter.text(
            pos2(tx, av_c.y - 1.0),
            Align2::LEFT_BOTTOM,
            "Daemon",
            fonts::strong(13.0),
            t().fg,
        );
        painter.text(
            pos2(tx, av_c.y + 1.0),
            Align2::LEFT_TOP,
            daemon.text(),
            mono(11.0),
            fill,
        );
        y += 6.0 + 30.0 + 12.0;

        // Pages.
        let current = self.page();
        for page in Page::ALL {
            let r = Rect::from_min_size(pos2(x0, y), vec2(w, NAV_ROW_H));
            y += NAV_ROW_H + NAV_GAP;
            let resp = ui.interact(r, Id::unique(("22nd-settings-nav", page)), Sense::click());
            resp.widget_info(|| {
                egui::WidgetInfo::selected(egui::Role::Tab, true, page == current, page.title())
            });
            if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                self.go(page);
            }
            nav_row(
                &painter,
                r,
                page,
                page == current,
                q.is_empty() || page.hit(&q),
            );
            if page.group_break() {
                y += GROUP_GAP;
            }
        }
    }

    /// Header and page; true when a setting changed.
    fn page_ui(&mut self, ui: &mut Ui, right: Rect, cx: &mut PageCx) -> bool {
        let painter = ui.painter().clone();
        let head = Rect::from_min_size(right.min, vec2(right.width(), HEAD_H));
        let pill = Rect::from_min_size(
            pos2(
                head.min.x + f32::from(CONTENT_PAD),
                head.center().y - PILL.y / 2.0,
            ),
            PILL,
        );
        painter.rect_filled(pill, PILL_RADIUS, t().surface);
        let halves = [
            Rect::from_min_max(pill.min, pos2(pill.center().x, pill.max.y)),
            Rect::from_min_max(pos2(pill.center().x, pill.min.y), pill.max),
        ];
        let can = [self.at > 0, self.at + 1 < self.history.len()];
        for (i, half) in halves.into_iter().enumerate() {
            let resp = ui.interact(
                half,
                Id::unique(("22nd-settings-history", i)),
                Sense::click(),
            );
            let label = if i == 0 { "Back" } else { "Forward" };
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, can[i], label));
            let color = if can[i] { t().dim } else { t().disabled_text };
            let c = pos2(
                if i == 0 {
                    half.max.x - 13.0
                } else {
                    half.min.x + 13.0
                },
                half.center().y,
            );
            chevron(&painter, c, i == 0, color);
            if can[i] && resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
                if i == 0 {
                    self.back();
                } else {
                    self.forward();
                }
            }
        }
        let page = self.page();
        painter.text(
            pos2(pill.max.x + 14.0, head.center().y),
            Align2::LEFT_CENTER,
            page.title(),
            fonts::strong(15.0),
            t().fg,
        );

        let content = Rect::from_min_max(pos2(right.min.x, head.max.y), right.max);
        let before = cx.settings.clone();
        *cx.rows = Rows::new(&self.query);
        ui.scope_builder(UiBuilder::new().max_rect(content), |ui| {
            ui.set_clip_rect(content.intersect(ui.clip_rect()));
            egui::ScrollArea::vertical()
                .id_salt(("22nd-settings-page", page))
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    egui::Frame::NONE
                        .inner_margin(egui::Margin {
                            left: CONTENT_PAD,
                            right: CONTENT_PAD,
                            top: 2,
                            bottom: CONTENT_PAD,
                        })
                        .show(ui, |ui| {
                            ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                            page.show(ui, cx);
                            // Its hits were labels it does not draw in this state (review
                            // A3): say so rather than leave the page blank.
                            if !cx.rows.query.is_empty() && cx.rows.hits == 0 {
                                ui.label(
                                    egui::RichText::new("No results")
                                        .font(mono(13.0))
                                        .color(t().faint),
                                );
                            }
                        });
                });
        });
        *cx.settings != before
    }
}

/// One page row: plate, title; `surface` and SemiBold when selected, `faint` when the search
/// has no hit on it.
fn nav_row(painter: &egui::Painter, r: Rect, page: Page, selected: bool, hit: bool) {
    if selected {
        painter.rect_filled(r, NAV_RADIUS, t().surface);
    }
    let (fill, rule, icon) = page.plate();
    let plate = Rect::from_center_size(
        pos2(r.min.x + 8.0 + PLATE / 2.0, r.center().y),
        egui::Vec2::splat(PLATE),
    );
    painter.rect_filled(plate, PLATE_RADIUS, fill);
    if let Some(rule) = rule {
        painter.rect_stroke(
            plate,
            PLATE_RADIUS,
            Stroke::new(1.0, rule),
            egui::StrokeKind::Inside,
        );
    }
    painter.text(
        plate.center(),
        Align2::CENTER_CENTER,
        icon.to_string(),
        fonts::icon(13.0),
        t().ink_on(fill),
    );
    let font = if selected {
        fonts::strong(13.0)
    } else {
        mono(13.0)
    };
    let color = if hit { t().fg } else { t().faint };
    painter.text(
        pos2(plate.max.x + 10.0, r.center().y),
        Align2::LEFT_CENTER,
        page.title(),
        font,
        color,
    );
}

/// A chevron pointing left or right, 8 px tall, centred on `c`.
fn chevron(painter: &egui::Painter, c: egui::Pos2, left: bool, color: Color32) {
    let dx = if left { 2.0 } else { -2.0 };
    painter.add(egui::Shape::line(
        vec![
            pos2(c.x + dx, c.y - 4.0),
            pos2(c.x - dx, c.y),
            pos2(c.x + dx, c.y + 4.0),
        ],
        Stroke::new(1.5, color),
    ));
}

/// History and search from outside the window (the window's own controls drive `Nav`).
#[cfg_attr(
    not(test),
    allow(
        dead_code,
        reason = "the window's own pill and field drive these today"
    )
)]
impl SettingsWindow {
    pub fn page(&self) -> Page {
        self.nav.page()
    }

    pub fn back(&mut self) {
        self.nav.back();
    }

    pub fn forward(&mut self) {
        self.nav.forward();
    }

    /// Search for `q` (what typing in the field does).
    pub fn set_query(&mut self, q: &str) {
        self.nav.set_query(q);
    }
}

/// The Settings window: closed, or open on its host.
#[derive(Debug)]
pub struct SettingsWindow {
    host: Host,
    /// `Some` while open.
    state: Option<HostState>,
    nav: Nav,
}

impl Default for SettingsWindow {
    fn default() -> Self {
        SettingsWindow::new()
    }
}

impl SettingsWindow {
    pub fn new() -> Self {
        SettingsWindow::with_host(HOST)
    }

    pub fn with_host(host: Host) -> Self {
        SettingsWindow {
            host,
            state: None,
            nav: Nav::default(),
        }
    }

    /// Opens the window, or brings the open one to the front; `Some(page)` shows that page.
    pub fn open(&mut self, page: Option<Page>) {
        match &mut self.state {
            Some(state) => state.request_focus(),
            None => self.state = Some(HostState::new(self.host)),
        }
        if let Some(page) = page {
            self.nav.go(page);
        }
    }

    /// Opens the window at launch (`TWENTY2ND_OPEN_SETTINGS=1`): in front of the main window,
    /// which would otherwise come up over it.
    pub fn open_at_launch(&mut self) {
        self.open(None);
        if let Some(state) = &mut self.state {
            state.focus_after_first_pass();
        }
    }

    /// Closes the window; it reopens on the same page, the search cleared.
    pub fn close(&mut self) {
        self.state = None;
        self.nav.query.clear();
    }

    pub fn is_open(&self) -> bool {
        self.state.is_some()
    }

    /// Where the window is drawn: its own native window, or a sheet over the main one.
    pub fn host(&self) -> Host {
        self.host
    }

    #[cfg(test)]
    pub fn query(&self) -> &str {
        &self.nav.query
    }

    /// A focus request is waiting for the next pass.
    #[cfg(test)]
    pub fn focus_requested(&self) -> bool {
        self.state.as_ref().is_some_and(HostState::focus_requested)
    }

    /// Draw the window while open (call every pass); true when a setting changed this pass.
    pub fn show(&mut self, ctx: &egui::Context, daemon: DaemonRow, cx: &mut PageCx) -> bool {
        let Some(state) = &mut self.state else {
            return false;
        };
        let nav = &mut self.nav;
        let mut out = NavOut::default();
        let host = host::show(ctx, state, |ui| {
            let o = nav.ui(ui, daemon, cx);
            out.changed |= o.changed;
            out.close |= o.close;
        });
        if host.close || out.close {
            self.close();
        }
        out.changed
    }

    /// Draws the window around `body` while open (the host tests' stand-in for the pages).
    #[cfg(test)]
    pub fn show_with(&mut self, ctx: &egui::Context, body: impl FnMut(&mut egui::Ui)) {
        let Some(state) = &mut self.state else {
            return;
        };
        if host::show(ctx, state, body).close {
            self.close();
        }
    }
}

#[cfg(test)]
mod tests;
