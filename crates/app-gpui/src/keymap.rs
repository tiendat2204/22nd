//! One gpui action per `core::commands::Command` (named after the variant), the `ViewKey`
//! actions and the terminal clipboard actions, and their key bindings from core's macOS chord
//! table (so the two frontends never disagree on a shortcut).
//!
//! Key contexts: `Workspace` (the root), `Terminal`, `TextField`, `Find`, `Launcher`, `Band`,
//! `Popover`, `SettingsWindow`, `Dropdown`, `Activity` (the sidebar's Activity mode, inside
//! `Workspace`). A deeper context wins.
//!
//! Rex adopt (A2): the gpui-only commands (`core::commands::GPUI_ONLY`: Undo Close, Activity,
//! prompt jumps, back / forward) have actions and bindings here too; core's `command_for_on`
//! (egui's path) never returns them, so their chords come from `chord_for` (or, for ⌘K's
//! Change Worktree, from the gpui table) alone. The
//! palette-only ones (Balance Splits, Split Best Fit, Reload Keybindings) have an action and
//! no default binding (`keybindings.json` may bind them). Copy Mode (F3) is bound to ⇧⌘X.
//!
//! F4: the command bindings come from core's [`Keymap`] (`keybindings.json` over the gpui
//! default table). [`install`] binds the defaults; [`apply`] swaps in another table, and
//! [`effective_chord`] answers what a command is bound to now.
//!
//! Rex keys (batch 2, spec §5 / G15-G17): the default table is core's
//! `keybindings::default_chord`: the macOS table with ⌘T New Tab, ⌘K Change Worktree… (the
//! launcher as a worktree and tab picker), ⇧⌘P the command palette, ⌘/ the sidebar (⌘B its
//! twin), ⇧⌘S Toggle Toolbar Layout, ⌥⌘W Close Tab (⇧⌘W its twin) and ⌥⌘U Mark as Unread.
//! The egui app keeps its table (⌘T / ⌘K the launcher).

use std::collections::HashSet;
use std::sync::{Arc, Mutex, OnceLock};

use gpui::{actions, Action, App, Global, KeyBinding};
use twenty2nd_core::commands::{Chord, Command, ViewKey};
pub use twenty2nd_core::keybindings::keystroke;
use twenty2nd_core::keybindings::{default_chord, Keymap};

/// The root view's key context.
pub const WORKSPACE: &str = "Workspace";
/// A terminal pane's key context.
pub const TERMINAL: &str = "Terminal";
/// The find bar's key context.
pub const FIND: &str = "Find";
/// The sidebar's Activity mode (G7): Esc leaves it, a second Esc does nothing more.
pub const ACTIVITY: &str = "Activity";

actions!(
    twentytwo,
    [
        NewTab,
        CloseTab,
        ClosePane,
        SplitRight,
        SplitDown,
        FocusNextPane,
        FocusPrevPane,
        NextTab,
        PrevTab,
        SelectTab1,
        SelectTab2,
        SelectTab3,
        SelectTab4,
        SelectTab5,
        SelectTab6,
        SelectTab7,
        SelectTab8,
        SelectTab9,
        NextWorktree,
        PrevWorktree,
        AddRepo,
        NewWorktree,
        SplitGroupRight,
        SplitGroupDown,
        FocusNextGroup,
        FocusPrevGroup,
        ToggleChanges,
        OpenSettings,
        OpenLauncher,
        NewClaudeTab,
        NewCodexTab,
        ZoomPane,
        ToggleSidebar,
        TermFontBigger,
        TermFontSmaller,
        // Rex adopt: the gpui-only commands.
        UndoClose,
        ToggleActivity,
        PrevPrompt,
        NextPrompt,
        NavigateBack,
        NavigateForward,
        // Palette-only (no chord): Balance Splits, Split Best Fit, Reload Keybindings (F4),
        // Copy Debug Info (E6), Show or Hide Tabs in Sidebar (F2).
        BalanceSplits,
        SplitBestFit,
        ReloadKeybindings,
        CopyDebugInfo,
        // Palette-only (E2): Mute Tab, Mark as Unread.
        MuteTab,
        MarkTabUnread,
        ToggleSidebarTabs,
        // Palette-only (F5): Show or Hide Quick Terminal (its global hotkey is Carbon's).
        ToggleQuickTerminal,
        // F3: copy mode on the focused terminal (⇧⌘X).
        CopyMode,
        // G5: ⌘PgUp / ⌘PgDn / ⌘Home / ⌘End scroll, ⌘0 resets the text size, ⌃⌘F full
        // screen; Select All in Pane is palette-only.
        ScrollPageUp,
        ScrollPageDown,
        ScrollToTop,
        ScrollToBottom,
        ResetFontSize,
        ToggleFullScreen,
        SelectAllInPane,
        // Palette-only (G6): Rename Tab, Rename Pane (the palette's prompt).
        RenameTab,
        RenamePane,
        // Palette-only: Add repo by path… (the path band; Add repo opens the folder picker).
        AddRepoByPath,
        // Rex batch 2: ⌘K's worktree picker, ⇧⌘S's toolbar layout.
        ChangeWorktree,
        ToggleToolbarLayout,
        // `ViewKey`s.
        Find,
        FindNext,
        FindPrev,
        CopySelection,
        Quit,
        // The terminal clipboard (bound by the terminal input task).
        Copy,
        Paste,
    ]
);

