//! The Accounts page (spec section 7, egui's `accounts_screen.rs` + `settings_window/
//! accounts.rs`, mockup `#p-accounts`): one section per installed tool with a card holding a
//! block per account (logo, name, status, Use / In use, its quota bars, its actions) and an
//! "Add account" row, then the Options card (status-bar quota, warning level, the usage-quota
//! switches, and the footer row: when quota was last updated, with Refresh).
//!
//! The page reads the workspace's `AccountsPanel` through [`hooks::with_accounts`] (the core is
//! borrowed for that step only) into a [`ScreenModel`], plans what to draw ([`plan`], pure) and
//! draws it; clicks become [`ScreenEvent`]s the panel runs ([`hooks::act_accounts`], which gives
//! the shell's pump a turn: a login opens its tab there and brings the main window forward).
//! The page's own two options are written to `settings.json`. The add / remove / log-out bands
//! dock at the bottom of the page; Esc closes them first. Never reads credentials.
//!
//! Colour only where it carries meaning (decision 11): provider logos are monochrome, status
//! colours (signed out, usage levels, a warning) only for status.
//!
//! Debug selectors (tests): a block's buttons are [`selector`]`(tool, key, what)` with `key`
//! `system` or the account id and `what` one of `use`, `login`, `logout`, `remove`,
//! `reshare-{i}`; the band is `acct-band` with `acct-band-confirm`, `acct-band-cancel` and
//! `acct-band-field`. Rows follow the row kit (`add-account-btn-0`, `quota-btn-0`, …).

use std::rc::Rc;
use std::time::SystemTime;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    div, px, AnyElement, App, AppContext as _, ClickEvent, Context, ElementId, Entity, FocusHandle,
    FontWeight, InteractiveElement as _, IntoElement, MouseButton, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, Window,
};
use twenty2nd_accounts::{Account, AccountStatus, Selection, Tool};
use twenty2nd_core::accounts::panel::AccountsPanel;
use twenty2nd_core::accounts::quota::{self, QuotaCell};
use twenty2nd_core::accounts::screen::{
    refresh_note, warning_options, QuotaOptions, ScreenEvent, ScreenModel, UsageModel,
    KEYCHAIN_NOTE, MCP_NOTE,
};
use twenty2nd_core::accounts::view::{
    diverged_text, remove_message, running_agents_note, status_text, unknown_agents_note,
    AccountAction, ToolState,
};
use twenty2nd_core::commands::Platform;
use twenty2nd_design::icons::Icon;
use twenty2nd_design::logos::Logo;
use twenty2nd_design::theme::{t, Theme};
use twenty2nd_design::tokens::COLOR_DESTRUCTIVE;
use twenty2nd_design::Rgba;
use twenty2nd_usage::{AccountRef, UsageTarget, LABEL_5H, LABEL_WEEK};

use super::super::hooks::{act_accounts, with_accounts};
use super::super::rows::{
    self, block, button_row, card, info_row, section, section_sub, toggle_row, ButtonKind,
    BUTTON_RADIUS,
};
use super::super::SettingsView;
use super::{dropdown, set, PageCx};
use crate::color::hsla;
use crate::fonts::{DOTO, MONO};
use crate::kit::icon;
use crate::kit::logo::logo;
use crate::kit::text_field::{FieldEvent, TextField};
use crate::settings_store::SettingsStore;

const LOGO: f32 = 16.0;
/// A block's text column: right of the logo.
const TEXT_X: f32 = LOGO + 8.0;
const NAME_SIZE: f32 = 13.0;
const SMALL: f32 = 11.5;
const BTN_H: f32 = 24.0;
const BAR_LINE_H: f32 = 20.0;
const BAR_H: f32 = 6.0;
const BAR_LABEL_W: f32 = 84.0;
const PCT_W: f32 = 44.0;
const RESET_W: f32 = 112.0;
/// The band: its label column, top rule, padding.
const BAND_LABEL_W: f32 = 200.0;
const BAND_RULE: f32 = 2.0;
const BAND_PAD_X: f32 = 20.0;

/// The account blocks' search label: the section title.
fn display_name(tool: Tool) -> &'static str {
    match tool {
        Tool::Claude => "Claude",
        Tool::Codex => "Codex",
    }
}

/// A block button's debug selector: `acct-{tool}-{key}-{what}`.
pub fn selector(tool: Tool, key: &str, what: &str) -> String {
    format!("acct-{}-{key}-{what}", tool.name())
}

/// One quota window as drawn: label, bar level, text (`42%` or `—`) and its colour, reset.
#[derive(Debug, Clone, PartialEq)]
pub struct BarDrawn {
    pub label: String,
    pub pct: Option<u8>,
    pub text: String,
    pub color: Rgba,
    pub reset: String,
}

