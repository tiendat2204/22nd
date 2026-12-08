//! The dialog band (egui's `band.rs` + `dialog_ui`): one band docked at the bottom of the main
//! column over a scrim that dims the whole window and takes its clicks. A 2 pt top rule in the
//! tone's colour (fg; destructive red), a label column (kind, Doto title, caption) and the body:
//! lines, fields, then the foot (a faint hint and the buttons, right-aligned).
//!
//! The band draws [`Dialog`] (core's) and reports [`BandIntent`]s; the shell turns them into
//! [`DialogOutcome`]s for `core.apply_dialog_outcome`. Keys, in the `Band` context: Esc cancels
//! (not while a job runs), Enter acts (Submit, close, or the focused delete button), Tab moves
//! between Cancel and the action. The text fields are kit [`TextField`]s ([`BandFields`]):
//! they take Esc and Enter themselves and the shell routes their events the same way. While
//! the band is open the `Workspace` shortcuts are held (the shell's `shortcut`), the terminals
//! lose the keyboard, and only Quit (global) still acts.
//!
//! Colour carries meaning only (decision 11): the destructive rule and kind label, the error
//! and warning lines; everything else is fg / dim / faint on `card`.

pub mod add_repo;
pub mod close;
pub mod delete;
pub mod new_worktree;
pub mod open_link;

use std::rc::Rc;

use gpui::prelude::FluentBuilder as _;
use gpui::{
    actions, div, px, AnyElement, App, AppContext as _, Context, Entity, FocusHandle, Hsla,
    InteractiveElement as _, IntoElement, KeyBinding, MouseButton, ParentElement as _,
    SharedString, StatefulInteractiveElement as _, Styled as _, Subscription, Window,
};
use twenty2nd_core::geom::Rect;
use twenty2nd_core::models::controls::{spec, Action, Variant};
use twenty2nd_core::workspace::dialogs_flow::{Dialog, DialogOutcome};
use twenty2nd_design::fonts::{cap_text, chrome_size, ui_text_size};
use twenty2nd_design::icons::Icon;
use twenty2nd_design::theme::{t, Theme};
use twenty2nd_design::tokens::{
    COLOR_DESTRUCTIVE, COLOR_DESTRUCTIVE_FG, COLOR_SCRIM, FONT_BODY_SIZE, FONT_CAP_SIZE,
};
use twenty2nd_design::Rgba;

use crate::color::hsla;
use crate::fonts::{DOTO, MONO};
use crate::kit::icon;
use crate::kit::radius::{around, RADIUS_SM};
use crate::kit::text_field::{FieldEvent, TextField};
use crate::shell::Shell;

actions!(band, [Cancel, Confirm, FocusNext, FocusPrev]);

/// The band's key context.
pub const CONTEXT: &str = "Band";
/// The label column's width.
pub const LABEL_W: f32 = 200.0;
/// The coloured top rule.
pub const TOP_RULE: f32 = 2.0;
/// The focus ring's gap around a button, its border, and its radius (concentric with the
/// button's across the gap and the border).
pub const RING_PAD: f32 = 2.0;
pub const RING_BORDER: f32 = 1.0;
pub const RING_RADIUS: f32 = around(RADIUS_SM, RING_PAD + RING_BORDER);

/// The Doto title in the label column.
const TITLE_SIZE: f32 = 22.0;
/// A field is never wider than this.
const FIELD_MAX_W: f32 = 560.0;

pub fn bind_keys(cx: &mut App) {
    let c = Some(CONTEXT);
    cx.bind_keys([
        KeyBinding::new("escape", Cancel, c),
        KeyBinding::new("enter", Confirm, c),
        KeyBinding::new("tab", FocusNext, c),
        KeyBinding::new("shift-tab", FocusPrev, c),
    ]);
}

/// Which dialog a band is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    AddRepo,
    NewWorktree,
    Delete,
    Close,
    /// G3: ⌘-click on a `file://` or `mailto:` link asks first.
    OpenLink,
}

