//! The ⚙ popover ("Accounts & quota"), anchored above the sidebar's ⚙ button: one section
//! per installed provider with its account picker (the existing one) and every window of the
//! active account as a full-width bar with the time to reset, then "Manage accounts".
//! Esc folds an expanded picker first, then closes it; an outside click or ⚙ again closes it,
//! and so does any dialog band or the launcher opening (the view closes it, so the band alone
//! takes the Esc; the `has_dialog` checks here are defensive). It never takes the keyboard
//! focus; while open it asks for one frame a minute so "refreshed …" and "resets in …" move.

use std::time::{Duration, SystemTime};

use eframe::egui::{self, pos2, vec2, Align2, Color32, CursorIcon, Id, Order, Rect, Sense, Shape};
use twenty2nd_accounts::{Selection, Tool};
use twenty2nd_ui::fonts;
use twenty2nd_ui::icons::Icon;
use twenty2nd_ui::logos::Logo;
use twenty2nd_ui::paint::hline;

use crate::accounts_panel::AccountsPanel;
use crate::accounts_view::{selected_label, AccountAction, ToolState};
use crate::draw::{self, mono};
use crate::quota::{self, Bar, ProviderUsage};
use crate::theme::t;

/// Popover width (mockup v2 `.pop`).
pub const WIDTH: f32 = 330.0;
/// Card radius (mockup v2), an approved exception to square corners like its shadow.
pub(crate) const RADIUS: u8 = 10;
/// Radius of the buttons' frames and hover plates inside the card.
#[cfg(test)]
pub(crate) const INNER_RADII: [u8; 2] = [4, 6];
const PAD: f32 = 12.0;
const HEAD_H: f32 = 36.0;
const BUSY_H: f32 = 22.0;
/// The "Update available" row.
const UPDATE_H: f32 = 36.0;
const TOP_H: f32 = 26.0;
const LABEL_H: f32 = 18.0;
const BAR_ROW_H: f32 = 14.0;
const BAR_H: f32 = 6.0;
/// Room right of a bar for its percent.
const PCT_W: f32 = 40.0;
const BTN_H: f32 = 26.0;
/// The button row with its padding above and below.
const BUTTONS_H: f32 = BTN_H + 20.0;
/// Free space kept between the popover's top and the window's top.
const MARGIN: f32 = 8.0;
/// The sections never get less than this, however small the window.
const MIN_SECTIONS_H: f32 = 60.0;
const LOGO: f32 = 16.0;
/// Gap between the popover's bottom edge and the ⚙ button.
const GAP: f32 = 8.0;
/// How often the open popover redraws on its own (its times are in minutes).
const TICK: Duration = Duration::from_secs(60);

/// What the owner asked for in the popover; the caller runs it.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct PopoverOut {
    /// "Manage accounts": open Settings on its Accounts page.
    pub manage: bool,
    /// "Open Settings".
    pub open_settings: bool,
    /// "Details" on the update row: open Settings on its General page.
    pub update_details: bool,
}

#[derive(Debug, Default)]
pub struct QuotaPopover {
    open: bool,
    /// Where it was drawn last frame (while open).
    rect: Option<Rect>,
}

impl QuotaPopover {
    pub fn is_open(&self) -> bool {
        self.open
    }

    /// Open it when closed, close it when open; `true` when it is now open.
    pub fn toggle(&mut self) -> bool {
        self.open = !self.open;
        self.open
    }

    pub fn close(&mut self) {
        self.open = false;
    }

    /// Where the open popover was drawn last.
    #[cfg(test)]
    #[cfg_attr(windows, allow(dead_code, reason = "used by a Unix-only test"))]
    pub fn rect(&self) -> Option<Rect> {
        self.rect.filter(|_| self.open)
    }