/// One account block.
#[derive(Debug, Clone, PartialEq)]
pub struct BlockDrawn {
    /// `system` or the account id.
    pub key: String,
    pub account: Option<Account>,
    pub name: String,
    pub detail: String,
    pub detail_color: Rgba,
    pub in_use: bool,
    pub bars: Vec<BarDrawn>,
    /// Why there is a dash.
    pub reason: Option<String>,
    /// Diverged entries (a note and Re-share each).
    pub diverged: Vec<String>,
    /// The buttons: `use`, then `login`, `logout`, `remove` for 22nd accounts.
    pub actions: Vec<&'static str>,
}

/// One tool's section.
#[derive(Debug, Clone, PartialEq)]
pub struct SectionDrawn {
    pub tool: Tool,
    pub title: &'static str,
    /// The faint note after the title (Claude with quota on: the refresh interval).
    pub sub: Option<String>,
    pub mcp_note: Option<&'static str>,
    pub blocks: Vec<BlockDrawn>,
    /// The "Add account" row.
    pub add: bool,
}

/// Which band is open.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BandKind {
    Add,
    Remove,
    LogOut,
}

/// The open band as drawn.
#[derive(Debug, Clone, PartialEq)]
pub struct BandDrawn {
    pub kind: BandKind,
    /// `claude account`.
    pub caption: String,
    /// Body lines: (text, colour, icon).
    pub lines: Vec<(String, Rgba, Icon)>,
    /// The add band's refusal.
    pub error: Option<String>,
    /// The band's first frame (its field or Cancel takes the focus).
    pub fresh: bool,
}

/// What the last frame planned (the tests' view of the page; the search may hide parts).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct AccountsDrawn {
    /// The notices card: (row label, text) for "In progress", "Login failed",
    /// "Accounts unavailable".
    pub notices: Vec<(&'static str, String)>,
    pub sections: Vec<SectionDrawn>,
    /// "No tools found".
    pub no_tools: bool,
    /// The Options card's rows.
    pub options: Vec<&'static str>,
    /// The footer's "updated hh:mm" (or "updated —").
    pub updated: String,
    pub band: Option<BandDrawn>,
}

/// What the page needs from the panel, copied out for one frame.
#[derive(Default)]
struct Snapshot {
    states: Vec<ToolState>,
    usage: Option<UsageModel>,
    busy: Option<String>,
    banner: Option<String>,
    problem: Option<String>,
    band: Option<BandDrawn>,
}

impl Snapshot {
    fn of(panel: &mut AccountsPanel) -> Snapshot {
        Snapshot {
            states: panel.states().into_iter().filter(|s| s.installed).collect(),
            usage: panel.usage_model(),
            busy: panel.busy().map(str::to_owned),
            banner: panel.screen_notice().map(str::to_owned),
            problem: panel.problem().map(str::to_owned),
            band: band_of(panel),
        }
    }
}

/// The open band of `panel`, as egui's `accounts_view::{add_ui, remove_ui, logout_ui}` word it.
fn band_of(panel: &mut AccountsPanel) -> Option<BandDrawn> {
    if !panel.can_pick() {
        return None;
    }
    let th = t();
    let v = panel.view_mut();
    if let Some(d) = v.add_dialog() {
        let fresh = d.take_fresh();
        return Some(BandDrawn {
            kind: BandKind::Add,
            caption: format!("{} account", d.tool.name()),
            lines: vec![(
                "A label for the new account".to_owned(),
                th.dim,
                Icon::UserRound,
            )],
            error: d.error.clone(),
            fresh,
        });
    }
    let (kind, account, fresh) = if let Some(d) = v.remove_dialog() {
        (BandKind::Remove, d.account.clone(), d.take_fresh())
    } else {
        let d = v.logout_dialog()?;
        (BandKind::LogOut, d.account.clone(), d.take_fresh())
    };
    let agents = v.agents_using(&account);
    let unknown = v.unknown_using(&account);
    let notes = running_agents_note(agents)
        .into_iter()
        .chain(unknown_agents_note(account.tool, unknown))
        .map(|n| (n, th.error, Icon::CircleStop));
    let lines = match kind {
        BandKind::Remove => remove_message(&account)
            .into_iter()
            .enumerate()
            .map(|(i, l)| match i {
                0 => (l, th.fg, Icon::UserX),
                1 => (l, th.dim, Icon::LogOut),
                _ => (l, th.dim, Icon::Folder),
            })
            .chain(notes)
            .collect(),
        _ => std::iter::once((
            format!("Signs {} out of {}.", account.label, account.tool.name()),
            th.fg,
            Icon::LogOut,
        ))
        .chain(notes)
        .collect(),
    };
    Some(BandDrawn {
        kind,
        caption: format!("{} account", account.tool.name()),
        lines,
        error: None,
        fresh,
    })
}