impl Kind {
    pub fn of(d: &Dialog) -> Kind {
        match d {
            Dialog::AddRepo { .. } => Kind::AddRepo,
            Dialog::NewWorktree { .. } => Kind::NewWorktree,
            Dialog::Delete { .. } => Kind::Delete,
            Dialog::Close { .. } => Kind::Close,
            Dialog::OpenLink { .. } => Kind::OpenLink,
        }
    }
}

/// A text field of the band.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    /// Add repo: the path (`~` expands to the home directory).
    Path,
    /// New worktree: the branch name, its base, and the existing-branch filter.
    Name,
    Base,
    Filter,
}

/// What the user did on the band.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BandIntent {
    /// A button.
    Outcome(DialogOutcome),
    /// New worktree: new branch (`false`) or an existing one.
    Existing(bool),
    /// New worktree: an existing branch was picked.
    Branch(String),
    /// Esc: cancel unless a job runs.
    Escape,
    /// Enter (outside a field).
    Enter,
    /// Tab (in a field too): the next stop of the band's focus ring ([`ring`]).
    FocusNext,
    /// Shift-Tab: the previous stop.
    FocusPrev,
}

/// A place the keyboard can be on the band.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stop {
    Field(Field),
    Cancel,
    Action,
}

/// The band's focus ring, in Tab order: its fields, then Cancel and the action, each of the
/// two only while it is enabled (a disabled plate takes no keyboard).
pub fn ring(d: &Dialog, theme: &Theme) -> Vec<Stop> {
    ring_of(d, &body(d, theme))
}

/// [`ring`] for the band `b` shows: Cancel needs `cancellable`; the action needs its foot
/// enabled and not busy.
fn ring_of(d: &Dialog, b: &Body) -> Vec<Stop> {
    let mut out = match d {
        Dialog::AddRepo { .. } => vec![Stop::Field(Field::Path)],
        Dialog::NewWorktree {
            existing: false, ..
        } => {
            vec![Stop::Field(Field::Name), Stop::Field(Field::Base)]
        }
        Dialog::NewWorktree { existing: true, .. } => vec![Stop::Field(Field::Filter)],
        Dialog::Delete { .. } | Dialog::Close { .. } | Dialog::OpenLink { .. } => Vec::new(),
    };
    if b.cancellable {
        out.push(Stop::Cancel);
    }
    if b.foot.enabled && b.foot.busy.is_none() {
        out.push(Stop::Action);
    }
    out
}

/// The stop after (`back`: before) `current` on `ring`; from outside the ring, its first
/// (`back`: last) stop; none when the ring is empty.
pub fn walk(ring: &[Stop], current: Option<Stop>, back: bool) -> Option<Stop> {
    let n = ring.len();
    if n == 0 {
        return None;
    }
    Some(
        match current.and_then(|c| ring.iter().position(|s| *s == c)) {
            Some(i) if back => ring[(i + n - 1) % n],
            Some(i) => ring[(i + 1) % n],
            None if back => ring[n - 1],
            None => ring[0],
        },
    )
}

/// Which dialog the band's fields belong to: its kind and its target (the repo, the
/// worktree, the panes asked about), so a replacement of the same kind starts fresh.
pub fn identity(d: &Dialog) -> (Kind, String) {
    let target = match d {
        Dialog::AddRepo { .. } => String::new(),
        Dialog::NewWorktree { repo, .. } => repo.display().to_string(),
        Dialog::Delete { worktree, .. } => worktree.display().to_string(),
        Dialog::Close { panes, tab, .. } => format!("{panes:?} {tab}"),
        Dialog::OpenLink { url } => url.clone(),
    };
    (Kind::of(d), target)
}

pub type OnBand = Rc<dyn Fn(BandIntent, &mut Window, &mut App)>;

/// The tone of the band's main action.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    /// A step forward (create, add): fg rule.
    Primary,
    /// Loses data or stops work: red rule, red kind label, focus starts on Cancel.
    Destructive,
}

/// The band's label column.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BandSpec {
    pub tone: Tone,
    pub icon: Icon,
    /// The kind word over the title (`destructive`, `create`).
    pub kind: &'static str,
    /// The Doto title (`DELETE`).
    pub title: &'static str,
    /// The caption under the title (`worktree + branch`).
    pub caption: String,
}