    /// Draw the popover above `anchor` (the ⚙ button) when open, with `usage` (the selected
    /// accounts' quota, read once this frame), and run the picker's choices on `accounts`.
    pub fn ui(
        &mut self,
        ctx: &egui::Context,
        anchor: Rect,
        accounts: &mut AccountsPanel,
        usage: &[ProviderUsage],
        update: Option<&str>,
    ) -> PopoverOut {
        let mut out = PopoverOut::default();
        if !self.open {
            return out;
        }
        // Defensive: the view closes the popover whenever a dialog opens, so this only matters
        // if one ever shows on top of it; the dialog then takes the Esc (see `dialog_ui`).
        // Otherwise the first Esc folds an expanded picker, and the next one closes.
        if !accounts.has_dialog()
            && ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, egui::Key::Escape))
            && !accounts.close_picker()
        {
            self.close_with(accounts);
            return out;
        }
        ctx.request_repaint_after(TICK);
        let states: Vec<ToolState> = accounts
            .states()
            .into_iter()
            .filter(|s| s.installed)
            .collect();
        let now = SystemTime::now();
        let refreshed = quota::refreshed_text(accounts.quota_updated(), now);
        let busy = accounts.busy().map(str::to_owned);
        // The popover never grows past the space above ⚙: the provider sections scroll, the
        // header and the buttons stay.
        let room = anchor.min.y - GAP - ctx.content_rect().min.y - MARGIN;
        let fixed = HEAD_H
            + if update.is_some() { UPDATE_H } else { 0.0 }
            + if busy.is_some() { BUSY_H } else { 0.0 }
            + BUTTONS_H;
        let sections_h = (room - fixed).max(MIN_SECTIONS_H);

        let area = egui::Area::new(Id::unique("22nd-quota-popover"))
            .order(Order::Foreground)
            .pivot(Align2::LEFT_BOTTOM)
            .fixed_pos(pos2(anchor.min.x, anchor.min.y - GAP))
            .constrain(true)
            .show(ctx, |ui| {
                ui.set_width(WIDTH);
                ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                // The shadow goes first, under the fill.
                let shadow = ui.painter().add(Shape::Noop);
                let back = ui.painter().add(Shape::Noop);
                if header(ui, &refreshed) {
                    accounts.act(AccountAction::Refresh);
                }
                if let Some(tag) = update {
                    out.update_details = update_row(ui, tag);
                }
                if let Some(busy) = &busy {
                    let (r, _) = ui.allocate_exact_size(vec2(WIDTH, BUSY_H), Sense::hover());
                    ui.painter().text(
                        pos2(r.min.x + PAD, r.center().y),
                        Align2::LEFT_CENTER,
                        format!("{} {busy}", Icon::LoaderCircle),
                        mono(11.0),
                        t().faint,
                    );
                    hline(ui.painter(), r.max.y - 0.5, r.x_range(), t().rule2);
                }
                egui::ScrollArea::vertical()
                    .id_salt("22nd-quota-popover-sections")
                    .max_height(sections_h)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing = vec2(0.0, 0.0);
                        for state in &states {
                            let u = usage.iter().find(|u| u.tool == state.tool);
                            section(ui, state, u, now, accounts);
                        }
                    });
                if states.is_empty() {
                    let (r, _) = ui.allocate_exact_size(vec2(WIDTH, 36.0), Sense::hover());
                    ui.painter().text(
                        pos2(r.min.x + PAD, r.center().y),
                        Align2::LEFT_CENTER,
                        "No Claude or Codex found on this machine",
                        mono(11.0),
                        t().faint,
                    );
                    hline(ui.painter(), r.max.y - 0.5, r.x_range(), t().rule2);
                }
                (out.manage, out.open_settings) = buttons(ui);
                let rect =
                    Rect::from_min_size(ui.min_rect().min, vec2(WIDTH, ui.min_rect().height()));
                let dark = t().dark;
                let shade = egui::epaint::Shadow {
                    offset: [0, 12],
                    blur: 40,
                    spread: 0,
                    color: Color32::from_black_alpha(if dark { 115 } else { 40 }),
                };
                ui.painter().set(shadow, shade.as_shape(rect, RADIUS));
                ui.painter().set(
                    back,
                    egui::epaint::RectShape::new(
                        rect,
                        RADIUS,
                        t().card,
                        egui::Stroke::new(1.0, t().rule),
                        egui::StrokeKind::Inside,
                    ),
                );
                rect
            });
        let rect = area.inner;
        self.rect = Some(rect);
        let outside = ctx.input(|i| {
            i.pointer.any_pressed()
                && i.pointer
                    .press_origin()
                    .is_some_and(|p| !rect.contains(p) && !anchor.contains(p))
        });
        // A click on an open accounts dialog belongs to the dialog, not to the popover.
        if outside && !accounts.has_dialog() {
            self.close_with(accounts);
        }
        if out.manage || out.open_settings || out.update_details {
            self.close_with(accounts);
        }
        out
    }

    /// Close, and fold the picker so it opens collapsed next time.
    fn close_with(&mut self, accounts: &mut AccountsPanel) {
        self.open = false;
        accounts.close_picker();
    }
}

