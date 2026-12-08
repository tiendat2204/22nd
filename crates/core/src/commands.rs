//! App keyboard shortcuts. On macOS everything without Cmd goes to the terminal; on Windows
//! plain Ctrl+letter does, and app commands use Ctrl+Shift, Alt+Shift or Windows conventions.

use crate::input::{Key, Modifiers};
pub use twenty2nd_os::Platform;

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
    /// Open the Settings window, or focus it when open (⌘, / Ctrl+,).
    OpenSettings,
    /// Open the quick-open launcher (⌘T and ⌘K): tabs, worktrees, commands and new tabs.
    OpenLauncher,
    /// A new tab running Claude with the account selected in the sidebar (⌘⌥T).
    NewClaudeTab,
    /// A new tab running Codex with the account selected in the sidebar (⌘⌥C).
    NewCodexTab,
    /// Show the focused pane alone over its tab, or restore the split (⌘⇧↩).
    ZoomPane,
    /// Hide or show the sidebar; the main column takes its width (⌘B).
    ToggleSidebar,
    /// Terminal text one point bigger / smaller, within the font size range (⌘+ / ⌘−).
    TermFontBigger,
    TermFontSmaller,
    // gpui only (`GPUI_ONLY`): chords in `chord_for` / `hint`, never from `command_for_on`.
    /// Reopen the last closed pane or tab while its session is still parked (⇧⌘T).
    UndoClose,
    /// Swap the sidebar list for the Activity list (⌘.).
    ToggleActivity,
    /// Scroll the focused terminal to the previous / next shell prompt (⌘↑ / ⌘↓).
    PrevPrompt,
    NextPrompt,
    /// Walk the focus history back / forward (⌥⌘[ / ⌥⌘]).
    NavigateBack,
    NavigateForward,
    /// Even out the focused tab's split ratios (palette-only).
    BalanceSplits,
    /// Split the focused pane across its longer side (palette-only; Rex binds ⌘↩).
    SplitBestFit,
    /// Read `keybindings.json` again (F4; palette only, no chord).
    ReloadKeybindings,
    /// Copy a plain-text debug report (versions, daemon, features, settings; no paths) to the
    /// clipboard (Rex `client.debug.copy`). Palette only: no chord.
    CopyDebugInfo,
    /// Mute the focused tab's notifications, sounds and badge count, or unmute it (palette
    /// only; the palette says "Unmute tab" while it is muted).
    MuteTab,
    /// Put the focused tab's latest seen Done back to unseen (palette only).
    MarkTabUnread,
    /// Show or hide the selected worktree's tabs in the sidebar (F2, Rex B2; the
    /// `sidebar_tabs` setting). Palette only: no chord.
    ToggleSidebarTabs,
    /// Show or hide the Quick Terminal (F5; its global hotkey is the
    /// `quick_terminal_hotkey` setting). Palette only: no chord.
    ToggleQuickTerminal,
    /// Enter or leave copy mode on the focused terminal (F3, Rex's Copy Mode): vim motions
    /// over the screen and scrollback, select, yank (⇧⌘X: Rex's ⇧⌘C is Show Changes here).
    CopyMode,
    /// G5 (Rex's Scroll Page Up / Down, Scroll to Top / Bottom): scroll the focused terminal
    /// a screen up / down (⌘PgUp / ⌘PgDn), or to the top / bottom of its scrollback
    /// (⌘Home / ⌘End).
    ScrollPageUp,
    ScrollPageDown,
    ScrollToTop,
    ScrollToBottom,
    /// Terminal text back to the default size (⌘0; G5, Rex's Reset Font Size).
    ResetFontSize,
    /// Enter or leave macOS full screen (⌃⌘F; G5, Rex's Toggle Full Screen).
    ToggleFullScreen,
    /// Select the focused terminal's visible screen (G5, Rex's Select All in Pane). Palette
    /// only, as in Rex: ⌘A stays the text fields'.
    SelectAllInPane,
    /// Name the focused tab (G6, Rex's Rename Tab): the palette asks for the text, prefilled
    /// with the current label; empty clears it. Palette only: no chord.
    RenameTab,
    /// Name the focused pane (G6, Rex's Rename Pane), as [`Command::RenameTab`]. Palette only.
    RenamePane,
    /// Add a repo by typing its path (the band with Tab completion). Palette only: with
    /// `Features::folder_picker`, Add repo opens the folder picker instead.
    AddRepoByPath,
    /// Rex's Change Session… (G15): the launcher as a picker of the worktrees and their tabs,
    /// with New worktree at the end (gpui ⌘K; its chord comes from
    /// `keybindings::default_chord`, egui's ⌘K stays the launcher).
    ChangeWorktree,
    /// Rex's Toggle Toolbar Layout (G17, ⇧⌘S): the sidebar layout (tabs Left) and the
    /// horizontal tabs (Above) swap; the choice is saved as `Settings::tab_bar_position`.
    ToggleToolbarLayout,
}

/// Keys handled by views, not by `take_commands`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ViewKey {
    Find,
    FindNext,
    FindPrev,
    CopySelection,
    Quit,
}

/// Commands the launcher lists, with the label it shows. The shortcut hint comes from [`hint`].
/// `NewTab` is the launcher's plain terminal: the launcher shortcut opens the launcher itself.
pub const LISTED: &[(Command, &str)] = &[
    (Command::NewTab, "New terminal tab"),
    (Command::CloseTab, "Close tab"),
    (Command::ClosePane, "Close pane"),
    (Command::SplitRight, "Split pane right"),
    (Command::SplitDown, "Split pane down"),
    (Command::SplitGroupRight, "Split group right"),
    (Command::SplitGroupDown, "Split group down"),
    (Command::FocusNextGroup, "Focus next group"),
    (Command::FocusPrevGroup, "Focus previous group"),
    (Command::FocusNextPane, "Focus next pane"),
    (Command::FocusPrevPane, "Focus previous pane"),
    (Command::NextTab, "Next tab"),
    (Command::PrevTab, "Previous tab"),
    (Command::NextWorktree, "Next worktree"),
    (Command::PrevWorktree, "Previous worktree"),
    (Command::AddRepo, "Add repo"),
    (Command::NewWorktree, "New worktree"),
    (Command::ToggleChanges, "Show or hide changes"),
    (Command::OpenSettings, "Open settings"),
    (Command::ZoomPane, "Zoom pane"),
    (Command::ToggleSidebar, "Show or hide sidebar"),
    (Command::TermFontBigger, "Bigger terminal text"),
    (Command::TermFontSmaller, "Smaller terminal text"),
];

/// Commands only the gpui app binds and runs: `command_for_on` (the egui app's path) never
/// returns them, and they do nothing unless their `Features` flag is on.
pub const GPUI_ONLY: &[Command] = &[
    Command::UndoClose,
    Command::ToggleActivity,
    Command::PrevPrompt,
    Command::NextPrompt,
    Command::NavigateBack,
    Command::NavigateForward,
    Command::BalanceSplits,
    Command::SplitBestFit,
    Command::ReloadKeybindings,
    Command::CopyDebugInfo,
    Command::MuteTab,
    Command::MarkTabUnread,
    Command::ToggleSidebarTabs,
    Command::ToggleQuickTerminal,
    Command::CopyMode,
    Command::ScrollPageUp,
    Command::ScrollPageDown,
    Command::ScrollToTop,
    Command::ScrollToBottom,
    Command::ResetFontSize,
    Command::ToggleFullScreen,
    Command::SelectAllInPane,
    Command::RenameTab,
    Command::RenamePane,
    Command::AddRepoByPath,
    Command::ChangeWorktree,
    Command::ToggleToolbarLayout,
];