/// egui's specs, per dialog.
pub fn spec_of(d: &Dialog) -> BandSpec {
    let (tone, icon, kind, title, caption) = match d {
        Dialog::AddRepo { .. } => (
            Tone::Primary,
            Icon::FolderPlus,
            "add",
            "add repo",
            "git repo or folder".to_owned(),
        ),
        Dialog::NewWorktree { repo_name, .. } => (
            Tone::Primary,
            Icon::GitBranchPlus,
            "create",
            "worktree",
            format!("in {repo_name}"),
        ),
        Dialog::Delete { .. } => (
            Tone::Destructive,
            Icon::Trash2,
            "destructive",
            "delete",
            "worktree + branch".to_owned(),
        ),
        Dialog::Close { tab, .. } => (
            Tone::Destructive,
            Icon::CircleStop,
            "destructive",
            "close",
            if *tab { "tab" } else { "pane" }.to_owned(),
        ),
        Dialog::OpenLink { .. } => (
            Tone::Primary,
            Icon::Link2,
            "open",
            "open link",
            "in another app".to_owned(),
        ),
    };
    BandSpec {
        tone,
        icon,
        kind,
        title,
        caption,
    }
}

/// The top rule's and the kind label's colours.
pub fn tone_colors(tone: Tone, theme: &Theme) -> (Rgba, Rgba) {
    match tone {
        Tone::Primary => (theme.fg, theme.fg),
        Tone::Destructive => (COLOR_DESTRUCTIVE, theme.error),
    }
}

/// One body line: an icon in its colour, then the text in its colour.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub icon: Icon,
    pub icon_color: Rgba,
    pub text: String,
    pub color: Rgba,
}

impl Line {
    pub fn new(icon: Icon, icon_color: Rgba, text: impl Into<String>, color: Rgba) -> Line {
        Line {
            icon,
            icon_color,
            text: text.into(),
            color,
        }
    }

    /// An error or warning line (`waiting`, as egui's `error_line`).
    pub fn warn(text: impl Into<String>, theme: &Theme) -> Line {
        Line::new(Icon::TriangleAlert, theme.waiting, text, theme.waiting)
    }
}

/// The foot's action button, as it shows this frame.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Foot {
    pub hint: &'static str,
    pub action: Action,
    /// A label other than the action's own.
    pub label: Option<String>,
    /// The key hint on the plate (`↵`).
    pub key: Option<&'static str>,
    pub enabled: bool,
    /// The busy label (`adding…`): the plate shows it and takes no clicks.
    pub busy: Option<&'static str>,
    /// What the action button asks for.
    pub outcome: DialogOutcome,
}

/// Everything the band shows besides its fields (also the pump's fingerprint of it).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Body {
    pub kind: Kind,
    /// Lines over the fields (add repo's prompt).
    pub head: Vec<Line>,
    /// Lines under the fields.
    pub lines: Vec<Line>,
    pub foot: Foot,
    /// New worktree: the existing-branch mode and its rows (name, selected).
    pub existing: Option<bool>,
    pub branches: Vec<(String, bool)>,
    /// Esc cancels (no job runs).
    pub cancellable: bool,
}

/// What `d` shows.
pub fn body(d: &Dialog, theme: &Theme) -> Body {
    match d {
        Dialog::AddRepo { .. } => add_repo::body(d, theme),
        Dialog::NewWorktree { .. } => new_worktree::body(d, theme),
        Dialog::Delete { .. } => delete::body(d, theme),
        Dialog::Close { .. } => close::body(d, theme),
        Dialog::OpenLink { .. } => open_link::body(d, theme),
    }
}

/// What Enter (outside a field) asks for, with Cancel focused (`on_cancel`) or not.
pub fn enter_outcome(d: &Dialog, on_cancel: bool, theme: &Theme) -> Option<DialogOutcome> {
    let b = body(d, theme);
    if on_cancel {
        return b.cancellable.then_some(DialogOutcome::Cancel);
    }
    b.foot.enabled.then_some(b.foot.outcome)
}

