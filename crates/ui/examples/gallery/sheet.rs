//! The component sheet of direction A (`docs/design/m4/components/sheet-a.html`, 1440x1100)
//! drawn with the real widgets: every plate variant × state, the badges, anatomy, the icon set
//! and the colour roles. Shared by the `gallery` example (PNG) and `tests/gallery.rs` (audit).

use std::sync::Arc;

use egui::emath::TSTransform;
use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{
    pos2, vec2, Align, Align2, Area, Color32, FontData, FontDefinitions, FontFamily, FontId, Id,
    Layout, Order, Painter, Pos2, Rangef, Rect, Ui, UiBuilder, Vec2,
};
use twenty2nd_ui::badge::{badge, AgentState, BadgeKind};
use twenty2nd_ui::color::c32;
use twenty2nd_ui::fonts::{self, cap_text, tracked, with_ui_fonts, DOTO};
use twenty2nd_ui::icons::Icon;
use twenty2nd_ui::paint::{hatch_clipped, hline, vline};
use twenty2nd_ui::plate::{PlateButton, PlateState, Variant};
use twenty2nd_ui::tokens::*;

/// The sheet's size in points.
pub const SIZE: Vec2 = vec2(1440.0, 1100.0);

/// Plex Mono Regular (+ Menlo for ⌘ ⌫ ↵ when present) under the ui fonts, like the app.
pub fn font_definitions() -> FontDefinitions {
    let mut defs = FontDefinitions::empty();
    defs.font_data.insert(
        "plex-mono".into(),
        Arc::new(FontData::from_static(include_bytes!(
            "../../../design/assets/fonts/IBMPlexMono-Regular.ttf"
        ))),
    );
    let mut chain = vec!["plex-mono".to_owned()];
    if let Ok(menlo) = std::fs::read("/System/Library/Fonts/Menlo.ttc") {
        defs.font_data
            .insert("menlo".into(), Arc::new(FontData::from_owned(menlo)));
        chain.push("menlo".into());
    }
    for family in [FontFamily::Monospace, FontFamily::Proportional] {
        defs.families.insert(family, chain.clone());
    }
    with_ui_fonts(defs)
}

const PAD_X: f32 = 28.0;
const LEFT_W: f32 = 966.0;
const COL_GAP: f32 = 24.0;
const RIGHT_X: f32 = PAD_X + LEFT_W + COL_GAP;
const RIGHT_END: f32 = 1440.0 - PAD_X;

fn mono(size: f32) -> FontId {
    FontId::monospace(size)
}

fn doto(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name(DOTO.into()))
}

/// Paint `s` anchored at `pos` by `align`; returns its rect.
fn text(
    p: &Painter,
    pos: Pos2,
    align: Align2,
    s: &str,
    font: FontId,
    color: Color32,
    tracking: f32,
) -> Rect {
    let galley = p.layout_job(tracked(s, font, color, tracking));
    let rect = align.anchor_size(pos, galley.size());
    p.galley(rect.min, galley, color);
    rect
}

/// A child Ui laid out left to right, vertically centred on `center_y`, from `x`.
fn row_at<R>(ui: &mut Ui, x: f32, center_y: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let rect = Rect::from_min_max(pos2(x, center_y - 20.0), pos2(x + 600.0, center_y + 20.0));
    ui.scope_builder(
        UiBuilder::new()
            .max_rect(rect)
            .layout(Layout::left_to_right(Align::Center)),
        add,
    )
    .inner
}

/// `.sh`: number in Doto, CAPS title, faint meta on the right, rule underneath (40 tall).
fn section(p: &Painter, x: Rangef, top: f32, no: &str, title: &str, meta: &str) {
    let y = top + 27.0;
    let no_rect = text(
        p,
        pos2(x.min, y),
        Align2::LEFT_CENTER,
        no,
        doto(18.0),
        c32(COLOR_FG),
        0.0,
    );
    text(
        p,
        pos2(no_rect.max.x + 12.0, y),
        Align2::LEFT_CENTER,
        title,
        fonts::strong(11.0),
        c32(COLOR_FG),
        1.54,
    );
    text(
        p,
        pos2(x.max, y),
        Align2::RIGHT_CENTER,
        &cap_text(meta),
        mono(10.0),
        c32(COLOR_FAINT),
        1.2,
    );
    hline(p, top + 39.5, x, c32(COLOR_RULE));
}

