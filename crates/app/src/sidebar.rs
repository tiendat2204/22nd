//! Repo → worktree sidebar (mockup v5): drawing. Repos carry a colour square, worktrees a
//! branch glyph, Δ and a status mark; a counts block and a footer (⚙, ?, the active account per
//! provider) sit at the bottom. The model and layout maths are
//! `twenty2nd_core::models::sidebar`; the layout functions here take and give egui rects.

use eframe::egui::{
    self, pos2, vec2, Align2, Color32, CornerRadius, CursorIcon, Painter, Rangef, Rect, Sense,
};
use twenty2nd_accounts::Tool;
use twenty2nd_core::models::sidebar as model;
use twenty2nd_ui::color::c32;
use twenty2nd_ui::fonts::{self, cap_text, tracked};
use twenty2nd_ui::icons::Icon;
use twenty2nd_ui::logos::Logo;
use twenty2nd_ui::paint::hline;
use twenty2nd_ui::status_mark::{status_mark, MarkKind};
use twenty2nd_ui::tokens::{FONT_CAP_SIZE, FONT_CAP_TRACKING, FONT_SIDE_TITLE_TRACKING};

use crate::controls::{self, Action};
use crate::draw;
use crate::egui_adapt::{ToCore, ToEgui};
use crate::theme::t;

use model::{
    counts_line, delta_color, fit_widths, repo_hue, ACCT_GAP, ACCT_LOGO, ACCT_LOGO_GAP,
    COUNT_ROW_H, FOOT_BTN, FOOT_PAD, GAP, GLYPH, MARK_W, RADIUS, ROW_INSET_X, ROW_PAD_L, SQUARE,
};
pub use model::{
    repo_language, ListRow, RepoRow, SidebarAction, SidebarModel, StatusCounts, Totals,
    WorktreeRow, PAD,
};
#[cfg(test)]
pub use model::{COUNTS_H, FOOT_H};

/// The sidebar's fixed regions in egui rects ([`model::SideRegions`]).
pub type SideRegions = model::SideRegions<Rect>;

/// Split the sidebar `area` into its regions ([`model::side_regions`]).
pub fn side_regions(area: Rect) -> SideRegions {
    model::side_regions(area.to_core()).map(ToEgui::to_egui)
}

/// The list rows from `top` with their y ranges ([`model::list_layout`]).
pub fn list_layout(top: f32, model: &SidebarModel) -> Vec<(ListRow, Rangef)> {
    model::list_layout(top, model)
        .into_iter()
        .map(|(row, (min, max))| (row, Rangef::new(min, max)))
        .collect()
}

/// A worktree row's rounded fill (selected or hovered).
fn row_fill(row: Rect) -> Rect {
    model::row_fill(row.to_core()).to_egui()
}

/// A worktree row's Δ cell and status-mark cell, right to left.
pub fn worktree_cells(row: Rect) -> (Rect, Rect) {
    let (delta, mark) = model::worktree_cells(row.to_core());
    (delta.to_egui(), mark.to_egui())
}

/// Right edge of a worktree row's branch text (the Δ and mark cells come after it).
pub fn branch_max_x(row: Rect) -> f32 {
    model::branch_max_x(row.to_core())
}

/// The footer's ⚙ and ? buttons.
pub fn footer_buttons(foot: Rect) -> (Rect, Rect) {
    let (gear, help) = model::footer_buttons(foot.to_core());
    (gear.to_egui(), help.to_egui())
}

/// Caption text in `font` with the caption tracking.
fn caption_job(text: &str, font: egui::FontId, color: Color32) -> egui::text::LayoutJob {
    tracked(&cap_text(text), font, color, FONT_CAP_TRACKING)
}

/// The head's meta line keeps the token caption size whatever the UI text size: the head is
/// a fixed block (as its Doto title, and the title cell's version), and Large text would cut
/// the root to a few letters (review B3).
fn head_font() -> egui::FontId {
    egui::FontId::monospace(FONT_CAP_SIZE)
}

fn caption_width(painter: &Painter, text: &str, font: egui::FontId) -> f32 {
    painter
        .layout_job(caption_job(text, font, t().dim))
        .size()
        .x
}

/// `text` cut from the left (`…tail`) until its caption width fits `max_w`.
fn fit_caption_left(painter: &Painter, text: &str, font: egui::FontId, max_w: f32) -> String {
    if caption_width(painter, text, font.clone()) <= max_w {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    for start in 1..chars.len() {
        let s: String = std::iter::once('…')
            .chain(chars[start..].iter().copied())
            .collect();
        if caption_width(painter, &s, font.clone()) <= max_w {
            return s;
        }
    }
    String::new()
}

/// Caption text (caps, tracked, in `font`) at `pos`.
fn caption(
    painter: &Painter,
    pos: egui::Pos2,
    align: Align2,
    (text, font): (&str, egui::FontId),
    color: Color32,
) -> Rect {
    let galley = painter.layout_job(caption_job(text, font, color));
    let rect = align.anchor_size(pos, galley.size());
    painter.galley(rect.min, galley, color);
    rect
}

/// A glyph centred in `rect`.
fn glyph(painter: &Painter, rect: Rect, icon: Icon, size: f32, color: Color32) {
    let g = painter.layout_no_wrap(icon.to_string(), fonts::icon(size), color);
    painter.galley(rect.center() - g.size() / 2.0, g, color);
}

fn radius() -> CornerRadius {
    CornerRadius::same(RADIUS as u8)
}

/// Draw the sidebar into `rect` and report clicks.
pub fn show(ui: &mut egui::Ui, rect: Rect, model: &SidebarModel) -> Vec<SidebarAction> {
    let mut actions = Vec::new();
    let painter = ui.painter_at(rect);
    painter.rect_filled(rect, 0.0, crate::chrome::chrome_bg(ui.ctx(), rect));
    let regions = side_regions(rect);
    let totals = model.totals();

    head(ui, &painter, regions.head, model, &totals, &mut actions);

    // Column captions.
    let cols = regions.cols;
    caption(
        &painter,
        pos2(cols.min.x + PAD, cols.center().y),
        Align2::LEFT_CENTER,
        ("Branch", fonts::cap()),
        t().dim,
    );
    let (delta_cell, _) = worktree_cells(cols);
    caption(
        &painter,
        pos2(delta_cell.max.x, cols.center().y),
        Align2::RIGHT_CENTER,
        ("Δ", fonts::cap()),
        t().dim,
    );
    hline(&painter, cols.max.y - 0.5, cols.x_range(), t().rule2);

    let list_rect = regions.list;
    let rows = list_layout(0.0, model);
    let content_h = rows.last().map_or(0.0, |(_, y)| y.max);
    if list_rect.height() > 0.0 {
        let mut list_ui = ui.new_child(
            egui::UiBuilder::new()
                .max_rect(list_rect)
                .id_salt("22nd-sidebar-list"),
        );
        list_ui.set_clip_rect(list_rect.intersect(ui.clip_rect()));
        egui::ScrollArea::vertical()
            .id_salt("22nd-sidebar-scroll")
            .auto_shrink([false, false])
            .show(&mut list_ui, |ui| {
                let (content, _) =
                    ui.allocate_exact_size(vec2(ui.available_width(), content_h), Sense::hover());
                let painter = ui.painter().clone();
                list_rows(ui, &painter, content, &rows, model, &mut actions);
            });
    }

    counts_block(ui, &painter, regions.counts, model.counts);
    footer(ui, &painter, regions.foot, model, &mut actions);
    actions
}

/// Running / Waiting / Done, each with its mark and count.
fn counts_block(ui: &egui::Ui, painter: &Painter, rect: Rect, counts: StatusCounts) {
    hline(painter, rect.min.y + 0.5, rect.x_range(), t().rule);
    let time = ui.input(|i| i.time);
    let rows = [
        (MarkKind::Running, "Running", counts.running, t().running),
        (MarkKind::Waiting, "Waiting", counts.waiting, t().waiting),
        (MarkKind::Done, "Done", counts.done, t().fg),
    ];
    for (i, (kind, label, n, color)) in rows.into_iter().enumerate() {
        let r = Rect::from_min_size(
            pos2(rect.min.x, rect.min.y + 4.0 + i as f32 * COUNT_ROW_H),
            vec2(rect.width(), COUNT_ROW_H),
        );
        if r.max.y > rect.max.y + 0.5 {
            break;
        }
        // Colour only with meaning: a zero count gets the faint idle dot (and no spinner).
        let kind = if n == 0 { MarkKind::Idle } else { kind };
        status_mark(
            painter,
            pos2(r.min.x + PAD + 6.0, r.center().y),
            kind,
            time,
            t(),
        );
        painter.text(
            pos2(r.min.x + PAD + 20.0, r.center().y),
            Align2::LEFT_CENTER,
            label,
            fonts::side(),
            t().dim,
        );
        painter.text(
            pos2(r.max.x - PAD, r.center().y),
            Align2::RIGHT_CENTER,
            n.to_string(),
            fonts::strong(fonts::side().size),
            color,
        );
    }
}

/// A footer icon button: rounded `surface` fill under the pointer.
fn foot_button(
    ui: &mut egui::Ui,
    painter: &Painter,
    rect: Rect,
    icon: Icon,
    name: &str,
) -> egui::Response {
    let resp = ui.interact(
        rect,
        egui::Id::unique(("22nd-sidebar-foot", name)),
        Sense::click(),
    );
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, name));
    let hovered = resp.hovered();
    if hovered {
        painter.rect_filled(rect, radius(), t().surface);
    }
    let color = if hovered { t().fg } else { t().dim };
    glyph(painter, rect, icon, 15.0, color);
    resp.on_hover_cursor(CursorIcon::PointingHand)
}