/// What the full palette lists: [`LISTED`] followed by the [`GPUI_ONLY`] commands.
pub const PALETTE: &[(Command, &str)] = &[
    (Command::NewTab, "New terminal tab"),
    (Command::CloseTab, "Close tab"),
    (Command::ClosePane, "Close pane"),
    (Command::SplitRight, "Split pane right"),
    (Command::SplitDown, "Split pane down"),
    (Command::SplitGroupRight, "Split group right"),
    (Command::SplitGroupDown, "Split group down"),
    (Command::FocusNextGroup, "Focus next group"),
    (Command::FocusPrevGroup, "Focus previous group"),
    (Command::FocusNextPane, "Focus next pane"),
    (Command::FocusPrevPane, "Focus previous pane"),
    (Command::NextTab, "Next tab"),
    (Command::PrevTab, "Previous tab"),
    (Command::NextWorktree, "Next worktree"),
    (Command::PrevWorktree, "Previous worktree"),
    (Command::AddRepo, "Add repo"),
    (Command::NewWorktree, "New worktree"),
    (Command::ToggleChanges, "Show or hide changes"),
    (Command::OpenSettings, "Open settings"),
    (Command::ZoomPane, "Zoom pane"),
    (Command::ToggleSidebar, "Show or hide sidebar"),
    (Command::TermFontBigger, "Bigger terminal text"),
    (Command::TermFontSmaller, "Smaller terminal text"),
    (Command::UndoClose, "Undo close"),
    (Command::ToggleActivity, "Show or hide activity"),
    (Command::PrevPrompt, "Previous prompt"),
    (Command::NextPrompt, "Next prompt"),
    (Command::NavigateBack, "Navigate back"),
    (Command::NavigateForward, "Navigate forward"),
    (Command::BalanceSplits, "Balance splits"),
    (Command::SplitBestFit, "Split pane best fit"),
    (Command::ReloadKeybindings, "Reload keybindings"),
    (Command::CopyDebugInfo, "Copy debug info"),
    (Command::MuteTab, "Mute tab"),
    (Command::MarkTabUnread, "Mark tab as unread"),
    (Command::ToggleSidebarTabs, "Show or hide tabs in sidebar"),
    (Command::ToggleQuickTerminal, "Show or hide Quick Terminal"),
    (Command::CopyMode, "Copy mode"),
    (Command::ScrollPageUp, "Scroll page up"),
    (Command::ScrollPageDown, "Scroll page down"),
    (Command::ScrollToTop, "Scroll to top"),
    (Command::ScrollToBottom, "Scroll to bottom"),
    (Command::ResetFontSize, "Reset font size"),
    (Command::ToggleFullScreen, "Toggle full screen"),
    (Command::SelectAllInPane, "Select all in pane"),
    (Command::RenameTab, "Rename tab"),
    (Command::RenamePane, "Rename pane"),
    (Command::AddRepoByPath, "Add repo by path…"),
    (Command::ChangeWorktree, "Change worktree…"),
    (Command::ToggleToolbarLayout, "Toggle toolbar layout"),
];

/// The palette label of [`Command::MuteTab`] while the focused tab is muted.
pub const UNMUTE_TAB: &str = "Unmute tab";

/// Launcher hint text for `c` on `p` (empty when it has no shortcut).
pub fn hint(p: Platform, c: Command) -> &'static str {
    match p {
        Platform::Mac => match c {
            Command::NewTab | Command::SelectTab(_) | Command::ReloadKeybindings => "",
            Command::CloseTab => "⌘⇧W",
            Command::ClosePane => "⌘W",
            Command::SplitRight => "⌘D",
            Command::SplitDown => "⌘⇧D",
            Command::SplitGroupRight => "⌘\\",
            Command::SplitGroupDown => "⌘⇧\\",
            Command::FocusNextGroup => "⌘⌥→",
            Command::FocusPrevGroup => "⌘⌥←",
            Command::FocusNextPane => "⌘]",
            Command::FocusPrevPane => "⌘[",
            Command::NextTab => "⌘⇧]",
            Command::PrevTab => "⌘⇧[",
            Command::NextWorktree => "⌘⌥↓",
            Command::PrevWorktree => "⌘⌥↑",
            Command::AddRepo => "⌘O",
            Command::NewWorktree => "⌘N",
            Command::ToggleChanges => "⌘⇧C",
            Command::OpenSettings => "⌘,",
            Command::OpenLauncher => "⌘T",
            Command::NewClaudeTab => "⌘⌥T",
            Command::NewCodexTab => "⌘⌥C",
            Command::ZoomPane => "⌘⇧↩",
            Command::ToggleSidebar => "⌘B",
            Command::TermFontBigger => "⌘+",
            Command::TermFontSmaller => "⌘−",
            Command::UndoClose => "⇧⌘T",
            Command::ToggleActivity => "⌘.",
            Command::PrevPrompt => "⌘↑",
            Command::NextPrompt => "⌘↓",
            Command::NavigateBack => "⌥⌘[",
            Command::NavigateForward => "⌥⌘]",
            Command::CopyMode => "⇧⌘X",
            Command::ScrollPageUp => "⌘⇞",
            Command::ScrollPageDown => "⌘⇟",
            Command::ScrollToTop => "⌘↖",
            Command::ScrollToBottom => "⌘↘",
            Command::ResetFontSize => "⌘0",
            Command::ToggleFullScreen => "⌃⌘F",
            Command::MarkTabUnread => "⌥⌘U",
            Command::ToggleToolbarLayout => "⇧⌘S",
            Command::BalanceSplits
            | Command::SplitBestFit
            | Command::CopyDebugInfo
            | Command::MuteTab
            | Command::ChangeWorktree
            | Command::ToggleSidebarTabs
            | Command::ToggleQuickTerminal
            | Command::SelectAllInPane
            | Command::RenameTab
            | Command::RenamePane
            | Command::AddRepoByPath => "",
        },
        Platform::Windows => match c {
            Command::NewTab | Command::SelectTab(_) => "",
            Command::CloseTab => "Ctrl+F4",
            Command::ClosePane => "Ctrl+Shift+W",
            Command::SplitRight => "Alt+Shift+=",
            Command::SplitDown => "Alt+Shift+-",
            Command::SplitGroupRight => "Ctrl+Alt+Shift+=",
            Command::SplitGroupDown => "Ctrl+Alt+Shift+-",
            Command::FocusNextGroup => "Ctrl+Shift+PageDown",
            Command::FocusPrevGroup => "Ctrl+Shift+PageUp",
            Command::FocusNextPane => "Ctrl+Shift+]",
            Command::FocusPrevPane => "Ctrl+Shift+[",
            Command::NextTab => "Ctrl+Tab",
            Command::PrevTab => "Ctrl+Shift+Tab",
            Command::NextWorktree => "Ctrl+Shift+Down",
            Command::PrevWorktree => "Ctrl+Shift+Up",
            Command::AddRepo => "Ctrl+Shift+O",
            Command::NewWorktree => "Ctrl+Shift+N",
            Command::ToggleChanges => "Ctrl+Shift+G",
            Command::OpenSettings => "Ctrl+,",
            Command::OpenLauncher => "Ctrl+Shift+T",
            Command::NewClaudeTab => "Ctrl+Alt+T",
            Command::NewCodexTab => "Ctrl+Alt+C",
            Command::ZoomPane => "Ctrl+Shift+Enter",
            Command::ToggleSidebar => "Ctrl+Shift+B",
            Command::TermFontBigger => "Ctrl+=",
            Command::TermFontSmaller => "Ctrl+-",
            Command::UndoClose
            | Command::ToggleActivity
            | Command::PrevPrompt
            | Command::NextPrompt
            | Command::NavigateBack
            | Command::NavigateForward
            | Command::BalanceSplits
            | Command::SplitBestFit
            | Command::ReloadKeybindings
            | Command::CopyDebugInfo
            | Command::MuteTab
            | Command::MarkTabUnread
            | Command::ToggleSidebarTabs
            | Command::ToggleQuickTerminal
            | Command::CopyMode
            | Command::ScrollPageUp
            | Command::ScrollPageDown
            | Command::ScrollToTop
            | Command::ScrollToBottom
            | Command::ResetFontSize
            | Command::ToggleFullScreen
            | Command::SelectAllInPane
            | Command::RenameTab
            | Command::RenamePane
            | Command::AddRepoByPath
            | Command::ChangeWorktree
            | Command::ToggleToolbarLayout => "",
        },
    }
}

/// Hint text for the view-level key `vk` on `p` (the Shortcuts page lists Find and Copy).
pub fn view_hint(p: Platform, vk: ViewKey) -> &'static str {
    match p {
        Platform::Mac => match vk {
            ViewKey::Find => "⌘F",
            ViewKey::FindNext => "⌘G",
            ViewKey::FindPrev => "⌘⇧G",
            ViewKey::CopySelection => "⌘C",
            ViewKey::Quit => "⌘Q",
        },
        Platform::Windows => match vk {
            ViewKey::Find => "Ctrl+Shift+F",
            ViewKey::FindNext => "F3",
            ViewKey::FindPrev => "Shift+F3",
            ViewKey::CopySelection => "Ctrl+Shift+C",
            ViewKey::Quit => "Alt+F4",
        },
    }
}