/// What Esc asks for.
pub fn escape_outcome(d: &Dialog) -> Option<DialogOutcome> {
    (!d.busy()).then_some(DialogOutcome::Cancel)
}

/// The band's text fields and focus targets, kept while one dialog stays open.
pub struct BandFields {
    kind: Option<(Kind, String)>,
    pub path: Option<Entity<TextField>>,
    pub name: Option<Entity<TextField>>,
    pub base: Option<Entity<TextField>>,
    pub filter: Option<Entity<TextField>>,
    /// The band itself (the close band: Enter stops and closes).
    pub root: FocusHandle,
    pub cancel: FocusHandle,
    pub action: FocusHandle,
    subs: Vec<Subscription>,
}

impl BandFields {
    pub fn new(cx: &mut App) -> BandFields {
        BandFields {
            kind: None,
            path: None,
            name: None,
            base: None,
            filter: None,
            root: cx.focus_handle(),
            cancel: cx.focus_handle(),
            action: cx.focus_handle(),
            subs: Vec::new(),
        }
    }

    /// The dialog the fields are for.
    pub fn kind(&self) -> Option<Kind> {
        self.kind.as_ref().map(|(k, _)| *k)
    }

    /// The focus handle of `stop` (a field the dialog does not have: none).
    pub fn handle(&self, stop: Stop, cx: &App) -> Option<FocusHandle> {
        match stop {
            Stop::Field(f) => self.field(f).map(|e| e.read(cx).focus_handle()),
            Stop::Cancel => Some(self.cancel.clone()),
            Stop::Action => Some(self.action.clone()),
        }
    }

    /// The stop of `ring` holding the keyboard.
    pub fn focused(&self, ring: &[Stop], window: &Window, cx: &App) -> Option<Stop> {
        ring.iter()
            .copied()
            .find(|s| self.handle(*s, cx).is_some_and(|h| h.is_focused(window)))
    }

    pub fn field(&self, f: Field) -> Option<&Entity<TextField>> {
        match f {
            Field::Path => self.path.as_ref(),
            Field::Name => self.name.as_ref(),
            Field::Base => self.base.as_ref(),
            Field::Filter => self.filter.as_ref(),
        }
    }
}

/// What a new band's fields start with: Add repo's path (a folder the picker could not add
/// comes back here with its error) and the home directory its placeholder shows.
#[derive(Debug, Clone, Default)]
pub struct Seed {
    pub path: String,
    pub home: Option<std::path::PathBuf>,
}

/// Add repo's placeholder: a path under the real home directory (`~` is shorthand for it).
pub fn path_placeholder(home: Option<&std::path::Path>) -> String {
    match home {
        Some(h) => format!(
            "{}/code/project",
            h.display().to_string().trim_end_matches('/')
        ),
        None => "~/code/project".to_owned(),
    }
}

/// Make the fields for the dialog showing (`ident`: [`identity`]), once per dialog, and give it the keyboard:
/// the first field, Cancel on a destructive delete, the band itself on a close. `None`: the
/// fields go (the keyboard goes back to the panes through the shell's focus sync).
pub fn sync(
    fields: &mut BandFields,
    ident: Option<(Kind, String)>,
    seed: Seed,
    window: &mut Window,
    cx: &mut Context<Shell>,
) {
    if fields.kind == ident {
        return;
    }
    let kind = ident.as_ref().map(|(k, _)| *k);
    fields.kind = ident;
    fields.subs.clear();
    fields.path = None;
    fields.name = None;
    fields.base = None;
    fields.filter = None;
    let Some(kind) = kind else {
        return;
    };
    let make = |f: Field, placeholder: &str, cx: &mut Context<Shell>| {
        let field = cx.new(|cx| TextField::new(cx, placeholder));
        let sub = cx.subscribe_in(
            &field,
            window,
            move |shell: &mut Shell, _, ev, window, cx| shell.band_field(f, ev, window, cx),
        );
        (field, sub)
    };
    let first = match kind {
        Kind::AddRepo => {
            let (f, s) = make(Field::Path, &path_placeholder(seed.home.as_deref()), cx);
            if !seed.path.is_empty() {
                f.update(cx, |f, cx| f.set_text(&seed.path, cx));
            }
            fields.subs.push(s);
            fields.path = Some(f.clone());
            Some(f)
        }
        Kind::NewWorktree => {
            let mut first = None;
            for (which, placeholder) in [
                (Field::Name, "branch name"),
                (Field::Base, "base (empty = HEAD)"),
                (Field::Filter, "filter branches"),
            ] {
                let (f, s) = make(which, placeholder, cx);
                fields.subs.push(s);
                match which {
                    Field::Name => {
                        first = Some(f.clone());
                        fields.name = Some(f);
                    }
                    Field::Base => fields.base = Some(f),
                    _ => fields.filter = Some(f),
                }
            }
            first
        }
        Kind::Delete | Kind::Close | Kind::OpenLink => None,
    };
    let handle = match (kind, first) {
        (_, Some(f)) => f.read(cx).focus_handle(),
        (Kind::Delete, None) => fields.cancel.clone(),
        _ => fields.root.clone(),
    };
    window.focus(&handle, cx);
}