/// The block of `account` (`None`: the system login) of `state`.
fn block_plan(state: &ToolState, account: Option<&Account>, model: &ScreenModel) -> BlockDrawn {
    let th = t();
    let tool = state.tool;
    let selection = account.map_or(Selection::System, |a| Selection::Account(a.id.clone()));
    let status = account.and_then(|a| state.statuses.get(&a.id));
    let (detail, detail_color) = match (account, status) {
        (None, _) => (tool.shared_display().to_owned(), th.faint),
        (Some(_), Some(s)) => {
            let (text, _) = status_text(s);
            // Status colour only for status: signed out.
            let color = if matches!(s, AccountStatus::SignedOut) {
                th.waiting
            } else {
                th.faint
            };
            (text, color)
        }
        (Some(_), None) => (String::new(), th.faint),
    };
    let target = UsageTarget {
        tool,
        account: account.map_or(AccountRef::System, |a| AccountRef::Account(a.id.clone())),
    };
    let entry = model
        .usage
        .and_then(|u| u.entries.iter().find(|e| e.target == target));
    let cell = if model.usage.is_some() {
        quota::cell(entry)
    } else {
        QuotaCell::Dash {
            reason: "usage quota is not available".to_owned(),
        }
    };
    let bar = |label: String, pct: Option<u8>, resets_at| {
        let (text, color) = match pct {
            Some(p) => (format!("{p}%"), quota::level_color(p)),
            None => ("—".to_owned(), th.faint),
        };
        BarDrawn {
            label,
            pct,
            text,
            color,
            reset: quota::reset_text(resets_at, model.now),
        }
    };
    let (bars, reason) = match cell {
        QuotaCell::Bars { windows, .. } => (
            windows
                .into_iter()
                .map(|w| bar(w.label, Some(w.used_pct), w.resets_at))
                .collect(),
            None,
        ),
        QuotaCell::Dash { reason } => (
            [LABEL_5H, LABEL_WEEK]
                .into_iter()
                .map(|l| bar(l.to_owned(), None, None))
                .collect(),
            Some(reason),
        ),
    };
    let in_use = state.selection == selection;
    let mut actions = Vec::new();
    if !in_use {
        actions.push("use");
    }
    if account.is_some() {
        actions.push("login");
        if matches!(status, Some(AccountStatus::SignedIn { .. })) {
            actions.push("logout");
        }
        actions.push("remove");
    }
    BlockDrawn {
        key: account.map_or_else(|| "system".to_owned(), |a| a.id.to_string()),
        account: account.cloned(),
        name: account.map_or_else(|| "System (your login)".to_owned(), |a| a.label.clone()),
        detail,
        detail_color,
        in_use,
        bars,
        reason,
        diverged: account
            .and_then(|a| state.diverged.get(&a.id))
            .cloned()
            .unwrap_or_default(),
        actions,
    }
}

/// What the page shows for `model` (egui's `accounts_screen::page`), with `band` open.
pub fn plan(model: &ScreenModel, band: Option<BandDrawn>) -> AccountsDrawn {
    let mut d = AccountsDrawn {
        band,
        ..AccountsDrawn::default()
    };
    if let Some(busy) = model.busy {
        d.notices.push(("In progress", busy.to_owned()));
    }
    if let Some(problem) = model.problem {
        d.notices.push(("Login failed", problem.to_owned()));
    }
    if let Some(banner) = model.banner {
        d.notices.push(("Accounts unavailable", banner.to_owned()));
    }
    if model.banner.is_none() {
        let quota_on = model.usage.is_some_and(|u| u.enabled);
        for state in model.tools {
            let claude = state.tool == Tool::Claude;
            d.sections.push(SectionDrawn {
                tool: state.tool,
                title: display_name(state.tool),
                sub: (claude && quota_on).then(refresh_note),
                mcp_note: claude.then_some(MCP_NOTE),
                blocks: std::iter::once(None)
                    .chain(state.accounts.iter().map(Some))
                    .map(|a| block_plan(state, a, model))
                    .collect(),
                add: true,
            });
        }
        d.no_tools = model.tools.is_empty();
    }
    d.options = vec!["Show quota in status bar", "Quota warning level"];
    if model.usage.is_some() {
        d.options.push("Usage quota");
        if model.options.keychain_row {
            d.options.push("Read Claude token from Keychain");
        }
    }
    d.options.push("Quota");
    d.updated = model
        .usage
        .and_then(|u| quota::last_updated(&u.entries))
        .map(|t| format!("updated {}", quota::clock_of(t)))
        .unwrap_or_else(|| "updated —".to_owned());
    d
}

/// The page's state between frames: the add band's field, the band's focus, the band drawn
/// over the page (taken by the page frame), and what was drawn.
pub struct AccountsPage {
    field: Option<(Entity<TextField>, Subscription)>,
    band_focus: FocusHandle,
    overlay: Option<AnyElement>,
    pub drawn: AccountsDrawn,
}

impl AccountsPage {
    pub fn new(cx: &mut Context<SettingsView>) -> AccountsPage {
        AccountsPage {
            field: None,
            band_focus: cx.focus_handle(),
            overlay: None,
            drawn: AccountsDrawn::default(),
        }
    }