/// ⚙ (with its badge dot), ? and the active account per provider, right-aligned.
fn footer(
    ui: &mut egui::Ui,
    painter: &Painter,
    foot: Rect,
    model: &SidebarModel,
    actions: &mut Vec<SidebarAction>,
) {
    hline(painter, foot.min.y + 0.5, foot.x_range(), t().rule);
    if foot.height() < FOOT_BTN.y {
        return;
    }
    let (gear, help) = footer_buttons(foot);
    if foot_button(ui, painter, gear, Icon::Settings, "Settings")
        .on_hover_text("Accounts & quota")
        .clicked()
    {
        actions.push(SidebarAction::OpenSettingsPopover);
    }
    if model.gear_badge {
        painter.circle_filled(pos2(gear.max.x - 7.0, gear.min.y + 7.0), 3.0, t().waiting);
    }
    if foot_button(ui, painter, help, Icon::CircleHelp, "Help")
        .on_hover_text("Commands and shortcuts")
        .clicked()
    {
        actions.push(SidebarAction::Help);
    }

    let right = foot.max.x - FOOT_PAD - 4.0;
    let left = help.max.x + FOOT_PAD;
    let n = model.footer_accounts.len();
    if n == 0 || right <= left {
        return;
    }
    let font = fonts::cap();
    let natural: Vec<f32> = model
        .footer_accounts
        .iter()
        .map(|(_, name)| ACCT_LOGO + ACCT_LOGO_GAP + draw::width(painter, name, font.clone()))
        .collect();
    let room = right - left - ACCT_GAP * (n - 1) as f32;
    let widths = fit_widths(&natural, room);
    let mut x = right - widths.iter().sum::<f32>() - ACCT_GAP * (n - 1) as f32;
    let cy = foot.center().y;
    let ctx = ui.ctx().clone();
    for ((tool, name), w) in model.footer_accounts.iter().zip(widths) {
        if w >= ACCT_LOGO {
            let logo = match tool {
                Tool::Claude => Logo::Claude,
                Tool::Codex => Logo::OpenAi,
            };
            let px = if ctx.pixels_per_point() >= 1.5 {
                32
            } else {
                16
            };
            let tex = twenty2nd_ui::logos::texture(&ctx, logo, px, t().dark);
            let r = Rect::from_min_size(pos2(x, cy - ACCT_LOGO / 2.0), vec2(ACCT_LOGO, ACCT_LOGO));
            let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            painter.image(tex.id(), r, uv, Color32::WHITE);
            let text = fit(painter, name, font.clone(), w - ACCT_LOGO - ACCT_LOGO_GAP);
            if !text.is_empty() {
                painter.text(
                    pos2(r.max.x + ACCT_LOGO_GAP, cy),
                    Align2::LEFT_CENTER,
                    text,
                    font.clone(),
                    t().faint,
                );
            }
        }
        x += w + ACCT_GAP;
    }
}

fn head(
    ui: &mut egui::Ui,
    painter: &Painter,
    head: Rect,
    model: &SidebarModel,
    totals: &Totals,
    actions: &mut Vec<SidebarAction>,
) {
    let title = painter.layout_job(tracked(
        "WORKTREES",
        fonts::side_title(),
        t().fg,
        FONT_SIDE_TITLE_TRACKING,
    ));
    painter.galley(head.min + vec2(PAD, 14.0), title, t().fg);
    let meta_y = head.max.y - 18.0;
    let counts = counts_line(totals.repos, totals.trees);
    let refresh_w = 22.0 + 4.0;
    let meta = match &model.root_label {
        Some(root) => {
            let room = head.width() - 2.0 * PAD - refresh_w;
            let with_root = format!("{counts} · {root}");
            if caption_width(painter, &with_root, head_font()) <= room {
                with_root
            } else {
                let rest = room - caption_width(painter, &format!("{counts} · "), head_font());
                format!(
                    "{counts} · {}",
                    fit_caption_left(painter, root, head_font(), rest.max(0.0))
                )
            }
        }
        None => counts,
    };
    caption(
        painter,
        pos2(head.min.x + PAD, meta_y),
        Align2::LEFT_CENTER,
        (&meta, head_font()),
        t().dim,
    );
    let button = Rect::from_center_size(pos2(head.max.x - PAD - 11.0, meta_y), vec2(22.0, 22.0));
    let resp = controls::in_rect(ui, button, true, |ui| {
        controls::button(ui, Action::RefreshIcon, true)
    });
    if resp.on_hover_text("Refresh repos").clicked() {
        actions.push(SidebarAction::Refresh);
    }
}