/// The app command bound to `key` with modifiers `m` on platform `p`, if any. Pure, so the
/// Windows table is testable on a Mac.
pub fn command_for_on(p: Platform, key: Key, m: Modifiers) -> Option<Command> {
    match p {
        Platform::Mac => mac_command(key, m),
        Platform::Windows => windows_command(key, m),
    }
}

fn digit(k: Key) -> Option<usize> {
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
}

fn mac_command(key: Key, m: Modifiers) -> Option<Command> {
    if !m.mac_cmd || m.ctrl {
        return None;
    }
    if m.alt {
        return match key {
            Key::ArrowDown if !m.shift => Some(Command::NextWorktree),
            Key::ArrowUp if !m.shift => Some(Command::PrevWorktree),
            Key::ArrowRight if !m.shift => Some(Command::FocusNextGroup),
            Key::ArrowLeft if !m.shift => Some(Command::FocusPrevGroup),
            Key::T if !m.shift => Some(Command::NewClaudeTab),
            Key::C if !m.shift => Some(Command::NewCodexTab),
            _ => None,
        };
    }
    let command = match (key, m.shift) {
        (Key::T | Key::K, false) => Command::OpenLauncher,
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
        (Key::Comma, false) => Command::OpenSettings,
        // ⌘= and ⌘+; with Shift held (⌘⇧= is how a US layout types ⌘+) the layout reports
        // either symbol.
        (Key::Equals | Key::Plus, _) => Command::TermFontBigger,
        (Key::Minus, false) => Command::TermFontSmaller,
        (Key::Enter, true) => Command::ZoomPane,
        (Key::B, false) => Command::ToggleSidebar,
        (k, false) => Command::SelectTab(digit(k)?),
        _ => return None,
    };
    Some(command)
}

/// Windows: plain Ctrl+letter belongs to the terminal. AltGr layouts report AltGr as Ctrl+Alt,
/// so Ctrl+Alt+T/C/digit may shadow an AltGr character there: egui-winit emits no `Text`
/// while Ctrl is held, so this cannot be told apart per event. Owner hand-check item.
/// Ctrl+C/Ctrl+X never reach here as keys
/// (egui-winit turns them into `Event::Copy` / `Event::Cut`), so they are not mapped. Avoids
/// Ctrl+Alt+arrows (GPU drivers rotate the screen) and Ctrl+Shift+C/V/X (clipboard).
fn windows_command(key: Key, m: Modifiers) -> Option<Command> {
    if m.mac_cmd {
        return None;
    }
    // `=` and `+`: the layout reports either symbol with Shift held (egui has no `_` key).
    let plus = matches!(key, Key::Equals | Key::Plus);
    let minus = key == Key::Minus;
    let command = match (m.ctrl, m.alt, m.shift) {
        (true, false, true) => match key {
            Key::T | Key::K => Command::OpenLauncher,
            Key::W => Command::ClosePane,
            Key::CloseBracket | Key::CloseCurlyBracket => Command::FocusNextPane,
            Key::OpenBracket | Key::OpenCurlyBracket => Command::FocusPrevPane,
            Key::Tab => Command::PrevTab,
            Key::ArrowDown => Command::NextWorktree,
            Key::ArrowUp => Command::PrevWorktree,
            Key::PageDown => Command::FocusNextGroup,
            Key::PageUp => Command::FocusPrevGroup,
            Key::O => Command::AddRepo,
            Key::N => Command::NewWorktree,
            Key::G => Command::ToggleChanges,
            Key::Enter => Command::ZoomPane,
            Key::B => Command::ToggleSidebar,
            _ => return None,
        },
        (true, false, false) => match key {
            Key::F4 => Command::CloseTab,
            Key::Tab => Command::NextTab,
            Key::Comma => Command::OpenSettings,
            Key::Equals => Command::TermFontBigger,
            Key::Minus => Command::TermFontSmaller,
            _ => return None,
        },
        (true, true, false) => match key {
            Key::T => Command::NewClaudeTab,
            Key::C => Command::NewCodexTab,
            k => Command::SelectTab(digit(k)?),
        },
        (true, true, true) if plus => Command::SplitGroupRight,
        (true, true, true) if minus => Command::SplitGroupDown,
        (false, true, true) if plus => Command::SplitRight,
        (false, true, true) if minus => Command::SplitDown,
        _ => return None,
    };
    Some(command)
}

/// The view-level key bound to `key` with `m` on platform `p`, if any.
pub fn view_key_on(p: Platform, key: Key, m: Modifiers) -> Option<ViewKey> {
    match p {
        Platform::Mac => {
            if !m.mac_cmd || m.ctrl || m.alt {
                return None;
            }
            match (key, m.shift) {
                (Key::F, false) => Some(ViewKey::Find),
                (Key::G, false) => Some(ViewKey::FindNext),
                (Key::G, true) => Some(ViewKey::FindPrev),
                (Key::C, false) => Some(ViewKey::CopySelection),
                (Key::Q, false) => Some(ViewKey::Quit),
                _ => None,
            }
        }
        Platform::Windows => {
            if m.mac_cmd {
                return None;
            }
            match (m.ctrl, m.alt, m.shift, key) {
                (true, false, true, Key::F) => Some(ViewKey::Find),
                (false, false, false, Key::F3) => Some(ViewKey::FindNext),
                (false, false, true, Key::F3) => Some(ViewKey::FindPrev),
                // egui-winit turns Ctrl+Shift+C (and Ctrl+Insert) into `Event::Copy`, which the
                // terminal handles with the frame's Shift. Kept so a Ctrl+Shift+C key, should
                // one arrive, stays an app chord that copies (never ^C).
                (true, false, true, Key::C) => Some(ViewKey::CopySelection),
                (false, true, false, Key::F4) => Some(ViewKey::Quit),
                _ => None,
            }
        }
    }
}

/// A key with the modifiers that trigger it.
pub type Chord = (Key, Modifiers);

