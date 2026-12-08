//! Rebindable shortcuts (Rex "Change Shortcut…", F4): the user's `keybindings.json` in the 22nd
//! home, merged over the gpui app's default table ([`default_chord`]: the macOS chord table
//! `commands::chord_for` with Rex's keys over it, batch 2). Only the gpui app reads the file
//! (`Features::keybindings`) or this table; the egui app keeps its fixed one.
//!
//! The file is a JSON array; each entry names a command by its id ([`IDS`]) and gives its keys
//! in gpui keystroke syntax, or `null` to unbind it:
//!
//! ```json
//! [
//!   { "command": "undo_close", "keys": "cmd-alt-z" },
//!   { "command": "toggle_sidebar", "keys": null }
//! ]
//! ```
//!
//! A bad entry (unknown command, bad keys) is skipped with a warning; the rest applies. Two
//! commands on one chord: the later wins (file entries come after the defaults, and a later
//! entry after an earlier one) and the earlier loses that chord, with a warning.

use std::path::Path;

use crate::commands::{chord_for, hint, view_key_on, Chord, Command, Platform};
use crate::input::{Key, Modifiers};

/// The file's name in the 22nd home.
pub const FILE: &str = "keybindings.json";

/// Every rebindable command and its id in `keybindings.json`: a public file format, so an id
/// never changes once shipped (`ids_are_pinned`). Snake case of the variant name; the tab
/// digits count from 1 as their chords do.
pub const IDS: &[(Command, &str)] = &[
    (Command::NewTab, "new_tab"),
    (Command::CloseTab, "close_tab"),
    (Command::ClosePane, "close_pane"),
    (Command::SplitRight, "split_right"),
    (Command::SplitDown, "split_down"),
    (Command::FocusNextPane, "focus_next_pane"),
    (Command::FocusPrevPane, "focus_prev_pane"),
    (Command::NextTab, "next_tab"),
    (Command::PrevTab, "prev_tab"),
    (Command::SelectTab(0), "select_tab_1"),
    (Command::SelectTab(1), "select_tab_2"),
    (Command::SelectTab(2), "select_tab_3"),
    (Command::SelectTab(3), "select_tab_4"),
    (Command::SelectTab(4), "select_tab_5"),
    (Command::SelectTab(5), "select_tab_6"),
    (Command::SelectTab(6), "select_tab_7"),
    (Command::SelectTab(7), "select_tab_8"),
    (Command::SelectTab(8), "select_tab_9"),
    (Command::NextWorktree, "next_worktree"),
    (Command::PrevWorktree, "prev_worktree"),
    (Command::AddRepo, "add_repo"),
    (Command::NewWorktree, "new_worktree"),
    (Command::SplitGroupRight, "split_group_right"),
    (Command::SplitGroupDown, "split_group_down"),
    (Command::FocusNextGroup, "focus_next_group"),
    (Command::FocusPrevGroup, "focus_prev_group"),
    (Command::ToggleChanges, "toggle_changes"),
    (Command::OpenSettings, "open_settings"),
    (Command::OpenLauncher, "open_launcher"),
    (Command::NewClaudeTab, "new_claude_tab"),
    (Command::NewCodexTab, "new_codex_tab"),
    (Command::ZoomPane, "zoom_pane"),
    (Command::ToggleSidebar, "toggle_sidebar"),
    (Command::TermFontBigger, "term_font_bigger"),
    (Command::TermFontSmaller, "term_font_smaller"),
    (Command::UndoClose, "undo_close"),
    (Command::ToggleActivity, "toggle_activity"),
    (Command::PrevPrompt, "prev_prompt"),
    (Command::NextPrompt, "next_prompt"),
    (Command::NavigateBack, "navigate_back"),
    (Command::NavigateForward, "navigate_forward"),
    (Command::BalanceSplits, "balance_splits"),
    (Command::SplitBestFit, "split_best_fit"),
    (Command::ReloadKeybindings, "reload_keybindings"),
    (Command::CopyDebugInfo, "copy_debug_info"),
    (Command::MuteTab, "mute_tab"),
    (Command::MarkTabUnread, "mark_tab_unread"),
    (Command::ToggleSidebarTabs, "toggle_sidebar_tabs"),
    (Command::ToggleQuickTerminal, "toggle_quick_terminal"),
    (Command::CopyMode, "copy_mode"),
    (Command::ScrollPageUp, "scroll_page_up"),
    (Command::ScrollPageDown, "scroll_page_down"),
    (Command::ScrollToTop, "scroll_to_top"),
    (Command::ScrollToBottom, "scroll_to_bottom"),
    (Command::ResetFontSize, "reset_font_size"),
    (Command::ToggleFullScreen, "toggle_full_screen"),
    (Command::SelectAllInPane, "select_all_in_pane"),
    (Command::RenameTab, "rename_tab"),
    (Command::RenamePane, "rename_pane"),
    (Command::AddRepoByPath, "add_repo_by_path"),
    (Command::ChangeWorktree, "change_worktree"),
    (Command::ToggleToolbarLayout, "toggle_toolbar_layout"),
];

/// `c`'s id in `keybindings.json` (`None`: not rebindable, e.g. `SelectTab(9)`).
pub fn id_of(c: Command) -> Option<&'static str> {
    IDS.iter().find(|&&(k, _)| k == c).map(|&(_, id)| id)
}

/// The command named `id` in `keybindings.json`.
pub fn command_of_id(id: &str) -> Option<Command> {
    IDS.iter().find(|&&(_, k)| k == id).map(|&(c, _)| c)
}