/// The list rows inside the scroll area.
fn list_rows(
    ui: &mut egui::Ui,
    painter: &Painter,
    content: Rect,
    rows: &[(ListRow, Rangef)],
    model: &SidebarModel,
    actions: &mut Vec<SidebarAction>,
) {
    let at = |y: Rangef| {
        Rect::from_x_y_ranges(
            content.x_range(),
            Rangef::new(y.min + content.min.y, y.max + content.min.y),
        )
    };
    for &(row, y) in rows {
        let r = at(y);
        if !ui.is_rect_visible(r) {
            continue;
        }
        match row {
            ListRow::Repo(i) => repo_row(ui, painter, r, &model.repos[i], actions),
            ListRow::RepoError(i) => {
                let err = model.repos[i].error.as_deref().unwrap_or("");
                let x = r.min.x + ROW_INSET_X + ROW_PAD_L;
                painter.text(
                    pos2(x, r.center().y),
                    Align2::LEFT_CENTER,
                    fit(painter, err, fonts::cap(), r.max.x - PAD - x),
                    fonts::cap(),
                    t().waiting,
                );
            }
            ListRow::Worktree(i, j) => {
                let repo = &model.repos[i];
                let wt = &repo.worktrees[j];
                if wt.selected && model.reveal_selected {
                    ui.scroll_to_rect(r, None);
                }
                worktree_row(ui, painter, r, wt, Some(repo), actions);
            }
            ListRow::OtherHead => {
                let galley = painter.layout_no_wrap(
                    "other".to_owned(),
                    fonts::strong(fonts::side().size),
                    t().dim,
                );
                painter.galley(
                    pos2(r.min.x + PAD, r.center().y - galley.size().y / 2.0),
                    galley,
                    t().dim,
                );
            }
            ListRow::Other(j) => {
                let wt = &model.other[j];
                if wt.selected && model.reveal_selected {
                    ui.scroll_to_rect(r, None);
                }
                worktree_row(ui, painter, r, wt, None, actions);
            }
            ListRow::AddRepo => add_repo_row(ui, painter, r, actions),
        }
    }
}

fn add_repo_row(ui: &mut egui::Ui, painter: &Painter, r: Rect, actions: &mut Vec<SidebarAction>) {
    let button = Rect::from_min_max(pos2(r.min.x + 8.0, r.min.y), pos2(r.max.x - 40.0, r.max.y));
    let clicked = controls::in_rect(ui, button, false, |ui| {
        controls::button(ui, Action::AddRepoRow, true).clicked()
    });
    painter.text(
        pos2(r.max.x - PAD, r.center().y),
        Align2::RIGHT_CENTER,
        "⌘O",
        fonts::cap(),
        t().faint,
    );
    if clicked {
        actions.push(SidebarAction::AddRepo);
    }
}

fn repo_row(
    ui: &mut egui::Ui,
    painter: &Painter,
    row: Rect,
    repo: &RepoRow,
    actions: &mut Vec<SidebarAction>,
) {
    let visible = row.intersect(painter.clip_rect());
    let resp = ui.interact(
        visible,
        egui::Id::unique(("22nd-sidebar-repo", &repo.root)),
        Sense::click(),
    );
    // Colour square: a folder while open, a chevron while collapsed.
    let square = Rect::from_min_size(
        pos2(row.min.x + PAD, row.center().y - SQUARE / 2.0),
        vec2(SQUARE, SQUARE),
    );
    painter.rect_filled(square, radius(), c32(repo_hue(&repo.root)));
    let icon = if repo.collapsed {
        Icon::ChevronRight
    } else {
        Icon::Folder
    };
    // White on the hue, as in the mockup (`.fi { color:#fff }`); a glyph, not text.
    glyph(painter, square, icon, GLYPH, Color32::WHITE);
    let name_x = square.max.x + 9.0;
    let mut right = row.max.x - PAD;
    let mut plus_clicked = false;
    if repo.can_branch && resp.contains_pointer() {
        let b = Rect::from_min_max(pos2(right - 22.0, row.min.y), pos2(right, row.max.y));
        let p = controls::in_rect(ui, b, true, |ui| {
            controls::button(ui, Action::NewWorktreeRow, true)
        });
        if p.on_hover_text("New worktree (⌘N)").clicked() {
            plus_clicked = true;
            actions.push(SidebarAction::NewWorktree(repo.root.clone()));
        }
        right -= 22.0 + 6.0;
    }
    if let Some(lang) = repo.lang {
        let r = painter.text(
            pos2(right, row.center().y),
            Align2::RIGHT_CENTER,
            lang,
            fonts::cap(),
            t().faint,
        );
        right = r.min.x - 8.0;
    }
    let font = fonts::strong(fonts::side().size);
    let name = fit(painter, &repo.name, font.clone(), right - name_x);
    let galley = painter.layout_no_wrap(name, font, t().fg);
    painter.galley(
        pos2(name_x, row.center().y - galley.size().y / 2.0),
        galley,
        t().fg,
    );
    if resp.clicked() && !plus_clicked {
        actions.push(SidebarAction::ToggleCollapse(repo.root.clone()));
    }
    resp.on_hover_cursor(CursorIcon::PointingHand)
        .context_menu(|ui| {
            if repo.can_branch && ui.button("New worktree…").clicked() {
                actions.push(SidebarAction::NewWorktree(repo.root.clone()));
                ui.close();
            }
            if ui.button("Remove repo from sidebar").clicked() {
                actions.push(SidebarAction::RemoveRepo(repo.root.clone()));
                ui.close();
            }
        });
}

/// `text` cut with a trailing `…` until it fits `max_w` in `font`.
pub fn fit(painter: &Painter, text: &str, font: egui::FontId, max_w: f32) -> String {
    if draw::width(painter, text, font.clone()) <= max_w {
        return text.to_owned();
    }
    let chars: Vec<char> = text.chars().collect();
    for n in (0..chars.len()).rev() {
        let s: String = chars[..n]
            .iter()
            .copied()
            .chain(std::iter::once('…'))
            .collect();
        if draw::width(painter, &s, font.clone()) <= max_w {
            return s;
        }
    }
    String::new()
}