/// "Update available: <tag>" and a "Details" button; `true` when Details was clicked.
fn update_row(ui: &mut egui::Ui, tag: &str) -> bool {
    let (r, _) = ui.allocate_exact_size(vec2(WIDTH, UPDATE_H), Sense::hover());
    let painter = ui.painter().clone();
    painter.text(
        pos2(r.min.x + PAD, r.center().y),
        Align2::LEFT_CENTER,
        format!("Update available: {tag}"),
        mono(11.0),
        t().fg,
    );
    let font = fonts::body();
    let w = draw::width(&painter, "Details", font.clone()) + 20.0;
    let btn = Rect::from_center_size(pos2(r.max.x - PAD - w / 2.0, r.center().y), vec2(w, 22.0));
    let resp = ui.interact(btn, Id::unique("22nd-quota-popover-update"), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Details"));
    let fill = if resp.hovered() {
        t().surface
    } else {
        t().card
    };
    painter.rect(
        btn,
        6.0,
        fill,
        egui::Stroke::new(1.0, t().rule),
        egui::StrokeKind::Inside,
    );
    painter.text(btn.center(), Align2::CENTER_CENTER, "Details", font, t().fg);
    hline(&painter, r.max.y - 0.5, r.x_range(), t().rule2);
    resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
}

/// Title, last refresh and the refresh button; `true` when refresh was clicked.
fn header(ui: &mut egui::Ui, refreshed: &str) -> bool {
    let (r, _) = ui.allocate_exact_size(vec2(WIDTH, HEAD_H), Sense::hover());
    let painter = ui.painter().clone();
    painter.text(
        pos2(r.min.x + PAD, r.center().y),
        Align2::LEFT_CENTER,
        "Accounts & quota",
        fonts::strong(13.0),
        t().fg,
    );
    let btn = Rect::from_center_size(pos2(r.max.x - PAD - 11.0, r.center().y), vec2(22.0, 22.0));
    let resp = ui.interact(
        btn,
        Id::unique("22nd-quota-popover-refresh"),
        Sense::click(),
    );
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Refresh quota"));
    let hovered = resp.hovered();
    if hovered {
        painter.rect_filled(btn, 4.0, t().surface);
    }
    painter.text(
        btn.center(),
        Align2::CENTER_CENTER,
        Icon::RefreshCw.to_string(),
        fonts::icon(13.0),
        if hovered { t().fg } else { t().dim },
    );
    painter.text(
        pos2(btn.min.x - 6.0, r.center().y),
        Align2::RIGHT_CENTER,
        refreshed,
        mono(11.0),
        t().faint,
    );
    hline(&painter, r.max.y - 0.5, r.x_range(), t().rule);
    resp.on_hover_text("Refresh quota and logins")
        .on_hover_cursor(CursorIcon::PointingHand)
        .clicked()
}

fn display_name(tool: Tool) -> &'static str {
    match tool {
        Tool::Claude => "Claude",
        Tool::Codex => "Codex",
    }
}