/// `key`'s name in gpui keystroke syntax ("down", "[", "a", "f3").
pub fn key_name(key: Key) -> String {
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

/// Keys a chord in the file may use: letters, digits, F1–F20, arrows, the editing keys and
/// the punctuation the default table uses (no media, browser or modifier keys).
fn bindable(k: Key) -> bool {
    !matches!(
        k,
        Key::Copy
            | Key::Cut
            | Key::Paste
            | Key::F21
            | Key::F22
            | Key::F23
            | Key::F24
            | Key::F25
            | Key::F26
            | Key::F27
            | Key::F28
            | Key::F29
            | Key::F30
            | Key::F31
            | Key::F32
            | Key::F33
            | Key::F34
            | Key::F35
    ) && (k as usize) <= Key::F35 as usize
}

/// The Cmd chord (macOS), as `chord_for` builds it.
fn cmd() -> Modifiers {
    Modifiers {
        mac_cmd: true,
        command: true,
        ..Modifiers::NONE
    }
}

/// Chords the views keep (Find, Find Next / Previous, Copy, Paste, Quit) and the gpui menu's
/// Hide ⌘H, Hide Others ⌥⌘H and Minimize ⌘M (F7): not rebindable onto.
fn reserved(c: Chord) -> bool {
    let (k, m) = c;
    let alt_cmd = Modifiers { alt: true, ..cmd() };
    view_key_on(Platform::Mac, k, m).is_some()
        || [
            (Key::V, cmd()),
            (Key::H, cmd()),
            (Key::H, alt_cmd),
            (Key::M, cmd()),
        ]
        .contains(&(k, m))
}

/// Parse `cmd-shift-t` (gpui keystroke syntax; modifiers `cmd`, `ctrl`, `alt`, `shift` in any
/// order, then one key). The chord needs Cmd, Ctrl or Alt.
pub fn parse_chord(text: &str) -> Result<Chord, String> {
    let lower = text.trim().to_ascii_lowercase();
    let mut rest = lower.as_str();
    let mut m = Modifiers::NONE;
    // The key itself may be `-` ("cmd--"): a prefix counts only with something after it.
    while let Some((head, tail)) = rest.split_once('-').filter(|(_, t)| !t.is_empty()) {
        match head {
            "cmd" => m = m | cmd(),
            "ctrl" => m.ctrl = true,
            "alt" => m.alt = true,
            "shift" => m.shift = true,
            _ => return Err(format!("unknown modifier \"{head}\" in \"{text}\"")),
        }
        rest = tail;
    }
    let key = Key::ALL
        .iter()
        .copied()
        .filter(|&k| bindable(k))
        .find(|&k| key_name(k) == rest)
        .ok_or_else(|| format!("unknown key \"{rest}\" in \"{text}\""))?;
    if !(m.mac_cmd || m.ctrl || m.alt) {
        return Err(format!("\"{text}\" needs cmd, ctrl or alt"));
    }
    if reserved((key, m)) {
        return Err(format!(
            "\"{text}\" is reserved (find, copy, paste, quit, hide or minimize)"
        ));
    }
    Ok((key, m))
}

/// `c` as a macOS menu shows it: ⌃⌥⇧⌘ then the key (`⇧⌘T`, `⌥⌘↓`).
pub fn mac_hint(c: Chord) -> String {
    let (key, m) = c;
    let mut s = String::new();
    for (on, glyph) in [
        (m.ctrl, "⌃"),
        (m.alt, "⌥"),
        (m.shift, "⇧"),
        (m.mac_cmd || m.command, "⌘"),
    ] {
        if on {
            s.push_str(glyph);
        }
    }
    let k = match key {
        Key::ArrowUp => "↑".to_owned(),
        Key::ArrowDown => "↓".to_owned(),
        Key::ArrowLeft => "←".to_owned(),
        Key::ArrowRight => "→".to_owned(),
        Key::Enter => "↩".to_owned(),
        Key::Tab => "⇥".to_owned(),
        Key::Space => "Space".to_owned(),
        Key::Backspace => "⌫".to_owned(),
        Key::Delete => "⌦".to_owned(),
        Key::Escape => "⎋".to_owned(),
        Key::Home => "↖".to_owned(),
        Key::End => "↘".to_owned(),
        Key::PageUp => "⇞".to_owned(),
        Key::PageDown => "⇟".to_owned(),
        Key::Minus => "−".to_owned(),
        other => key_name(other).to_uppercase(),
    };
    s.push_str(&k);
    s
}

/// The gpui app's default chord for `c`: the macOS table ([`chord_for`]) with Rex's keys over
/// it (batch 2, spec §5 and G15-G17): ⌘T New Tab, ⌘K Change Worktree…, ⇧⌘P the command
/// palette (the full launcher), ⌘/ the sidebar (⌘B stays as a twin), ⌥⌘W Close Tab (⇧⌘W
/// stays as a twin). The egui app never reads this: its ⌘T and ⌘K stay the launcher.
pub fn default_chord(c: Command) -> Option<Chord> {
    let shift = Modifiers {
        shift: true,
        ..cmd()
    };
    let alt = Modifiers { alt: true, ..cmd() };
    match c {
        Command::NewTab => Some((Key::T, cmd())),
        Command::ChangeWorktree => Some((Key::K, cmd())),
        Command::OpenLauncher => Some((Key::P, shift)),
        Command::ToggleSidebar => Some((Key::Slash, cmd())),
        Command::CloseTab => Some((Key::W, alt)),
        c => chord_for(Platform::Mac, c),
    }
}

/// The hint the gpui app shows for `c` on `p` with the default table: the fixed text
/// ([`hint`]) where [`default_chord`] is the macOS table's chord, else (Rex's keys, macOS)
/// that chord as the menu shows it.
pub fn default_hint(p: Platform, c: Command) -> String {
    let chord = default_chord(c);
    if p != Platform::Mac || chord == chord_for(Platform::Mac, c) {
        return hint(p, c).to_owned();
    }
    chord.map(mac_hint).unwrap_or_default()
}

/// The chords besides the primary one that the default table also accepts for `c` (the
/// shifted symbols a layout may report instead, ⌘B for the sidebar and ⇧⌘W for Close Tab
/// (their chords before Rex's ⌘/ and ⌥⌘W), and G5's ⌃Tab / ⌃⇧Tab for the next / previous
/// tab, Rex's and every macOS tabbed app's; a terminal cannot tell ⌃Tab from Tab without a
/// keyboard protocol, so the PTY loses nothing).
pub fn default_alternatives(c: Command) -> Vec<Chord> {
    let shift = Modifiers {
        shift: true,
        ..cmd()
    };
    let ctrl = Modifiers {
        ctrl: true,
        ..Modifiers::NONE
    };
    let ctrl_shift = Modifiers {
        shift: true,
        ..ctrl
    };
    match c {
        Command::NextTab => vec![(Key::CloseCurlyBracket, shift), (Key::Tab, ctrl)],
        Command::PrevTab => vec![(Key::OpenCurlyBracket, shift), (Key::Tab, ctrl_shift)],
        Command::SplitGroupDown => vec![(Key::Pipe, shift)],
        Command::TermFontBigger => vec![(Key::Plus, cmd()), (Key::Equals, shift)],
        // Rex (G16): ⌘/ toggles the sidebar; ⌘B stays as its twin.
        Command::ToggleSidebar => vec![(Key::B, cmd())],
        // Rex: ⌥⌘W closes the tab; ⇧⌘W (22nd's chord, Rex's Close Window) stays as its twin.
        Command::CloseTab => vec![(Key::W, shift)],
        _ => Vec::new(),
    }
}

/// One command's effective chords.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Binding {
    command: Command,
    chord: Option<Chord>,
    alternatives: Vec<Chord>,
}