fn worktree_row(
    ui: &mut egui::Ui,
    painter: &Painter,
    row: Rect,
    wt: &WorktreeRow,
    repo: Option<&RepoRow>,
    actions: &mut Vec<SidebarAction>,
) {
    let resp = ui.interact(
        row.intersect(painter.clip_rect()),
        egui::Id::unique(("22nd-sidebar-wt", &wt.path)),
        Sense::click(),
    );
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, &wt.label));
    let hovered = resp.contains_pointer();
    let fill = row_fill(row);
    if wt.selected {
        painter.rect_filled(fill, radius(), t().selection);
    } else if hovered {
        painter.rect_filled(fill, radius(), t().surface);
    }
    let icon_rect = Rect::from_center_size(
        pos2(fill.min.x + ROW_PAD_L + GLYPH / 2.0, row.center().y),
        vec2(GLYPH, GLYPH),
    );
    glyph(painter, icon_rect, Icon::GitBranch, GLYPH, t().faint);
    let text_color = if wt.selected { t().fg } else { t().dim };
    let font = fonts::side();
    let label_x = icon_rect.max.x + GAP;
    let label = fit(
        painter,
        &wt.label,
        font.clone(),
        branch_max_x(row) - label_x,
    );
    let galley = painter.layout_no_wrap(label, font, text_color);
    painter.galley(
        pos2(label_x, row.center().y - galley.size().y / 2.0),
        galley,
        text_color,
    );

    if wt.unread {
        let c = pos2(fill.min.x + ROW_PAD_L / 2.0, row.center().y);
        painter.rect_filled(Rect::from_center_size(c, vec2(5.0, 5.0)), 0.0, t().waiting);
    }

    let (delta, mark) = worktree_cells(row);
    let mut delete_clicked = false;
    let mut changes_clicked = false;
    let can_delete = wt.deletable && repo.is_some_and(|r| r.can_branch);
    let delta_text = wt.dirty.map_or_else(|| "–".to_owned(), |d| format!("Δ{d}"));
    painter.text(
        pos2(delta.max.x, row.center().y),
        Align2::RIGHT_CENTER,
        delta_text,
        fonts::cap(),
        c32(delta_color(wt.dirty, twenty2nd_design::theme::t())),
    );
    if wt.dirty.is_some_and(|d| d > 0) {
        let r = ui.interact(
            delta.intersect(painter.clip_rect()),
            egui::Id::unique(("22nd-sidebar-wt-changes", &wt.path)),
            Sense::click(),
        );
        changes_clicked = r
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text("Show changes")
            .clicked();
    }
    // The trash plate takes the mark cell under the pointer.
    if can_delete && hovered {
        let plate = Rect::from_center_size(mark.center(), vec2(MARK_W, MARK_W));
        let p = controls::in_rect(ui, plate, true, |ui| {
            controls::button(ui, Action::DeleteWorktreeRow, true)
        });
        if p.on_hover_text("Delete worktree…").clicked() {
            delete_clicked = true;
        }
    } else {
        if can_delete {
            // The trash plate only shows under the pointer; assistive tech can still reach it.
            let r = ui.interact(
                mark.intersect(painter.clip_rect()),
                egui::Id::unique(("22nd-sidebar-wt-delete", &wt.path)),
                Sense::click(),
            );
            r.widget_info(|| {
                egui::WidgetInfo::labeled(
                    egui::Role::Button,
                    true,
                    format!("delete worktree {}", wt.label),
                )
            });
            delete_clicked |= r.clicked();
        }
        if let Some(kind) = wt.mark {
            status_mark(painter, mark.center(), kind, ui.input(|i| i.time), t());
        }
    }
    let resp = resp.on_hover_cursor(CursorIcon::PointingHand);
    if let (true, Some(repo)) = (delete_clicked, repo) {
        actions.push(SidebarAction::DeleteWorktree {
            repo: repo.root.clone(),
            worktree: wt.path.clone(),
        });
    } else if changes_clicked {
        actions.push(SidebarAction::OpenChanges(wt.path.clone()));
    } else if resp.clicked() {
        actions.push(SidebarAction::Select(wt.path.clone()));
    }
    if let Some(repo) = repo {
        resp.context_menu(|ui| {
            if repo.can_branch && ui.button("New worktree…").clicked() {
                actions.push(SidebarAction::NewWorktree(repo.root.clone()));
                ui.close();
            }
            if wt.deletable && ui.button("Delete worktree…").clicked() {
                actions.push(SidebarAction::DeleteWorktree {
                    repo: repo.root.clone(),
                    worktree: wt.path.clone(),
                });
                ui.close();
            }
        });
    }
}

/// The shape audit for a frame drawn for `platform` (the one the harness pins) that includes
/// the (shown) sidebar: everything outside it must be square;
/// inside the sidebar (clip rect within the frame's sidebar rect, both axes) the only
/// exceptions are rects rounded by exactly [`RADIUS`] and the status-mark circles (mockup v5).
#[cfg(test)]
pub(crate) fn assert_sidebar_shapes(
    shapes: &[egui::epaint::ClippedShape],
    platform: crate::shortcuts::Platform,
) {
    // The window is the union of the clip rects (the root layer clips to the screen).
    let screen = shapes
        .iter()
        .map(|s| s.clip_rect)
        .reduce(|a, b| a.union(b))
        .unwrap_or(Rect::NOTHING);
    let sidebar = crate::chrome::frame_layout(screen, platform, false).sidebar;
    assert_shapes_with_sidebar(shapes, sidebar);
}

/// [`assert_sidebar_shapes`] for a frame whose sidebar is shown or `sidebar_hidden` (then the
/// sidebar rules apply nowhere and its area is the main column), plus the approved radii
/// outside the sidebar: quota bars
/// ([`crate::quota::BAR_RADIUS`], at most [`crate::quota::BAR_MAX_H`] tall) in the status line
/// or in the open `popover`, and inside the popover its card and shadow
/// ([`crate::quota_popover::RADIUS`]) and its buttons' radii; in the main area the pane
/// cards and the focus outline, and inside pane header rows the buttons' hover plates
/// ([`crate::workspace_view::HEADER_BTN`] square, radius 6) and the status-mark dots.
/// Anything else rounded fails.
#[cfg(test)]
pub(crate) fn assert_frame_shapes(
    shapes: &[egui::epaint::ClippedShape],
    platform: crate::shortcuts::Platform,
    sidebar_hidden: bool,
    popover: Option<Rect>,
) {
    let screen = shapes
        .iter()
        .map(|s| s.clip_rect)
        .reduce(|a, b| a.union(b))
        .unwrap_or(Rect::NOTHING);
    // The frame as drawn: with the sidebar hidden its area is the main column.
    let frame = crate::chrome::frame_layout(screen, platform, sidebar_hidden);
    assert_frame_shapes_in(shapes, &frame, platform, popover, &[]);
}