/// One provider: logo, name and the active login (a click opens the picker), the picker
/// when open, then the active login's windows (or one grey bar with "—" when there is no
/// report: quota off or not fetched yet).
fn section(
    ui: &mut egui::Ui,
    state: &ToolState,
    usage: Option<&ProviderUsage>,
    now: SystemTime,
    accounts: &mut AccountsPanel,
) {
    ui.add_space(6.0);
    let (top, _) = ui.allocate_exact_size(vec2(WIDTH, TOP_H), Sense::hover());
    let ctx = ui.ctx().clone();
    let painter = ui.painter().clone();
    let logo = match state.tool {
        Tool::Claude => Logo::Claude,
        Tool::Codex => Logo::OpenAi,
    };
    let px = if ctx.pixels_per_point() >= 1.5 {
        32
    } else {
        16
    };
    let tex = twenty2nd_ui::logos::texture(&ctx, logo, px, t().dark);
    let logo_r = Rect::from_min_size(
        pos2(top.min.x + PAD, top.center().y - LOGO / 2.0),
        vec2(LOGO, LOGO),
    );
    let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
    painter.image(tex.id(), logo_r, uv, Color32::WHITE);
    painter.text(
        pos2(logo_r.max.x + 8.0, top.center().y),
        Align2::LEFT_CENTER,
        display_name(state.tool),
        fonts::strong(13.0),
        t().fg,
    );
    // The active login, right-aligned; with the picker usable it is the picker's button.
    let who = selected_label(state);
    let pickable = accounts.can_pick();
    let font = mono(11.0);
    let chevron_w = if pickable { 16.0 } else { 0.0 };
    let room = WIDTH - 2.0 * PAD - LOGO - 8.0 - 70.0 - chevron_w;
    let who = crate::sidebar::fit(&painter, &who, font.clone(), room);
    let who_w = draw::width(&painter, &who, font.clone());
    let who_r = Rect::from_min_max(
        pos2(top.max.x - PAD - chevron_w - who_w - 6.0, top.min.y + 2.0),
        pos2(top.max.x - PAD + 4.0, top.max.y - 2.0),
    );
    let open = accounts.picker_open(state.tool);
    let mut hovered = false;
    if pickable {
        let resp = ui.interact(
            who_r,
            Id::unique(("22nd-quota-popover-who", state.tool)),
            Sense::click(),
        );
        resp.widget_info(|| {
            egui::WidgetInfo::labeled(
                egui::Role::Button,
                true,
                format!("{} account", display_name(state.tool)),
            )
        });
        hovered = resp.hovered();
        if resp.on_hover_cursor(CursorIcon::PointingHand).clicked() {
            accounts.toggle_picker(state.tool);
        }
        if hovered || open {
            painter.rect_filled(who_r, 4.0, t().surface);
        }
        painter.text(
            pos2(who_r.max.x - 4.0, top.center().y),
            Align2::RIGHT_CENTER,
            if open {
                Icon::ChevronUp
            } else {
                Icon::ChevronDown
            }
            .to_string(),
            fonts::icon(12.0),
            t().dim,
        );
    }
    let who_color = if hovered || open || state.selection != Selection::System {
        t().fg
    } else {
        t().dim
    };
    painter.text(
        pos2(top.max.x - PAD - chevron_w, top.center().y),
        Align2::RIGHT_CENTER,
        who,
        font,
        who_color,
    );
    if accounts.picker_open(state.tool) {
        ui.add_space(4.0);
        let top = ui.cursor().min.y;
        // Inset 1 pt: the rows' fills stay inside the popover's border.
        ui.horizontal(|ui| {
            ui.add_space(1.0);
            ui.vertical(|ui| {
                ui.set_width(WIDTH - 2.0);
                crate::accounts_panel::picker_ui(accounts, ui, state);
            });
        });
        hline(ui.painter(), top + 0.5, ui.max_rect().x_range(), t().rule2);
    }
    ui.add_space(2.0);
    match usage {
        Some(u) if !u.all.is_empty() => {
            for b in &u.all {
                bar_ui(ui, b, now);
            }
        }
        _ => bar_ui(
            ui,
            &Bar {
                label: "quota".to_owned(),
                pct: None,
                resets_at: None,
            },
            now,
        ),
    }
    ui.add_space(10.0);
    let y = ui.cursor().min.y;
    hline(ui.painter(), y - 0.5, ui.max_rect().x_range(), t().rule2);
}