    /// The keyboard is on a band that is no longer drawn (it closed): the caller gives it back
    /// to the search field.
    pub fn focus_left_behind(&self, window: &Window, cx: &App) -> bool {
        if self.drawn.band.is_some() {
            return false;
        }
        self.band_focus.is_focused(window)
            || self
                .field
                .as_ref()
                .is_some_and(|(f, _)| f.read(cx).focus_handle().is_focused(window))
    }

    /// The band drawn this frame (it docks over the page, outside its scroll).
    pub fn take_overlay(&mut self) -> Option<AnyElement> {
        self.overlay.take()
    }

    /// The add band's label field, made once.
    fn field(&mut self, window: &mut Window, cx: &mut Context<SettingsView>) -> Entity<TextField> {
        if let Some((f, _)) = &self.field {
            return f.clone();
        }
        let f = cx.new(|cx| TextField::new(cx, "label"));
        let sub = cx.subscribe_in(
            &f,
            window,
            |_: &mut SettingsView, field, ev: &FieldEvent, window, cx| match ev {
                FieldEvent::Submitted { .. } => {
                    let label = field.read(cx).text().to_owned();
                    submit_add(&label, cx);
                    window.refresh();
                }
                FieldEvent::Escaped => {
                    cancel_band(cx);
                    window.refresh();
                }
                _ => {}
            },
        );
        self.field = Some((f.clone(), sub));
        f
    }
}

/// Close the open band, if any; true when one was open.
pub fn cancel_band(cx: &mut App) -> bool {
    let open = with_accounts(cx, |p| p.has_dialog()).unwrap_or(false);
    if open {
        act_accounts(cx, AccountsPanel::cancel_dialog);
    }
    open
}

/// The add band's submit: the label is checked; a good one adds the account (and logs in).
fn submit_add(label: &str, cx: &mut App) {
    let label = label.to_owned();
    act_accounts(cx, move |p| {
        let v = p.view_mut();
        if let Some(d) = v.add_dialog() {
            d.set_label(&label);
        }
        if let Some(a) = v.submit_add() {
            p.act(a);
        }
    });
}

/// Run `ev`: the page's own options go to `settings.json`, the rest to the panel.
fn apply(ev: ScreenEvent, store: &Entity<SettingsStore>, cx: &mut App) {
    match ev {
        ScreenEvent::ShowQuota(on) => store.update(cx, |s, cx| {
            s.update(cx, |st| st.show_quota_in_status_bar = on);
        }),
        ScreenEvent::WarningLevel(pct) => store.update(cx, |s, cx| {
            s.update(cx, |st| st.quota_warning_level = pct);
        }),
        ev => act_accounts(cx, move |p| p.screen_event(ev)),
    }
}

type OnClick = Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>;

/// A click that runs `ev` and draws the window again.
fn on_event(ev: ScreenEvent, store: &Entity<SettingsStore>) -> OnClick {
    let store = store.clone();
    Rc::new(move |_, window, cx| {
        apply(ev.clone(), &store, cx);
        window.refresh();
    })
}

pub fn show(p: &mut PageCx, cx: &mut Context<SettingsView>) {
    let options = QuotaOptions {
        show_in_status_bar: p.settings.show_quota_in_status_bar,
        warning_level: p.settings.quota_warning_level,
        // The Keychain holds Claude's token on macOS only.
        keychain_row: p.platform == Platform::Mac,
    };
    let snap = with_accounts(cx, Snapshot::of).unwrap_or_default();
    let model = ScreenModel {
        tools: &snap.states,
        usage: snap.usage.as_ref(),
        busy: snap.busy.as_deref(),
        banner: snap.banner.as_deref(),
        problem: snap.problem.as_deref(),
        now: SystemTime::now(),
        options,
    };
    let drawn = plan(&model, snap.band);
    let theme = p.theme;
    let scale = p.window.scale_factor();
    let store = p.store.clone();

    if !drawn.notices.is_empty() {
        card(p.rows, |rows, c| {
            for (label, text) in &drawn.notices {
                let row = match *label {
                    "Login failed" => button_row(
                        rows,
                        "Login failed",
                        "Login failed",
                        Some(text),
                        &[("Dismiss", ButtonKind::Plain)],
                        {
                            let f = on_event(ScreenEvent::DismissProblem, &store);
                            move |_, window, cx| f(&ClickEvent::default(), window, cx)
                        },
                    ),
                    label => info_row(rows, label, Some(text), "", None),
                };
                c.push(row);
            }
        });
    }
    for s in &drawn.sections {
        match &s.sub {
            Some(sub) => section_sub(p.rows, s.title, sub),
            None => section(p.rows, s.title),
        }
        card(p.rows, |rows, c| {
            if let Some(note) = s.mcp_note {
                c.push(info_row(rows, "MCP servers", Some(note), "", None));
            }
            for b in &s.blocks {
                c.push(block(rows, s.title, || {
                    account_block(s.tool, b, &store, theme, scale)
                }));
            }
            let tool = s.tool;
            let f = on_event(ScreenEvent::Add(tool), &store);
            c.push(button_row(
                rows,
                "Add account",
                "Add account",
                None,
                &[("Add…", ButtonKind::Primary)],
                move |_, window, cx| f(&ClickEvent::default(), window, cx),
            ));
        });
    }
    if drawn.no_tools {
        card(p.rows, |rows, c| {
            c.push(info_row(
                rows,
                "No tools found",
                Some("No Claude or Codex found on this machine."),
                "",
                None,
            ));
        });
    }
    options_card(p, &model, &drawn, cx);

    p.accounts.overlay = drawn
        .band
        .as_ref()
        .map(|b| band(b, p.accounts, p.window, theme, cx));
    p.accounts.drawn = drawn;
}

