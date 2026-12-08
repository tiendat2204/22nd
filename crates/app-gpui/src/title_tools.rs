//! The title row's buttons in the sidebar's title cell, as Rex's (G11): after the traffic
//! lights the sidebar toggle (⌘/ or ⌘B), then at the cell's right edge the eye (Activity, ⌘.,
//! with a blue dot while some activity is unseen), ⌘ (the command palette) and `+` (New Tab
//! in the focused pane's directory). Core's `frame::title_tools_rects` places the three; with
//! the sidebar hidden (or a cell too narrow for them) there are none and the bars keep their
//! own buttons. Changes is no longer here: ⌘⇧C and the palette reach it.
//!
//! Look (Rex, measured on its screenshots): glyphs in `dim` with no plate at rest; a round
//! `surface` plate on hover; the eye in Activity mode sits on that plate in `fg`. The glyph
//! sizes come from core's `controls::TITLE_*_GLYPH` (Lucide, so the ink matches Rex's).

use gpui::prelude::FluentBuilder as _;
use gpui::{div, px, AnyElement, InteractiveElement as _, IntoElement as _, MouseButton};
use gpui::{ParentElement as _, SharedString, StatefulInteractiveElement as _, Styled as _};
use twenty2nd_core::commands::{Command, Platform};
use twenty2nd_core::geom::Rect;
use twenty2nd_core::models::controls::{title_cell_tools, TitleTool, TITLE_TOGGLE_GLYPH};
use twenty2nd_core::models::frame::{title_tools_rects, FrameLayout, PLACED_LIGHTS_ROOM};
use twenty2nd_core::models::tabs::{DOT_D, DOT_INSET};
use twenty2nd_design::icons::Icon;
use twenty2nd_design::theme::{t, Theme};
use twenty2nd_design::Rgba;

use crate::color::hsla;
use crate::shell::groups::Layout;
use crate::shell::{place, Act, Intent, Recorder};

/// The buttons the title cell draws this frame (besides the toggle).
#[derive(Debug, Clone, PartialEq)]
pub struct TitleTools {
    /// Eye, ⌘, + (left to right) and where each goes.
    pub tools: [TitleTool; 3],
    pub rects: [Rect; 3],
}

impl TitleTools {
    /// The buttons' span (the title cell's drag areas stop at it).
    pub fn span(&self) -> Rect {
        self.rects[0].union(self.rects[2])
    }
}

/// The buttons for `frame` (macOS only: the title cell is the traffic lights' row), or
/// `None` while the sidebar is hidden or its cell is too narrow. `activity`: Activity mode
/// is on; `unseen`: some activity is unseen (core's `activity_dot`).
pub fn plan(
    frame: &FrameLayout,
    platform: Platform,
    sidebar_hidden: bool,
    activity: bool,
    unseen: bool,
) -> Option<TitleTools> {
    if platform != Platform::Mac || sidebar_hidden {
        return None;
    }
    let rects = title_tools_rects(frame.title_cell, PLACED_LIGHTS_ROOM)?;
    Some(TitleTools {
        tools: title_cell_tools(activity, unseen, platform),
        rects,
    })
}

/// The button name a tool is recorded under (`title-tool-<name>`).
pub fn tool_name(c: Command) -> &'static str {
    match c {
        Command::ToggleActivity => "activity",
        Command::OpenLauncher => "palette",
        Command::NewTab => "new-tab",
        _ => "other",
    }
}

/// What a click on `tool` does: the ⌘ opens the launcher unless it is open already.
fn intent(tool: &TitleTool) -> Intent {
    match tool.command {
        Command::OpenLauncher => Intent::Launcher,
        c => Intent::Run(c),
    }
}

/// The eye / ⌘ / + over the title cell (recorded in `rec` as `title-tool-<name>`).
pub fn render(layout: &Layout, act: &Act, rec: &mut Recorder) -> Vec<AnyElement> {
    let Some(tt) = &layout.title_tools else {
        return Vec::new();
    };
    tt.tools
        .iter()
        .zip(tt.rects)
        .map(|(tool, at)| {
            let name = format!("title-tool-{}", tool_name(tool.command));
            rec.button(&name, at, Some(&tool.tip));
            if tool.on {
                rec.fill(&format!("{name}-on"), at, t().surface);
            }
            button(
                name,
                at,
                tool.icon,
                tool.glyph,
                tool.on,
                tool.dot,
                tool.tip.clone(),
                act,
                intent(tool),
            )
        })
        .collect()
}

