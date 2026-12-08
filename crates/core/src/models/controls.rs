//! Function → plate, and the tab bar's buttons, in one place (docs/design/m4/components/README.md,
//! direction A): what each button does ([`Action`]), the plate [`Variant`], icon and label it
//! gets ([`spec`]), the tab capsule's close plate ([`close_action`]) and the bar's icon buttons
//! with their tooltips ([`bar_tools`]). Every frontend draws its buttons from these tables, so
//! the two never disagree on an icon or a tooltip. The status table (`PaneStatus` →
//! `AgentState`) is [`crate::workspace::models::agent_badge`].

use twenty2nd_design::icons::Icon;

use crate::commands::{hint, Command, Platform};
use crate::models::tabs::{TabAction, TabInfo, TitleButtons};

/// What a plate does, which sets its colour. One primary per surface.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Variant {
    /// The one step forward: create worktree, add repo, add account, log in (fg plate).
    Primary,
    /// Cancel, close dialog, refresh (surface plate).
    Secondary,
    /// Loses data or kills work: delete worktree + branch, remove account, kill a terminal
    /// with a running agent (`#7f1d1d` plate).
    Destructive,
    /// Starts something live: run agent, resume, re-attach (green plate).
    Success,
    /// Waiting on you, diverged or degraded: re-share config, retry daemon upgrade (yellow).
    Warning,
    /// Inline table actions, tab-bar hints, log out, the "add repo" row (no plate, dim text).
    Ghost,
    /// Inline remove, row-hover delete (no plate, `#f87171` text).
    GhostDanger,
    /// Split right/down, new tab, close tab: a square icon plate (26, or 22 small).
    IconOnly,
    /// [`Variant::IconOnly`] that hovers red: close a tab with a running agent.
    IconOnlyDanger,
}

impl Variant {
    /// Every variant, in the sheet's row order.
    pub const ALL: [Variant; 9] = [
        Variant::Primary,
        Variant::Secondary,
        Variant::Destructive,
        Variant::Success,
        Variant::Warning,
        Variant::Ghost,
        Variant::GhostDanger,
        Variant::IconOnly,
        Variant::IconOnlyDanger,
    ];

    /// A solid block at rest (as opposed to ghost and icon-only plates).
    pub const fn is_filled(self) -> bool {
        matches!(
            self,
            Variant::Primary
                | Variant::Secondary
                | Variant::Destructive
                | Variant::Success
                | Variant::Warning
        )
    }

    /// A square plate with only an icon (the label is the accessible name).
    pub const fn is_icon_only(self) -> bool {
        matches!(self, Variant::IconOnly | Variant::IconOnlyDanger)
    }
}

/// What a button does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    // primary: the one step forward
    CreateWorktree,
    AddRepo,
    AddAccount,
    // secondary
    Cancel,
    // destructive: loses data or kills work
    DeleteWorktree,
    RemoveAccount,
    StopAgentTerminal,
    // ghost: inline row actions and hints
    AddRepoRow,
    // icon-only
    NewTab,
    CloseTab,
    /// A narrow bar's `…`: the bar's buttons in a menu.
    GroupMenu,
    NewWorktreeRow,
    RefreshIcon,
    // icon-only·danger: close with a running agent, row-hover delete
    CloseTabWithAgent,
    DeleteWorktreeRow,
    /// G3: the Open link band's action (gpui only).
    OpenLink,
}