/// The Options card: the two settings rows, the usage-quota switches, the footer.
fn options_card(
    p: &mut PageCx,
    model: &ScreenModel,
    drawn: &AccountsDrawn,
    cx: &mut Context<SettingsView>,
) {
    let store = p.store.clone();
    let level = model.options.warning_level;
    let level_dd = rows::matches(&p.rows.query, "Quota warning level").then(|| {
        dropdown(
            p.dropdowns,
            &p.store,
            "Quota warning level",
            warning_options(level),
            &level,
            |s, v| s.quota_warning_level = v,
            cx,
        )
    });
    let show_quota = set(&p.store, |s, v| s.show_quota_in_status_bar = v);
    section(p.rows, "Options");
    card(p.rows, |rows, c| {
        c.push(toggle_row(
            rows,
            "Show quota in status bar",
            None,
            model.options.show_in_status_bar,
            show_quota,
        ));
        c.push(rows::dropdown_row(
            rows,
            "Quota warning level",
            Some("Yellow dot on ⚙"),
            || level_dd.expect("made when the row shows"),
        ));
        if let Some(usage) = model.usage {
            let s1 = store.clone();
            c.push(toggle_row(
                rows,
                "Usage quota",
                Some("Shows how much of each account's 5h / weekly limit is used."),
                usage.enabled,
                move |on, window, cx| {
                    apply(ScreenEvent::SetEnabled(on), &s1, cx);
                    window.refresh();
                },
            ));
            if model.options.keychain_row {
                let s2 = store.clone();
                c.push(toggle_row(
                    rows,
                    "Read Claude token from Keychain",
                    Some(KEYCHAIN_NOTE),
                    usage.claude_keychain,
                    move |on, window, cx| {
                        apply(ScreenEvent::SetClaudeKeychain(on), &s2, cx);
                        window.refresh();
                    },
                ));
            }
        }
        let f = on_event(ScreenEvent::RefreshQuota, &store);
        c.push(button_row(
            rows,
            "Quota",
            "Quota",
            Some(&drawn.updated),
            &[("Refresh", ButtonKind::Plain)],
            move |_, window, cx| f(&ClickEvent::default(), window, cx),
        ));
    });
}

fn mono(text: impl Into<SharedString>, size: f32, color: Rgba) -> gpui::Div {
    div()
        .font_family(MONO)
        .text_size(px(size))
        .text_color(hsla(color))
        .child(text.into())
}

/// A plain button (mockup `.btn`): `surface`, `secondary_hover` on hover.
fn button(id: String, text: &str, theme: &Theme, f: OnClick) -> AnyElement {
    let selector = id.clone();
    let hover = hsla(theme.secondary_hover);
    div()
        .id(ElementId::Name(id.into()))
        .debug_selector(move || selector)
        .flex_none()
        .h(px(BTN_H))
        .px(px(10.))
        .rounded(px(BUTTON_RADIUS))
        .flex()
        .items_center()
        .bg(hsla(theme.surface))
        .hover(move |s| s.bg(hover))
        .cursor_pointer()
        .text_size(px(12.))
        .text_color(hsla(theme.ink_on(theme.surface)))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |e, window, cx| f(e, window, cx))
        .child(SharedString::from(text.to_owned()))
        .into_any_element()
}