/// The chord tests press for `c` on `p` (the first binding when there are two). `None` for
/// commands without a shortcut (`NewTab`: the launcher lists it; the palette-only `MuteTab`
/// and `MarkTabUnread`) and for the [`GPUI_ONLY`] commands on Windows.
pub fn chord_for(p: Platform, c: Command) -> Option<Chord> {
    let cmd = Modifiers {
        mac_cmd: true,
        command: true,
        ..Modifiers::NONE
    };
    let ctrl = Modifiers {
        ctrl: true,
        command: true,
        ..Modifiers::NONE
    };
    let with = |m: Modifiers, alt: bool, shift: bool| Modifiers { alt, shift, ..m };
    let num = |n: usize| {
        [
            Key::Num1,
            Key::Num2,
            Key::Num3,
            Key::Num4,
            Key::Num5,
            Key::Num6,
            Key::Num7,
            Key::Num8,
            Key::Num9,
        ][n]
    };
    Some(match p {
        Platform::Mac => match c {
            Command::NewTab | Command::ReloadKeybindings => return None,
            Command::OpenLauncher => (Key::T, cmd),
            Command::NewClaudeTab => (Key::T, with(cmd, true, false)),
            Command::NewCodexTab => (Key::C, with(cmd, true, false)),
            Command::ClosePane => (Key::W, cmd),
            Command::CloseTab => (Key::W, with(cmd, false, true)),
            Command::SplitRight => (Key::D, cmd),
            Command::SplitDown => (Key::D, with(cmd, false, true)),
            Command::SplitGroupRight => (Key::Backslash, cmd),
            Command::SplitGroupDown => (Key::Backslash, with(cmd, false, true)),
            Command::FocusNextPane => (Key::CloseBracket, cmd),
            Command::FocusPrevPane => (Key::OpenBracket, cmd),
            Command::NextTab => (Key::CloseBracket, with(cmd, false, true)),
            Command::PrevTab => (Key::OpenBracket, with(cmd, false, true)),
            Command::SelectTab(n) => (num(n), cmd),
            Command::NextWorktree => (Key::ArrowDown, with(cmd, true, false)),
            Command::PrevWorktree => (Key::ArrowUp, with(cmd, true, false)),
            Command::FocusNextGroup => (Key::ArrowRight, with(cmd, true, false)),
            Command::FocusPrevGroup => (Key::ArrowLeft, with(cmd, true, false)),
            Command::AddRepo => (Key::O, cmd),
            Command::NewWorktree => (Key::N, cmd),
            Command::ToggleChanges => (Key::C, with(cmd, false, true)),
            Command::OpenSettings => (Key::Comma, cmd),
            Command::ZoomPane => (Key::Enter, with(cmd, false, true)),
            Command::ToggleSidebar => (Key::B, cmd),
            Command::TermFontBigger => (Key::Equals, cmd),
            Command::TermFontSmaller => (Key::Minus, cmd),
            Command::UndoClose => (Key::T, with(cmd, false, true)),
            Command::ToggleActivity => (Key::Period, cmd),
            Command::PrevPrompt => (Key::ArrowUp, cmd),
            Command::NextPrompt => (Key::ArrowDown, cmd),
            Command::NavigateBack => (Key::OpenBracket, with(cmd, true, false)),
            Command::NavigateForward => (Key::CloseBracket, with(cmd, true, false)),
            Command::CopyMode => (Key::X, with(cmd, false, true)),
            Command::ScrollPageUp => (Key::PageUp, cmd),
            Command::ScrollPageDown => (Key::PageDown, cmd),
            Command::ScrollToTop => (Key::Home, cmd),
            Command::ScrollToBottom => (Key::End, cmd),
            Command::ResetFontSize => (Key::Num0, cmd),
            Command::ToggleFullScreen => (Key::F, Modifiers { ctrl: true, ..cmd }),
            // Rex: Mark as Unread ⌥⌘U, Toggle Toolbar Layout ⇧⌘S (both free in egui).
            Command::MarkTabUnread => (Key::U, with(cmd, true, false)),
            Command::ToggleToolbarLayout => (Key::S, with(cmd, false, true)),
            // Rex's ⌘K: egui's ⌘K is the launcher, so the chord is gpui's alone
            // (`keybindings::default_chord`).
            Command::ChangeWorktree => return None,
            Command::BalanceSplits
            | Command::SplitBestFit
            | Command::CopyDebugInfo
            | Command::MuteTab
            | Command::ToggleSidebarTabs
            | Command::ToggleQuickTerminal
            | Command::SelectAllInPane
            | Command::RenameTab
            | Command::RenamePane
            | Command::AddRepoByPath => return None,
        },
        Platform::Windows => match c {
            Command::NewTab => return None,
            Command::OpenLauncher => (Key::T, with(ctrl, false, true)),
            Command::NewClaudeTab => (Key::T, with(ctrl, true, false)),
            Command::NewCodexTab => (Key::C, with(ctrl, true, false)),
            Command::ClosePane => (Key::W, with(ctrl, false, true)),
            Command::CloseTab => (Key::F4, ctrl),
            Command::SplitRight => (Key::Equals, with(Modifiers::NONE, true, true)),
            Command::SplitDown => (Key::Minus, with(Modifiers::NONE, true, true)),
            Command::SplitGroupRight => (Key::Equals, with(ctrl, true, true)),
            Command::SplitGroupDown => (Key::Minus, with(ctrl, true, true)),
            Command::FocusNextPane => (Key::CloseBracket, with(ctrl, false, true)),
            Command::FocusPrevPane => (Key::OpenBracket, with(ctrl, false, true)),
            Command::NextTab => (Key::Tab, ctrl),
            Command::PrevTab => (Key::Tab, with(ctrl, false, true)),
            Command::SelectTab(n) => (num(n), with(ctrl, true, false)),
            Command::NextWorktree => (Key::ArrowDown, with(ctrl, false, true)),
            Command::PrevWorktree => (Key::ArrowUp, with(ctrl, false, true)),
            Command::FocusNextGroup => (Key::PageDown, with(ctrl, false, true)),
            Command::FocusPrevGroup => (Key::PageUp, with(ctrl, false, true)),
            Command::AddRepo => (Key::O, with(ctrl, false, true)),
            Command::NewWorktree => (Key::N, with(ctrl, false, true)),
            Command::ToggleChanges => (Key::G, with(ctrl, false, true)),
            Command::OpenSettings => (Key::Comma, ctrl),
            Command::ZoomPane => (Key::Enter, with(ctrl, false, true)),
            Command::ToggleSidebar => (Key::B, with(ctrl, false, true)),
            Command::TermFontBigger => (Key::Equals, ctrl),
            Command::TermFontSmaller => (Key::Minus, ctrl),
            Command::UndoClose
            | Command::ToggleActivity
            | Command::PrevPrompt
            | Command::NextPrompt
            | Command::NavigateBack
            | Command::NavigateForward
            | Command::BalanceSplits
            | Command::SplitBestFit
            | Command::ReloadKeybindings
            | Command::CopyDebugInfo
            | Command::MuteTab
            | Command::MarkTabUnread
            | Command::ToggleSidebarTabs
            | Command::ToggleQuickTerminal
            | Command::CopyMode
            | Command::ScrollPageUp
            | Command::ScrollPageDown
            | Command::ScrollToTop
            | Command::ScrollToBottom
            | Command::ResetFontSize
            | Command::ToggleFullScreen
            | Command::SelectAllInPane
            | Command::RenameTab
            | Command::RenamePane
            | Command::AddRepoByPath
            | Command::ChangeWorktree
            | Command::ToggleToolbarLayout => return None,
        },
    })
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
        assert_eq!(
            command_for_on(Platform::Mac, Key::T, cmd()),
            Some(Command::OpenLauncher)
        );
    }

    #[test]
    fn cmd_d_split_right() {
        assert_eq!(
            command_for_on(Platform::Mac, Key::D, cmd()),
            Some(Command::SplitRight)
        );
    }

    #[test]
    fn cmd_shift_d_split_down() {
        assert_eq!(
            command_for_on(Platform::Mac, Key::D, cmd_shift()),
            Some(Command::SplitDown)
        );
    }

    #[test]
    fn cmd_w_close_pane_and_shift_closes_tab() {
        assert_eq!(
            command_for_on(Platform::Mac, Key::W, cmd()),
            Some(Command::ClosePane)
        );
        assert_eq!(
            command_for_on(Platform::Mac, Key::W, cmd_shift()),
            Some(Command::CloseTab)
        );
    }

    #[test]
    fn cmd_digits_select_tab() {
        assert_eq!(
            command_for_on(Platform::Mac, Key::Num1, cmd()),
            Some(Command::SelectTab(0))
        );
        assert_eq!(
            command_for_on(Platform::Mac, Key::Num5, cmd()),
            Some(Command::SelectTab(4))
        );
        assert_eq!(
            command_for_on(Platform::Mac, Key::Num9, cmd()),
            Some(Command::SelectTab(8))
        );
        assert_eq!(command_for_on(Platform::Mac, Key::Num0, cmd()), None);
    }

    #[test]
    fn cmd_brackets_focus_and_tabs() {
        assert_eq!(
            command_for_on(Platform::Mac, Key::CloseBracket, cmd()),
            Some(Command::FocusNextPane)
        );
        assert_eq!(
            command_for_on(Platform::Mac, Key::OpenBracket, cmd()),
            Some(Command::FocusPrevPane)
        );
        assert_eq!(
            command_for_on(Platform::Mac, Key::CloseBracket, cmd_shift()),
            Some(Command::NextTab)
        );
        assert_eq!(
            command_for_on(Platform::Mac, Key::OpenBracket, cmd_shift()),
            Some(Command::PrevTab)
        );
        // With Shift held the keyboard layout may report the shifted symbol instead.
        assert_eq!(
            command_for_on(Platform::Mac, Key::CloseCurlyBracket, cmd_shift()),
            Some(Command::NextTab)
        );
        assert_eq!(
            command_for_on(Platform::Mac, Key::OpenCurlyBracket, cmd_shift()),
            Some(Command::PrevTab)
        );
    }

    #[test]
    fn cmd_alt_arrows_worktree() {
        let m = Modifiers { alt: true, ..cmd() };
        assert_eq!(
            command_for_on(Platform::Mac, Key::ArrowDown, m),
            Some(Command::NextWorktree)
        );
        assert_eq!(
            command_for_on(Platform::Mac, Key::ArrowUp, m),
            Some(Command::PrevWorktree)
        );
        assert_eq!(command_for_on(Platform::Mac, Key::ArrowDown, cmd()), None);
        assert_eq!(
            command_for_on(Platform::Mac, Key::O, cmd()),
            Some(Command::AddRepo)
        );
        assert_eq!(
            command_for_on(Platform::Mac, Key::N, cmd()),
            Some(Command::NewWorktree)
        );
    }

    #[test]
    fn group_shortcuts_do_not_clash() {
        let alt = Modifiers { alt: true, ..cmd() };
        assert_eq!(
            command_for_on(Platform::Mac, Key::Backslash, cmd()),
            Some(Command::SplitGroupRight)
        );
        assert_eq!(
            command_for_on(Platform::Mac, Key::Backslash, cmd_shift()),
            Some(Command::SplitGroupDown)
        );
        assert_eq!(
            command_for_on(Platform::Mac, Key::Pipe, cmd_shift()),
            Some(Command::SplitGroupDown)
        );
        assert_eq!(
            command_for_on(Platform::Mac, Key::ArrowRight, alt),
            Some(Command::FocusNextGroup)
        );
        assert_eq!(
            command_for_on(Platform::Mac, Key::ArrowLeft, alt),
            Some(Command::FocusPrevGroup)
        );
        // In-tab splits and pane focus keep their keys; plain ⌘← / ⌘→ go to the terminal.
        assert_eq!(
            command_for_on(Platform::Mac, Key::D, cmd()),
            Some(Command::SplitRight)
        );
        assert_eq!(
            command_for_on(Platform::Mac, Key::D, cmd_shift()),
            Some(Command::SplitDown)
        );
        assert_eq!(command_for_on(Platform::Mac, Key::ArrowLeft, cmd()), None);
        assert_eq!(command_for_on(Platform::Mac, Key::ArrowRight, cmd()), None);
        assert_eq!(
            command_for_on(
                Platform::Mac,
                Key::ArrowLeft,
                Modifiers { shift: true, ..alt }
            ),
            None
        );
        // Every bound key maps to one command only.
        let keys = [
            Key::T,
            Key::K,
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
        // ⌘T and ⌘K are the one pair that share a command (the launcher).
        let mut seen = std::collections::HashMap::new();
        for k in keys {
            for m in [cmd(), cmd_shift(), alt] {
                if let Some(c) = command_for_on(Platform::Mac, k, m) {
                    let twin = c == Command::OpenLauncher && k == Key::K;
                    assert!(
                        twin || seen.insert(format!("{c:?}"), (k, m)).is_none(),
                        "{c:?} bound twice"
                    );
                }
            }
        }
    }

    #[test]
    fn launcher_shortcuts_are_free() {
        let alt = Modifiers { alt: true, ..cmd() };
        assert_eq!(
            command_for_on(Platform::Mac, Key::T, cmd()),
            Some(Command::OpenLauncher)
        );
        assert_eq!(
            command_for_on(Platform::Mac, Key::K, cmd()),
            Some(Command::OpenLauncher)
        );
        assert_eq!(
            command_for_on(Platform::Mac, Key::T, alt),
            Some(Command::NewClaudeTab)
        );
        assert_eq!(
            command_for_on(Platform::Mac, Key::C, alt),
            Some(Command::NewCodexTab)
        );
        // The neighbours keep their keys.
        assert_eq!(
            command_for_on(Platform::Mac, Key::C, cmd_shift()),
            Some(Command::ToggleChanges)
        );
        assert_eq!(command_for_on(Platform::Mac, Key::T, cmd_shift()), None);
        assert_eq!(command_for_on(Platform::Mac, Key::K, cmd_shift()), None);
        assert_eq!(command_for_on(Platform::Mac, Key::K, alt), None);
        assert_eq!(
            command_for_on(Platform::Mac, Key::T, Modifiers { shift: true, ..alt }),
            None
        );
        // Every key bound anywhere maps to one command; the launcher's list never names a
        // launcher command, and no hint is bound to two listed commands.
        let mut hints = std::collections::HashSet::new();
        for &(c, label) in LISTED {
            let hint = hint(Platform::Mac, c);
            assert!(!label.is_empty());
            assert!(
                !matches!(
                    c,
                    Command::OpenLauncher | Command::NewClaudeTab | Command::NewCodexTab
                ),
                "{c:?} is the launcher's own"
            );
            assert!(hint.is_empty() || hints.insert(hint), "hint {hint} twice");
        }
    }

    #[test]
    fn cmd_shift_c_toggles_changes() {
        assert_eq!(
            command_for_on(Platform::Mac, Key::C, cmd_shift()),
            Some(Command::ToggleChanges)
        );
        assert_eq!(command_for_on(Platform::Mac, Key::C, cmd()), None);
    }

    #[test]
    fn cmd_comma_opens_settings() {
        assert_eq!(
            command_for_on(Platform::Mac, Key::Comma, cmd()),
            Some(Command::OpenSettings)
        );
        assert_eq!(command_for_on(Platform::Mac, Key::Comma, cmd_shift()), None);
        assert_eq!(
            command_for_on(Platform::Mac, Key::Comma, Modifiers::NONE),
            None
        );
        assert_eq!(
            command_for_on(Platform::Windows, Key::Comma, ctrl()),
            Some(Command::OpenSettings)
        );
        assert_eq!(
            command_for_on(Platform::Windows, Key::Comma, win(true, false, true)),
            None
        );
        assert_eq!(hint(Platform::Mac, Command::OpenSettings), "⌘,");
        assert_eq!(hint(Platform::Windows, Command::OpenSettings), "Ctrl+,");
        assert!(LISTED.contains(&(Command::OpenSettings, "Open settings")));
    }

    #[test]
    fn font_chords_per_platform() {
        let mac = |k, m| command_for_on(Platform::Mac, k, m);
        // ⌘= and ⌘+, with or without the Shift a US layout needs for `+`.
        for k in [Key::Equals, Key::Plus] {
            assert_eq!(mac(k, cmd()), Some(Command::TermFontBigger), "{k:?}");
            assert_eq!(mac(k, cmd_shift()), Some(Command::TermFontBigger), "{k:?}");
            assert_eq!(mac(k, Modifiers::NONE), None);
        }
        assert_eq!(mac(Key::Minus, cmd()), Some(Command::TermFontSmaller));
        assert_eq!(mac(Key::Minus, Modifiers::NONE), None);
        assert_eq!(wcmd(Key::Equals, ctrl()), Some(Command::TermFontBigger));
        assert_eq!(wcmd(Key::Minus, ctrl()), Some(Command::TermFontSmaller));
        // Alt+Shift (pane splits) keep theirs.
        assert_eq!(
            wcmd(Key::Equals, win(false, true, true)),
            Some(Command::SplitRight)
        );
        assert_eq!(
            wcmd(Key::Minus, win(false, true, true)),
            Some(Command::SplitDown)
        );
        for (c, label) in [
            (Command::TermFontBigger, "Bigger terminal text"),
            (Command::TermFontSmaller, "Smaller terminal text"),
        ] {
            assert!(LISTED.contains(&(c, label)), "{c:?}");
        }
        assert_eq!(hint(Platform::Mac, Command::TermFontBigger), "⌘+");
        assert_eq!(hint(Platform::Mac, Command::TermFontSmaller), "⌘−");
        assert_eq!(hint(W, Command::TermFontBigger), "Ctrl+=");
        assert_eq!(hint(W, Command::TermFontSmaller), "Ctrl+-");
    }

    #[test]
    fn ctrl_and_plain_keys_not_intercepted() {
        assert_eq!(command_for_on(Platform::Mac, Key::D, Modifiers::CTRL), None);
        assert_eq!(command_for_on(Platform::Mac, Key::D, Modifiers::NONE), None);
        assert_eq!(command_for_on(Platform::Mac, Key::D, Modifiers::ALT), None);
        assert_eq!(
            command_for_on(Platform::Mac, Key::T, Modifiers::SHIFT),
            None
        );
    }

    fn ctrl() -> Modifiers {
        Modifiers {
            ctrl: true,
            command: true,
            ..Modifiers::NONE
        }
    }

    fn win(ctrl_: bool, alt: bool, shift: bool) -> Modifiers {
        Modifiers {
            ctrl: ctrl_,
            command: ctrl_,
            alt,
            shift,
            ..Modifiers::NONE
        }
    }

    const W: Platform = Platform::Windows;

    fn wcmd(key: Key, m: Modifiers) -> Option<Command> {
        command_for_on(W, key, m)
    }

    fn bound_commands() -> Vec<Command> {
        LISTED
            .iter()
            .map(|&(c, _)| c)
            .chain([
                Command::OpenLauncher,
                Command::NewClaudeTab,
                Command::NewCodexTab,
            ])
            .chain((0..9).map(Command::SelectTab))
            .collect()
    }

    #[test]
    fn windows_table() {
        let cs = win(true, false, true);
        let ca = win(true, true, false);
        let cas = win(true, true, true);
        let as_ = win(false, true, true);
        assert_eq!(wcmd(Key::T, cs), Some(Command::OpenLauncher));
        assert_eq!(wcmd(Key::K, cs), Some(Command::OpenLauncher));
        assert_eq!(wcmd(Key::T, ca), Some(Command::NewClaudeTab));
        assert_eq!(wcmd(Key::C, ca), Some(Command::NewCodexTab));
        assert_eq!(wcmd(Key::W, cs), Some(Command::ClosePane));
        assert_eq!(wcmd(Key::F4, ctrl()), Some(Command::CloseTab));
        for k in [Key::Equals, Key::Plus] {
            assert_eq!(wcmd(k, as_), Some(Command::SplitRight));
            assert_eq!(wcmd(k, cas), Some(Command::SplitGroupRight));
        }
        assert_eq!(wcmd(Key::Minus, as_), Some(Command::SplitDown));
        assert_eq!(wcmd(Key::Minus, cas), Some(Command::SplitGroupDown));
        for k in [Key::CloseBracket, Key::CloseCurlyBracket] {
            assert_eq!(wcmd(k, cs), Some(Command::FocusNextPane));
        }
        for k in [Key::OpenBracket, Key::OpenCurlyBracket] {
            assert_eq!(wcmd(k, cs), Some(Command::FocusPrevPane));
        }
        assert_eq!(wcmd(Key::Tab, ctrl()), Some(Command::NextTab));
        assert_eq!(wcmd(Key::Tab, cs), Some(Command::PrevTab));
        assert_eq!(wcmd(Key::Num1, ca), Some(Command::SelectTab(0)));
        assert_eq!(wcmd(Key::Num9, ca), Some(Command::SelectTab(8)));
        assert_eq!(wcmd(Key::Num0, ca), None);
        assert_eq!(wcmd(Key::ArrowDown, cs), Some(Command::NextWorktree));
        assert_eq!(wcmd(Key::ArrowUp, cs), Some(Command::PrevWorktree));
        assert_eq!(wcmd(Key::PageDown, cs), Some(Command::FocusNextGroup));
        assert_eq!(wcmd(Key::PageUp, cs), Some(Command::FocusPrevGroup));
        assert_eq!(wcmd(Key::O, cs), Some(Command::AddRepo));
        assert_eq!(wcmd(Key::N, cs), Some(Command::NewWorktree));
        assert_eq!(wcmd(Key::G, cs), Some(Command::ToggleChanges));
        assert_eq!(wcmd(Key::Comma, ctrl()), Some(Command::OpenSettings));
        let v = |k, m| view_key_on(W, k, m);
        assert_eq!(v(Key::F, cs), Some(ViewKey::Find));
        assert_eq!(v(Key::F3, Modifiers::NONE), Some(ViewKey::FindNext));
        assert_eq!(v(Key::F3, Modifiers::SHIFT), Some(ViewKey::FindPrev));
        assert_eq!(v(Key::C, cs), Some(ViewKey::CopySelection));
        assert_eq!(v(Key::Insert, ctrl()), None);
        assert_eq!(v(Key::F4, Modifiers::ALT), Some(ViewKey::Quit));
    }

    #[test]
    fn windows_plain_ctrl_letters_reach_terminal() {
        for k in Key::ALL {
            let name = k.name();
            if name.len() == 1 && name.chars().all(|c| c.is_ascii_alphabetic()) {
                assert_eq!(wcmd(*k, ctrl()), None, "Ctrl+{k:?}");
                assert_eq!(view_key_on(W, *k, ctrl()), None, "Ctrl+{k:?}");
            }
        }
    }

    #[test]
    fn windows_avoids_clipboard_chords() {
        let cs = win(true, false, true);
        for k in [Key::C, Key::V, Key::X] {
            assert_eq!(wcmd(k, cs), None);
            assert_eq!(wcmd(k, ctrl()), None);
        }
        assert_eq!(view_key_on(W, Key::C, cs), Some(ViewKey::CopySelection));
        assert_eq!(view_key_on(W, Key::V, cs), None);
        assert_eq!(view_key_on(W, Key::X, cs), None);
    }

    #[test]
    fn windows_no_ctrl_alt_arrows() {
        for k in [
            Key::ArrowUp,
            Key::ArrowDown,
            Key::ArrowLeft,
            Key::ArrowRight,
        ] {
            for shift in [false, true] {
                let m = win(true, true, shift);
                assert_eq!(wcmd(k, m), None);
                assert_eq!(view_key_on(W, k, m), None);
            }
        }
    }

    #[test]
    fn no_chord_is_bound_twice_on_either_platform() {
        for p in [Platform::Mac, Platform::Windows] {
            // Brute force every key x modifier combination: a chord is never both a command
            // and a view key.
            for &k in Key::ALL {
                for bits in 0..16u8 {
                    let ctrl_ = bits & 1 != 0;
                    let m = Modifiers {
                        ctrl: ctrl_,
                        alt: bits & 2 != 0,
                        shift: bits & 4 != 0,
                        mac_cmd: bits & 8 != 0,
                        command: ctrl_ || bits & 8 != 0,
                    };
                    assert!(
                        command_for_on(p, k, m).is_none() || view_key_on(p, k, m).is_none(),
                        "{p:?} {k:?} {m:?} is a command and a view key"
                    );
                }
            }
            // Every chord, alternates included: collect which commands claim it, compare with
            // each command's primary chord. Aliases differ from the primary only by key and
            // never equal another command's primary chord.
            let mut primaries = std::collections::HashMap::new();
            for c in bound_commands()
                .into_iter()
                .filter(|c| *c != Command::NewTab)
            {
                let (k, m) = chord_for(p, c).expect("bound");
                let key = (k, m.ctrl, m.alt, m.shift, m.mac_cmd);
                let clash = primaries.insert(key, c);
                assert!(clash.is_none(), "{p:?}: {c:?} and {clash:?} share a chord");
            }
            for &k in Key::ALL {
                for bits in 0..16u8 {
                    let ctrl_ = bits & 1 != 0;
                    let m = Modifiers {
                        ctrl: ctrl_,
                        alt: bits & 2 != 0,
                        shift: bits & 4 != 0,
                        mac_cmd: bits & 8 != 0,
                        command: ctrl_ || bits & 8 != 0,
                    };
                    let Some(c) = command_for_on(p, k, m) else {
                        continue;
                    };
                    let key = (k, m.ctrl, m.alt, m.shift, m.mac_cmd);
                    match primaries.get(&key) {
                        Some(owner) => assert_eq!(*owner, c, "{p:?} {k:?} {m:?}"),
                        None => {
                            let (pk, pm) = chord_for(p, c).expect("bound");
                            // ⌘+ is typed with Shift on a US layout: its shifted twins are
                            // the one alias that differs by a modifier.
                            let shifted_plus =
                                p == Platform::Mac && c == Command::TermFontBigger && m.shift;
                            let pm_shift = pm.shift || shifted_plus;
                            assert!(
                                (pm.ctrl, pm.alt, pm_shift, pm.mac_cmd)
                                    == (m.ctrl, m.alt, m.shift, m.mac_cmd)
                                    && (pk != k || shifted_plus),
                                "{p:?}: alias {k:?} {m:?} of {c:?} differs by more than the key"
                            );
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn new_chords_do_not_collide() {
        let enter = |m: Modifiers| (Key::Enter, m);
        let cases = [
            (Platform::Mac, Command::ZoomPane, enter(cmd_shift()), "⌘⇧↩"),
            (Platform::Mac, Command::ToggleSidebar, (Key::B, cmd()), "⌘B"),
            (
                W,
                Command::ZoomPane,
                enter(win(true, false, true)),
                "Ctrl+Shift+Enter",
            ),
            (
                W,
                Command::ToggleSidebar,
                (Key::B, win(true, false, true)),
                "Ctrl+Shift+B",
            ),
            (
                Platform::Mac,
                Command::TermFontBigger,
                (Key::Equals, cmd()),
                "⌘+",
            ),
            (
                Platform::Mac,
                Command::TermFontSmaller,
                (Key::Minus, cmd()),
                "⌘−",
            ),
            (W, Command::TermFontBigger, (Key::Equals, ctrl()), "Ctrl+="),
            (W, Command::TermFontSmaller, (Key::Minus, ctrl()), "Ctrl+-"),
        ];
        for (p, c, (k, m), h) in cases {
            assert_eq!(chord_for(p, c), Some((k, m)), "{p:?} {c:?}");
            assert_eq!(command_for_on(p, k, m), Some(c), "{p:?} {c:?}");
            assert_eq!(view_key_on(p, k, m), None, "{p:?} {c:?} is a view key");
            assert_eq!(hint(p, c), h);
            assert!(LISTED.iter().any(|&(l, _)| l == c), "{c:?} not listed");
            // No other command claims the chord as its own.
            for other in bound_commands().into_iter().filter(|o| *o != c) {
                if let Some((ok, om)) = chord_for(p, other) {
                    let same = (ok, om.ctrl, om.alt, om.shift, om.mac_cmd)
                        == (k, m.ctrl, m.alt, m.shift, m.mac_cmd);
                    assert!(!same, "{p:?}: {c:?} collides with {other:?}");
                }
            }
        }
        // The neighbours keep theirs: plain Enter and ⌘↩ reach the terminal; Ctrl+B is ^B.
        assert_eq!(command_for_on(Platform::Mac, Key::Enter, cmd()), None);
        assert_eq!(command_for_on(Platform::Mac, Key::B, cmd_shift()), None);
        assert_eq!(wcmd(Key::B, ctrl()), None);
        assert_eq!(wcmd(Key::Enter, ctrl()), None);
        // Font size: ⌘0 stays free (tab digits start at 1); Ctrl+Shift+= / Ctrl+Shift+- stay
        // free on Windows, Alt+Shift splits keep theirs.
        assert_eq!(command_for_on(Platform::Mac, Key::Num0, cmd()), None);
        assert_eq!(wcmd(Key::Equals, win(true, false, true)), None);
        assert_eq!(wcmd(Key::Minus, win(true, false, true)), None);
        assert_eq!(
            command_for_on(Platform::Mac, Key::Minus, cmd_shift()),
            None,
            "⌘⇧− is free"
        );
    }

    #[test]
    fn chord_for_roundtrips() {
        for p in [Platform::Mac, Platform::Windows] {
            assert_eq!(chord_for(p, Command::NewTab), None);
            for c in bound_commands()
                .into_iter()
                .filter(|c| *c != Command::NewTab)
            {
                let (k, m) = chord_for(p, c).expect("bound");
                assert_eq!(command_for_on(p, k, m), Some(c), "{p:?} {c:?}");
            }
        }
    }

    #[test]
    fn hints_unique_per_platform() {
        for p in [Platform::Mac, Platform::Windows] {
            let mut seen = std::collections::HashSet::new();
            for c in bound_commands() {
                let h = hint(p, c);
                assert!(h.is_empty() || seen.insert(h), "{p:?}: hint {h} twice");
            }
        }
        assert_eq!(hint(W, Command::CloseTab), "Ctrl+F4");
    }

    #[test]
    fn mac_hints_unchanged() {
        let want = [
            "",
            "⌘⇧W",
            "⌘W",
            "⌘D",
            "⌘⇧D",
            "⌘\\",
            "⌘⇧\\",
            "⌘⌥→",
            "⌘⌥←",
            "⌘]",
            "⌘[",
            "⌘⇧]",
            "⌘⇧[",
            "⌘⌥↓",
            "⌘⌥↑",
            "⌘O",
            "⌘N",
            "⌘⇧C",
            "⌘,",
            "⌘⇧↩",
            "⌘B",
            "⌘+",
            "⌘−",
        ];
        let got: Vec<_> = LISTED
            .iter()
            .map(|&(c, _)| hint(Platform::Mac, c))
            .collect();
        assert_eq!(got, want);
    }
}

/// Rex-adopt scaffold (A0): the gpui-only commands leave the egui chord tables untouched.
#[cfg(test)]
mod gpui_only_tests {
    use super::*;

    const M: Platform = Platform::Mac;
    const W: Platform = Platform::Windows;

    /// Bits: 1 alt, 2 ctrl, 4 shift, 8 mac_cmd (`command` follows ctrl or mac_cmd).
    fn mods(bits: u8) -> Modifiers {
        Modifiers {
            alt: bits & 1 != 0,
            ctrl: bits & 2 != 0,
            shift: bits & 4 != 0,
            mac_cmd: bits & 8 != 0,
            command: bits & 10 != 0,
        }
    }

    /// Every chord `command_for_on` answered before the gpui-only commands existed (captured
    /// from `mac_command` / `windows_command` at 408fac1).
    const BEFORE: &[(Platform, Key, u8, Command)] = &[
        (M, Key::ArrowDown, 9, Command::NextWorktree),
        (M, Key::ArrowLeft, 9, Command::FocusPrevGroup),
        (M, Key::ArrowRight, 9, Command::FocusNextGroup),
        (M, Key::ArrowUp, 9, Command::PrevWorktree),
        (M, Key::Enter, 12, Command::ZoomPane),
        (M, Key::Comma, 8, Command::OpenSettings),
        (M, Key::Minus, 8, Command::TermFontSmaller),
        (M, Key::Plus, 8, Command::TermFontBigger),
        (M, Key::Plus, 12, Command::TermFontBigger),
        (M, Key::Equals, 8, Command::TermFontBigger),
        (M, Key::Equals, 12, Command::TermFontBigger),
        (M, Key::OpenBracket, 8, Command::FocusPrevPane),
        (M, Key::OpenBracket, 12, Command::PrevTab),
        (M, Key::CloseBracket, 8, Command::FocusNextPane),
        (M, Key::CloseBracket, 12, Command::NextTab),
        (M, Key::OpenCurlyBracket, 12, Command::PrevTab),
        (M, Key::CloseCurlyBracket, 12, Command::NextTab),
        (M, Key::Backslash, 8, Command::SplitGroupRight),
        (M, Key::Backslash, 12, Command::SplitGroupDown),
        (M, Key::Pipe, 12, Command::SplitGroupDown),
        (M, Key::Num1, 8, Command::SelectTab(0)),
        (M, Key::Num2, 8, Command::SelectTab(1)),
        (M, Key::Num3, 8, Command::SelectTab(2)),
        (M, Key::Num4, 8, Command::SelectTab(3)),
        (M, Key::Num5, 8, Command::SelectTab(4)),
        (M, Key::Num6, 8, Command::SelectTab(5)),
        (M, Key::Num7, 8, Command::SelectTab(6)),
        (M, Key::Num8, 8, Command::SelectTab(7)),
        (M, Key::Num9, 8, Command::SelectTab(8)),
        (M, Key::B, 8, Command::ToggleSidebar),
        (M, Key::C, 9, Command::NewCodexTab),
        (M, Key::C, 12, Command::ToggleChanges),
        (M, Key::D, 8, Command::SplitRight),
        (M, Key::D, 12, Command::SplitDown),
        (M, Key::K, 8, Command::OpenLauncher),
        (M, Key::N, 8, Command::NewWorktree),
        (M, Key::O, 8, Command::AddRepo),
        (M, Key::T, 8, Command::OpenLauncher),
        (M, Key::T, 9, Command::NewClaudeTab),
        (M, Key::W, 8, Command::ClosePane),
        (M, Key::W, 12, Command::CloseTab),
        (W, Key::ArrowDown, 6, Command::NextWorktree),
        (W, Key::ArrowUp, 6, Command::PrevWorktree),
        (W, Key::Tab, 2, Command::NextTab),
        (W, Key::Tab, 6, Command::PrevTab),
        (W, Key::Enter, 6, Command::ZoomPane),
        (W, Key::PageUp, 6, Command::FocusPrevGroup),
        (W, Key::PageDown, 6, Command::FocusNextGroup),
        (W, Key::Comma, 2, Command::OpenSettings),
        (W, Key::Minus, 2, Command::TermFontSmaller),
        (W, Key::Minus, 5, Command::SplitDown),
        (W, Key::Minus, 7, Command::SplitGroupDown),
        (W, Key::Plus, 5, Command::SplitRight),
        (W, Key::Plus, 7, Command::SplitGroupRight),
        (W, Key::Equals, 2, Command::TermFontBigger),
        (W, Key::Equals, 5, Command::SplitRight),
        (W, Key::Equals, 7, Command::SplitGroupRight),
        (W, Key::OpenBracket, 6, Command::FocusPrevPane),
        (W, Key::CloseBracket, 6, Command::FocusNextPane),
        (W, Key::OpenCurlyBracket, 6, Command::FocusPrevPane),
        (W, Key::CloseCurlyBracket, 6, Command::FocusNextPane),
        (W, Key::Num1, 3, Command::SelectTab(0)),
        (W, Key::Num2, 3, Command::SelectTab(1)),
        (W, Key::Num3, 3, Command::SelectTab(2)),
        (W, Key::Num4, 3, Command::SelectTab(3)),
        (W, Key::Num5, 3, Command::SelectTab(4)),
        (W, Key::Num6, 3, Command::SelectTab(5)),
        (W, Key::Num7, 3, Command::SelectTab(6)),
        (W, Key::Num8, 3, Command::SelectTab(7)),
        (W, Key::Num9, 3, Command::SelectTab(8)),
        (W, Key::B, 6, Command::ToggleSidebar),
        (W, Key::C, 3, Command::NewCodexTab),
        (W, Key::G, 6, Command::ToggleChanges),
        (W, Key::K, 6, Command::OpenLauncher),
        (W, Key::N, 6, Command::NewWorktree),
        (W, Key::O, 6, Command::AddRepo),
        (W, Key::T, 3, Command::NewClaudeTab),
        (W, Key::T, 6, Command::OpenLauncher),
        (W, Key::W, 6, Command::ClosePane),
        (W, Key::F4, 2, Command::CloseTab),
    ];

    #[test]
    fn egui_chords_unchanged() {
        for p in [M, W] {
            for &k in Key::ALL {
                for bits in 0..16u8 {
                    let got = command_for_on(p, k, mods(bits));
                    if let Some(c) = got {
                        assert!(!GPUI_ONLY.contains(&c), "{p:?} {k:?} {bits}: {c:?}");
                    }
                    let want = BEFORE
                        .iter()
                        .find(|&&(bp, bk, bb, _)| bp == p && bk == k && bb == bits)
                        .map(|&(_, _, _, c)| c);
                    assert_eq!(got, want, "{p:?} {k:?} bits {bits}");
                }
            }
        }
    }

    #[test]
    fn gpui_only_commands_have_mac_chords() {
        let cmd = Modifiers {
            mac_cmd: true,
            command: true,
            ..Modifiers::NONE
        };
        let cmd_shift = Modifiers { shift: true, ..cmd };
        let cmd_alt = Modifiers { alt: true, ..cmd };
        let want = [
            (Command::UndoClose, (Key::T, cmd_shift)),
            (Command::ToggleActivity, (Key::Period, cmd)),
            (Command::PrevPrompt, (Key::ArrowUp, cmd)),
            (Command::NextPrompt, (Key::ArrowDown, cmd)),
            (Command::NavigateBack, (Key::OpenBracket, cmd_alt)),
            (Command::NavigateForward, (Key::CloseBracket, cmd_alt)),
            (Command::CopyMode, (Key::X, cmd_shift)),
            // G5: Rex's scrollback and standard chords.
            (Command::ScrollPageUp, (Key::PageUp, cmd)),
            (Command::ScrollPageDown, (Key::PageDown, cmd)),
            (Command::ScrollToTop, (Key::Home, cmd)),
            (Command::ScrollToBottom, (Key::End, cmd)),
            (Command::ResetFontSize, (Key::Num0, cmd)),
            (
                Command::ToggleFullScreen,
                (Key::F, Modifiers { ctrl: true, ..cmd }),
            ),
            // Rex batch 2 (G15-G17 and §5): Mark as Unread, Toggle Toolbar Layout.
            (Command::MarkTabUnread, (Key::U, cmd_alt)),
            (Command::ToggleToolbarLayout, (Key::S, cmd_shift)),
        ];
        assert_eq!(
            want.len() + PALETTE_ONLY.len() + GPUI_KEYMAP_ONLY.len(),
            GPUI_ONLY.len()
        );
        for (c, chord) in want {
            assert!(GPUI_ONLY.contains(&c), "{c:?}");
            assert_eq!(chord_for(M, c), Some(chord), "{c:?}");
            assert_eq!(chord_for(W, c), None, "{c:?}");
            assert_eq!(hint(W, c), "", "{c:?}");
            assert!(!hint(M, c).is_empty(), "{c:?}");
            // No egui command shares the chord.
            assert_eq!(command_for_on(M, chord.0, chord.1), None, "{c:?}");
            assert_eq!(view_key_on(M, chord.0, chord.1), None, "{c:?}");
        }
        assert_eq!(hint(M, Command::UndoClose), "⇧⌘T");
        assert_eq!(hint(M, Command::CopyMode), "⇧⌘X");
        assert_eq!(hint(M, Command::ResetFontSize), "⌘0");
        assert_eq!(hint(M, Command::ToggleFullScreen), "⌃⌘F");
        assert_eq!(hint(M, Command::MarkTabUnread), "⌥⌘U");
        assert_eq!(hint(M, Command::ToggleToolbarLayout), "⇧⌘S");
        // Rex's ⌘K Change Worktree: egui's ⌘K stays the launcher, so its chord is the gpui
        // keymap's alone (`keybindings::default_chord`).
        for c in GPUI_KEYMAP_ONLY {
            assert!(GPUI_ONLY.contains(&c), "{c:?}");
            for p in [M, W] {
                assert_eq!(chord_for(p, c), None, "{p:?} {c:?}");
                assert_eq!(hint(p, c), "", "{p:?} {c:?}");
            }
        }
        // ⌘0 was free: the tab digits start at ⌘1.
        assert_eq!(command_for_on(M, Key::Num0, cmd), None);
        // Palette-only: no chord and no hint on either platform.
        for c in PALETTE_ONLY {
            assert!(GPUI_ONLY.contains(&c), "{c:?}");
            for p in [M, W] {
                assert_eq!(chord_for(p, c), None, "{p:?} {c:?}");
                assert_eq!(hint(p, c), "", "{p:?} {c:?}");
            }
        }
    }

    /// The gpui-only commands the palette alone runs (E3: Balance Splits, Split Best Fit; ⌘↩
    /// for the latter is the owner's call). Mark Tab Unread left for ⌥⌘U (Rex batch 2).
    const PALETTE_ONLY: [Command; 11] = [
        Command::BalanceSplits,
        Command::SplitBestFit,
        Command::ReloadKeybindings,
        Command::CopyDebugInfo,
        Command::MuteTab,
        Command::ToggleSidebarTabs,
        Command::ToggleQuickTerminal,
        Command::SelectAllInPane,
        Command::RenameTab,
        Command::RenamePane,
        Command::AddRepoByPath,
    ];

    /// The gpui-only commands whose chord only the gpui keymap has (it would clash with an
    /// egui chord in `chord_for`).
    const GPUI_KEYMAP_ONLY: [Command; 1] = [Command::ChangeWorktree];

    #[test]
    fn listed_is_unchanged() {
        assert_eq!(LISTED.len(), 23);
        for &(c, _) in LISTED {
            assert!(!GPUI_ONLY.contains(&c), "{c:?}");
        }
    }

    #[test]
    fn palette_is_listed_plus_gpui_only() {
        let (head, tail) = PALETTE.split_at(LISTED.len());
        assert_eq!(head, LISTED);
        let tail: Vec<Command> = tail.iter().map(|&(c, _)| c).collect();
        assert_eq!(tail, GPUI_ONLY);
        for &(c, label) in PALETTE {
            assert!(!label.is_empty(), "{c:?}");
        }
    }
}