/// Every command with its action (`SelectTab(n)` for n in 0..9).
macro_rules! command_table {
    ($($action:ident => $command:expr,)*) => {
        /// The command `a` stands for, if it is a command action.
        pub fn command_of(a: &dyn Action) -> Option<Command> {
            let any = a.as_any();
            $(if any.is::<$action>() { return Some($command); })*
            None
        }

        /// The action for `c`.
        pub fn action_for(c: Command) -> Box<dyn Action> {
            $(if c == $command { return Box::new($action); })*
            unreachable!("every command has an action: {c:?}")
        }

        /// `KeyBinding::new` is generic over the action type: one arm per command.
        fn binding(c: Command, keystroke: &'static str, context: Option<&str>) -> KeyBinding {
            $(if c == $command { return KeyBinding::new(keystroke, $action, context); })*
            unreachable!("every command has an action: {c:?}")
        }

        /// Every command, in table order.
        pub fn all_commands() -> Vec<Command> {
            vec![$($command,)*]
        }
    };
}

command_table! {
    NewTab => Command::NewTab,
    CloseTab => Command::CloseTab,
    ClosePane => Command::ClosePane,
    SplitRight => Command::SplitRight,
    SplitDown => Command::SplitDown,
    FocusNextPane => Command::FocusNextPane,
    FocusPrevPane => Command::FocusPrevPane,
    NextTab => Command::NextTab,
    PrevTab => Command::PrevTab,
    SelectTab1 => Command::SelectTab(0),
    SelectTab2 => Command::SelectTab(1),
    SelectTab3 => Command::SelectTab(2),
    SelectTab4 => Command::SelectTab(3),
    SelectTab5 => Command::SelectTab(4),
    SelectTab6 => Command::SelectTab(5),
    SelectTab7 => Command::SelectTab(6),
    SelectTab8 => Command::SelectTab(7),
    SelectTab9 => Command::SelectTab(8),
    NextWorktree => Command::NextWorktree,
    PrevWorktree => Command::PrevWorktree,
    AddRepo => Command::AddRepo,
    NewWorktree => Command::NewWorktree,
    SplitGroupRight => Command::SplitGroupRight,
    SplitGroupDown => Command::SplitGroupDown,
    FocusNextGroup => Command::FocusNextGroup,
    FocusPrevGroup => Command::FocusPrevGroup,
    ToggleChanges => Command::ToggleChanges,
    OpenSettings => Command::OpenSettings,
    OpenLauncher => Command::OpenLauncher,
    NewClaudeTab => Command::NewClaudeTab,
    NewCodexTab => Command::NewCodexTab,
    ZoomPane => Command::ZoomPane,
    ToggleSidebar => Command::ToggleSidebar,
    TermFontBigger => Command::TermFontBigger,
    TermFontSmaller => Command::TermFontSmaller,
    UndoClose => Command::UndoClose,
    ToggleActivity => Command::ToggleActivity,
    PrevPrompt => Command::PrevPrompt,
    NextPrompt => Command::NextPrompt,
    NavigateBack => Command::NavigateBack,
    NavigateForward => Command::NavigateForward,
    BalanceSplits => Command::BalanceSplits,
    SplitBestFit => Command::SplitBestFit,
    ReloadKeybindings => Command::ReloadKeybindings,
    CopyDebugInfo => Command::CopyDebugInfo,
    MuteTab => Command::MuteTab,
    MarkTabUnread => Command::MarkTabUnread,
    ToggleSidebarTabs => Command::ToggleSidebarTabs,
    ToggleQuickTerminal => Command::ToggleQuickTerminal,
    CopyMode => Command::CopyMode,
    ScrollPageUp => Command::ScrollPageUp,
    ScrollPageDown => Command::ScrollPageDown,
    ScrollToTop => Command::ScrollToTop,
    ScrollToBottom => Command::ScrollToBottom,
    ResetFontSize => Command::ResetFontSize,
    ToggleFullScreen => Command::ToggleFullScreen,
    SelectAllInPane => Command::SelectAllInPane,
    RenameTab => Command::RenameTab,
    RenamePane => Command::RenamePane,
    AddRepoByPath => Command::AddRepoByPath,
    ChangeWorktree => Command::ChangeWorktree,
    ToggleToolbarLayout => Command::ToggleToolbarLayout,
}