/// One account: header (logo, name, status, Use / In use), its bars, its notes and actions.
fn account_block(
    tool: Tool,
    b: &BlockDrawn,
    store: &Entity<SettingsStore>,
    theme: &Theme,
    scale: f32,
) -> AnyElement {
    let l = match tool {
        Tool::Claude => Logo::Claude,
        Tool::Codex => Logo::OpenAi,
    };
    let right = if b.in_use {
        mono("In use", 12., theme.dim)
            .flex_none()
            .into_any_element()
    } else {
        let selection = b
            .account
            .as_ref()
            .map_or(Selection::System, |a| Selection::Account(a.id.clone()));
        button(
            selector(tool, &b.key, "use"),
            "Use",
            theme,
            on_event(
                ScreenEvent::Action(AccountAction::Select(tool, selection)),
                store,
            ),
        )
    };
    let head = div()
        .flex()
        .items_start()
        .gap(px(8.))
        .child(div().pt(px(2.)).child(logo(l, LOGO, theme.fg, scale)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    div()
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(NAME_SIZE))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(hsla(theme.fg))
                        .child(SharedString::from(b.name.clone())),
                )
                .when(!b.detail.is_empty(), |d| {
                    d.child(
                        mono(b.detail.clone(), SMALL, b.detail_color)
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis(),
                    )
                }),
        )
        .child(right);
    let mut col = div().flex().flex_col().child(head).child(div().h(px(6.)));
    for bar in &b.bars {
        col = col.child(bar_line(bar, theme));
    }
    if let Some(reason) = &b.reason {
        col = col.child(
            mono(reason.clone(), SMALL, theme.faint)
                .pl(px(TEXT_X))
                .h(px(18.))
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis(),
        );
    }
    for (i, name) in b.diverged.iter().enumerate() {
        let f: OnClick = match &b.account {
            Some(a) => on_event(
                ScreenEvent::Action(AccountAction::Relink(tool, a.id.clone(), name.clone())),
                store,
            ),
            None => Rc::new(|_, _, _| {}),
        };
        col = col.child(
            div()
                .mt(px(4.))
                .pl(px(TEXT_X))
                .flex()
                .items_center()
                .gap(px(8.))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .child(icon(Icon::TriangleAlert, 12., hsla(theme.waiting)))
                        .child(
                            mono(diverged_text(name), SMALL, theme.waiting)
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis(),
                        ),
                )
                .child(button(
                    selector(tool, &b.key, &format!("reshare-{i}")),
                    "Re-share",
                    theme,
                    f,
                )),
        );
    }
    if let Some(account) = &b.account {
        let mut actions = div().mt(px(6.)).pl(px(TEXT_X)).flex().gap(px(6.));
        for what in b.actions.iter().filter(|a| **a != "use") {
            let (text, ev) = match *what {
                "login" => (
                    "Log in",
                    ScreenEvent::Action(AccountAction::LogIn(tool, account.id.clone())),
                ),
                "logout" => (
                    "Log out",
                    ScreenEvent::Action(AccountAction::LogOut(tool, account.id.clone())),
                ),
                _ => ("Remove…", ScreenEvent::AskRemove(account.clone())),
            };
            actions = actions.child(button(
                selector(tool, &b.key, what),
                text,
                theme,
                on_event(ev, store),
            ));
        }
        col = col.child(actions);
    }
    col.into_any_element()
}

/// One window: label, bar, percent in its level colour (`—` in `faint` on a grey empty bar
/// when unknown), time to reset.
fn bar_line(b: &BarDrawn, theme: &Theme) -> AnyElement {
    div()
        .h(px(BAR_LINE_H))
        .pl(px(TEXT_X))
        .flex()
        .items_center()
        .child(
            mono(b.label.clone(), SMALL, theme.dim)
                .w(px(BAR_LABEL_W))
                .flex_none()
                .overflow_hidden()
                .whitespace_nowrap()
                .text_ellipsis(),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(40.))
                .h(px(BAR_H))
                .flex()
                .child(bar_fill(b.pct, theme)),
        )
        .child(
            mono(b.text.clone(), SMALL, b.color)
                .w(px(PCT_W))
                .flex_none()
                .flex()
                .justify_end()
                .pr(px(4.)),
        )
        .child(
            mono(b.reset.clone(), SMALL, theme.faint)
                .w(px(RESET_W))
                .flex_none()
                .flex()
                .justify_end()
                .overflow_hidden()
                .whitespace_nowrap(),
        )
        .into_any_element()
}

/// The bar's track and its level fill, in the width it is given.
fn bar_fill(pct: Option<u8>, theme: &Theme) -> AnyElement {
    let track = div()
        .size_full()
        .rounded(px(BAR_H / 2.0))
        .bg(hsla(theme.surface))
        .flex();
    match pct {
        Some(p) if p > 0 => track
            .child(
                div()
                    .h_full()
                    .min_w(px(BAR_H))
                    .w(gpui::relative(f32::from(p.min(100)) / 100.0))
                    .rounded(px(BAR_H / 2.0))
                    .bg(hsla(quota::level_color(p))),
            )
            .into_any_element(),
        _ => track.into_any_element(),
    }
}