/// [`assert_frame_shapes`] for the frame as drawn (`frame`: its title strip follows the tab
/// bar settings) with the Left / Right tab columns at `side_bars`, where the tab capsules are
/// allowed too.
#[cfg(test)]
pub(crate) fn assert_frame_shapes_in(
    shapes: &[egui::epaint::ClippedShape],
    frame: &crate::chrome::FrameLayout,
    platform: crate::shortcuts::Platform,
    popover: Option<Rect>,
    side_bars: &[Rect],
) {
    use crate::quota::{BAR_MAX_H, BAR_RADIUS};
    use crate::quota_popover::{INNER_RADII, RADIUS as CARD_RADIUS};
    let frame = *frame;
    let status = frame.status;
    let main = frame.main.expand(0.5);
    let toggle_area = {
        let slot = crate::chrome::toggle_slot(&frame, platform);
        Rect::from_min_size(
            slot.min,
            egui::vec2(crate::chrome::TOGGLE_LEADING + 4.0, slot.height()),
        )
    };
    fn square(
        shape: &mut egui::Shape,
        ok: &dyn Fn(&egui::epaint::RectShape) -> bool,
        outline: &dyn Fn(&egui::epaint::RectShape) -> bool,
        mark: &dyn Fn(&egui::epaint::CircleShape) -> bool,
    ) {
        match shape {
            egui::Shape::Vec(v) => v.iter_mut().for_each(|s| square(s, ok, outline, mark)),
            // The focused pane's accent outline: approved, so out of the audit.
            egui::Shape::Rect(r) if outline(r) => *shape = egui::Shape::Noop,
            // A pane header's status mark (dot, halo): approved, so out of the audit.
            egui::Shape::Circle(c) if mark(c) => *shape = egui::Shape::Noop,
            egui::Shape::Rect(r) if ok(r) => {
                r.corner_radius = CornerRadius::ZERO;
                r.blur_width = 0.0;
            }
            _ => {}
        }
    }
    let pane_radius = CornerRadius::same(twenty2nd_ui::tokens::LAYOUT_PANE_RADIUS as u8);
    // Pane header rows: the top of every pane fill in the main area.
    let mut headers = Vec::new();
    fn pane_fills(shape: &egui::Shape, radius: CornerRadius, main: Rect, out: &mut Vec<Rect>) {
        match shape {
            egui::Shape::Vec(v) => v.iter().for_each(|s| pane_fills(s, radius, main, out)),
            egui::Shape::Rect(r)
                if r.corner_radius == radius
                    && r.fill.a() > 0
                    && r.stroke.width == 0.0
                    && main.contains_rect(r.rect) =>
            {
                out.push(Rect::from_min_size(
                    r.rect.min,
                    egui::vec2(
                        r.rect.width(),
                        twenty2nd_ui::tokens::LAYOUT_PANE_HEADER_HEIGHT,
                    ),
                ));
            }
            _ => {}
        }
    }
    shapes
        .iter()
        .for_each(|s| pane_fills(&s.shape, pane_radius, main, &mut headers));
    let in_header = |r: Rect| headers.iter().any(|h| h.contains_rect(r));
    // Status marks in pane headers: the dot (4 pt) and the Waiting halo (7 pt).
    let header_mark = |c: &egui::epaint::CircleShape| {
        c.radius <= 7.0
            && in_header(Rect::from_center_size(
                c.center,
                egui::Vec2::splat(2.0 * c.radius),
            ))
    };
    // Panes in the main area: rounded fills, and the focus outline (1.5 pt accent, inside).
    let pane_outline = |r: &egui::epaint::RectShape| {
        r.corner_radius == pane_radius
            && r.blur_width == 0.0
            && r.fill.a() == 0
            && r.stroke == egui::Stroke::new(1.5, t().accent)
            && r.stroke_kind == egui::StrokeKind::Inside
            && main.contains_rect(r.rect)
    };
    let ok = |r: &egui::epaint::RectShape| {
        let radius = |n: u8| r.corner_radius == CornerRadius::same(n);
        let in_popover = |pad: f32| popover.is_some_and(|p| p.expand(pad).contains_rect(r.rect));
        let bar = radius(BAR_RADIUS)
            && r.blur_width == 0.0
            && r.rect.height() <= BAR_MAX_H + 0.01
            && (status.contains_rect(r.rect) || in_popover(0.0));
        // The card, and its shadow (offset below the card, never blurred elsewhere).
        let card = radius(CARD_RADIUS) && in_popover(16.0);
        let inner =
            r.blur_width == 0.0 && INNER_RADII.iter().any(|&n| radius(n)) && in_popover(0.0);
        let pane = r.corner_radius == pane_radius
            && r.blur_width == 0.0
            && r.stroke.width == 0.0
            && main.contains_rect(r.rect);
        // The sidebar toggle's hover plate: 28x28, radius 6, in the Mac title cell or at the
        // left end of the Windows tab bar only.
        let toggle = radius(crate::chrome::TOGGLE_RADIUS)
            && r.blur_width == 0.0
            && (r.rect.width() - crate::chrome::TOGGLE_SIZE).abs() < 0.01
            && (r.rect.height() - crate::chrome::TOGGLE_SIZE).abs() < 0.01
            && toggle_area.contains_rect(r.rect);
        // A pane header button's hover plate: 26x26, radius 6, inside a pane header only.
        let header_plate = radius(crate::workspace_view::HEADER_BTN_RADIUS)
            && r.blur_width == 0.0
            && (r.rect.width() - crate::workspace_view::HEADER_BTN).abs() < 0.01
            && (r.rect.height() - crate::workspace_view::HEADER_BTN).abs() < 0.01
            && in_header(r.rect);
        bar || card || inner || pane || toggle || header_plate
    };
    let shapes: Vec<_> = shapes
        .iter()
        .cloned()
        .map(|mut s| {
            if !frame.sidebar.expand(0.5).contains_rect(s.clip_rect) {
                square(&mut s.shape, &ok, &pane_outline, &header_mark);
            }
            s
        })
        .collect();
    assert_shapes_with_sidebar_in(&shapes, frame.sidebar, side_bars);
}

/// [`assert_sidebar_shapes`] with the sidebar at `sidebar`.
#[cfg(test)]
pub(crate) fn assert_shapes_with_sidebar(shapes: &[egui::epaint::ClippedShape], sidebar: Rect) {
    assert_shapes_with_sidebar_in(shapes, sidebar, &[]);
}

/// [`assert_shapes_with_sidebar`] with Left / Right tab columns at `side_bars`.
#[cfg(test)]
pub(crate) fn assert_shapes_with_sidebar_in(
    shapes: &[egui::epaint::ClippedShape],
    sidebar: Rect,
    side_bars: &[Rect],
) {
    use twenty2nd_ui::audit::{audit, Violation};
    let sidebar = sidebar.expand(0.5);
    let (side, rest): (Vec<_>, Vec<_>) = shapes
        .iter()
        .cloned()
        .partition(|s| sidebar.contains_rect(s.clip_rect));
    // Outside the sidebar: square, except the tab capsules inside tab bars.
    crate::tabs::assert_tab_bar_shapes_in(&rest, side_bars);
    // Rects rounded by the sidebar radius are fine: square them for the audit.
    fn square_ours(shape: &mut egui::Shape) {
        match shape {
            egui::Shape::Vec(v) => v.iter_mut().for_each(square_ours),
            egui::Shape::Rect(r) if r.corner_radius == radius() => {
                r.corner_radius = CornerRadius::ZERO;
            }
            _ => {}
        }
    }
    let side: Vec<_> = side
        .into_iter()
        .map(|mut s| {
            square_ours(&mut s.shape);
            s
        })
        .collect();
    let bad: Vec<Violation> = audit(&side)
        .into_iter()
        .filter(|v| !matches!(v, Violation::Circle(_)))
        .collect();
    assert!(bad.is_empty(), "sidebar shapes: {bad:?}");
}

#[cfg(test)]
mod tests {
    use super::*;
    use model::{MIN_W, ROW_H};