/// Variant, icon and label of `action`'s plate.
pub fn spec(action: Action) -> (Variant, Icon, &'static str) {
    use Action as A;
    use Variant as V;
    match action {
        A::CreateWorktree => (V::Primary, Icon::GitBranchPlus, "create"),
        A::AddRepo => (V::Primary, Icon::FolderPlus, "add repo"),
        A::AddAccount => (V::Primary, Icon::UserPlus, "add account"),
        A::Cancel => (V::Secondary, Icon::X, "cancel"),
        A::DeleteWorktree => (V::Destructive, Icon::Trash2, "delete"),
        A::RemoveAccount => (V::Destructive, Icon::UserX, "remove"),
        A::StopAgentTerminal => (V::Destructive, Icon::CircleStop, "stop"),
        A::AddRepoRow => (V::Ghost, Icon::FolderPlus, "add repo"),
        A::NewTab => (V::IconOnly, Icon::Plus, "new tab"),
        A::CloseTab => (V::IconOnly, Icon::X, "close tab"),
        A::GroupMenu => (V::IconOnly, Icon::Ellipsis, "group actions"),
        A::NewWorktreeRow => (V::IconOnly, Icon::GitBranchPlus, "new worktree"),
        A::RefreshIcon => (V::IconOnly, Icon::RefreshCw, "refresh"),
        A::CloseTabWithAgent => (V::IconOnlyDanger, Icon::X, "close tab"),
        A::DeleteWorktreeRow => (V::IconOnlyDanger, Icon::Trash2, "delete worktree"),
        A::OpenLink => (V::Primary, Icon::Link2, "open"),
    }
}

/// The tab capsule's close plate: red hover when it would stop an agent.
pub fn close_action(info: &TabInfo) -> Action {
    if info.agent_running {
        Action::CloseTabWithAgent
    } else {
        Action::CloseTab
    }
}

/// The capsule close plate's tooltip.
pub const CLOSE_TAB_TIP: &str = "Close tab (⌘⇧W)";
/// The bar's `+` plate's tooltip.
pub const NEW_TAB_TIP: &str = "Open (⌘T): new tab, tabs, worktrees, commands";
/// The gpui bars' `+` (Rex keys, batch 2: ⌘T is New Tab, the palette is ⇧⌘P).
pub const PALETTE_NEW_TAB_TIP: &str = "Open (⇧⌘P): new tab, tabs, worktrees, commands";
/// The `…` plate's tooltip (a narrow bar's buttons in a menu).
pub const GROUP_MENU_TIP: &str = "Group actions";

/// One icon button at a tab bar's right end.
#[derive(Debug, Clone, PartialEq)]
pub struct Tool {
    pub icon: Icon,
    pub tip: String,
    pub action: TabAction,
    /// The accent dot at its top-right (the eye, with uncommitted changes).
    pub dot: bool,
}

/// A bar's buttons at its right end, left to right: close group (`close_plate`), then the eye
/// and ⌘ (`title_buttons`, the title row's top-right bar), with tooltips naming the shortcut on
/// `platform`.
pub fn bar_tools(
    close_plate: bool,
    title_buttons: Option<TitleButtons>,
    platform: Platform,
) -> Vec<Tool> {
    let mut tools = Vec::new();
    if close_plate {
        tools.push(Tool {
            icon: Icon::X,
            tip: "Close group (its tabs move beside it)".to_owned(),
            action: TabAction::CloseGroup,
            dot: false,
        });
    }
    if let Some(b) = title_buttons {
        let tip = |what: &str, c: Command| match hint(platform, c) {
            "" => what.to_owned(),
            key => format!("{what} {key}"),
        };
        tools.push(Tool {
            icon: Icon::Eye,
            tip: tip("Changes", Command::ToggleChanges),
            action: TabAction::Changes,
            dot: b.changes_dot,
        });
        tools.push(Tool {
            icon: Icon::Command,
            tip: tip("Open launcher", Command::OpenLauncher),
            action: TabAction::Launcher,
            dot: false,
        });
    }
    tools
}

/// [`bar_tools`] in the gpui bars: the launcher button names the gpui chord (Rex keys,
/// batch 2: ⇧⌘P), not egui's ⌘T.
pub fn palette_bar_tools(
    close_plate: bool,
    title_buttons: Option<TitleButtons>,
    platform: Platform,
) -> Vec<Tool> {
    let mut tools = bar_tools(close_plate, title_buttons, platform);
    for t in &mut tools {
        if t.action == TabAction::Launcher {
            t.tip = match crate::keybindings::default_hint(platform, Command::OpenLauncher) {
                key if key.is_empty() => "Open launcher".to_owned(),
                key => format!("Open launcher {key}"),
            };
        }
    }
    tools
}