/// The band docked at the bottom of the page over a scrim (egui's `band::band`): the label
/// column (kind, Doto title, caption), then the lines, the add band's field, the foot with its
/// buttons. Clicks outside it are taken by the scrim.
fn band(
    b: &BandDrawn,
    page: &mut AccountsPage,
    window: &mut Window,
    theme: &'static Theme,
    cx: &mut Context<SettingsView>,
) -> AnyElement {
    let destructive = b.kind != BandKind::Add;
    let (rule, kind_color) = if destructive {
        (COLOR_DESTRUCTIVE, theme.error)
    } else {
        (theme.fg, theme.fg)
    };
    let (icon_kind, kind, title) = match b.kind {
        BandKind::Add => (Icon::UserPlus, "add", "account"),
        BandKind::Remove => (Icon::UserX, "destructive", "remove"),
        BandKind::LogOut => (Icon::LogOut, "destructive", "log out"),
    };
    let label = div()
        .w(px(BAND_LABEL_W))
        .flex_none()
        .border_r_1()
        .border_color(hsla(theme.rule))
        .px(px(16.))
        .py(px(14.))
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(icon(icon_kind, 13., hsla(kind_color)))
                .child(mono(kind.to_uppercase(), 11., kind_color).font_weight(FontWeight::BOLD)),
        )
        .child(
            div()
                .font_family(DOTO)
                .font_weight(FontWeight::BLACK)
                .text_size(px(22.))
                .text_color(hsla(theme.fg))
                .child(title.to_uppercase()),
        )
        .child(mono(b.caption.to_uppercase(), 10., theme.dim));
    let mut body = div()
        .flex_1()
        .min_w_0()
        .px(px(BAND_PAD_X))
        .pt(px(12.))
        .pb(px(16.))
        .flex()
        .flex_col()
        .gap(px(6.));
    for (text, color, glyph) in &b.lines {
        body = body.child(
            div()
                .flex()
                .items_start()
                .gap(px(8.))
                .child(div().pt(px(1.)).child(icon(*glyph, 13., hsla(theme.faint))))
                .child(mono(text.clone(), 12., *color)),
        );
    }
    let confirm_text = match b.kind {
        BandKind::Add => "ADD AND LOG IN",
        BandKind::Remove => "REMOVE",
        BandKind::LogOut => "LOG OUT",
    };
    if b.kind == BandKind::Add {
        let field = page.field(window, cx);
        if b.fresh {
            field.update(cx, |f, cx| f.set_text("", cx));
            let h = field.read(cx).focus_handle();
            window.focus(&h, cx);
        }
        body = body.child(
            div()
                .debug_selector(|| "acct-band-field".into())
                .max_w(px(560.))
                .h(px(28.))
                .px(px(8.))
                .rounded(px(6.))
                .bg(hsla(theme.bg))
                .border_1()
                .border_color(hsla(theme.rule))
                .flex()
                .items_center()
                .child(field),
        );
        if let Some(e) = &b.error {
            body = body.child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(8.))
                    .child(icon(Icon::TriangleAlert, 13., hsla(theme.waiting)))
                    .child(mono(e.clone(), 12., theme.waiting)),
            );
        }
    } else if b.fresh {
        // Focus starts on the band (Cancel's place): typing never reaches the search field.
        window.focus(&page.band_focus, cx);
    }
    let field = page.field.as_ref().map(|(f, _)| f.clone());
    let kind_now = b.kind;
    let confirm = band_button(
        "acct-band-confirm",
        confirm_text,
        if destructive { rule } else { theme.accent },
        theme,
        Rc::new(move |_, window, cx| {
            match kind_now {
                BandKind::Add => {
                    let label = field
                        .as_ref()
                        .map(|f| f.read(cx).text().to_owned())
                        .unwrap_or_default();
                    submit_add(&label, cx);
                }
                BandKind::Remove => act_accounts(cx, |p| {
                    if let Some(a) = p.view_mut().confirm_remove() {
                        p.act(a);
                    }
                }),
                BandKind::LogOut => act_accounts(cx, |p| {
                    if let Some(a) = p.view_mut().confirm_log_out() {
                        p.act(a);
                    }
                }),
            }
            window.refresh();
        }),
    );
    let cancel = band_button(
        "acct-band-cancel",
        "CANCEL",
        theme.surface,
        theme,
        Rc::new(|_, window, cx| {
            cancel_band(cx);
            window.refresh();
        }),
    );
    let hint = if b.kind == BandKind::Add {
        "esc cancels · enter adds and logs in"
    } else {
        "esc cancels · focus starts on cancel"
    };
    body = body.child(
        div()
            .mt(px(6.))
            .flex()
            .items_center()
            .child(mono(hint, 11., theme.faint).flex_1())
            .child(div().flex().gap(px(14.)).child(confirm).child(cancel)),
    );
    let scrim = div()
        .id("acct-band-scrim")
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .bg(gpui::black().opacity(0.35))
        .occlude()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
    let band = div()
        .id("acct-band")
        .debug_selector(|| "acct-band".into())
        .track_focus(&page.band_focus)
        .absolute()
        .bottom_0()
        .left_0()
        .w_full()
        .bg(hsla(theme.card))
        .border_t(px(BAND_RULE))
        .border_color(hsla(rule))
        .border_b_1()
        .occlude()
        .flex()
        .child(label)
        .child(body);
    div()
        .absolute()
        .top_0()
        .left_0()
        .size_full()
        .child(scrim)
        .child(band)
        .into_any_element()
}