    fn wt_row(
        label: &str,
        selected: bool,
        mark: Option<MarkKind>,
        dirty: Option<u32>,
    ) -> WorktreeRow {
        WorktreeRow {
            path: format!("/w/{label}").into(),
            label: label.into(),
            dirty,
            mark,
            selected,
            unread: false,
            deletable: true,
        }
    }

    fn demo_model(groups: &[usize]) -> SidebarModel {
        SidebarModel {
            repos: groups
                .iter()
                .enumerate()
                .map(|(i, &n)| RepoRow {
                    name: format!("repo-{i}"),
                    root: format!("/r/{i}").into(),
                    collapsed: false,
                    can_branch: true,
                    error: None,
                    worktrees: (0..n)
                        .map(|j| {
                            wt_row(
                                &format!("b{i}-{j}"),
                                i == 0 && j == 1,
                                [
                                    Some(MarkKind::Running),
                                    Some(MarkKind::Waiting),
                                    Some(MarkKind::Done),
                                    None,
                                ][j % 4],
                                Some(j as u32),
                            )
                        })
                        .collect(),
                    lang: Some("rust"),
                })
                .collect(),
            other: Vec::new(),
            root_label: Some("~/code".into()),
            reveal_selected: false,
            counts: StatusCounts {
                running: 1,
                waiting: 1,
                done: 1,
            },
            footer_accounts: vec![
                (Tool::Claude, "system".into()),
                (Tool::Codex, "work".into()),
            ],
            gear_badge: false,
            quota: Vec::new(),
        }
    }

    fn r(x0: f32, y0: f32, x1: f32, y1: f32) -> Rect {
        Rect::from_min_max(pos2(x0, y0), pos2(x1, y1))
    }

    const SIDE: f32 = 300.0;

    fn render_at(
        model: &SidebarModel,
        width: f32,
        ppp: f32,
        hover: Option<egui::Pos2>,
    ) -> egui::FullOutput {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        crate::theme::install_style(&ctx);
        ctx.set_pixels_per_point(ppp);
        let mut out = None;
        for _ in 0..3 {
            let input = egui::RawInput {
                screen_rect: Some(r(0.0, 0.0, 1440.0, 900.0)),
                events: hover.map(egui::Event::PointerMoved).into_iter().collect(),
                ..Default::default()
            };
            let mut o = ctx.run_ui(input, |ui| {
                show(ui, r(0.0, 36.0, width, 876.0), model);
            });
            o.textures_delta.clear();
            out = Some(o);
        }
        out.unwrap()
    }

    fn render(model: &SidebarModel, ppp: f32, hover: Option<egui::Pos2>) -> egui::FullOutput {
        render_at(model, SIDE, ppp, hover)
    }

    fn flat(shapes: &[egui::epaint::ClippedShape]) -> Vec<egui::Shape> {
        fn walk(s: &egui::Shape, out: &mut Vec<egui::Shape>) {
            match s {
                egui::Shape::Vec(v) => v.iter().for_each(|s| walk(s, out)),
                s => out.push(s.clone()),
            }
        }
        let mut out = Vec::new();
        shapes.iter().for_each(|c| walk(&c.shape, &mut out));
        out
    }

    /// Every painted text with its bounds and colour.
    fn texts(out: &egui::FullOutput) -> Vec<(String, Rect, Color32)> {
        flat(&out.shapes)
            .into_iter()
            .filter_map(|s| match s {
                egui::Shape::Text(t) => {
                    let color = t
                        .galley
                        .job
                        .sections
                        .first()
                        .map(|s| s.format.color)
                        .filter(|c| *c != Color32::PLACEHOLDER)
                        .unwrap_or(t.fallback_color);
                    Some((t.galley.text().to_owned(), t.visual_bounding_rect(), color))
                }
                _ => None,
            })
            .collect()
    }

    /// Move to `pos`, press and release; every action the sidebar reported.
    fn click(model: &SidebarModel, pos: egui::Pos2) -> Vec<SidebarAction> {
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        crate::theme::install_style(&ctx);
        let button = |pressed| egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let mut actions = Vec::new();
        for events in [
            vec![egui::Event::PointerMoved(pos)],
            vec![egui::Event::PointerMoved(pos)],
            vec![button(true)],
            vec![button(false)],
            vec![],
        ] {
            let input = egui::RawInput {
                screen_rect: Some(r(0.0, 0.0, 1440.0, 900.0)),
                events,
                ..Default::default()
            };
            let mut o = ctx.run_ui(input, |ui| {
                actions.extend(show(ui, r(0.0, 36.0, SIDE, 876.0), model));
            });
            o.textures_delta.clear();
        }
        actions
    }

    fn row_center_y(model: &SidebarModel, which: ListRow) -> f32 {
        let regions = side_regions(r(0.0, 36.0, SIDE, 876.0));
        let (_, y) = list_layout(0.0, model)
            .into_iter()
            .find(|(row, _)| *row == which)
            .unwrap();
        regions.list.min.y + y.center()
    }

    #[test]
    fn delta_and_trash_have_separate_hit_areas() {
        let model = demo_model(&[3]);
        let cy = row_center_y(&model, ListRow::Worktree(0, 2));
        let row = r(0.0, cy - ROW_H / 2.0, SIDE, cy + ROW_H / 2.0);
        let (delta, mark) = worktree_cells(row);
        let path = model.repos[0].worktrees[2].path.clone();
        assert_eq!(
            click(&model, delta.center()),
            vec![SidebarAction::OpenChanges(path)]
        );
        let got = click(&model, mark.center());
        assert!(
            matches!(got.as_slice(), [SidebarAction::DeleteWorktree { .. }]),
            "{got:?}"
        );
    }

    #[test]
    fn gear_click_emits_open_settings_popover() {
        let model = demo_model(&[1]);
        let foot = side_regions(r(0.0, 36.0, SIDE, 876.0)).foot;
        let (gear, help) = footer_buttons(foot);
        assert_eq!(
            click(&model, gear.center()),
            vec![SidebarAction::OpenSettingsPopover]
        );
        assert_eq!(click(&model, help.center()), vec![SidebarAction::Help]);
    }

    #[test]
    fn gear_badge_dot_shows_only_when_asked() {
        let waiting_dots = |model: &SidebarModel| {
            let foot = side_regions(r(0.0, 36.0, SIDE, 876.0)).foot;
            flat(&render(model, 1.0, None).shapes)
                .into_iter()
                .filter(|s| {
                    matches!(s, egui::Shape::Circle(c)
                        if c.fill == t().waiting && foot.contains(c.center))
                })
                .count()
        };
        let mut model = demo_model(&[1]);
        assert_eq!(waiting_dots(&model), 0);
        model.gear_badge = true;
        assert_eq!(waiting_dots(&model), 1);
    }