/// The whole sheet. Paint it on a `SIZE` screen at the origin.
pub fn show(ui: &mut Ui) {
    let p = ui.painter().clone();
    p.rect_filled(Rect::from_min_size(Pos2::ZERO, SIZE), 0.0, c32(COLOR_BG));
    header(&p);
    buttons(ui, &p);
    badges(ui, &p);
    let icons_top = 636.0;
    icons(&p, icons_top);
    colours(&p, icons_top + 40.0 + 4.0 * 66.0);
}

fn header(p: &Painter) {
    let full = Rangef::new(PAD_X, RIGHT_END);
    let title = text(
        p,
        pos2(PAD_X, 62.0),
        Align2::LEFT_BOTTOM,
        "COMPONENTS",
        doto(34.0),
        c32(COLOR_FG),
        0.0,
    );
    text(
        p,
        pos2(title.max.x + 18.0, 56.0),
        Align2::LEFT_BOTTOM,
        &cap_text("direction a — filled spec plates"),
        mono(12.0),
        c32(COLOR_DIM),
        1.2,
    );
    for (i, line) in [
        "22nd · component system · direction A",
        "plex mono · doto · lucide 1.73.0 subset · rev 01",
    ]
    .iter()
    .enumerate()
    {
        text(
            p,
            pos2(RIGHT_END, 38.0 + 16.0 * i as f32),
            Align2::RIGHT_CENTER,
            &cap_text(line),
            mono(10.5),
            c32(COLOR_FAINT),
            1.26,
        );
    }
    hline(p, 75.5, full, c32(COLOR_RULE));
}

/// One sheet row: the variant, its swatch, function text and plate content.
struct Row {
    variant: Variant,
    swatch: Color32,
    name: &'static str,
    functions: [&'static str; 2],
    icon: Icon,
    label: &'static str,
    key: Option<&'static str>,
    busy: &'static str,
}

const ROWS: [Row; 8] = [
    Row {
        variant: Variant::Primary,
        swatch: c32(COLOR_FG),
        name: "primary",
        functions: ["create worktree, add repo,", "add account, log in"],
        icon: Icon::GitBranchPlus,
        label: "create",
        key: Some("↵"),
        busy: "creating…",
    },
    Row {
        variant: Variant::Secondary,
        swatch: c32(COLOR_SURFACE),
        name: "secondary",
        functions: ["cancel, close dialog,", "refresh"],
        icon: Icon::X,
        label: "cancel",
        key: Some("esc"),
        busy: "refreshing…",
    },
    Row {
        variant: Variant::Destructive,
        swatch: c32(COLOR_DESTRUCTIVE),
        name: "destructive",
        functions: ["delete worktree + branch,", "remove account, kill agent"],
        icon: Icon::Trash2,
        label: "delete",
        key: Some("⌘⌫"),
        busy: "stopping…",
    },
    Row {
        variant: Variant::Success,
        swatch: c32(COLOR_RUNNING),
        name: "success",
        functions: ["run agent, resume,", "re-attach session"],
        icon: Icon::Play,
        label: "run",
        key: Some("⌘K"),
        busy: "starting…",
    },
    Row {
        variant: Variant::Warning,
        swatch: c32(COLOR_WAITING),
        name: "warning",
        functions: ["re-share config,", "retry daemon upgrade"],
        icon: Icon::Link2,
        label: "re-share",
        key: None,
        busy: "linking…",
    },
    Row {
        variant: Variant::Ghost,
        swatch: c32(COLOR_DIM),
        name: "ghost",
        functions: ["table rows, tab-bar hints,", "log out, add repo row"],
        icon: Icon::LogOut,
        label: "log out",
        key: None,
        busy: "logging out…",
    },
    Row {
        variant: Variant::GhostDanger,
        swatch: c32(COLOR_DANGER),
        name: "ghost · danger",
        functions: ["remove account row,", "delete from row hover"],
        icon: Icon::UserX,
        label: "remove",
        key: None,
        busy: "removing…",
    },
    Row {
        variant: Variant::IconOnly,
        swatch: c32(COLOR_DIM),
        name: "icon-only",
        functions: ["split right/down, new tab,", "close tab, refresh"],
        icon: Icon::Columns2,
        label: "split right",
        key: None,
        busy: "splitting",
    },
];

/// Column left edges of the buttons table (180, 126, 126, 126, 130, 126, 150).
const COLS: [f32; 8] = [28.0, 208.0, 334.0, 460.0, 586.0, 716.0, 842.0, 992.0];

fn plate(row: &Row, state: PlateState) -> PlateButton<'static> {
    let mut plate = PlateButton::new(row.variant, row.label)
        .icon(row.icon)
        .busy_label(row.busy)
        .force_state(state);
    if let Some(key) = row.key {
        plate = plate.shortcut(key);
    }
    plate
}