/// A field event's meaning for the dialog (text changes are written by the shell).
pub fn field_outcome(d: &Dialog, ev: &FieldEvent, theme: &Theme) -> Option<DialogOutcome> {
    match ev {
        FieldEvent::Submitted { .. } => {
            let b = body(d, theme);
            b.foot.enabled.then_some(b.foot.outcome)
        }
        FieldEvent::Escaped => escape_outcome(d),
        FieldEvent::Changed(_) | FieldEvent::Nav(_) => None,
    }
}

/// Write a field's text into the dialog.
pub fn write_field(d: &mut Dialog, f: Field, text: &str) {
    match (d, f) {
        (Dialog::AddRepo { input, .. }, Field::Path) => *input = text.to_owned(),
        (Dialog::NewWorktree { name, .. }, Field::Name) => *name = text.to_owned(),
        (Dialog::NewWorktree { base, .. }, Field::Base) => *base = text.to_owned(),
        (Dialog::NewWorktree { filter, .. }, Field::Filter) => *filter = text.to_owned(),
        _ => {}
    }
}

/// The band over `screen`, docked at the bottom of `area` (the main column), with the scrim
/// over everything else.
pub fn band(
    d: &Dialog,
    fields: &BandFields,
    area: Rect,
    screen: Rect,
    on: OnBand,
    window: &Window,
) -> AnyElement {
    let theme = t();
    let spec = spec_of(d);
    let b = body(d, theme);
    let (rule, kind_color) = tone_colors(spec.tone, theme);
    let caps = px(chrome_size(FONT_CAP_SIZE, ui_text_size()));
    let label = div()
        .flex_none()
        .w(px(LABEL_W.min(area.width())))
        .border_r_1()
        .border_color(hsla(theme.rule))
        .pl(px(16.))
        .pt(px(14.))
        .pb(px(14.))
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(icon(spec.icon, 13.0, hsla(kind_color)))
                .child(
                    div()
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_size(caps)
                        .text_color(hsla(kind_color))
                        .child(cap_text(spec.kind)),
                ),
        )
        .child(
            div()
                .font_family(DOTO)
                .font_weight(gpui::FontWeight::BLACK)
                .text_size(px(TITLE_SIZE))
                .text_color(hsla(theme.fg))
                .child(cap_text(spec.title)),
        )
        .child(
            div()
                .text_size(caps)
                .text_color(hsla(theme.dim))
                .child(cap_text(&spec.caption)),
        );
    let mut content = div()
        .flex_1()
        .min_w_0()
        .px(px(20.))
        .pt(px(12.))
        .pb(px(16.))
        .flex()
        .flex_col()
        .gap(px(6.))
        .text_size(px(chrome_size(FONT_BODY_SIZE, ui_text_size())));
    for l in &b.head {
        content = content.child(line(l));
    }
    content = match b.kind {
        Kind::AddRepo => content.children(fields.path.clone().map(field_row)),
        Kind::NewWorktree => new_worktree::fields(content, &b, fields, &on, theme),
        Kind::Delete | Kind::Close | Kind::OpenLink => content,
    };
    for l in &b.lines {
        content = content.child(line(l));
    }
    content = content.child(foot(&b, fields, &on, window, theme));
    let esc = on.clone();
    let enter = on.clone();
    let tab = on.clone();
    let back = on.clone();
    let panel = div()
        .id("band")
        .debug_selector(|| "band".to_owned())
        .key_context(CONTEXT)
        .track_focus(&fields.root)
        .on_action(move |_: &Cancel, window, cx| esc(BandIntent::Escape, window, cx))
        .on_action(move |_: &Confirm, window, cx| enter(BandIntent::Enter, window, cx))
        .on_action(move |_: &FocusNext, window, cx| tab(BandIntent::FocusNext, window, cx))
        .on_action(move |_: &FocusPrev, window, cx| back(BandIntent::FocusPrev, window, cx))
        .absolute()
        .left(px(area.min.x))
        .w(px(area.width().max(0.0)))
        .bottom(px((screen.max.y - area.max.y).max(0.0)))
        .max_h(px(area.height().max(0.0)))
        .occlude()
        .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        .bg(hsla(theme.card))
        .border_b_1()
        .border_color(hsla(theme.rule))
        .font_family(MONO)
        .text_color(hsla(theme.fg))
        .flex()
        .flex_col()
        .child(div().h(px(TOP_RULE)).w_full().bg(hsla(rule)))
        .child(div().flex().flex_row().child(label).child(content));
    // The scrim dims the window and takes its clicks (the band and the popovers draw above).
    div()
        .absolute()
        .size_full()
        .child(
            div()
                .id("band-scrim")
                .absolute()
                .size_full()
                .occlude()
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .bg(hsla(COLOR_SCRIM)),
        )
        .child(panel)
        .into_any_element()
}