/// The effective shortcut table: the defaults with `keybindings.json` merged over them, and
/// what was wrong with the file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Keymap {
    bindings: Vec<Binding>,
    warnings: Vec<String>,
}

impl Default for Keymap {
    /// The default macOS table, no file.
    fn default() -> Self {
        Keymap {
            bindings: IDS
                .iter()
                .map(|&(command, _)| Binding {
                    command,
                    chord: default_chord(command),
                    alternatives: default_alternatives(command),
                })
                .collect(),
            warnings: Vec::new(),
        }
    }
}

/// Compare chords by what is pressed (`command` follows Cmd on macOS).
fn same(a: Chord, b: Chord) -> bool {
    let k = |(key, m): Chord| (key, m.ctrl, m.alt, m.shift, m.mac_cmd || m.command);
    k(a) == k(b)
}

impl Keymap {
    /// `root/keybindings.json` merged over the defaults. No file: the defaults; a file that
    /// cannot be read: the defaults and a warning.
    pub fn load(root: &Path) -> Keymap {
        match std::fs::read_to_string(root.join(FILE)) {
            Ok(text) => Keymap::from_json(&text),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Keymap::default(),
            Err(e) => Keymap {
                warnings: vec![format!("cannot read it ({e})")],
                ..Keymap::default()
            },
        }
    }

    /// The file's text merged over the defaults.
    pub fn from_json(text: &str) -> Keymap {
        let mut warnings = Vec::new();
        let entries = match serde_json::from_str::<serde_json::Value>(text) {
            Ok(serde_json::Value::Array(entries)) => entries,
            Ok(_) => {
                warnings.push("not a JSON array of bindings".to_owned());
                Vec::new()
            }
            Err(e) => {
                warnings.push(format!("not valid JSON ({e})"));
                Vec::new()
            }
        };
        let mut parsed = Vec::new();
        for (i, entry) in entries.iter().enumerate() {
            match parse_entry(entry) {
                Ok(p) => parsed.push(p),
                Err(why) => warnings.push(format!("entry {}: {why}", i + 1)),
            }
        }
        let mut km = Keymap::merge(&parsed);
        warnings.append(&mut km.warnings);
        km.warnings = warnings;
        km
    }

    /// The defaults with `entries` (command, keys) applied in order.
    pub fn merge(entries: &[(Command, Option<Chord>)]) -> Keymap {
        let mut km = Keymap::default();
        // Who claims a chord last wins it: defaults rank 0, file entries by position.
        let mut rank = vec![0usize; km.bindings.len()];
        for (i, &(c, chord)) in entries.iter().enumerate() {
            let Some(at) = km.bindings.iter().position(|b| b.command == c) else {
                continue;
            };
            if rank[at] != 0 {
                km.warnings.push(format!(
                    "{} is listed twice: the later entry applies",
                    id_of(c).unwrap_or_default()
                ));
            }
            rank[at] = i + 1;
            let b = &mut km.bindings[at];
            let default = default_chord(c);
            if chord.zip(default).is_some_and(|(a, d)| same(a, d)) {
                b.chord = default;
                b.alternatives = default_alternatives(c);
            } else {
                b.chord = chord;
                b.alternatives.clear();
            }
        }
        // Every (rank, binding, chord), lowest rank first: a later claim takes the chord.
        let mut claims: Vec<(usize, usize, Chord)> = Vec::new();
        for (at, b) in km.bindings.iter().enumerate() {
            for &ch in b.chord.iter().chain(&b.alternatives) {
                claims.push((rank[at], at, ch));
            }
        }
        claims.sort_by_key(|&(r, at, _)| (r, at));
        let mut owner: Vec<(Chord, usize)> = Vec::new();
        let mut lost: Vec<(usize, Chord)> = Vec::new();
        for (_, at, ch) in claims {
            match owner.iter_mut().find(|(o, _)| same(*o, ch)) {
                Some(slot) if slot.1 != at => {
                    let loser = slot.1;
                    lost.push((loser, slot.0));
                    km.warnings.push(format!(
                        "{} moved from {} to {}",
                        keystroke(ch),
                        id_of(km.bindings[loser].command).unwrap_or_default(),
                        id_of(km.bindings[at].command).unwrap_or_default(),
                    ));
                    *slot = (ch, at);
                }
                Some(_) => {}
                None => owner.push((ch, at)),
            }
        }
        for (at, ch) in lost {
            let b = &mut km.bindings[at];
            b.alternatives.retain(|&a| !same(a, ch));
            if b.chord.is_some_and(|c| same(c, ch)) {
                // A twin left (⌘K for the launcher) becomes the chord it is known by.
                b.chord = (!b.alternatives.is_empty()).then(|| b.alternatives.remove(0));
            }
        }
        km
    }

