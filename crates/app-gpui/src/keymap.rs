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
//! (egui's path) never returns them, so their chords come from `chord_for` alone. The
//! palette-only ones (Balance Splits, Split Best Fit) have an action and no binding.

use std::collections::HashSet;
use std::sync::{Mutex, OnceLock};

use gpui::{actions, Action, App, KeyBinding};
use twenty2nd_core::commands::{chord_for, Chord, Command, Platform, ViewKey};
use twenty2nd_core::input::Key;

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
        // Palette-only (no chord): Balance Splits, Split Best Fit.
        BalanceSplits,
        SplitBestFit,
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

/// gpui's name for `key` in keystroke syntax.
fn key_name(key: Key) -> String {
    let named = match key {
        Key::ArrowDown => "down",
        Key::ArrowLeft => "left",
        Key::ArrowRight => "right",
        Key::ArrowUp => "up",
        Key::Escape => "escape",
        Key::Tab => "tab",
        Key::Backspace => "backspace",
        Key::Enter => "enter",
        Key::Space => "space",
        Key::Insert => "insert",
        Key::Delete => "delete",
        Key::Home => "home",
        Key::End => "end",
        Key::PageUp => "pageup",
        Key::PageDown => "pagedown",
        Key::Colon => ":",
        Key::Comma => ",",
        Key::Backslash => "\\",
        Key::Slash => "/",
        Key::Pipe => "|",
        Key::Questionmark => "?",
        Key::Exclamationmark => "!",
        Key::OpenBracket => "[",
        Key::CloseBracket => "]",
        Key::OpenCurlyBracket => "{",
        Key::CloseCurlyBracket => "}",
        Key::Backtick => "`",
        Key::Minus => "-",
        Key::Period => ".",
        Key::Plus => "+",
        Key::Equals => "=",
        Key::Semicolon => ";",
        Key::Quote => "'",
        // Letters, digits and F-keys: egui's name lowercased ("a", "1", "f3").
        other => return other.name().to_ascii_lowercase(),
    };
    named.to_owned()
}

/// `c` in gpui keystroke syntax, modifiers first: `"cmd-shift-["`, `"cmd-alt-right"`.
pub fn keystroke(c: Chord) -> String {
    let (key, m) = c;
    let mut s = String::new();
    if m.mac_cmd || m.command {
        s.push_str("cmd-");
    }
    if m.ctrl {
        s.push_str("ctrl-");
    }
    if m.alt {
        s.push_str("alt-");
    }
    if m.shift {
        s.push_str("shift-");
    }
    s.push_str(&key_name(key));
    s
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

/// Alternative keystrokes core also accepts for a command (shifted symbols the layout may
/// report instead).
fn alternatives(c: Command) -> &'static [&'static str] {
    match c {
        Command::NextTab => &["cmd-shift-}"],
        Command::PrevTab => &["cmd-shift-{"],
        Command::SplitGroupDown => &["cmd-shift-|"],
        Command::TermFontBigger => &["cmd-+", "cmd-shift-="],
        Command::OpenLauncher => &["cmd-k"],
        _ => &[],
    }
}

/// Every binding: each command with a macOS chord in `Workspace` (`OpenSettings` global, so it
/// works from any window), `Quit` global, and the view keys in `Terminal` / `Find`.
pub fn bindings() -> Vec<KeyBinding> {
    let mut out = Vec::new();
    for c in all_commands() {
        let Some(chord) = chord_for(Platform::Mac, c) else {
            continue;
        };
        let context = if c == Command::OpenSettings {
            None
        } else {
            Some(WORKSPACE)
        };
        let primary = intern(keystroke(chord));
        for ks in std::iter::once(primary).chain(alternatives(c).iter().copied()) {
            out.push(binding(c, ks, context));
        }
    }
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

pub fn install(cx: &mut App) {
    cx.bind_keys(bindings());
    cx.bind_keys(launcher_bindings());
    crate::kit::bind_keys(cx);
    crate::terminal::input::bind_keys(cx);
    // G8: the dialog band and CHANGES.
    crate::band::bind_keys(cx);
    crate::diff_view::bind_keys(cx);
    // Rex adopt (G7): the Activity list's keys.
    crate::activity_view::bind_keys(cx);
}

#[cfg(test)]
mod tests {
    use super::*;
    use twenty2nd_core::commands::LISTED;
    use twenty2nd_core::input::Modifiers;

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
            let Some(ch) = chord_for(Platform::Mac, c) else {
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

    /// Every binding, hand-typed ones and alternatives included, is a chord core maps to the
    /// same command or view key (a gpui-only command: its `chord_for` chord, which
    /// `command_for_on` never returns).
    #[test]
    fn every_binding_parses_back_to_core() {
        use twenty2nd_core::commands::{command_for_on, view_key_on, GPUI_ONLY};
        for b in bindings() {
            let ks = b.keystrokes()[0].inner();
            let (key, m) = chord_of(ks).unwrap_or_else(|| panic!("unknown key in {ks:?}"));
            let action = b.action();
            match (command_of(action), view_key_of(action)) {
                (Some(c), _) if GPUI_ONLY.contains(&c) => {
                    assert_eq!(command_for_on(Platform::Mac, key, m), None, "{ks:?}");
                    let want = parse(&keystroke(chord_for(Platform::Mac, c).unwrap()));
                    assert_eq!(ks, &want, "{c:?}");
                }
                (Some(c), _) => {
                    assert_eq!(command_for_on(Platform::Mac, key, m), Some(c), "{ks:?}")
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
            let Some(ch) = chord_for(Platform::Mac, c) else {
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
