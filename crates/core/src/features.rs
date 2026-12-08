//! Which Rex-adopt behaviours are on. Only the gpui app turns any on (`set_features`); the
//! egui app never does, so with [`Features::NONE`] every shared path behaves exactly as
//! before the plan.

use crate::commands::{Command, GPUI_ONLY};

/// One switch per Rex-adopt behaviour. `Default` is [`Features::NONE`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Features {
    /// Pane status from program reports (OSC 7501 / 9;4), Error included.
    pub program_status: bool,
    /// 22nd-owned agent hooks reach Claude (and Codex when opted in) through the shim.
    pub agent_hooks: bool,
    /// The zsh wrapper emits OSC 133 prompt marks and OSC 7 directories.
    pub shell_marks: bool,
    /// OSC 9 / 777 terminal notices become notifications.
    pub osc_notices: bool,
    /// Closing a pane or tab parks its session for ⇧⌘T.
    pub undo_close: bool,
    /// A daemon restart or a reboot rebuilds the saved layout with fresh shells.
    pub rebuild_layout: bool,
    /// The launcher lists settings and every command, and runs the palette-only ones
    /// (Balance Splits, Split Best Fit).
    pub full_palette: bool,
    /// ⌘↑ / ⌘↓ jump between shell prompts.
    pub prompt_jumps: bool,
    /// ⌥⌘[ / ⌥⌘] walk the focus history.
    pub focus_history: bool,
    /// ⌘. shows the Activity list in the sidebar.
    pub activity: bool,
    /// `keybindings.json` rebinds the shortcuts; the palette's Reload Keybindings reads it.
    pub keybindings: bool,
    /// The selected worktree lists its tabs in the sidebar (F2; `Settings::sidebar_tabs`).
    pub sidebar_tabs: bool,
    /// The pane header shows the session's listening TCP ports as a chip that opens
    /// `http://localhost:<port>` (the daemon reports them; in process there are none).
    pub ports_chip: bool,
    /// A global hotkey (`Settings::quick_terminal_hotkey`) or the palette shows a shell in
    /// `$HOME` in a window pinned to the top of the screen (F5).
    pub quick_terminal: bool,
    /// ⇧⌘X enters copy mode on the focused terminal (F3).
    pub copy_mode: bool,
    /// The terminal types macOS's text-editing keys (G1, Rex's Send Key defaults): ⌘← ^A,
    /// ⌘→ ^E, ⌘⌫ ^U, ⌥← ESC b, ⌥→ ESC f, unless a command holds the chord.
    pub text_edit_keys: bool,
    /// G5: keyboard scrollback (⌘PgUp / ⌘PgDn / ⌘Home / ⌘End), Reset Font Size (⌘0), Toggle
    /// Full Screen (⌃⌘F) and Select All in Pane.
    pub standard_chords: bool,
    /// Autobalance Splits (G8): with `Settings::autobalance_splits` on, a split or a pane
    /// close evens the tab's panes; a divider drag marks its split so that is kept.
    pub autobalance_splits: bool,
    /// Add repo asks the frontend for folders (`Effects::pick_folders`: macOS's folder
    /// picker) instead of opening the path band; the palette's Add repo by path… opens the
    /// band. Picked folders go through [`crate::workspace::WorkspaceCore::add_picked_repos`].
    pub folder_picker: bool,
    /// Rex tabs (Rex UI G18 / G20): closing a worktree's last tab jumps back to the tab viewed
    /// before (the R7 focus history), a selected tab or worktree that disappears falls back
    /// to the previous one, and in the sidebar layout (tabs Left / Right) each worktree has
    /// one tab list: saved tab groups are flattened and nothing makes new ones.
    pub rex_tabs: bool,
    /// Rex batch 2 (G17): ⇧⌘S swaps the sidebar layout and the horizontal tabs (Toggle
    /// Toolbar Layout).
    pub toolbar_layout: bool,
}

impl Features {
    /// Everything off: today's behaviour (the egui app).
    pub const NONE: Features = Features {
        program_status: false,
        agent_hooks: false,
        shell_marks: false,
        osc_notices: false,
        undo_close: false,
        rebuild_layout: false,
        full_palette: false,
        prompt_jumps: false,
        focus_history: false,
        activity: false,
        keybindings: false,
        sidebar_tabs: false,
        ports_chip: false,
        quick_terminal: false,
        copy_mode: false,
        text_edit_keys: false,
        standard_chords: false,
        autobalance_splits: false,
        folder_picker: false,
        rex_tabs: false,
        toolbar_layout: false,
    };