fn icon_plate(variant: Variant, icon: Icon, state: PlateState) -> PlateButton<'static> {
    PlateButton::new(variant, icon.name())
        .icon(icon)
        .force_state(state)
}

fn buttons(ui: &mut Ui, p: &Painter) {
    let left = Rangef::new(PAD_X, PAD_X + LEFT_W);
    section(
        p,
        left,
        76.0,
        "01",
        "BUTTONS",
        "variant × state · 26 px · focus = + corner marks",
    );
    let head_y = 116.0;
    for (i, head) in [
        "variant / function",
        "default",
        "hover",
        "pressed",
        "focus",
        "disabled",
        "busy",
    ]
    .iter()
    .enumerate()
    {
        let x = if i == 0 { COLS[0] } else { COLS[i] + 3.0 };
        text(
            p,
            pos2(x, head_y + 13.0),
            Align2::LEFT_CENTER,
            &cap_text(head),
            mono(10.0),
            c32(COLOR_FAINT),
            1.2,
        );
    }
    hline(
        p,
        head_y + 25.5,
        Rangef::new(COLS[0], COLS[7]),
        c32(COLOR_RULE),
    );

    for (r, row) in ROWS.iter().enumerate() {
        let top = head_y + 26.0 + 56.0 * r as f32;
        let cy = top + 28.0;
        // Variant cell: swatch + CAPS name, two faint function lines.
        let name_y = cy - 21.5 + 7.5;
        p.rect_filled(
            Rect::from_min_size(pos2(COLS[0], name_y - 4.0), Vec2::splat(8.0)),
            0.0,
            row.swatch,
        );
        text(
            p,
            pos2(COLS[0] + 14.0, name_y),
            Align2::LEFT_CENTER,
            &cap_text(row.name),
            fonts::strong(11.0),
            c32(COLOR_FG),
            1.1,
        );
        for (i, line) in row.functions.iter().enumerate() {
            text(
                p,
                pos2(COLS[0], cy - 6.5 + 7.0 + 14.0 * i as f32),
                Align2::LEFT_CENTER,
                line,
                mono(10.5),
                c32(COLOR_FAINT),
                0.0,
            );
        }
        for (c, state) in PlateState::ALL.into_iter().enumerate() {
            let x = COLS[c + 1] + 3.0;
            if row.variant == Variant::IconOnly {
                row_at(ui, x, cy, |ui| {
                    ui.spacing_mut().item_spacing.x = 7.5;
                    match state {
                        PlateState::Default => {
                            for icon in [Icon::Columns2, Icon::Rows2, Icon::Plus] {
                                icon_plate(Variant::IconOnly, icon, state).show(ui);
                            }
                        }
                        PlateState::Hover => {
                            icon_plate(Variant::IconOnly, Icon::Columns2, state).show(ui);
                            icon_plate(Variant::IconOnlyDanger, Icon::X, state).show(ui);
                        }
                        _ => {
                            icon_plate(Variant::IconOnly, Icon::Columns2, state).show(ui);
                        }
                    }
                });
            } else {
                row_at(ui, x, cy, |ui| plate(row, state).show(ui));
            }
        }
        hline(
            p,
            top + 55.5,
            Rangef::new(COLS[0], COLS[7]),
            c32(COLOR_RULE_SOFT),
        );
    }
}