/// The view key `a` stands for, if any.
pub fn view_key_of(a: &dyn Action) -> Option<ViewKey> {
    let any = a.as_any();
    if any.is::<Find>() {
        Some(ViewKey::Find)
    } else if any.is::<FindNext>() {
        Some(ViewKey::FindNext)
    } else if any.is::<FindPrev>() {
        Some(ViewKey::FindPrev)
    } else if any.is::<CopySelection>() {
        Some(ViewKey::CopySelection)
    } else if any.is::<Quit>() {
        Some(ViewKey::Quit)
    } else {
        None
    }
}

/// `KeyBinding::new` takes `&'static str`; the chord strings form a small fixed set, kept once.
fn intern(s: String) -> &'static str {
    static SEEN: OnceLock<Mutex<HashSet<&'static str>>> = OnceLock::new();
    let mut seen = SEEN
        .get_or_init(Default::default)
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    if let Some(&kept) = seen.get(s.as_str()) {
        return kept;
    }
    let kept: &'static str = Box::leak(s.into_boxed_str());
    seen.insert(kept);
    kept
}

/// The command bindings of `keymap`: each command's chords (the effective one, then the
/// shifted twins core also accepts) in `Workspace`, `OpenSettings` global so it works from any
/// window.
pub fn command_bindings(keymap: &Keymap) -> Vec<KeyBinding> {
    let mut out = Vec::new();
    for c in all_commands() {
        let context = if c == Command::OpenSettings {
            None
        } else {
            Some(WORKSPACE)
        };
        for chord in keymap.chords(c) {
            out.push(binding(c, intern(keystroke(chord)), context));
        }
    }
    out
}

/// Every binding of the default table: [`command_bindings`], `Quit` global, and the view
/// keys in `Terminal` / `Find`.
pub fn bindings() -> Vec<KeyBinding> {
    let mut out = command_bindings(&Keymap::default());
    out.push(KeyBinding::new("cmd-q", Quit, None));
    for context in [TERMINAL, FIND] {
        out.push(KeyBinding::new("cmd-f", Find, Some(context)));
        out.push(KeyBinding::new("cmd-g", FindNext, Some(context)));
        out.push(KeyBinding::new("cmd-shift-g", FindPrev, Some(context)));
    }
    out.push(KeyBinding::new("cmd-c", CopySelection, Some(TERMINAL)));
    out
}

/// G6: the launcher's list keys besides ↑ ↓ (its field's `NavDown` / `NavUp`): ⌃J and ⌃N
/// down, ⌃K and ⌃P up, in the `Launcher` context only (no core chord: a terminal never sees
/// them while the launcher is open, and outside it they stay the shell's).
pub fn launcher_bindings() -> Vec<KeyBinding> {
    use crate::kit::text_field::{NavDown, NavUp};
    let c = Some(crate::launcher::CONTEXT);
    vec![
        KeyBinding::new("ctrl-j", NavDown, c),
        KeyBinding::new("ctrl-n", NavDown, c),
        KeyBinding::new("ctrl-k", NavUp, c),
        KeyBinding::new("ctrl-p", NavUp, c),
    ]
}

/// F4: the shortcut table the command bindings were built from.
struct ActiveKeymap(Arc<Keymap>);

impl Global for ActiveKeymap {}

/// F4: the chord `c` runs from now (`keybindings.json` over the gpui default table; `None`:
/// unbound or no shortcut). The one place frontends ask: the menu bar, copy mode and the
/// Quick Terminal read their chords here.
pub fn effective_chord(cx: &App, c: Command) -> Option<Chord> {
    match cx.try_global::<ActiveKeymap>() {
        Some(active) => active.0.chord(c),
        None => default_chord(c),
    }
}