    /// The gpui app's set: everything on (Codex hooks stay a separate opt-in, see S9).
    pub const GPUI: Features = Features {
        program_status: true,
        agent_hooks: true,
        shell_marks: true,
        osc_notices: true,
        undo_close: true,
        rebuild_layout: true,
        full_palette: true,
        prompt_jumps: true,
        focus_history: true,
        activity: true,
        keybindings: true,
        sidebar_tabs: true,
        ports_chip: true,
        quick_terminal: true,
        copy_mode: true,
        text_edit_keys: true,
        standard_chords: true,
        autobalance_splits: true,
        folder_picker: true,
        rex_tabs: true,
        toolbar_layout: true,
    };

    /// Whether `c` may act: every command but the gpui-only ones always may; those only
    /// with their switch on. A gpui-only command without a switch here never acts (so adding
    /// one to `GPUI_ONLY` cannot reach the egui app by mistake).
    pub fn enables(self, c: Command) -> bool {
        match c {
            Command::UndoClose => self.undo_close,
            Command::ToggleActivity => self.activity,
            Command::PrevPrompt | Command::NextPrompt => self.prompt_jumps,
            Command::NavigateBack | Command::NavigateForward => self.focus_history,
            // Palette-only: reachable from the full palette alone.
            Command::BalanceSplits | Command::SplitBestFit => self.full_palette,
            Command::ReloadKeybindings => self.keybindings,
            Command::CopyDebugInfo => self.full_palette,
            Command::MuteTab | Command::MarkTabUnread => self.program_status,
            Command::ToggleSidebarTabs => self.sidebar_tabs,
            Command::ToggleQuickTerminal => self.quick_terminal,
            Command::CopyMode => self.copy_mode,
            Command::ScrollPageUp
            | Command::ScrollPageDown
            | Command::ScrollToTop
            | Command::ScrollToBottom
            | Command::ResetFontSize
            | Command::ToggleFullScreen
            | Command::SelectAllInPane => self.standard_chords,
            // Palette-only (G6): the prompt is the full palette's.
            Command::RenameTab | Command::RenamePane => self.full_palette,
            // Palette-only: the path band, once Add repo opens the folder picker.
            Command::AddRepoByPath => self.folder_picker,
            // G15: ⌘K's worktree picker is the full palette's launcher in another mode.
            Command::ChangeWorktree => self.full_palette,
            Command::ToggleToolbarLayout => self.toolbar_layout,
            c if GPUI_ONLY.contains(&c) => false,
            _ => true,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::LISTED;

    #[test]
    fn default_features_are_none() {
        assert_eq!(Features::default(), Features::NONE);
        for &c in GPUI_ONLY {
            assert!(!Features::NONE.enables(c), "{c:?}");
            assert!(Features::GPUI.enables(c), "{c:?}");
        }
        for &(c, _) in LISTED {
            assert!(Features::NONE.enables(c), "{c:?}");
        }
    }

    /// Each gpui-only command has its own switch: turning that one flag on enables it, and
    /// nothing else does (the `GPUI_ONLY` fallback arm answers false).
    #[test]
    fn gpui_only_commands_each_have_a_flag() {
        let singles: Vec<Features> = (0..20)
            .map(|i| {
                let mut f = Features::NONE;
                let flags = [
                    &mut f.program_status,
                    &mut f.agent_hooks,
                    &mut f.shell_marks,
                    &mut f.osc_notices,
                    &mut f.undo_close,
                    &mut f.rebuild_layout,
                    &mut f.full_palette,
                    &mut f.prompt_jumps,
                    &mut f.focus_history,
                    &mut f.activity,
                    &mut f.keybindings,
                    &mut f.sidebar_tabs,
                    &mut f.ports_chip,
                    &mut f.quick_terminal,
                    &mut f.copy_mode,
                    &mut f.text_edit_keys,
                    &mut f.standard_chords,
                    &mut f.autobalance_splits,
                    &mut f.folder_picker,
                    &mut f.toolbar_layout,
                ];
                *flags.into_iter().nth(i).unwrap() = true;
                f
            })
            .collect();
        for &c in GPUI_ONLY {
            let on = singles.iter().filter(|f| f.enables(c)).count();
            assert_eq!(on, 1, "{c:?} is enabled by exactly one flag");
        }
    }
}