fn badges(ui: &mut Ui, p: &Painter) {
    use AgentState::*;
    use BadgeKind::*;
    // Beats the globs: `AgentState::Error` (unreachable in egui: Features::NONE) shares the name.
    use BadgeKind::Error;
    let right = Rangef::new(RIGHT_X, RIGHT_END);
    section(p, right, 76.0, "02", "BADGES", "18 px · colour = meaning");
    let rows: [(&str, &[BadgeKind]); 8] = [
        (
            "agent",
            &[Agent(Run), Agent(Wait), Agent(Idle), Agent(Unknown)],
        ),
        ("changes", &[Dirty(3), Dirty(0), Ahead(2), Behind(1)]),
        ("branch", &[Branch("feat/rate-limit"), Branch("main")]),
        ("account", &[AccountSelected("work"), SignedIn]),
        ("", &[SignedOut, AccountUnknown, System]),
        ("daemon", &[Upgrading, Reconnecting]),
        ("error", &[Error("error"), Error("spawn failed")]),
        (
            "status line",
            &[
                Session("[22nd]"),
                AgentCount(Run, 3),
                AgentCount(Wait, 3),
                AgentCount(Idle, 6),
            ],
        ),
    ];
    for (i, (name, kinds)) in rows.iter().enumerate() {
        let top = 116.0 + 31.0 * i as f32;
        let cy = top + 15.5;
        text(
            p,
            pos2(RIGHT_X, cy),
            Align2::LEFT_CENTER,
            &cap_text(name),
            mono(10.0),
            c32(COLOR_FAINT),
            1.2,
        );
        row_at(ui, RIGHT_X + 96.0, cy, |ui| {
            ui.spacing_mut().item_spacing.x = BADGE_SPACING;
            for kind in kinds.iter() {
                badge(ui, *kind);
            }
        });
        hline(p, top + 30.5, right, c32(COLOR_RULE_SOFT));
    }

    // The rules paragraph.
    let mut job = LayoutJob::default();
    let format = |color| TextFormat {
        font_id: mono(10.5),
        color,
        line_height: Some(16.0),
        ..Default::default()
    };
    job.append(
        "plates.",
        0.0,
        TextFormat {
            font_id: fonts::strong(10.5),
            ..format(c32(COLOR_FG))
        },
    );
    job.append(
        " every button is a solid flat block; colour of the block is the meaning. labels are \
         CAPS 11 px, shortcut sits in a keyed sub-plate. hover lightens, pressed darkens, \
         disabled and busy are hatched (busy keeps its colour under dark stripes). badges are \
         the same plates at 18 px: solid = live fact, hatch = unknown/absent. only one light \
         plate (primary) per surface.",
        0.0,
        format(c32(COLOR_DIM)),
    );
    job.wrap = TextWrapping {
        max_width: RIGHT_END - RIGHT_X,
        ..Default::default()
    };
    let rules_top = 116.0 + 31.0 * 8.0 + 10.0;
    let galley = p.layout_job(job);
    let rules_bottom = rules_top + galley.size().y;
    p.galley(pos2(RIGHT_X, rules_top), galley, c32(COLOR_DIM));

    // 05 anatomy.
    let top = rules_bottom.max(486.0) + 6.0;
    section(p, right, top, "05", "ANATOMY", "rect + 2 galleys");
    let cy = top + 40.0 + 52.0;
    let anchor = pos2(RIGHT_X + 16.0, cy);
    let layer = Area::new(Id::unique("anatomy"))
        .order(Order::Middle)
        .fixed_pos(pos2(anchor.x, cy - 13.0))
        .show(ui.ctx(), |ui| {
            plate(&ROWS[0], PlateState::Focus).show(ui);
        })
        .response
        .layer_id;
    ui.ctx()
        .set_transform_layer(layer, TSTransform::new(anchor.to_vec2() * (1.0 - 1.4), 1.4));
    for (i, line) in [
        "h 26 · pad 9 · gap 7 · icon 13 px",
        "CAPS 11 / 600 / +0.06em",
        "key plate: 1 px rule at 22 % ink",
        "focus: 7 px + crosses, 4 px out",
        "sm: h 22 · pad 8 · CAPS 10.5",
    ]
    .iter()
    .enumerate()
    {
        text(
            p,
            pos2(RIGHT_X + 196.0, cy - 30.0 + 15.0 * i as f32),
            Align2::LEFT_CENTER,
            line,
            mono(10.0),
            c32(COLOR_FAINT),
            0.0,
        );
    }
}