/// One window: its label and time to reset, then a full-width bar and its percent ("—" when
/// unknown, on a grey empty bar).
fn bar_ui(ui: &mut egui::Ui, b: &Bar, now: SystemTime) {
    let (line, _) = ui.allocate_exact_size(vec2(WIDTH, LABEL_H), Sense::hover());
    let painter = ui.painter();
    painter.text(
        pos2(line.min.x + PAD, line.center().y),
        Align2::LEFT_CENTER,
        &b.label,
        mono(11.0),
        t().dim,
    );
    let reset = quota::reset_text(b.resets_at, now);
    if !reset.is_empty() {
        painter.text(
            pos2(line.max.x - PAD, line.center().y),
            Align2::RIGHT_CENTER,
            reset,
            mono(11.0),
            t().faint,
        );
    }
    let (row, _) = ui.allocate_exact_size(vec2(WIDTH, BAR_ROW_H), Sense::hover());
    let painter = ui.painter();
    let bar = Rect::from_min_max(
        pos2(row.min.x + PAD, row.center().y - BAR_H / 2.0),
        pos2(row.max.x - PAD - PCT_W, row.center().y + BAR_H / 2.0),
    );
    quota::draw_bar(painter, bar, b.pct);
    let (text, color) = match b.pct {
        Some(p) => (format!("{p}%"), quota::level_color(p)),
        None => ("—".to_owned(), t().faint),
    };
    painter.text(
        pos2(row.max.x - PAD, row.center().y),
        Align2::RIGHT_CENTER,
        text,
        mono(11.0),
        color,
    );
}

