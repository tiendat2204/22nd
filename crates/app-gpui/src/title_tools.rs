//! The eye / ⌘ / + plates at the right edge of the sidebar's title cell, as Rex's (G8), placed
//! by core's `frame::title_tools_rects` (U1); while they show, the tab bar and the title strip
//! lose their eye and ⌘ (the bars keep their own `+` and close-group). With the sidebar hidden
//! (or a cell too narrow for them) there are none and the bars keep today's buttons.

use gpui::AnyElement;
use twenty2nd_core::commands::{Command, Platform};
use twenty2nd_core::geom::Rect;
use twenty2nd_core::models::controls::{title_cell_tools, Tool};
use twenty2nd_core::models::frame::{title_tools_rects, FrameLayout, PLACED_LIGHTS_ROOM};
use twenty2nd_core::models::tabs::TabAction;
use twenty2nd_core::workspace::groups::GroupId;
use twenty2nd_design::theme::Theme;
use twenty2nd_design::Rgba;

use crate::shell::groups::Layout;
use crate::shell::tab_bar::{tool_button, tool_name};
use crate::shell::{Act, Intent, Recorder};

/// The plates the title cell draws this frame.
#[derive(Debug, Clone, PartialEq)]
pub struct TitleTools {
    /// Eye, ⌘, + (left to right) and where each goes.
    pub tools: [Tool; 3],
    pub rects: [Rect; 3],
    /// The group the `+` opens its launcher in (the focused one).
    pub group: GroupId,
}

impl TitleTools {
    /// The plates' span (the title cell's drag areas stop at it).
    pub fn span(&self) -> Rect {
        self.rects[0].union(self.rects[2])
    }
}

/// The plates for `frame` (macOS only: the title cell is the traffic lights' row), or `None`
/// while the sidebar is hidden or its cell is too narrow (the bars keep their eye and ⌘).
pub fn plan(
    frame: &FrameLayout,
    platform: Platform,
    sidebar_hidden: bool,
    changes_dot: bool,
    group: GroupId,
) -> Option<TitleTools> {
    if platform != Platform::Mac || sidebar_hidden {
        return None;
    }
    let rects = title_tools_rects(frame.title_cell, PLACED_LIGHTS_ROOM)?;
    Some(TitleTools {
        tools: title_cell_tools(changes_dot, platform),
        rects,
        group,
    })
}

/// The plates over the title cell (their buttons recorded in `rec` as `title-tool-<name>`).
pub fn render(layout: &Layout, act: &Act, rec: &mut Recorder) -> Vec<AnyElement> {
    let Some(tt) = &layout.title_tools else {
        return Vec::new();
    };
    tt.tools
        .iter()
        .zip(tt.rects)
        .map(|(tool, at)| {
            let intent = match tool.action {
                TabAction::Changes => Intent::Run(Command::ToggleChanges),
                TabAction::Launcher => Intent::Launcher,
                a => Intent::Group(tt.group, a),
            };
            let name = format!("title-tool-{}", tool_name(tool.action));
            tool_button(name, at, tool, act, intent, rec)
        })
        .collect()
}

/// The plates' glyph (`faint`) on the title cell (`bg`) and on its hover plate (`surface`).
/// Under Glass the cell's tint is checked by `glass::contrast_pairs`.
pub fn contrast_pairs(theme: &Theme) -> Vec<(&'static str, Rgba, Rgba)> {
    vec![
        ("title tool glyph", theme.faint, theme.bg),
        ("title tool glyph hovered", theme.faint, theme.surface),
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
}