/// One button of the sidebar title cell's row (Rex, G11): what it runs, its glyph and size,
/// tooltip, the blue dot and the "on" plate.
#[derive(Debug, Clone, PartialEq)]
pub struct TitleTool {
    pub icon: Icon,
    /// The glyph's font size (pt), chosen so the Lucide glyph's ink matches Rex's: the eye
    /// about 17×11, ⌘ 12×12, `+` 10×10 (Lucide draws in a 24-unit box with a 2-unit stroke).
    pub glyph: f32,
    pub tip: String,
    pub command: Command,
    /// The accent dot at its top-right (the eye, with unseen activity).
    pub dot: bool,
    /// Shown as on: a round plate behind a full-strength glyph (the eye in Activity mode).
    pub on: bool,
}

/// The sidebar title cell's tools, left to right (see `frame::title_tools_rects`), as Rex's:
/// the eye toggles Activity (⌘.; `activity`: the mode is on, `unseen`: its dot), ⌘ opens the
/// command palette (the full launcher), `+` runs New Tab. Changes is not here: ⌘⇧C and the
/// palette reach it.
pub fn title_cell_tools(activity: bool, unseen: bool, p: Platform) -> [TitleTool; 3] {
    // The gpui app's hints (Rex keys: ⇧⌘P the palette, ⌘T New Tab).
    let tip = |what: &str, c: Command| match crate::keybindings::default_hint(p, c).as_str() {
        "" => what.to_owned(),
        key => format!("{what} {key}"),
    };
    [
        TitleTool {
            icon: Icon::Eye,
            glyph: TITLE_EYE_GLYPH,
            tip: tip("Activity", Command::ToggleActivity),
            command: Command::ToggleActivity,
            dot: unseen,
            on: activity,
        },
        TitleTool {
            icon: Icon::Command,
            glyph: TITLE_COMMAND_GLYPH,
            tip: tip("Command Palette", Command::OpenLauncher),
            command: Command::OpenLauncher,
            dot: false,
            on: false,
        },
        TitleTool {
            icon: Icon::Plus,
            glyph: TITLE_PLUS_GLYPH,
            tip: tip("New Tab", Command::NewTab),
            command: Command::NewTab,
            dot: false,
            on: false,
        },
    ]
}

/// Glyph sizes of the title row (Rex's ink over Lucide's 24-unit box: the eye's ink is
/// about 21 units wide, ⌘'s 20, `+`'s 16, the panel's 20).
pub const TITLE_EYE_GLYPH: f32 = 19.0;
pub const TITLE_COMMAND_GLYPH: f32 = 14.0;
pub const TITLE_PLUS_GLYPH: f32 = 15.0;
/// The sidebar toggle's panel glyph (Rex's is about 15×12; Lucide's is square).
pub const TITLE_TOGGLE_GLYPH: f32 = 16.0;

/// The `+` as an entry of the `…` menu, when the bar is too narrow for both plates.
pub fn new_tab_tool() -> Tool {
    Tool {
        icon: Icon::Plus,
        tip: "New tab or launcher (⌘T)".to_owned(),
        action: TabAction::New,
        dot: false,
    }
}