/// F4: bind `keymap`'s command chords in place of the current ones. Every other binding (view
/// keys, the terminal's, the kit's, Settings') stays, in its order, after the commands as
/// [`install`] put them. Nothing happens when `keymap` is already the active one.
pub fn apply(keymap: Arc<Keymap>, cx: &mut App) {
    if cx
        .try_global::<ActiveKeymap>()
        .is_some_and(|active| *active.0 == *keymap)
    {
        return;
    }
    let rest: Vec<KeyBinding> = cx
        .key_bindings()
        .borrow()
        .bindings()
        .filter(|b| command_of(b.action()).is_none())
        .cloned()
        .collect();
    cx.clear_key_bindings();
    cx.bind_keys(command_bindings(&keymap));
    cx.bind_keys(rest);
    cx.set_global(ActiveKeymap(keymap));
    // The menu's key equivalents are read when the menu is set: set it again.
    crate::menu::install(cx);
}

pub fn install(cx: &mut App) {
    cx.set_global(ActiveKeymap(Arc::new(Keymap::default())));
    cx.bind_keys(bindings());
    cx.bind_keys(launcher_bindings());
    crate::kit::bind_keys(cx);
    crate::terminal::input::bind_keys(cx);
    // G8: the dialog band and CHANGES.
    crate::band::bind_keys(cx);
    crate::diff_view::bind_keys(cx);
    // Rex adopt (G7): the Activity list's keys.
    crate::activity_view::bind_keys(cx);
    // F7: Hide, Hide Others and Minimize (the menu shows them).
    crate::menu::bind_keys(cx);
}

#[cfg(test)]
mod tests {
    use super::*;
    use twenty2nd_core::commands::LISTED;
    use twenty2nd_core::input::{Key, Modifiers};
    use twenty2nd_core::keybindings::{key_name, IDS};

    fn parse(s: &str) -> gpui::Keystroke {
        gpui::Keystroke::parse_with_os(s, gpui::OperatingSystem::Mac).unwrap()
    }

    #[test]
    fn keystroke_names() {
        let cmd = Modifiers::COMMAND;
        assert_eq!(
            keystroke((Key::OpenBracket, cmd | Modifiers::SHIFT)),
            "cmd-shift-["
        );
        assert_eq!(
            keystroke((Key::ArrowRight, cmd | Modifiers::ALT)),
            "cmd-alt-right"
        );
        assert_eq!(keystroke((Key::Comma, cmd)), "cmd-,");
        assert_eq!(keystroke((Key::Num3, Modifiers::MAC_CMD)), "cmd-3");
        assert_eq!(keystroke((Key::Minus, cmd)), "cmd--");
    }

    #[test]
    fn every_listed_command_has_a_binding() {
        let all = bindings();
        for &(c, label) in LISTED {
            let Some(ch) = default_chord(c) else {
                continue;
            };
            let want = parse(&keystroke(ch));
            let found = all
                .iter()
                .find(|b| b.keystrokes().len() == 1 && b.keystrokes()[0].inner() == &want);
            let b = found.unwrap_or_else(|| panic!("{label}: no binding for {want:?}"));
            assert_eq!(command_of(b.action()), Some(c), "{label}");
        }
    }

    /// gpui keystroke text back to core's chord (the inverse of `keystroke`).
    fn chord_of(ks: &gpui::Keystroke) -> Option<Chord> {
        let key = *Key::ALL.iter().find(|&&k| key_name(k) == ks.key)?;
        let m = &ks.modifiers;
        let mods = Modifiers {
            alt: m.alt,
            ctrl: m.control,
            shift: m.shift,
            mac_cmd: m.platform,
            command: m.platform,
        };
        Some((key, mods))
    }

    /// Every binding, hand-typed ones and alternatives included, is a chord core's default
    /// keymap maps to the same command, or a view key core maps the same way; a gpui-only
    /// command's chord is never an egui one (`command_for_on` never returns it).
    #[test]
    fn every_binding_parses_back_to_core() {
        use twenty2nd_core::commands::{command_for_on, view_key_on, Platform, GPUI_ONLY};
        let km = Keymap::default();
        for b in bindings() {
            let ks = b.keystrokes()[0].inner();
            let (key, m) = chord_of(ks).unwrap_or_else(|| panic!("unknown key in {ks:?}"));
            let action = b.action();
            match (command_of(action), view_key_of(action)) {
                (Some(c), _) => {
                    assert_eq!(km.command_on((key, m)), Some(c), "{ks:?}");
                    if GPUI_ONLY.contains(&c) {
                        assert_ne!(command_for_on(Platform::Mac, key, m), Some(c), "{ks:?}");
                    }
                }
                (None, Some(vk)) => {
                    assert_eq!(view_key_on(Platform::Mac, key, m), Some(vk), "{ks:?}")
                }
                (None, None) => panic!("{ks:?} is bound to {}", action.name()),
            }
        }
    }