    /// The effective chord of `c` (`None`: unbound, or not rebindable).
    pub fn chord(&self, c: Command) -> Option<Chord> {
        self.binding(c).and_then(|b| b.chord)
    }

    /// Every chord that runs `c`: the effective one first, then the alternatives.
    pub fn chords(&self, c: Command) -> Vec<Chord> {
        self.binding(c)
            .map(|b| b.chord.iter().chain(&b.alternatives).copied().collect())
            .unwrap_or_default()
    }

    /// The launcher's hint for `c` on `p`: [`default_hint`] while `c` keeps its default
    /// chord, else the effective chord as macOS shows it (empty when unbound).
    pub fn hint(&self, p: Platform, c: Command) -> String {
        let chord = self.chord(c);
        if self.binding(c).is_none() || chord == default_chord(c) {
            return default_hint(p, c);
        }
        chord.map(mac_hint).unwrap_or_default()
    }

    /// The command that `chord` runs (its effective chord or an alternative), if any.
    pub fn command_on(&self, chord: Chord) -> Option<Command> {
        self.bindings
            .iter()
            .find(|b| {
                b.chord
                    .iter()
                    .chain(&b.alternatives)
                    .any(|&c| same(c, chord))
            })
            .map(|b| b.command)
    }

    /// What was wrong with the file, one item each.
    pub fn warnings(&self) -> &[String] {
        &self.warnings
    }

    /// The status line's warning (`None`: the file is fine or absent).
    pub fn warning(&self) -> Option<String> {
        (!self.warnings.is_empty()).then(|| format!("{FILE}: {}", self.warnings.join("; ")))
    }

    fn binding(&self, c: Command) -> Option<&Binding> {
        self.bindings.iter().find(|b| b.command == c)
    }
}