/// One body line.
pub fn line(l: &Line) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(px(8.))
        .child(icon(l.icon, 13.0, hsla(l.icon_color)))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_color(hsla(l.color))
                .child(SharedString::from(l.text.clone())),
        )
        .into_any_element()
}

/// A full-width frameless field (hairline underline), at most `FIELD_MAX_W` wide.
pub fn field_row(field: Entity<TextField>) -> AnyElement {
    div()
        .w_full()
        .max_w(px(FIELD_MAX_W))
        .py(px(3.))
        .border_b_1()
        .border_color(hsla(t().rule))
        .flex()
        .child(field)
        .into_any_element()
}

/// A plate's fill, label and hover fill: decision 11 keeps the variant colours (the one
/// primary step is fg, a destructive step red, the rest neutral).
pub fn plate_colors(variant: Variant, enabled: bool, theme: &Theme) -> (Rgba, Rgba, Rgba) {
    if !enabled {
        return (theme.surface, theme.dim, theme.surface);
    }
    match variant {
        Variant::Primary => (theme.fg, theme.ink_on(theme.fg), theme.primary_hover),
        Variant::Destructive => (
            COLOR_DESTRUCTIVE,
            COLOR_DESTRUCTIVE_FG,
            twenty2nd_design::tokens::COLOR_DESTRUCTIVE_HOVER,
        ),
        _ => (theme.surface, theme.fg, theme.secondary_hover),
    }
}