/// A band button (the plates' look): `fill`, its ink, CAPS.
fn band_button(
    id: &'static str,
    text: &'static str,
    fill: Rgba,
    theme: &Theme,
    f: OnClick,
) -> AnyElement {
    div()
        .id(id)
        .debug_selector(move || id.into())
        .h(px(26.))
        .px(px(12.))
        .rounded(px(BUTTON_RADIUS))
        .flex()
        .items_center()
        .bg(hsla(fill))
        .cursor_pointer()
        .text_size(px(11.5))
        .font_weight(FontWeight::BOLD)
        .text_color(hsla(theme.ink_on(fill)))
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .on_click(move |e, window, cx| f(e, window, cx))
        .child(text)
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;
    use twenty2nd_accounts::AccountId;
    use twenty2nd_design::theme::{dark, set_for_test};
    use twenty2nd_usage::{UsageEntry, UsageReport, Window as UsageWindow};

    fn work() -> Account {
        Account {
            id: AccountId::parse("work").unwrap(),
            tool: Tool::Claude,
            label: "Work".into(),
            created_unix: 0,
        }
    }

    fn state(selection: Selection) -> ToolState {
        ToolState {
            tool: Tool::Claude,
            accounts: vec![work()],
            selection,
            statuses: HashMap::new(),
            diverged: HashMap::new(),
            installed: true,
        }
    }

    fn model<'a>(tools: &'a [ToolState], usage: Option<&'a UsageModel>) -> ScreenModel<'a> {
        ScreenModel {
            tools,
            usage,
            busy: None,
            banner: None,
            problem: None,
            now: SystemTime::now(),
            options: QuotaOptions::default(),
        }
    }

    /// Spec call 6 on the page: an Unknown report is a grey empty bar and "—"; a window with
    /// no `resets_at` has no reset text.
    #[test]
    fn unknown_report_shows_dash_bar() {
        set_for_test(dark());
        let system = UsageTarget {
            tool: Tool::Claude,
            account: AccountRef::System,
        };
        let w = UsageTarget {
            tool: Tool::Claude,
            account: AccountRef::Account(work().id),
        };
        let usage = UsageModel {
            entries: vec![
                UsageEntry {
                    target: system.clone(),
                    latest: Some(UsageReport::ok(
                        &system,
                        vec![UsageWindow {
                            label: "5h".into(),
                            used_pct: 90,
                            resets_at: None,
                        }],
                    )),
                    last_ok: None,
                },
                UsageEntry {
                    target: w.clone(),
                    latest: Some(UsageReport::unknown(&w, "network error")),
                    last_ok: None,
                },
            ],
            enabled: true,
            claude_keychain: true,
        };
        let tools = [state(Selection::System)];
        let d = plan(&model(&tools, Some(&usage)), None);
        let blocks = &d.sections[0].blocks;
        assert_eq!(blocks[0].bars[0].text, "90%");
        assert_eq!(
            blocks[0].bars[0].color,
            dark().error,
            "status colour by level"
        );
        assert_eq!(blocks[0].bars[0].reset, "");
        assert!(blocks[1].bars.iter().all(|b| b.text == "—"));
        assert!(blocks[1].bars.iter().all(|b| b.color == dark().faint));
        assert_eq!(blocks[0].actions, Vec::<&str>::new(), "system is in use");
        assert_eq!(blocks[1].actions, ["use", "login", "remove"]);
        assert_eq!(
            d.options,
            [
                "Show quota in status bar",
                "Quota warning level",
                "Usage quota",
                "Read Claude token from Keychain",
                "Quota"
            ]
        );
    }

    #[test]
    fn no_usage_service_draws_dashes_and_no_switches() {
        set_for_test(dark());
        let tools = [state(Selection::Account(work().id))];
        let d = plan(&model(&tools, None), None);
        assert_eq!(d.sections[0].sub, None);
        assert_eq!(
            d.sections[0].blocks[0].reason.as_deref(),
            Some("usage quota is not available")
        );
        assert_eq!(
            d.options,
            ["Show quota in status bar", "Quota warning level", "Quota"]
        );
        assert_eq!(d.updated, "updated —");
        let d = plan(&model(&[], None), None);
        assert!(d.no_tools && d.sections.is_empty());
    }

    /// A banner (accounts unavailable or deferred) replaces the tools.
    #[test]
    fn a_banner_replaces_the_tools() {
        set_for_test(dark());
        let tools = [state(Selection::System)];
        let mut m = model(&tools, None);
        m.banner = Some("accounts unavailable: no home");
        m.busy = Some("loading accounts…");
        let d = plan(&m, None);
        assert!(d.sections.is_empty() && !d.no_tools);
        assert_eq!(
            d.notices,
            [
                ("In progress", "loading accounts…".to_owned()),
                (
                    "Accounts unavailable",
                    "accounts unavailable: no home".to_owned()
                )
            ]
        );
    }
}
