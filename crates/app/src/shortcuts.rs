//! App keyboard shortcuts. Everything without Cmd goes to the terminal.

use eframe::egui::{Key, Modifiers};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    NewTab,
    CloseTab,
    ClosePane,
    SplitRight,
    SplitDown,
    FocusNextPane,
    FocusPrevPane,
    NextTab,
    PrevTab,
    SelectTab(usize),
    NextWorktree,
    PrevWorktree,
    AddRepo,
    NewWorktree,
    /// A new tab group right of / below the focused one (in-tab splits stay on ⌘D / ⌘⇧D).
    SplitGroupRight,
    SplitGroupDown,
    /// Focus the next / previous tab group (reading order).
    FocusNextGroup,
    FocusPrevGroup,
    /// Show or hide the changed files and diff of the selected worktree.
    ToggleChanges,
    /// Open the Accounts screen (macOS settings shortcut).
    OpenAccounts,
}

/// The app command bound to `key` with modifiers `m`, if any.
pub fn command_for(key: Key, m: Modifiers) -> Option<Command> {
    if !m.mac_cmd || m.ctrl {
        return None;
    }
    let digit = |k: Key| -> Option<usize> {
        let keys = [
            Key::Num1,
            Key::Num2,
            Key::Num3,
            Key::Num4,
            Key::Num5,
            Key::Num6,
            Key::Num7,
            Key::Num8,
            Key::Num9,
        ];
        keys.iter().position(|&d| d == k)
    };
    if m.alt {
        return match key {
            Key::ArrowDown if !m.shift => Some(Command::NextWorktree),
            Key::ArrowUp if !m.shift => Some(Command::PrevWorktree),
            Key::ArrowRight if !m.shift => Some(Command::FocusNextGroup),
            Key::ArrowLeft if !m.shift => Some(Command::FocusPrevGroup),
            _ => None,
        };
    }
    let command = match (key, m.shift) {
        (Key::T, false) => Command::NewTab,
        (Key::W, false) => Command::ClosePane,
        (Key::W, true) => Command::CloseTab,
        (Key::D, false) => Command::SplitRight,
        (Key::D, true) => Command::SplitDown,
        (Key::CloseBracket, false) => Command::FocusNextPane,
        (Key::OpenBracket, false) => Command::FocusPrevPane,
        (Key::CloseBracket | Key::CloseCurlyBracket, true) => Command::NextTab,
        (Key::OpenBracket | Key::OpenCurlyBracket, true) => Command::PrevTab,
        (Key::O, false) => Command::AddRepo,
        (Key::N, false) => Command::NewWorktree,
        (Key::Backslash, false) => Command::SplitGroupRight,
        // With Shift held the layout may report `|` instead.
        (Key::Backslash | Key::Pipe, true) => Command::SplitGroupDown,
        (Key::C, true) => Command::ToggleChanges,
        (Key::Comma, false) => Command::OpenAccounts,
        (k, false) => Command::SelectTab(digit(k)?),
        _ => return None,
    };
    Some(command)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cmd() -> Modifiers {
        Modifiers {
            mac_cmd: true,
            command: true,
            ..Modifiers::NONE
        }
    }

    fn cmd_shift() -> Modifiers {
        Modifiers {
            shift: true,
            ..cmd()
        }
    }

    #[test]
    fn cmd_t_new_tab() {
        assert_eq!(command_for(Key::T, cmd()), Some(Command::NewTab));
    }

    #[test]
    fn cmd_d_split_right() {
        assert_eq!(command_for(Key::D, cmd()), Some(Command::SplitRight));
    }

    #[test]
    fn cmd_shift_d_split_down() {
        assert_eq!(command_for(Key::D, cmd_shift()), Some(Command::SplitDown));
    }

    #[test]
    fn cmd_w_close_pane_and_shift_closes_tab() {
        assert_eq!(command_for(Key::W, cmd()), Some(Command::ClosePane));
        assert_eq!(command_for(Key::W, cmd_shift()), Some(Command::CloseTab));
    }

    #[test]
    fn cmd_digits_select_tab() {
        assert_eq!(command_for(Key::Num1, cmd()), Some(Command::SelectTab(0)));
        assert_eq!(command_for(Key::Num5, cmd()), Some(Command::SelectTab(4)));
        assert_eq!(command_for(Key::Num9, cmd()), Some(Command::SelectTab(8)));
        assert_eq!(command_for(Key::Num0, cmd()), None);
    }

    #[test]
    fn cmd_brackets_focus_and_tabs() {
        assert_eq!(
            command_for(Key::CloseBracket, cmd()),
            Some(Command::FocusNextPane)
        );
        assert_eq!(
            command_for(Key::OpenBracket, cmd()),
            Some(Command::FocusPrevPane)
        );
        assert_eq!(
            command_for(Key::CloseBracket, cmd_shift()),
            Some(Command::NextTab)
        );
        assert_eq!(
            command_for(Key::OpenBracket, cmd_shift()),
            Some(Command::PrevTab)
        );
        // With Shift held the keyboard layout may report the shifted symbol instead.
        assert_eq!(
            command_for(Key::CloseCurlyBracket, cmd_shift()),
            Some(Command::NextTab)
        );
        assert_eq!(
            command_for(Key::OpenCurlyBracket, cmd_shift()),
            Some(Command::PrevTab)
        );
    }

    #[test]
    fn cmd_alt_arrows_worktree() {
        let m = Modifiers { alt: true, ..cmd() };
        assert_eq!(command_for(Key::ArrowDown, m), Some(Command::NextWorktree));
        assert_eq!(command_for(Key::ArrowUp, m), Some(Command::PrevWorktree));
        assert_eq!(command_for(Key::ArrowDown, cmd()), None);
        assert_eq!(command_for(Key::O, cmd()), Some(Command::AddRepo));
        assert_eq!(command_for(Key::N, cmd()), Some(Command::NewWorktree));
    }

    #[test]
    fn group_shortcuts_do_not_clash() {
        let alt = Modifiers { alt: true, ..cmd() };
        assert_eq!(
            command_for(Key::Backslash, cmd()),
            Some(Command::SplitGroupRight)
        );
        assert_eq!(
            command_for(Key::Backslash, cmd_shift()),
            Some(Command::SplitGroupDown)
        );
        assert_eq!(
            command_for(Key::Pipe, cmd_shift()),
            Some(Command::SplitGroupDown)
        );
        assert_eq!(
            command_for(Key::ArrowRight, alt),
            Some(Command::FocusNextGroup)
        );
        assert_eq!(
            command_for(Key::ArrowLeft, alt),
            Some(Command::FocusPrevGroup)
        );
        // In-tab splits and pane focus keep their keys; plain ⌘← / ⌘→ go to the terminal.
        assert_eq!(command_for(Key::D, cmd()), Some(Command::SplitRight));
        assert_eq!(command_for(Key::D, cmd_shift()), Some(Command::SplitDown));
        assert_eq!(command_for(Key::ArrowLeft, cmd()), None);
        assert_eq!(command_for(Key::ArrowRight, cmd()), None);
        assert_eq!(
            command_for(Key::ArrowLeft, Modifiers { shift: true, ..alt }),
            None
        );
        // Every bound key maps to one command only.
        let keys = [
            Key::T,
            Key::W,
            Key::D,
            Key::O,
            Key::N,
            Key::C,
            Key::Comma,
            Key::Backslash,
            Key::OpenBracket,
            Key::CloseBracket,
            Key::ArrowLeft,
            Key::ArrowRight,
            Key::ArrowUp,
            Key::ArrowDown,
        ];
        let mut seen = std::collections::HashMap::new();
        for k in keys {
            for m in [cmd(), cmd_shift(), alt] {
                if let Some(c) = command_for(k, m) {
                    assert!(
                        seen.insert(format!("{c:?}"), (k, m)).is_none(),
                        "{c:?} bound twice"
                    );
                }
            }
        }
    }

    #[test]
    fn cmd_shift_c_toggles_changes() {
        assert_eq!(
            command_for(Key::C, cmd_shift()),
            Some(Command::ToggleChanges)
        );
        assert_eq!(command_for(Key::C, cmd()), None);
    }

    #[test]
    fn cmd_comma_opens_accounts() {
        assert_eq!(command_for(Key::Comma, cmd()), Some(Command::OpenAccounts));
        assert_eq!(command_for(Key::Comma, cmd_shift()), None);
        assert_eq!(command_for(Key::Comma, Modifiers::NONE), None);
    }

    #[test]
    fn ctrl_and_plain_keys_not_intercepted() {
        assert_eq!(command_for(Key::D, Modifiers::CTRL), None);
        assert_eq!(command_for(Key::D, Modifiers::NONE), None);
        assert_eq!(command_for(Key::D, Modifiers::ALT), None);
        assert_eq!(command_for(Key::T, Modifiers::SHIFT), None);
    }
}