/// A plate button, ringed while it has the keyboard focus.
#[allow(clippy::too_many_arguments, reason = "one plate's whole look")]
pub fn plate(
    name: &'static str,
    action: Action,
    label: Option<&str>,
    key: Option<&str>,
    enabled: bool,
    focus: &FocusHandle,
    window: &Window,
    on_click: impl Fn(&mut Window, &mut App) + 'static,
) -> AnyElement {
    let theme = t();
    let (variant, glyph, own) = spec(action);
    let (fill, ink, hover) = plate_colors(variant, enabled, theme);
    let text = label.unwrap_or(own).to_owned();
    let focused = focus.is_focused(window);
    let ring: Hsla = if focused {
        hsla(theme.fg)
    } else {
        gpui::transparent_black()
    };
    let mut p = div()
        .id(name)
        .debug_selector(move || name.to_owned())
        .h(px(28.))
        .px(px(12.))
        .rounded(px(RADIUS_SM))
        .flex()
        .items_center()
        .gap(px(8.))
        .bg(hsla(fill))
        .text_color(hsla(ink))
        .child(icon(glyph, 13.0, hsla(ink)))
        .child(SharedString::from(text))
        .when_some(key.map(str::to_owned), |d, k| {
            d.child(div().pl(px(8.)).text_color(hsla(ink)).child(k))
        });
    if enabled {
        let hover = hsla(hover);
        p = p
            .cursor_pointer()
            .hover(move |s| s.bg(hover))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .on_click(move |_, window, cx| on_click(window, cx));
    }
    div()
        .track_focus(focus)
        .p(px(RING_PAD))
        .rounded(px(RING_RADIUS))
        .border_1()
        .border_color(ring)
        .child(p)
        .into_any_element()
}

/// The foot: the hint on the left, Cancel and the action on the right.
fn foot(b: &Body, fields: &BandFields, on: &OnBand, window: &Window, theme: &Theme) -> AnyElement {
    let f = &b.foot;
    let cancel = {
        let on = on.clone();
        plate(
            "band-cancel",
            Action::Cancel,
            None,
            Some("esc"),
            b.cancellable,
            &fields.cancel,
            window,
            move |window, cx| on(BandIntent::Outcome(DialogOutcome::Cancel), window, cx),
        )
    };
    let act = {
        let on = on.clone();
        let outcome = f.outcome.clone();
        let label = f.busy.map(str::to_owned).or_else(|| f.label.clone());
        plate(
            "band-action",
            f.action,
            label.as_deref(),
            f.key,
            f.enabled && f.busy.is_none(),
            &fields.action,
            window,
            move |window, cx| on(BandIntent::Outcome(outcome.clone()), window, cx),
        )
    };
    div()
        .mt(px(6.))
        .flex()
        .items_center()
        .gap(px(14.))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .text_size(px(11.))
                .text_color(hsla(theme.faint))
                .child(f.hint),
        )
        .child(cancel)
        .child(act)
        .into_any_element()
}