/// "Manage accounts" and "Open Settings": (manage, open settings) clicked.
fn buttons(ui: &mut egui::Ui) -> (bool, bool) {
    ui.add_space(10.0);
    let (row, _) = ui.allocate_exact_size(vec2(WIDTH, BTN_H), Sense::hover());
    ui.add_space(10.0);
    let mut x = row.min.x + PAD;
    let mut button = |ui: &mut egui::Ui, label: &str| {
        let font = fonts::body();
        let w = draw::width(ui.painter(), label, font.clone()) + 20.0;
        let r = Rect::from_min_size(pos2(x, row.min.y), vec2(w, BTN_H));
        x = r.max.x + 8.0;
        let resp = ui.interact(
            r,
            Id::unique(("22nd-quota-popover-btn", label)),
            Sense::click(),
        );
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
        let painter = ui.painter();
        // Filled (the card's colour, `surface` on hover) under the rule hairline: a framed
        // fill like the card's own, not an outline box.
        let fill = if resp.hovered() {
            t().surface
        } else {
            t().card
        };
        painter.rect(
            r,
            6.0,
            fill,
            egui::Stroke::new(1.0, t().rule),
            egui::StrokeKind::Inside,
        );
        painter.text(r.center(), Align2::CENTER_CENTER, label, font, t().fg);
        resp.on_hover_cursor(CursorIcon::PointingHand).clicked()
    };
    let manage = button(ui, "Manage accounts");
    let settings = button(ui, "Open Settings");
    (manage, settings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use twenty2nd_ui::theme::{contrast, dark, light};

    /// Open and idle, it asks for a frame a minute later so "refreshed …" and "resets in …"
    /// move; it never asks sooner, and nothing when closed.
    #[test]
    fn open_popover_ticks_once_a_minute() {
        let ctx = egui::Context::default();
        let mut accounts = AccountsPanel::disabled();
        let mut popover = QuotaPopover::default();
        let anchor = Rect::from_min_size(pos2(10.0, 700.0), vec2(30.0, 28.0));
        let mut delay = |popover: &mut QuotaPopover| {
            let mut last = std::time::Duration::ZERO;
            for i in 0..4 {
                let raw = egui::RawInput {
                    time: Some(i as f64 * 0.1),
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 800.0))),
                    ..Default::default()
                };
                let mut out = ctx.run_ui(raw, |ui| {
                    popover.ui(ui.ctx(), anchor, &mut accounts, &[], None);
                });
                out.textures_delta.clear();
                last = out.viewport_output[&egui::ViewportId::ROOT].repaint_delay;
            }
            last
        };
        assert!(
            delay(&mut popover) > std::time::Duration::from_secs(3600),
            "closed"
        );
        popover.toggle();
        let open = delay(&mut popover);
        assert!(
            open >= std::time::Duration::from_secs(59)
                && open <= std::time::Duration::from_secs(60),
            "{open:?}"
        );
    }

    /// Every text colour the popover draws reads at 4.5:1 or better on its `card` fill.
    #[test]
    fn popover_text_contrast_on_card() {
        for theme in [dark(), light()] {
            for (name, c) in [
                ("fg", theme.fg),
                ("dim", theme.dim),
                ("faint", theme.faint),
                ("running", theme.running),
                ("waiting", theme.waiting),
                ("error", theme.error),
            ] {
                let r = contrast(c, theme.card);
                assert!(r >= 4.5, "{} {name} on card: {r:.2}", theme.name);
            }
            // The hovered / open account button: its label and chevron on `surface`.
            for (name, c) in [("fg", theme.fg), ("dim", theme.dim)] {
                let r = contrast(c, theme.surface);
                assert!(r >= 4.5, "{} {name} on surface: {r:.2}", theme.name);
            }
        }
    }

    /// Both buttons show and report their click; either closes the popover.
    #[test]
    fn popover_buttons_open_settings() {
        let ctx = egui::Context::default();
        let mut accounts = AccountsPanel::disabled();
        let anchor = Rect::from_min_size(pos2(10.0, 700.0), vec2(30.0, 28.0));
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 800.0));
        let mut run = |popover: &mut QuotaPopover, events: Vec<egui::Event>| {
            let raw = egui::RawInput {
                screen_rect: Some(screen),
                events,
                ..Default::default()
            };
            let mut got = PopoverOut::default();
            let mut out = ctx.run_ui(raw, |ui| {
                got = popover.ui(ui.ctx(), anchor, &mut accounts, &[], None);
            });
            out.textures_delta.clear();
            (got, out)
        };
        let find = |out: &egui::FullOutput, text: &str| {
            fn walk(s: &Shape, text: &str) -> Option<Rect> {
                match s {
                    Shape::Vec(v) => v.iter().find_map(|s| walk(s, text)),
                    Shape::Text(t) if t.galley.job.text == text => {
                        Some(t.galley.rect.translate(t.pos.to_vec2()))
                    }
                    _ => None,
                }
            }
            out.shapes.iter().find_map(|c| walk(&c.shape, text))
        };
        for (label, want) in [
            (
                "Open Settings",
                PopoverOut {
                    manage: false,
                    open_settings: true,
                    update_details: false,
                },
            ),
            (
                "Manage accounts",
                PopoverOut {
                    manage: true,
                    open_settings: false,
                    update_details: false,
                },
            ),
        ] {
            let mut popover = QuotaPopover::default();
            popover.toggle();
            // A new area is laid out unseen on its first pass.
            run(&mut popover, vec![]);
            let (_, out) = run(&mut popover, vec![]);
            let at = find(&out, label)
                .unwrap_or_else(|| panic!("{label} is shown"))
                .center();
            let button = |pressed| egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: egui::Modifiers::NONE,
            };
            run(&mut popover, vec![egui::Event::PointerMoved(at)]);
            run(&mut popover, vec![button(true)]);
            let (got, _) = run(&mut popover, vec![button(false)]);
            assert_eq!(got, want, "{label}");
            assert!(!popover.is_open(), "{label} closes the popover");
        }
    }

    #[test]
    fn toggle_opens_then_closes() {
        let mut p = QuotaPopover::default();
        assert!(!p.is_open());
        assert!(p.toggle());
        assert!(!p.toggle());
        p.toggle();
        p.close();
        assert!(!p.is_open());
    }
}