    #[test]
    fn counts_show_done() {
        let mut model = demo_model(&[1]);
        model.counts = StatusCounts {
            running: 4,
            waiting: 2,
            done: 3,
        };
        let out = render(&model, 1.0, None);
        let t = texts(&out);
        let row = |label: &str| {
            t.iter()
                .find(|(s, ..)| s == label)
                .unwrap_or_else(|| panic!("{label} drawn"))
                .1
        };
        let value = |label: &str, v: &str| {
            let y = row(label).center().y;
            t.iter()
                .find(|(s, rect, _)| s == v && (rect.center().y - y).abs() < 2.0)
                .unwrap_or_else(|| panic!("{v} beside {label}"))
                .2
        };
        assert_eq!(value("Running", "4"), crate::theme::t().running);
        assert_eq!(value("Waiting", "2"), crate::theme::t().waiting);
        assert_eq!(value("Done", "3"), crate::theme::t().fg);
        // The old totals table is gone.
        assert!(!t.iter().any(|(s, ..)| s.contains("DIRTY FILES")));
    }

    #[test]
    fn caps_labels_use_dim() {
        let out = render(&demo_model(&[1]), 1.0, None);
        let t = texts(&out);
        for label in ["BRANCH", "Δ", "Running", "Waiting", "Done"] {
            let (_, _, color) = t
                .iter()
                .find(|(s, ..)| s == label)
                .unwrap_or_else(|| panic!("{label} drawn"));
            assert_eq!(*color, crate::theme::t().dim, "{label}");
        }
        // Sizes come from the tokens.
        let branch = t.iter().find(|(s, ..)| s == "BRANCH").unwrap();
        assert!(branch.1.height() <= FONT_CAP_SIZE + 2.0, "{:?}", branch.1);
    }

    #[test]
    fn footer_truncates_at_min_width() {
        let mut model = demo_model(&[1]);
        model.footer_accounts = vec![
            (Tool::Claude, "a-very-long-account-name".into()),
            (Tool::Codex, "a-very-long-account-name".into()),
        ];
        let out = render_at(&model, MIN_W, 1.0, None);
        let foot = side_regions(r(0.0, 36.0, MIN_W, 876.0)).foot;
        let (_, help) = footer_buttons(foot);
        let names: Vec<(String, Rect, Color32)> = texts(&out)
            .into_iter()
            .filter(|(s, rect, _)| s.starts_with("a-") && foot.contains(rect.center()))
            .collect();
        assert_eq!(names.len(), 2, "{names:?}");
        for (s, rect, _) in &names {
            assert!(s.ends_with('…'), "{s}");
            assert!(rect.max.x <= MIN_W, "{rect:?}");
            assert!(rect.min.x >= help.max.x, "{rect:?} overlaps ? {help:?}");
        }
        assert!(names[0].1.max.x <= names[1].1.min.x, "{names:?}");
        // Logos sit left of their names and never under the buttons.
        let logos: Vec<Rect> = flat(&out.shapes)
            .into_iter()
            .filter_map(|s| match s {
                egui::Shape::Mesh(m) if m.texture_id != egui::TextureId::default() => Some(
                    Rect::from_points(&m.vertices.iter().map(|v| v.pos).collect::<Vec<_>>()),
                ),
                _ => None,
            })
            .filter(|rect| foot.contains(rect.center()))
            .collect();
        assert_eq!(logos.len(), 2, "{logos:?}");
        for (logo, (_, name, _)) in logos.iter().zip(&names) {
            assert!(
                logo.min.x >= help.max.x && logo.max.x <= name.min.x,
                "{logo:?}"
            );
        }
        // Wide enough: names are whole.
        let out = render(&demo_model(&[1]), 1.0, None);
        let t = texts(&out);
        assert!(t.iter().any(|(s, ..)| s == "system"));
        assert!(t.iter().any(|(s, ..)| s == "work"));
    }

    #[test]
    fn long_names_truncate_before_columns() {
        let long = "feat/".to_owned() + &"x".repeat(55);
        let mut model = demo_model(&[1]);
        model.repos[0].name = "Dự án 1".into();
        model.repos[0].worktrees[0].label = long.clone();
        let out = render(&model, 1.0, None);
        let t = texts(&out);
        let (text, rect, _) = t
            .iter()
            .find(|(s, ..)| s.starts_with("feat/x"))
            .expect("branch drawn");
        assert!(text.ends_with('…'), "{text}");
        let row = r(0.0, rect.min.y, SIDE, rect.max.y);
        assert!(rect.max.x <= worktree_cells(row).0.min.x, "{rect:?}");
        let repo = t
            .iter()
            .find(|(s, ..)| s.contains("Dự án"))
            .expect("repo drawn");
        assert!(!repo.0.contains('\u{fffd}'));
        // Every glyph exists in the fonts (no tofu).
        let ctx = egui::Context::default();
        crate::theme::install_fonts(&ctx);
        let mut o = ctx.run_ui(egui::RawInput::default(), |_| {});
        o.textures_delta.clear();
        let font = fonts::strong(fonts::side().size);
        assert!("Dự án 1"
            .chars()
            .all(|c| ctx.fonts_mut(|f| f.has_glyph(&font, c))));
    }

    #[test]
    fn selected_row_has_rounded_fill() {
        let out = render(&demo_model(&[3]), 1.0, None);
        let fills: Vec<(Rect, Color32, egui::CornerRadius)> = flat(&out.shapes)
            .into_iter()
            .filter_map(|s| match s {
                egui::Shape::Rect(rs) => Some((rs.rect, rs.fill, rs.corner_radius)),
                _ => None,
            })
            .collect();
        let (rect, _, radius) = fills
            .iter()
            .find(|(_, c, _)| *c == t().selection)
            .expect("selected fill");
        assert_eq!(*radius, egui::CornerRadius::same(RADIUS as u8));
        assert_eq!(rect.min.x, ROW_INSET_X);
        assert_eq!(rect.max.x, SIDE - ROW_INSET_X);
        // No left bar any more, no right border rule.
        assert!(!fills
            .iter()
            .any(|(r, c, _)| *c == t().fg && r.width() <= 2.0));
    }

    #[test]
    fn repo_square_takes_the_repo_hue() {
        let model = demo_model(&[1]);
        let out = render(&model, 1.0, None);
        let hue = c32(repo_hue(&model.repos[0].root));
        assert!(flat(&out.shapes).iter().any(|s| matches!(s,
            egui::Shape::Rect(rs) if rs.fill == hue
                && rs.rect.width() == SQUARE
                && rs.corner_radius == egui::CornerRadius::same(RADIUS as u8))));
    }