/// The band's text/background pairs for `palette::contrast_pairs`.
pub fn contrast_pairs(theme: &Theme) -> Vec<(&'static str, Rgba, Rgba)> {
    let mut out = vec![
        ("band title", theme.fg, theme.card),
        ("band kind", theme.fg, theme.card),
        ("band kind destructive", theme.error, theme.card),
        ("band caption", theme.dim, theme.card),
        ("band line", theme.dim, theme.card),
        ("band line strong", theme.fg, theme.card),
        ("band hint", theme.faint, theme.card),
        ("band warning", theme.waiting, theme.card),
        ("band error line", theme.error, theme.card),
        ("band branch row", theme.dim, theme.card),
        ("band branch row hovered", theme.dim, theme.surface),
        ("band branch row selected", theme.fg, theme.selection),
    ];
    for (name, variant) in [
        ("band primary plate", Variant::Primary),
        ("band secondary plate", Variant::Secondary),
        ("band destructive plate", Variant::Destructive),
        ("band toggle plate", Variant::Ghost),
    ] {
        let (fill, ink, _) = plate_colors(variant, true, theme);
        out.push((name, ink, fill));
    }
    let (fill, ink, _) = plate_colors(Variant::Primary, false, theme);
    out.push(("band disabled plate", ink, fill));
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use twenty2nd_design::theme::dark;

    #[test]
    fn destructive_band_is_red_and_primary_is_fg() {
        let th = dark();
        assert_eq!(
            tone_colors(Tone::Destructive, th),
            (COLOR_DESTRUCTIVE, th.error)
        );
        assert_eq!(tone_colors(Tone::Primary, th), (th.fg, th.fg));
    }

    #[test]
    fn the_ring_walks_both_ways_and_wraps() {
        let r = [
            Stop::Field(Field::Name),
            Stop::Field(Field::Base),
            Stop::Cancel,
            Stop::Action,
        ];
        let f = |c, back| walk(&r, c, back);
        assert_eq!(
            f(Some(Stop::Field(Field::Name)), false),
            Some(Stop::Field(Field::Base))
        );
        assert_eq!(f(Some(Stop::Action), false), Some(Stop::Field(Field::Name)));
        assert_eq!(f(Some(Stop::Field(Field::Name)), true), Some(Stop::Action));
        assert_eq!(f(None, false), Some(Stop::Field(Field::Name)));
        assert_eq!(f(None, true), Some(Stop::Action));
        assert_eq!(walk(&[], None, false), None);
    }

    fn add_repo(input: &str) -> Dialog {
        Dialog::AddRepo {
            fresh: true,
            input: input.to_owned(),
            error: None,
            busy: None,
        }
    }

    #[test]
    fn the_ring_skips_disabled_stops() {
        let th = dark();
        // Nothing typed: the action is disabled, so Tab never lands on it.
        assert_eq!(
            ring(&add_repo(""), th),
            [Stop::Field(Field::Path), Stop::Cancel]
        );
        assert_eq!(
            ring(&add_repo("~/x"), th),
            [Stop::Field(Field::Path), Stop::Cancel, Stop::Action]
        );
        let d = add_repo("~/x");
        // A running job: no Cancel, no action; only the field.
        let mut b = body(&d, th);
        b.cancellable = false;
        b.foot.busy = Some("adding…");
        assert_eq!(ring_of(&d, &b), [Stop::Field(Field::Path)]);
        // Busy alone drops the action; not cancellable alone drops Cancel.
        let mut b = body(&d, th);
        b.foot.busy = Some("adding…");
        assert_eq!(ring_of(&d, &b), [Stop::Field(Field::Path), Stop::Cancel]);
        let mut b = body(&d, th);
        b.cancellable = false;
        assert_eq!(ring_of(&d, &b), [Stop::Field(Field::Path), Stop::Action]);
    }

    #[test]
    fn a_close_band_for_other_panes_is_another_dialog() {
        use twenty2nd_core::workspace::panes::PaneId;
        let close = |p: u64| Dialog::Close {
            panes: vec![PaneId(p)],
            tab: true,
            epoch: Some(1),
            agents: 1,
            undo_secs: 0,
        };
        assert_eq!(identity(&close(1)), identity(&close(1)));
        assert_ne!(identity(&close(1)), identity(&close(2)));
    }

    #[test]
    fn an_open_link_band_asks_with_the_url_and_enter_opens() {
        let th = dark();
        let d = Dialog::OpenLink {
            url: "file:///tmp/a.txt".to_owned(),
        };
        assert_eq!(Kind::of(&d), Kind::OpenLink);
        let b = body(&d, th);
        assert_eq!(b.lines.len(), 1);
        assert_eq!(b.lines[0].text, "Open /tmp/a.txt in its app?");
        assert_eq!(b.foot.outcome, DialogOutcome::OpenLinkConfirmed);
        assert_eq!(
            enter_outcome(&d, false, th),
            Some(DialogOutcome::OpenLinkConfirmed)
        );
        assert_eq!(enter_outcome(&d, true, th), Some(DialogOutcome::Cancel));
        assert_eq!(escape_outcome(&d), Some(DialogOutcome::Cancel));
        assert_eq!(ring(&d, th), [Stop::Cancel, Stop::Action]);
        assert_eq!(spec_of(&d).tone, Tone::Primary);
        let other = Dialog::OpenLink {
            url: "mailto:a@b.c".to_owned(),
        };
        assert_ne!(identity(&d), identity(&other));
    }

    #[test]
    fn write_field_fills_only_its_own_dialog() {
        let mut d = Dialog::AddRepo {
            fresh: true,
            input: String::new(),
            error: None,
            busy: None,
        };
        write_field(&mut d, Field::Path, "~/x");
        write_field(&mut d, Field::Name, "nope");
        assert!(matches!(&d, Dialog::AddRepo { input, .. } if input == "~/x"));
    }
}