/// The sidebar toggle at `at` (recorded as `sidebar-toggle` with `tip`), in the row's look.
pub fn toggle(at: Rect, tip: String, act: &Act, rec: &mut Recorder) -> AnyElement {
    rec.button("sidebar-toggle", at, Some(&tip));
    button(
        "sidebar-toggle".to_owned(),
        at,
        Icon::PanelLeft,
        TITLE_TOGGLE_GLYPH,
        false,
        false,
        tip,
        act,
        Intent::Run(Command::ToggleSidebar),
    )
}

/// One title-row button: a `dim` glyph with no plate at rest, a round `surface` plate on
/// hover, and when `on` that plate at rest with an `fg` glyph; `dot`: the accent dot at the
/// top-right.
#[allow(clippy::too_many_arguments)]
fn button(
    name: String,
    at: Rect,
    glyph: Icon,
    size: f32,
    on: bool,
    dot: bool,
    tip: String,
    act: &Act,
    intent: Intent,
) -> AnyElement {
    let theme = t();
    let act = act.clone();
    let tip: SharedString = tip.into();
    let surface = hsla(theme.surface);
    let ink = if on { theme.fg } else { theme.dim };
    place(at)
        .child(
            div()
                .id(SharedString::from(name.clone()))
                .debug_selector(|| name.clone())
                .size_full()
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .when(on, |d| d.bg(surface))
                .hover(move |s| s.bg(surface))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .on_click(move |_, window, cx| {
                    cx.stop_propagation();
                    act(intent.clone(), window, cx);
                })
                .tooltip(move |_, cx| crate::shell::tip(tip.clone(), cx))
                .child(crate::kit::icon(glyph, size, hsla(ink))),
        )
        .when(dot, |d| {
            d.child(
                div()
                    .absolute()
                    .left(px(at.width() - DOT_INSET - DOT_D / 2.0))
                    .top(px(DOT_INSET - DOT_D / 2.0))
                    .size(px(DOT_D))
                    .rounded_full()
                    .bg(hsla(theme.accent)),
            )
        })
        .into_any_element()
}

/// The glyphs (`dim` at rest, `fg` on) on the title cell (`bg`) and on the round plate
/// (`surface`), and the unseen dot (`accent`) on both. Under Glass the cell's tint is checked
/// by `glass::contrast_pairs`.
pub fn contrast_pairs(theme: &Theme) -> Vec<(&'static str, Rgba, Rgba)> {
    vec![
        ("title tool glyph", theme.dim, theme.bg),
        ("title tool glyph hovered", theme.dim, theme.surface),
        ("title tool glyph on", theme.fg, theme.surface),
    ]
}

/// The unseen dot over the cell and over the eye's plate (a mark, not text: ≥ 3:1).
pub fn dot_pairs(theme: &Theme) -> Vec<(&'static str, Rgba, Rgba)> {
    vec![
        ("title tool dot", theme.accent, theme.bg),
        ("title tool dot on plate", theme.accent, theme.surface),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;
    use twenty2nd_design::theme::{contrast, dark, light};

    #[test]
    fn title_tools_pairs_meet_4_5() {
        for theme in [dark(), light()] {
            let pairs = contrast_pairs(theme);
            assert!(!pairs.is_empty(), "the glyphs have their pairs");
            for (name, fg, bg) in pairs {
                let c = contrast(fg, bg);
                assert!(c >= 4.5, "{} {name}: {c:.2}", theme.name);
            }
        }
    }

    #[test]
    fn title_tools_dot_is_visible() {
        for theme in [dark(), light()] {
            for (name, fg, bg) in dot_pairs(theme) {
                let c = contrast(fg, bg);
                assert!(c >= 3.0, "{} {name}: {c:.2}", theme.name);
            }
        }
    }

    #[test]
    fn names_and_intents() {
        let tools = title_cell_tools(false, false, Platform::Mac);
        let names: Vec<_> = tools.iter().map(|t| tool_name(t.command)).collect();
        assert_eq!(names, ["activity", "palette", "new-tab"]);
        assert!(matches!(
            intent(&tools[0]),
            Intent::Run(Command::ToggleActivity)
        ));
        assert!(matches!(intent(&tools[1]), Intent::Launcher));
        assert!(matches!(intent(&tools[2]), Intent::Run(Command::NewTab)));
    }
}