    #[test]
    fn frame_audit_allows_bar_and_card_radii_only_where_they_belong() {
        use egui::epaint::{ClippedShape, RectShape};
        let platform = crate::shortcuts::Platform::Mac;
        let screen = r(0.0, 0.0, 1440.0, 900.0);
        let frame = crate::chrome::frame_layout(screen, platform, false);
        let rect = |at: Rect, radius: u8| ClippedShape {
            clip_rect: screen,
            shape: egui::Shape::Rect(RectShape::filled(
                at,
                CornerRadius::same(radius),
                t().surface,
            )),
            transform_after_tessellation: Default::default(),
        };
        let bar = |min: egui::Pos2| Rect::from_min_size(min, vec2(46.0, 6.0));
        let popover = Rect::from_min_size(frame.main.min + vec2(10.0, 10.0), vec2(330.0, 200.0));
        let passes = |shapes: Vec<ClippedShape>| {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                assert_frame_shapes(&shapes, platform, false, Some(popover))
            }))
            .is_ok()
        };
        assert!(passes(vec![
            rect(bar(frame.status.min + vec2(200.0, 4.0)), 3),
            rect(bar(popover.min + vec2(12.0, 40.0)), 3),
            rect(popover, 10),
        ]));
        // A bar radius in the panes, a taller rect at the bar radius, a card radius elsewhere.
        assert!(!passes(vec![rect(bar(frame.main.center()), 3)]));
        assert!(!passes(vec![rect(
            Rect::from_min_size(frame.status.min + vec2(200.0, 2.0), vec2(46.0, 12.0)),
            3
        )]));
        assert!(!passes(vec![rect(
            Rect::from_min_size(frame.main.max - vec2(400.0, 300.0), vec2(330.0, 200.0)),
            10
        )]));
    }

    #[test]
    fn frame_audit_follows_the_sidebar_state() {
        use egui::epaint::{ClippedShape, RectShape};
        let platform = crate::shortcuts::Platform::Mac;
        let screen = r(0.0, 0.0, 1440.0, 900.0);
        let shown = crate::chrome::frame_layout(screen, platform, false);
        // A sidebar-radius row where the sidebar would be.
        let row = ClippedShape {
            clip_rect: shown.sidebar,
            shape: egui::Shape::Rect(RectShape::filled(
                Rect::from_min_size(shown.sidebar.min + vec2(8.0, 40.0), vec2(200.0, 24.0)),
                radius(),
                t().surface,
            )),
            transform_after_tessellation: Default::default(),
        };
        let root = ClippedShape {
            clip_rect: screen,
            shape: egui::Shape::Noop,
            transform_after_tessellation: Default::default(),
        };
        let passes = |hidden: bool| {
            let shapes = vec![root.clone(), row.clone()];
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                assert_frame_shapes(&shapes, platform, hidden, None)
            }))
            .is_ok()
        };
        assert!(
            passes(false),
            "the sidebar's own radius in the shown sidebar"
        );
        // Hidden, that area is the main column: the sidebar rules no longer apply there.
        assert!(
            !passes(true),
            "sidebar rules applied to a hidden-sidebar frame"
        );
    }

    #[test]
    fn frame_audit_allows_pane_radius_and_outline_in_the_main_area_only() {
        use egui::epaint::{ClippedShape, RectShape};
        use egui::{Stroke, StrokeKind};
        use twenty2nd_ui::tokens::LAYOUT_PANE_RADIUS;
        let platform = crate::shortcuts::Platform::Mac;
        let screen = r(0.0, 0.0, 1440.0, 900.0);
        let frame = crate::chrome::frame_layout(screen, platform, false);
        let radius = CornerRadius::same(LAYOUT_PANE_RADIUS as u8);
        let clipped = |shape: RectShape| ClippedShape {
            clip_rect: screen,
            shape: egui::Shape::Rect(shape),
            transform_after_tessellation: Default::default(),
        };
        let fill = |at: Rect, color| clipped(RectShape::filled(at, radius, color));
        let outline = |at: Rect, width: f32, color| {
            clipped(RectShape::stroke(
                at,
                radius,
                Stroke::new(width, color),
                StrokeKind::Inside,
            ))
        };
        let pane = frame.main.shrink(8.0);
        let passes = |shapes: Vec<ClippedShape>| {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                assert_frame_shapes(&shapes, platform, false, None)
            }))
            .is_ok()
        };
        assert!(passes(vec![
            fill(pane, t().pane),
            fill(pane, t().pane_inactive),
            outline(pane, 1.5, t().accent),
        ]));
        // The pane radius outside the main area (the status line), another radius in the
        // main area, an outline of another width or colour.
        let status = Rect::from_min_size(frame.status.min + vec2(200.0, 2.0), vec2(46.0, 12.0));
        assert!(!passes(vec![fill(status, t().pane)]));
        assert!(!passes(vec![clipped(RectShape::filled(
            pane,
            CornerRadius::same(6),
            t().pane
        ))]));
        assert!(!passes(vec![outline(pane, 3.0, t().accent)]));
        assert!(!passes(vec![outline(pane, 1.5, t().fg)]));
    }

    #[test]
    fn sidebar_audit_allows_only_its_radius_inside_the_sidebar() {
        use egui::epaint::{ClippedShape, RectShape};
        let screen = r(0.0, 0.0, 1440.0, 900.0);
        let platform = crate::shortcuts::Platform::Mac;
        let side = crate::chrome::frame_layout(screen, platform, false).sidebar;
        let shape = |clip: Rect, radius: u8| ClippedShape {
            clip_rect: clip,
            shape: egui::Shape::Rect(RectShape::filled(
                Rect::from_min_size(clip.min, vec2(10.0, 10.0)),
                CornerRadius::same(radius),
                t().surface,
            )),
            transform_after_tessellation: Default::default(),
        };
        let root = ClippedShape {
            clip_rect: screen,
            shape: egui::Shape::Noop,
            transform_after_tessellation: Default::default(),
        };
        let ok = vec![root.clone(), shape(side, RADIUS as u8)];
        assert_sidebar_shapes(&ok, platform);
        let fails = |shapes: Vec<ClippedShape>| {
            std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                assert_sidebar_shapes(&shapes, platform)
            }))
            .is_err()
        };
        // Another radius in the sidebar, or the sidebar radius outside it (below it in y).
        assert!(fails(vec![root.clone(), shape(side, 3)]));
        let below = Rect::from_min_size(pos2(0.0, side.max.y + 1.0), vec2(200.0, 20.0));
        assert!(fails(vec![root, shape(below, RADIUS as u8)]));
    }

    #[test]
    fn zero_counts_get_the_idle_dot() {
        let mut model = demo_model(&[1]);
        model.repos[0].worktrees.clear();
        model.counts = StatusCounts::default();
        let counts = side_regions(r(0.0, 36.0, SIDE, 876.0)).counts;
        let colored: Vec<Color32> = flat(&render(&model, 1.0, None).shapes)
            .into_iter()
            .filter_map(|s| match s {
                egui::Shape::Circle(c) if counts.contains(c.center) => Some(c.fill),
                egui::Shape::Path(p) if p.points.iter().any(|q| counts.contains(*q)) => {
                    match p.stroke.color {
                        egui::epaint::ColorMode::Solid(c) => Some(c),
                        egui::epaint::ColorMode::UV(_) => None,
                    }
                }
                _ => None,
            })
            .collect();
        let idle = t().faint.gamma_multiply(0.55);
        assert_eq!(colored, vec![idle; 3], "{colored:?}");
    }

    #[test]
    fn sidebar_passes_audit() {
        let model = demo_model(&[3, 3, 2, 2, 1]);
        for ppp in [1.0, 1.5, 2.0] {
            // Pointer over a row of the first repo: hover fill and the trash plate.
            let y = row_center_y(&model, ListRow::Worktree(0, 2));
            let out = render(&model, ppp, Some(pos2(100.0, y)));
            assert_shapes_with_sidebar(&out.shapes, r(0.0, 36.0, SIDE, 876.0));
        }
    }
}