/// [`new_tab_tool`] in the gpui bars (Rex keys: the palette is ⇧⌘P).
pub fn palette_new_tab_tool() -> Tool {
    Tool {
        tip: "New tab or launcher (⇧⌘P)".to_owned(),
        ..new_tab_tool()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The README's FUNCTION → VARIANT / ICON table.
    #[test]
    fn variants_follow_the_readme_table() {
        use Action as A;
        use Variant as V;
        let cases = [
            (A::CreateWorktree, V::Primary, Icon::GitBranchPlus),
            (A::AddRepo, V::Primary, Icon::FolderPlus),
            (A::AddAccount, V::Primary, Icon::UserPlus),
            (A::Cancel, V::Secondary, Icon::X),
            (A::DeleteWorktree, V::Destructive, Icon::Trash2),
            (A::RemoveAccount, V::Destructive, Icon::UserX),
            (A::StopAgentTerminal, V::Destructive, Icon::CircleStop),
            (A::AddRepoRow, V::Ghost, Icon::FolderPlus),
            (A::NewTab, V::IconOnly, Icon::Plus),
            (A::CloseTab, V::IconOnly, Icon::X),
            (A::CloseTabWithAgent, V::IconOnlyDanger, Icon::X),
            (A::DeleteWorktreeRow, V::IconOnlyDanger, Icon::Trash2),
            (A::OpenLink, V::Primary, Icon::Link2),
        ];
        for (action, variant, icon) in cases {
            let (v, i, _) = spec(action);
            assert_eq!((v, i), (variant, icon), "{action:?}");
        }
    }

    /// Red only where work or data is lost.
    #[test]
    fn only_losing_actions_are_red() {
        use Action as A;
        let red = [
            A::DeleteWorktree,
            A::RemoveAccount,
            A::StopAgentTerminal,
            A::CloseTabWithAgent,
            A::DeleteWorktreeRow,
        ];
        for a in red {
            assert!(matches!(
                spec(a).0,
                Variant::Destructive | Variant::GhostDanger | Variant::IconOnlyDanger
            ));
        }
        for a in [A::Cancel, A::AddRepo, A::NewTab, A::OpenLink] {
            assert!(!matches!(
                spec(a).0,
                Variant::Destructive | Variant::GhostDanger | Variant::IconOnlyDanger
            ));
        }
    }

    #[test]
    fn bar_tools_name_their_shortcut_and_carry_the_dot() {
        let tools = bar_tools(
            true,
            Some(TitleButtons { changes_dot: true }),
            Platform::Mac,
        );
        let actions: Vec<_> = tools.iter().map(|t| t.action).collect();
        assert_eq!(
            actions,
            [
                TabAction::CloseGroup,
                TabAction::Changes,
                TabAction::Launcher
            ]
        );
        assert!(tools[1].tip.starts_with("Changes ") && tools[1].dot);
        assert_eq!(
            tools[2].tip,
            format!(
                "Open launcher {}",
                hint(Platform::Mac, Command::OpenLauncher)
            )
        );
        assert!(bar_tools(false, None, Platform::Mac).is_empty());
    }

    #[test]
    fn tool_tips_name_shortcuts() {
        let t = title_cell_tools(false, true, Platform::Mac);
        let c: Vec<_> = t.iter().map(|t| t.command).collect();
        assert_eq!(
            c,
            [
                Command::ToggleActivity,
                Command::OpenLauncher,
                Command::NewTab
            ]
        );
        let icons: Vec<_> = t.iter().map(|t| t.icon).collect();
        assert_eq!(icons, [Icon::Eye, Icon::Command, Icon::Plus]);
        assert!(t[0].dot && !t[1].dot && !t[2].dot);
        assert!(t.iter().all(|t| !t.on));
        assert_eq!(t[0].tip, "Activity ⌘.");
        // Rex keys (batch 2): the palette is ⇧⌘P, New Tab ⌘T.
        assert_eq!(t[1].tip, "Command Palette ⇧⌘P");
        assert_eq!(t[2].tip, "New Tab ⌘T");
        let bar = palette_bar_tools(
            false,
            Some(TitleButtons { changes_dot: false }),
            Platform::Mac,
        );
        assert_eq!(bar[1].tip, "Open launcher ⇧⌘P");
        assert_eq!(palette_new_tab_tool().tip, "New tab or launcher (⇧⌘P)");
        assert!(PALETTE_NEW_TAB_TIP.contains("⇧⌘P"));
        let on = title_cell_tools(true, false, Platform::Mac);
        assert!(on[0].on && !on[0].dot && !on[1].on && !on[2].on);
    }

    /// The glyphs' ink (Lucide: eye 21, ⌘ 20, + 16, panel 20 of 24 units) lands on Rex's
    /// measured sizes within a point.
    #[test]
    fn title_glyphs_match_rex_ink() {
        let ink = |units: f32, size: f32| units / 24.0 * size;
        assert!((ink(21.0, TITLE_EYE_GLYPH) - 17.0).abs() <= 1.0);
        assert!((ink(20.0, TITLE_COMMAND_GLYPH) - 12.0).abs() <= 1.0);
        assert!((ink(16.0, TITLE_PLUS_GLYPH) - 10.0).abs() <= 1.0);
        assert!((ink(20.0, TITLE_TOGGLE_GLYPH) - 13.5).abs() <= 1.5);
    }
}