/// What each icon does (sheet-a's icon grid captions).
fn icon_use(icon: Icon) -> &'static str {
    match icon {
        Icon::Plus => "new tab / add",
        Icon::FolderPlus => "add repo",
        Icon::GitBranchPlus => "create worktree",
        Icon::GitBranch => "branch",
        Icon::FolderGit2 => "worktree",
        Icon::Folder => "repo / path",
        Icon::SquareTerminal => "shell tab",
        Icon::Bot => "agent tab",
        Icon::Play => "run agent",
        Icon::Columns2 => "split right",
        Icon::Rows2 => "split down",
        Icon::X => "close / cancel",
        Icon::Trash2 => "delete worktree",
        Icon::CircleStop => "kill terminal",
        Icon::UserRound => "account",
        Icon::UserPlus => "add account",
        Icon::UserX => "remove account",
        Icon::Monitor => "system login",
        Icon::LogIn => "log in",
        Icon::LogOut => "log out",
        Icon::RefreshCw => "refresh",
        Icon::Link2 => "re-share config",
        Icon::TriangleAlert => "warning",
        Icon::Check => "selected / ok",
        Icon::CircleCheck => "signed in",
        Icon::ChevronDown => "expanded",
        Icon::ChevronRight => "collapsed",
        Icon::ChevronUp => "collapse",
        Icon::Search => "filter branches",
        Icon::LoaderCircle => "busy",
        Icon::Unplug => "reconnecting",
        Icon::OctagonX => "error",
        Icon::ArrowUp => "ahead",
        Icon::ArrowDown => "behind",
        Icon::Diff => "file changes",
        Icon::Activity => "agent RUN",
        Icon::BellDot => "agent WAIT",
        Icon::CircleDashed => "agent IDLE",
        Icon::CircleHelp => "unknown",
        Icon::CornerDownLeft => "confirm ↵",
        Icon::Ellipsis => "more",
        Icon::Settings => "settings",
        Icon::PanelLeft => "toggle sidebar",
        Icon::Maximize2 => "maximise pane",
        Icon::Minimize2 => "restore pane",
        Icon::ChevronsUpDown => "picker",
        Icon::Terminal => "terminal",
        Icon::Eye => "view",
        Icon::Command => "command key",
    }
}