/// One file entry: `{ "command": "<id>", "keys": "<chord>" | null }`.
fn parse_entry(entry: &serde_json::Value) -> Result<(Command, Option<Chord>), String> {
    let obj = entry
        .as_object()
        .ok_or("not an object with \"command\" and \"keys\"")?;
    let id = obj
        .get("command")
        .and_then(|v| v.as_str())
        .ok_or("no \"command\"")?;
    let c = command_of_id(id).ok_or_else(|| format!("unknown command \"{id}\""))?;
    match obj.get("keys") {
        Some(serde_json::Value::Null) => Ok((c, None)),
        Some(serde_json::Value::String(s)) => parse_chord(s)
            .map(|ch| (c, Some(ch)))
            .map_err(|e| format!("{id}: {e}")),
        _ => Err(format!("{id}: \"keys\" must be a string or null")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::commands::{GPUI_ONLY, PALETTE};

    fn shift_cmd() -> Modifiers {
        Modifiers {
            shift: true,
            ..cmd()
        }
    }

    /// The ids are a public file format: this list only ever grows at the end.
    #[test]
    fn ids_are_pinned() {
        let want = [
            "new_tab",
            "close_tab",
            "close_pane",
            "split_right",
            "split_down",
            "focus_next_pane",
            "focus_prev_pane",
            "next_tab",
            "prev_tab",
            "select_tab_1",
            "select_tab_2",
            "select_tab_3",
            "select_tab_4",
            "select_tab_5",
            "select_tab_6",
            "select_tab_7",
            "select_tab_8",
            "select_tab_9",
            "next_worktree",
            "prev_worktree",
            "add_repo",
            "new_worktree",
            "split_group_right",
            "split_group_down",
            "focus_next_group",
            "focus_prev_group",
            "toggle_changes",
            "open_settings",
            "open_launcher",
            "new_claude_tab",
            "new_codex_tab",
            "zoom_pane",
            "toggle_sidebar",
            "term_font_bigger",
            "term_font_smaller",
            "undo_close",
            "toggle_activity",
            "prev_prompt",
            "next_prompt",
            "navigate_back",
            "navigate_forward",
            "balance_splits",
            "split_best_fit",
            "reload_keybindings",
            "copy_debug_info",
            "mute_tab",
            "mark_tab_unread",
            "toggle_sidebar_tabs",
            "toggle_quick_terminal",
            "copy_mode",
            "scroll_page_up",
            "scroll_page_down",
            "scroll_to_top",
            "scroll_to_bottom",
            "reset_font_size",
            "toggle_full_screen",
            "select_all_in_pane",
            "rename_tab",
            "rename_pane",
            "add_repo_by_path",
            "change_worktree",
            "toggle_toolbar_layout",
        ];
        let got: Vec<&str> = IDS.iter().map(|&(_, id)| id).collect();
        assert_eq!(got, want);
    }

    /// Each id is the snake case of its variant's name (tab digits from 1), derived once.
    #[test]
    fn ids_are_snake_case_of_the_variant() {
        let mut seen = std::collections::HashSet::new();
        for &(c, id) in IDS {
            let want = match c {
                Command::SelectTab(n) => format!("select_tab_{}", n + 1),
                c => {
                    let mut s = String::new();
                    for (i, ch) in format!("{c:?}").chars().enumerate() {
                        if ch.is_ascii_uppercase() && i > 0 {
                            s.push('_');
                        }
                        s.push(ch.to_ascii_lowercase());
                    }
                    s
                }
            };
            assert_eq!(id, want, "{c:?}");
            assert!(seen.insert(id), "{id} twice");
            assert!(seen.len() <= IDS.len());
            assert_eq!(command_of_id(id), Some(c));
            assert_eq!(id_of(c), Some(id));
        }
        assert_eq!(id_of(Command::SelectTab(9)), None);
        assert_eq!(command_of_id("nope"), None);
    }

    /// Every command with a chord or a palette row is rebindable.
    #[test]
    fn every_bound_or_listed_command_has_an_id() {
        for &(c, _) in PALETTE {
            assert!(id_of(c).is_some(), "{c:?}");
        }
        for &c in GPUI_ONLY {
            assert!(id_of(c).is_some(), "{c:?}");
        }
        for c in [
            Command::OpenLauncher,
            Command::NewClaudeTab,
            Command::NewCodexTab,
        ]
        .into_iter()
        .chain((0..9).map(Command::SelectTab))
        {
            assert!(id_of(c).is_some(), "{c:?}");
        }
    }

    #[test]
    fn chords_parse_and_print_back() {
        assert_eq!(parse_chord("cmd-shift-t"), Ok((Key::T, shift_cmd())));
        assert_eq!(parse_chord(" Shift-CMD-T "), Ok((Key::T, shift_cmd())));
        assert_eq!(parse_chord("cmd--"), Ok((Key::Minus, cmd())));
        assert_eq!(parse_chord("cmd-shift--"), Ok((Key::Minus, shift_cmd())));
        assert_eq!(
            parse_chord("ctrl-alt-right"),
            Ok((
                Key::ArrowRight,
                Modifiers {
                    ctrl: true,
                    alt: true,
                    ..Modifiers::NONE
                }
            ))
        );
        assert_eq!(parse_chord("cmd-f5"), Ok((Key::F5, cmd())));
        assert_eq!(parse_chord("cmd-["), Ok((Key::OpenBracket, cmd())));
        // Every default chord (the macOS table's and Rex's) prints in the syntax and parses
        // back to itself.
        for &(c, _) in IDS {
            for ch in chord_for(Platform::Mac, c)
                .into_iter()
                .chain(default_chord(c))
                .chain(default_alternatives(c))
            {
                assert_eq!(parse_chord(&keystroke(ch)), Ok(ch), "{c:?}");
            }
        }
        assert_eq!(parse_chord("cmd-/"), Ok((Key::Slash, cmd())));
    }

    #[test]
    fn bad_chords_are_refused() {
        for bad in [
            "",
            "cmd-",
            "t",
            "shift-t",
            "cmd-tee",
            "hyper-t",
            "cmd-f30",
            "cmd-copy",
            "cmd-shift",
        ] {
            assert!(parse_chord(bad).is_err(), "{bad}");
        }
        // The views' own chords stay theirs.
        for reserved in ["cmd-f", "cmd-g", "cmd-shift-g", "cmd-c", "cmd-v", "cmd-q"] {
            let e = parse_chord(reserved).unwrap_err();
            assert!(e.contains("reserved"), "{reserved}: {e}");
        }
    }

    /// F7: the menu's Hide ⌘H, Hide Others ⌥⌘H and Minimize ⌘M stay the menu's: a binding on
    /// one warns like any bad entry and the command keeps its chord.
    #[test]
    fn menu_chords_are_reserved() {
        for menu in ["cmd-h", "cmd-alt-h", "alt-cmd-h", "cmd-m"] {
            let e = parse_chord(menu).unwrap_err();
            assert!(e.contains("reserved"), "{menu}: {e}");
        }
        // Other modifiers on the same keys stay free.
        assert!(parse_chord("cmd-shift-h").is_ok());
        assert!(parse_chord("cmd-alt-m").is_ok());
        let km = Keymap::from_json(
            r#"[{ "command": "toggle_sidebar", "keys": "cmd-h" },
                { "command": "zoom_pane", "keys": "cmd-m" }]"#,
        );
        assert_eq!(
            km.chord(Command::ToggleSidebar),
            default_chord(Command::ToggleSidebar)
        );
        assert_eq!(
            km.chord(Command::ZoomPane),
            default_chord(Command::ZoomPane)
        );
        assert_eq!(km.warnings().len(), 2, "{:?}", km.warnings());
        let line = km.warning().unwrap();
        assert!(line.contains("\"cmd-h\" is reserved"), "{line}");
        assert!(line.contains("\"cmd-m\" is reserved"), "{line}");
    }

    #[test]
    fn default_keymap_is_the_table() {
        let km = Keymap::default();
        assert!(km.warnings().is_empty());
        assert_eq!(km.warning(), None);
        for &(c, _) in IDS {
            assert_eq!(km.chord(c), default_chord(c), "{c:?}");
            for p in [Platform::Mac, Platform::Windows] {
                assert_eq!(km.hint(p, c), default_hint(p, c), "{p:?} {c:?}");
            }
        }
        assert_eq!(
            km.chords(Command::OpenLauncher),
            vec![(Key::P, shift_cmd())]
        );
        assert_eq!(
            km.chords(Command::ToggleSidebar),
            vec![(Key::Slash, cmd()), (Key::B, cmd())]
        );
        assert_eq!(Keymap::from_json("[]"), Keymap::default());
        assert_eq!(Keymap::merge(&[]), Keymap::default());
    }

    /// Rex batch 2 (§5, G15-G17): the gpui defaults. ⌘T New Tab, ⌘K Change Worktree…, ⇧⌘P the
    /// palette, ⌘/ the sidebar (⌘B its twin), ⇧⌘S the toolbar layout, ⌥⌘W Close Tab (⇧⌘W its
    /// twin), ⌥⌘U Mark as Unread; each with its hint, and no chord runs two commands.
    #[test]
    fn default_keymap_has_rex_keys() {
        let km = Keymap::default();
        let alt = Modifiers { alt: true, ..cmd() };
        let want = [
            (Command::NewTab, (Key::T, cmd()), "⌘T"),
            (Command::ChangeWorktree, (Key::K, cmd()), "⌘K"),
            (Command::OpenLauncher, (Key::P, shift_cmd()), "⇧⌘P"),
            (Command::ToggleSidebar, (Key::Slash, cmd()), "⌘/"),
            (Command::ToggleToolbarLayout, (Key::S, shift_cmd()), "⇧⌘S"),
            (Command::CloseTab, (Key::W, alt), "⌥⌘W"),
            (Command::MarkTabUnread, (Key::U, alt), "⌥⌘U"),
        ];
        for (c, chord, hint) in want {
            assert_eq!(km.chord(c), Some(chord), "{c:?}");
            assert_eq!(km.command_on(chord), Some(c), "{c:?}");
            assert_eq!(km.hint(Platform::Mac, c), hint, "{c:?}");
        }
        assert_eq!(km.command_on((Key::B, cmd())), Some(Command::ToggleSidebar));
        assert_eq!(
            km.command_on((Key::W, shift_cmd())),
            Some(Command::CloseTab)
        );
        // Unchanged neighbours.
        assert_eq!(km.command_on((Key::N, cmd())), Some(Command::NewWorktree));
        assert_eq!(
            km.command_on((Key::T, shift_cmd())),
            Some(Command::UndoClose)
        );
        let mut all: Vec<Chord> = Vec::new();
        for &(c, _) in IDS {
            for ch in km.chords(c) {
                assert!(!all.iter().any(|&o| same(o, ch)), "{c:?} {ch:?}");
                all.push(ch);
            }
        }
    }

    /// Every one of Rex's new chords can be rebound and unbound in `keybindings.json`: the
    /// rebound command takes the file's chord alone (twins dropped), the default chord is free.
    #[test]
    fn rex_chords_rebind_and_unbind() {
        let ctrl_alt = Modifiers {
            ctrl: true,
            alt: true,
            ..Modifiers::NONE
        };
        for c in [
            Command::NewTab,
            Command::ChangeWorktree,
            Command::OpenLauncher,
            Command::ToggleSidebar,
            Command::ToggleToolbarLayout,
            Command::CloseTab,
            Command::MarkTabUnread,
        ] {
            let id = id_of(c).unwrap();
            let old = default_chord(c).unwrap();
            let km = Keymap::from_json(&format!(
                r#"[{{ "command": "{id}", "keys": "ctrl-alt-f9" }}]"#
            ));
            assert!(km.warnings().is_empty(), "{id}: {:?}", km.warnings());
            assert_eq!(km.chords(c), vec![(Key::F9, ctrl_alt)], "{id}");
            assert_eq!(km.command_on(old), None, "{id}");
            assert_eq!(km.hint(Platform::Mac, c), "⌃⌥F9", "{id}");
            let km = Keymap::from_json(&format!(r#"[{{ "command": "{id}", "keys": null }}]"#));
            assert!(km.chords(c).is_empty(), "{id}");
            assert_eq!(km.hint(Platform::Mac, c), "", "{id}");
        }
    }

    /// G5 (Rex's Show Next / Previous Tab): ⌃Tab and ⌃⇧Tab are twins of ⌘⇧] and ⌘⇧[ in
    /// the macOS keymap (a terminal cannot tell ⌃Tab from Tab anyway); a rebind drops them.
    #[test]
    fn ctrl_tab_twins_next_and_prev_tab() {
        let ctrl = Modifiers {
            ctrl: true,
            ..Modifiers::NONE
        };
        let ctrl_shift = Modifiers {
            shift: true,
            ..ctrl
        };
        let km = Keymap::default();
        assert!(km.chords(Command::NextTab).contains(&(Key::Tab, ctrl)));
        assert!(km
            .chords(Command::PrevTab)
            .contains(&(Key::Tab, ctrl_shift)));
        assert_eq!(km.command_on((Key::Tab, ctrl)), Some(Command::NextTab));
        assert_eq!(
            km.command_on((Key::Tab, ctrl_shift)),
            Some(Command::PrevTab)
        );
        assert_eq!(keystroke((Key::Tab, ctrl)), "ctrl-tab");
        assert_eq!(keystroke((Key::Tab, ctrl_shift)), "ctrl-shift-tab");
        // The primary chords and hints stay ⌘⇧] / ⌘⇧[.
        assert_eq!(
            km.chord(Command::NextTab),
            chord_for(Platform::Mac, Command::NextTab)
        );
        assert_eq!(km.hint(Platform::Mac, Command::PrevTab), "⌘⇧[");
        let km = Keymap::from_json(r#"[{ "command": "next_tab", "keys": "cmd-alt-n" }]"#);
        assert_eq!(km.command_on((Key::Tab, ctrl)), None);
        assert_eq!(
            km.command_on((Key::Tab, ctrl_shift)),
            Some(Command::PrevTab)
        );
    }

    #[test]
    fn file_overrides_and_unbinds() {
        let km = Keymap::from_json(
            r#"[
                { "command": "undo_close", "keys": "cmd-alt-z" },
                { "command": "toggle_sidebar", "keys": null },
                { "command": "new_tab", "keys": "ctrl-shift-n" }
            ]"#,
        );
        assert_eq!(km.warnings(), &[] as &[String]);
        let cmd_alt = Modifiers { alt: true, ..cmd() };
        assert_eq!(km.chord(Command::UndoClose), Some((Key::Z, cmd_alt)));
        assert_eq!(km.hint(Platform::Mac, Command::UndoClose), "⌥⌘Z");
        assert_eq!(km.chord(Command::ToggleSidebar), None);
        assert_eq!(km.hint(Platform::Mac, Command::ToggleSidebar), "");
        assert_eq!(km.hint(Platform::Mac, Command::NewTab), "⌃⇧N");
        // The rest keep the table's chords and text.
        assert_eq!(km.chord(Command::SplitRight), Some((Key::D, cmd())));
        assert_eq!(km.hint(Platform::Mac, Command::SplitRight), "⌘D");
    }

    #[test]
    fn a_rebound_command_drops_its_alternatives() {
        let km = Keymap::from_json(r#"[{ "command": "toggle_sidebar", "keys": "cmd-alt-s" }]"#);
        let alt = Modifiers { alt: true, ..cmd() };
        assert_eq!(km.chords(Command::ToggleSidebar), vec![(Key::S, alt)]);
        assert_eq!(km.command_on((Key::B, cmd())), None);
        // Naming the default chord keeps it as it was.
        let km = Keymap::from_json(r#"[{ "command": "toggle_sidebar", "keys": "cmd-/" }]"#);
        assert_eq!(km, Keymap::default());
        let km = Keymap::from_json(r#"[{ "command": "open_launcher", "keys": "cmd-shift-p" }]"#);
        assert_eq!(km, Keymap::default());
    }

    #[test]
    fn bad_entries_warn_and_the_rest_applies() {
        let km = Keymap::from_json(
            r#"[
                { "command": "nope", "keys": "cmd-y" },
                { "command": "zoom_pane", "keys": "cmd-blah" },
                { "command": "split_right", "keys": 3 },
                "close_tab",
                { "keys": "cmd-y" },
                { "command": 7, "keys": "cmd-y" },
                { "command": "add_repo", "keys": "cmd-shift-o" }
            ]"#,
        );
        assert_eq!(km.chord(Command::AddRepo), Some((Key::O, shift_cmd())));
        assert_eq!(
            km.chord(Command::ZoomPane),
            default_chord(Command::ZoomPane)
        );
        assert_eq!(km.warnings().len(), 6, "{:?}", km.warnings());
        let line = km.warning().unwrap();
        assert!(
            line.starts_with("keybindings.json: entry 1: unknown command \"nope\""),
            "{line}"
        );
        assert!(line.contains("zoom_pane: unknown key \"blah\""), "{line}");
        assert!(line.contains("entry 3: split_right"), "{line}");
        assert!(line.contains("entry 4: not an object"), "{line}");
        assert!(line.contains("entry 5: no \"command\""), "{line}");
        assert!(line.contains("entry 6: no \"command\""), "{line}");
    }

    #[test]
    fn a_broken_file_keeps_the_defaults_with_a_warning() {
        for text in ["{", "{\"a\": 1}", ""] {
            let km = Keymap::from_json(text);
            assert_eq!(km.warnings().len(), 1, "{text}");
            assert!(km.warning().is_some());
            for &(c, _) in IDS {
                assert_eq!(km.chord(c), default_chord(c));
            }
        }
    }

    #[test]
    fn the_later_claim_wins_a_chord() {
        let alt = Modifiers { alt: true, ..cmd() };
        // A file chord over a default one: the default command loses it, and its twin left
        // (⇧⌘W) becomes the chord it is known by.
        let km = Keymap::from_json(r#"[{ "command": "close_pane", "keys": "cmd-alt-w" }]"#);
        assert_eq!(km.chord(Command::ClosePane), Some((Key::W, alt)));
        assert_eq!(km.chord(Command::CloseTab), Some((Key::W, shift_cmd())));
        assert_eq!(km.hint(Platform::Mac, Command::CloseTab), "⇧⌘W");
        assert_eq!(
            km.warnings(),
            &["cmd-alt-w moved from close_tab to close_pane".to_owned()]
        );
        // A swap names both: no conflict left, no warning.
        let km = Keymap::from_json(
            r#"[{ "command": "close_pane", "keys": "cmd-shift-w" },
                { "command": "close_tab", "keys": "cmd-w" }]"#,
        );
        assert!(km.warnings().is_empty(), "{:?}", km.warnings());
        assert_eq!(km.chord(Command::CloseTab), Some((Key::W, cmd())));
        assert_eq!(km.chord(Command::ClosePane), Some((Key::W, shift_cmd())));
        // Two entries on one chord: the later wins.
        let km = Keymap::from_json(
            r#"[{ "command": "add_repo", "keys": "cmd-y" },
                { "command": "new_worktree", "keys": "cmd-y" }]"#,
        );
        assert_eq!(km.chord(Command::AddRepo), None);
        assert_eq!(km.chord(Command::NewWorktree), Some((Key::Y, cmd())));
        assert_eq!(
            km.warnings(),
            &["cmd-y moved from add_repo to new_worktree".to_owned()]
        );
        // The main chord taken, a twin left becomes the chord: ⌘B still toggles the sidebar.
        let km = Keymap::from_json(r#"[{ "command": "new_tab", "keys": "cmd-/" }]"#);
        assert_eq!(km.chord(Command::NewTab), Some((Key::Slash, cmd())));
        assert_eq!(km.chord(Command::ToggleSidebar), Some((Key::B, cmd())));
        assert_eq!(km.chords(Command::ToggleSidebar), vec![(Key::B, cmd())]);
        assert_eq!(km.hint(Platform::Mac, Command::ToggleSidebar), "⌘B");
        assert_eq!(
            km.warnings(),
            &["cmd-/ moved from toggle_sidebar to new_tab".to_owned()]
        );
        // Both taken: no chord left.
        let km = Keymap::from_json(
            r#"[{ "command": "new_tab", "keys": "cmd-/" },
                { "command": "add_repo", "keys": "cmd-b" }]"#,
        );
        assert_eq!(km.chord(Command::ToggleSidebar), None);
        assert!(km.chords(Command::ToggleSidebar).is_empty());
        // A default alternative (⌘B toggles the sidebar) is taken too; ⌘/ stays.
        let km = Keymap::from_json(r#"[{ "command": "change_worktree", "keys": "cmd-b" }]"#);
        assert_eq!(km.chords(Command::ToggleSidebar), vec![(Key::Slash, cmd())]);
        assert_eq!(km.chord(Command::ChangeWorktree), Some((Key::B, cmd())));
        assert_eq!(km.warnings().len(), 1);
    }

    #[test]
    fn a_command_listed_twice_takes_the_later_entry() {
        let km = Keymap::from_json(
            r#"[{ "command": "add_repo", "keys": "cmd-y" },
                { "command": "add_repo", "keys": "cmd-u" }]"#,
        );
        assert_eq!(km.chords(Command::AddRepo), vec![(Key::U, cmd())]);
        assert_eq!(
            km.warnings(),
            &["add_repo is listed twice: the later entry applies".to_owned()]
        );
    }

    /// After any merge no chord runs two commands.
    #[test]
    fn no_chord_runs_two_commands_after_a_merge() {
        let km = Keymap::from_json(
            r#"[{ "command": "split_right", "keys": "cmd-shift-]" },
                { "command": "next_tab", "keys": "cmd-shift-d" },
                { "command": "term_font_smaller", "keys": "cmd-shift-=" }]"#,
        );
        let mut all: Vec<Chord> = Vec::new();
        for &(c, _) in IDS {
            for ch in km.chords(c) {
                assert!(!all.iter().any(|&o| same(o, ch)), "{c:?} {ch:?}");
                all.push(ch);
            }
        }
        // ⌘⇧= was ⌘+'s twin: the smaller-text entry takes it, ⌘= and ⌘+ stay bigger.
        assert_eq!(
            km.chords(Command::TermFontBigger),
            vec![(Key::Equals, cmd()), (Key::Plus, cmd())]
        );
        // ⌘⇧] is free again (next_tab moved): split_right takes it without a fight.
        assert_eq!(km.warnings().len(), 2, "{:?}", km.warnings());
    }

    #[test]
    fn load_reads_the_home_file() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(Keymap::load(dir.path()), Keymap::default());
        std::fs::write(
            dir.path().join(FILE),
            r#"[{ "command": "toggle_activity", "keys": "cmd-shift-a" }]"#,
        )
        .unwrap();
        let km = Keymap::load(dir.path());
        assert_eq!(
            km.chord(Command::ToggleActivity),
            Some((Key::A, shift_cmd()))
        );
        assert_eq!(km.hint(Platform::Mac, Command::ToggleActivity), "⇧⌘A");
    }

    /// A file that cannot be read (here a directory of that name): the defaults, one warning,
    /// and no path in it (the status line never shows the home).
    #[test]
    fn an_unreadable_file_warns_without_its_path() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join(FILE)).unwrap();
        let km = Keymap::load(dir.path());
        assert_eq!(km.warnings().len(), 1, "{:?}", km.warnings());
        for &(c, _) in IDS {
            assert_eq!(km.chord(c), default_chord(c), "{c:?}");
        }
        let line = km.warning().unwrap();
        assert!(
            line.starts_with("keybindings.json: cannot read it"),
            "{line}"
        );
        assert!(!line.contains(dir.path().to_str().unwrap()), "{line}");
    }

    /// No warning of any kind names a path: bad JSON, not an array, bad entries, conflicts,
    /// duplicates.
    #[test]
    fn no_warning_carries_a_path() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().to_str().unwrap();
        for text in [
            "{",
            "\"x\"",
            r#"[1, {"keys": null}, {"command": "nope", "keys": "cmd-y"},
                {"command": "add_repo", "keys": "cmd-zz"},
                {"command": "add_repo", "keys": "cmd-w"},
                {"command": "add_repo", "keys": "cmd-w"}]"#,
        ] {
            std::fs::write(dir.path().join(FILE), text).unwrap();
            let km = Keymap::load(dir.path());
            assert!(!km.warnings().is_empty(), "{text}");
            let line = km.warning().unwrap();
            assert!(!line.contains(root), "{line}");
            assert!(!line.contains('/') && !line.contains('\\'), "{line}");
        }
    }

    #[test]
    fn mac_hints_of_chords() {
        assert_eq!(mac_hint((Key::T, shift_cmd())), "⇧⌘T");
        assert_eq!(
            mac_hint((
                Key::ArrowDown,
                Modifiers {
                    ctrl: true,
                    alt: true,
                    ..Modifiers::NONE
                }
            )),
            "⌃⌥↓"
        );
        assert_eq!(mac_hint((Key::Comma, cmd())), "⌘,");
        assert_eq!(mac_hint((Key::F5, cmd())), "⌘F5");
        assert_eq!(mac_hint((Key::Enter, cmd())), "⌘↩");
    }
}