    /// Every palette command (the listed ones and the gpui-only ones) has an action that maps
    /// back to it, and each with a macOS chord is bound to that chord.
    #[test]
    fn every_palette_command_has_an_action() {
        use twenty2nd_core::commands::PALETTE;
        let all = bindings();
        for &(c, label) in PALETTE {
            assert_eq!(command_of(action_for(c).as_ref()), Some(c), "{label}");
            let Some(ch) = default_chord(c) else {
                continue;
            };
            let want = parse(&keystroke(ch));
            let b = all
                .iter()
                .find(|b| b.keystrokes().len() == 1 && b.keystrokes()[0].inner() == &want)
                .unwrap_or_else(|| panic!("{label}: no binding for {want:?}"));
            assert_eq!(command_of(b.action()), Some(c), "{label}");
        }
    }

    /// F4: every command with an action has a `keybindings.json` id, in the same order.
    #[test]
    fn every_action_command_has_an_id() {
        let ids: Vec<Command> = IDS.iter().map(|&(c, _)| c).collect();
        assert_eq!(all_commands(), ids);
    }

    /// F4: a keymap's bindings follow it: a rebound command loses its default chord and its
    /// twins, an unbound one has none, the rest keep theirs; the defaults are `bindings()`.
    #[test]
    fn command_bindings_follow_the_keymap() {
        let of = |bs: &[KeyBinding], c: Command| -> Vec<gpui::Keystroke> {
            bs.iter()
                .filter(|b| command_of(b.action()) == Some(c))
                .map(|b| b.keystrokes()[0].inner().clone())
                .collect()
        };
        let km = Keymap::from_json(
            r#"[{ "command": "open_launcher", "keys": "cmd-p" },
                { "command": "toggle_sidebar", "keys": null },
                { "command": "reload_keybindings", "keys": "cmd-alt-r" },
                { "command": "change_worktree", "keys": "cmd-shift-k" },
                { "command": "new_tab", "keys": "cmd-alt-n" },
                { "command": "toggle_toolbar_layout", "keys": "cmd-alt-l" }]"#,
        );
        let bs = command_bindings(&km);
        assert_eq!(of(&bs, Command::OpenLauncher), vec![parse("cmd-p")]);
        assert_eq!(of(&bs, Command::ChangeWorktree), vec![parse("cmd-shift-k")]);
        assert_eq!(of(&bs, Command::NewTab), vec![parse("cmd-alt-n")]);
        assert_eq!(
            of(&bs, Command::ToggleToolbarLayout),
            vec![parse("cmd-alt-l")]
        );
        assert!(of(&bs, Command::ToggleSidebar).is_empty());
        assert_eq!(
            of(&bs, Command::ReloadKeybindings),
            vec![parse("cmd-alt-r")]
        );
        assert_eq!(of(&bs, Command::SplitRight), vec![parse("cmd-d")]);
        let defaults = command_bindings(&Keymap::default());
        // Rex keys (batch 2).
        assert_eq!(
            of(&defaults, Command::OpenLauncher),
            vec![parse("cmd-shift-p")]
        );
        assert_eq!(of(&defaults, Command::ChangeWorktree), vec![parse("cmd-k")]);
        assert_eq!(of(&defaults, Command::NewTab), vec![parse("cmd-t")]);
        assert_eq!(
            of(&defaults, Command::ToggleSidebar),
            vec![parse("cmd-/"), parse("cmd-b")]
        );
        assert_eq!(
            of(&defaults, Command::ToggleToolbarLayout),
            vec![parse("cmd-shift-s")]
        );
        assert_eq!(
            of(&defaults, Command::CloseTab),
            vec![parse("cmd-alt-w"), parse("cmd-shift-w")]
        );
        assert_eq!(
            of(&defaults, Command::MarkTabUnread),
            vec![parse("cmd-alt-u")]
        );
        assert_eq!(
            of(&defaults, Command::TermFontBigger),
            vec![parse("cmd-="), parse("cmd-+"), parse("cmd-shift-=")]
        );
        assert!(of(&defaults, Command::ReloadKeybindings).is_empty());
        let all = bindings();
        assert_eq!(
            defaults.len() + 8,
            all.len(),
            "Quit and the view keys follow"
        );
    }

    #[test]
    fn actions_round_trip_and_view_keys() {
        for c in all_commands() {
            assert_eq!(command_of(action_for(c).as_ref()), Some(c));
            assert_eq!(view_key_of(action_for(c).as_ref()), None);
        }
        assert_eq!(view_key_of(&Quit), Some(ViewKey::Quit));
        assert_eq!(view_key_of(&FindPrev), Some(ViewKey::FindPrev));
        assert_eq!(command_of(&Paste), None);
    }
}