fn icons(p: &Painter, top: f32) {
    let full = Rangef::new(PAD_X, RIGHT_END);
    let kb = include_bytes!("../../../design/assets/fonts/lucide-22nd.ttf").len() as f32 / 1024.0;
    section(
        p,
        full,
        top,
        "03",
        "ICONS",
        &format!(
            "lucide-static 1.73.0 · isc · {} glyphs · {kb:.1} kb subset ttf · 14 px / 12 px",
            Icon::ALL.len()
        ),
    );
    let grid_top = top + 40.0;
    let cell_w = (RIGHT_END - PAD_X) / 11.0;
    let rows = Icon::ALL.len().div_ceil(11);
    vline(
        p,
        PAD_X,
        Rangef::new(grid_top, grid_top + 66.0 * rows as f32),
        c32(COLOR_RULE_SOFT),
    );
    for (i, icon) in Icon::ALL.into_iter().enumerate() {
        let x0 = PAD_X + cell_w * (i % 11) as f32;
        let y0 = grid_top + 66.0 * (i / 11) as f32;
        let x1 = x0 + cell_w;
        vline(
            p,
            x1 - 1.0,
            Rangef::new(y0, y0 + 66.0),
            c32(COLOR_RULE_SOFT),
        );
        hline(p, y0 + 65.0, Rangef::new(x0, x1), c32(COLOR_RULE_SOFT));
        let gy = y0 + 8.0 + 10.0;
        let big = text(
            p,
            pos2(x0 + 8.0, gy - 14.0 * ICON_BASELINE),
            Align2::LEFT_CENTER,
            &icon.to_string(),
            fonts::icon(14.0),
            c32(COLOR_FG),
            0.0,
        );
        text(
            p,
            pos2(big.max.x + 10.0, gy - 12.0 * ICON_BASELINE),
            Align2::LEFT_CENTER,
            &icon.to_string(),
            fonts::icon(12.0),
            c32(COLOR_DIM),
            0.0,
        );
        text(
            p,
            pos2(x0 + 8.0, y0 + 32.0 + 6.5),
            Align2::LEFT_CENTER,
            icon.name(),
            mono(10.5),
            c32(COLOR_FG),
            0.0,
        );
        text(
            p,
            pos2(x0 + 8.0, y0 + 45.0 + 6.0),
            Align2::LEFT_CENTER,
            icon_use(icon),
            mono(9.5),
            c32(COLOR_FAINT),
            0.19,
        );
    }
}

fn colours(p: &Painter, top: f32) {
    let full = Rangef::new(PAD_X, RIGHT_END);
    section(
        p,
        full,
        top,
        "04",
        "COLOUR = MEANING",
        "never decorative · one forward action per surface",
    );
    let grid_top = top + 40.0;
    let cell_w = (RIGHT_END - PAD_X) / 6.0;
    vline(
        p,
        PAD_X,
        Rangef::new(grid_top, grid_top + 104.0),
        c32(COLOR_RULE_SOFT),
    );
    let roles: [(Option<Color32>, &str, [&str; 2]); 6] = [
        (
            Some(c32(COLOR_FG)),
            "fg #fafafa",
            ["primary · selected", "the one forward step"],
        ),
        (
            Some(c32(COLOR_SURFACE)),
            "surface #27272a",
            ["secondary · neutral", "idle · counts"],
        ),
        (
            Some(c32(COLOR_DESTRUCTIVE)),
            "destructive #7f1d1d",
            ["loses data or kills", "work · text #f87171"],
        ),
        (
            Some(c32(COLOR_RUNNING)),
            "run #4ade80",
            ["agent running · start", "something live"],
        ),
        (
            Some(c32(COLOR_WAITING)),
            "wait #facc15",
            ["waiting on you · diverged", "· degraded daemon"],
        ),
        (
            None,
            "hatch #1f1f22",
            ["unavailable · unknown", "· disabled · busy"],
        ),
    ];
    for (i, (fill, name, lines)) in roles.iter().enumerate() {
        let x0 = PAD_X + cell_w * i as f32;
        let x1 = x0 + cell_w;
        vline(
            p,
            x1 - 1.0,
            Rangef::new(grid_top, grid_top + 104.0),
            c32(COLOR_RULE_SOFT),
        );
        let chip = Rect::from_min_max(
            pos2(x0 + 10.0, grid_top + 12.0),
            pos2(x1 - 11.0, grid_top + 38.0),
        );
        match fill {
            Some(c) => {
                p.rect_filled(chip, 0.0, *c);
            }
            None => {
                p.rect_filled(chip, 0.0, c32(COLOR_HATCH_BASE));
                hatch_clipped(p, chip);
            }
        }
        text(
            p,
            pos2(x0 + 10.0, grid_top + 46.0 + 10.0),
            Align2::LEFT_CENTER,
            &cap_text(name),
            fonts::strong(10.5),
            c32(COLOR_FG),
            1.05,
        );
        for (j, line) in lines.iter().enumerate() {
            text(
                p,
                pos2(x0 + 10.0, grid_top + 66.0 + 7.0 + 14.0 * j as f32),
                Align2::LEFT_CENTER,
                line,
                mono(10.5),
                c32(COLOR_FAINT),
                0.0,
            );
        }
    }
}
