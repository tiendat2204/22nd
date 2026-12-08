//! [`WorkspaceCore::run`]: what a command does to the workspace, plus the other entry points a
//! frontend calls with the user's intent (a launcher pick, a sidebar action, a login), the
//! settings and update check the workspace owns, and the [`Effects`] that only the frontend
//! can carry out (open its Settings window, close its popover, raise its window).

use std::path::PathBuf;
use std::sync::{Arc, MutexGuard};
use std::time::{Duration, Instant};

use twenty2nd_accounts::{AccountId, Tool};
use twenty2nd_client::RepoKind;

use crate::accounts::panel::{AccountsPanel, UNAVAILABLE};
use crate::commands::Command;
use crate::geom::{vec2, Rect};
use crate::jobs::Jobs;
use crate::launcher::{self, Launcher};
use crate::models::group_geom::BAR_H;
use crate::models::sidebar::SidebarAction;
use crate::prefs::settings::{
    InterfaceStyle, Settings, SharedSettings, TabBarPosition, Visibility,
};
use crate::prefs::update_check::{self, UpdateChecker};
use crate::settings_nav::Page;
use crate::terminal::copy_mode::CopyMode;
use crate::terminal::selection::Anchored;
use crate::workspace::core::WorkspaceCore;
use crate::workspace::groups::{GroupId, Side};
use crate::workspace::panes::{Dir, Tab};
use crate::workspace::quick::QuickToggle;
use crate::workspace::snapshot::tag_of;
use crate::workspace::spawn::login_in_new_tab;

/// How long the selection must rest before an open CHANGES view moves to it.
pub const CHANGES_DEBOUNCE: Duration = Duration::from_millis(200);
/// How long the settings rest before `settings.json` is written.
pub const SETTINGS_SAVE_DEBOUNCE: Duration = Duration::from_millis(500);
/// The launcher's inset from the top left of the group's panes when it does not hang from a
/// `+` plate.
pub const LAUNCHER_INSET: f32 = 12.0;
/// After a failed `settings.json` save, the next try (one wake, not a repaint loop).
pub const SETTINGS_SAVE_RETRY: Duration = Duration::from_secs(5);
/// Lines Scroll to Top / Bottom ask for (G5): more than any scrollback holds, so both engines
/// clamp it to the end; small enough that alacritty's `display_offset + delta` stays an i32.
pub const SCROLL_ALL: i32 = 1 << 30;
// An offset of up to 2^30 - 1 lines plus it still fits.
const _: () = assert!(SCROLL_ALL as i64 + (1 << 30) - 1 <= i32::MAX as i64);

pub fn lock_settings(settings: &SharedSettings) -> MutexGuard<'_, Settings> {
    settings.lock().unwrap_or_else(|e| e.into_inner())
}

/// How far G5's scroll commands move the viewport (up is positive, as `Backend::scroll`).
#[derive(Debug, Clone, Copy)]
enum Scroll {
    Lines(i32),
    Pages(i32),
}

/// What an operation asks of the frontend, beyond the state it changed in the core.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Effects {
    /// The launcher opened (it is in [`WorkspaceCore::launcher`]): focus its field.
    pub open_launcher: bool,
    /// Open the Settings window, on this page (`None`: the page it was on).
    pub open_settings: Option<Option<Page>>,
    /// Re-read [`WorkspaceCore::changes`]: the operation set it (opened, moved or closed it,
    /// or closed it while it was already closed, as `launch_agent` does). It is not a toggle;
    /// the frontend's diff view follows `changes` (and `changes_gen`), whatever it was before.
    pub toggle_changes: bool,
    /// The terminal font size stepped by this much (the settings already hold it).
    pub font_step: Option<f32>,
    /// Draw again now.
    pub repaint: bool,
    /// Close the ⚙ popover (it hangs off the sidebar, which was hidden).
    pub close_popover: bool,
    /// The ⚙ button was pressed: toggle the popover, and when it opens call
    /// [`WorkspaceCore::popover_opened`].
    pub toggle_popover: bool,
    /// Bring the main window in front (a login tab opened in it).
    pub focus_window: bool,
    /// The operation changed the shared settings (a palette setting pick): the frontend tells
    /// whatever watches them (gpui's `SettingsStore` observers: the Settings window, the theme).
    pub settings_touched: bool,
    /// F4: `keybindings.json` was read again ([`WorkspaceCore::keymap`]): rebind the keys.
    pub keybindings: bool,
    /// Put this text on the clipboard and say so (Copy Debug Info).
    pub copy_text: Option<String>,
    /// F5: show or hide the Quick Terminal's window.
    pub quick: Option<QuickToggle>,
    /// G5: enter or leave full screen with the main window.
    pub toggle_fullscreen: bool,
    /// Add repo with `Features::folder_picker`: ask for folders (macOS's folder picker) and
    /// hand the chosen ones to [`WorkspaceCore::add_picked_repos`].
    pub pick_folders: bool,
}

impl Effects {
    /// Fold in what a nested operation asked for (the later one wins where both set a value).
    pub fn merge(&mut self, other: Effects) {
        self.open_launcher |= other.open_launcher;
        if other.open_settings.is_some() {
            self.open_settings = other.open_settings;
        }
        self.toggle_changes |= other.toggle_changes;
        if other.font_step.is_some() {
            self.font_step = other.font_step;
        }
        self.repaint |= other.repaint;
        self.close_popover |= other.close_popover;
        self.toggle_popover |= other.toggle_popover;
        self.focus_window |= other.focus_window;
        self.settings_touched |= other.settings_touched;
        self.keybindings |= other.keybindings;
        if other.copy_text.is_some() {
            self.copy_text = other.copy_text;
        }
        if other.quick.is_some() {
            self.quick = other.quick;
        }
        self.toggle_fullscreen |= other.toggle_fullscreen;
        self.pick_folders |= other.pick_folders;
    }
}

/// The worktree CHANGES shows, while open; the frontend draws its diff view over it.
#[derive(Clone)]
pub struct ChangesTarget {
    pub worktree: PathBuf,
    /// The view's title: the branch, else the path.
    pub label: String,
    /// The one worker every CHANGES view reads git on.
    pub jobs: Jobs,
}

impl WorkspaceCore {
    /// Run `command` on the workspace.
    pub fn run(&mut self, command: Command) -> Effects {
        let gen = self.changes_gen;
        let mut fx = self.run_inner(command);
        fx.toggle_changes |= self.changes_gen != gen;
        fx
    }

    fn run_inner(&mut self, command: Command) -> Effects {
        let mut fx = Effects::default();
        // The gpui-only commands do nothing at all (not even close CHANGES) with their
        // feature off: the egui app never turns one on.
        if !self.features.enables(command) {
            return fx;
        }
        // CHANGES hides the panes: a close shortcut only dismisses it (never closes a pane
        // the user cannot see), and other pane commands reveal the panes they act on.
        if self.changes.is_some() {
            match command {
                Command::CloseTab | Command::ClosePane => {
                    self.close_changes();
                    return fx;
                }
                Command::ToggleChanges
                | Command::NextWorktree
                | Command::PrevWorktree
                | Command::AddRepo
                | Command::AddRepoByPath
                | Command::NewWorktree
                | Command::OpenLauncher
                | Command::OpenSettings
                | Command::TermFontBigger
                | Command::TermFontSmaller
                | Command::ToggleSidebar
                | Command::ToggleActivity
                | Command::PrevPrompt
                | Command::NextPrompt
                | Command::ReloadKeybindings
                | Command::CopyDebugInfo
                | Command::MuteTab
                | Command::MarkTabUnread
                | Command::ToggleSidebarTabs
                | Command::ToggleQuickTerminal
                | Command::ResetFontSize
                | Command::ToggleFullScreen
                | Command::ChangeWorktree
                | Command::ToggleToolbarLayout => {}
                _ => self.close_changes(),
            }
        }
        match command {
            Command::NewTab => self.new_tab(),
            Command::OpenLauncher => {
                self.open_launcher(None);
                fx.open_launcher = self.launcher.is_some();
            }
            Command::ChangeWorktree => {
                self.open_picker();
                fx.open_launcher = self.launcher.is_some();
            }
            Command::ToggleToolbarLayout => fx.merge(self.toggle_toolbar_layout()),
            Command::NewClaudeTab => self.launch_agent(Tool::Claude, None),
            Command::NewCodexTab => self.launch_agent(Tool::Codex, None),
            Command::CloseTab => self.request_close_tab(None),
            Command::ClosePane => self.request_close_pane(),
            Command::SplitRight => self.split(Dir::Right),
            Command::SplitDown => self.split(Dir::Down),
            Command::SplitBestFit => {
                let area = self.focused_body();
                // A split while zoomed measures the restored layout, as `split` does.
                if let Some(dir) = self.active_tab_mut().and_then(|t| t.best_fit_dir(area)) {
                    self.split(dir);
                }
            }
            Command::BalanceSplits => {
                if self.active_tab_mut().is_some_and(|t| t.balance()) {
                    self.mark_changed();
                }
            }
            Command::FocusNextPane | Command::FocusPrevPane => {
                if let Some(tab) = self.active_tab_mut() {
                    if command == Command::FocusNextPane {
                        tab.focus_next();
                    } else {
                        tab.focus_prev();
                    }
                    self.mark_changed();
                }
            }
            Command::NextTab => self.step_tab(1),
            Command::PrevTab => self.step_tab(-1),
            Command::SelectTab(i) => {
                if self.selected_tabs_mut().is_some_and(|wt| wt.select_tab(i)) {
                    self.mark_changed();
                }
            }
            Command::SplitGroupRight => self.split_group(Side::Right),
            Command::SplitGroupDown => self.split_group(Side::Bottom),
            Command::FocusNextGroup => self.step_group(1),
            Command::FocusPrevGroup => self.step_group(-1),
            Command::NextWorktree => self.step_worktree(1),
            Command::PrevWorktree => self.step_worktree(-1),
            Command::AddRepo => fx.pick_folders = self.add_repo_asked(),
            Command::AddRepoByPath => self.open_add_repo(),
            Command::ToggleChanges if self.changes.is_some() => self.close_changes(),
            Command::ToggleChanges => self.open_changes(),
            Command::OpenSettings => fx.open_settings = Some(None),
            Command::TermFontBigger | Command::TermFontSmaller => {
                let by = if command == Command::TermFontBigger {
                    1.0
                } else {
                    -1.0
                };
                if lock_settings(&self.settings).step_font_size(by) {
                    self.settings_changed();
                    fx.font_step = Some(by);
                }
            }
            Command::ZoomPane => {
                if let Some(tab) = self.active_tab_mut() {
                    tab.toggle_zoom();
                }
            }
            Command::ToggleSidebar => {
                // G7: a sidebar shown only for Activity mode hides without a layout change.
                if !self.activity_hide_sidebar() {
                    self.layout.sidebar_hidden = !self.layout.sidebar_hidden;
                    self.mark_changed();
                }
                // The ⚙ popover hangs off the sidebar's footer.
                fx.close_popover = true;
            }
            Command::UndoClose => fx.merge(self.undo_close()),
            Command::ToggleActivity => self.toggle_activity(),
            Command::PrevPrompt => self.prompt_jump(-1),
            Command::NextPrompt => self.prompt_jump(1),
            Command::NavigateBack => self.navigate(-1),
            Command::NavigateForward => self.navigate(1),
            Command::ReloadKeybindings => {
                self.load_keymap();
                fx.keybindings = true;
                fx.repaint = true;
            }
            Command::CopyDebugInfo => fx.copy_text = Some(self.debug_info()),
            Command::MuteTab => self.toggle_mute_tab(),
            Command::MarkTabUnread => self.mark_tab_unread(),
            Command::ToggleSidebarTabs => fx.merge(self.toggle_sidebar_tabs()),
            Command::ToggleQuickTerminal => fx.quick = self.toggle_quick(),
            Command::CopyMode => fx.repaint = self.toggle_copy_mode(),
            Command::ScrollPageUp => fx.repaint = self.scroll_focused(Scroll::Pages(1)),
            Command::ScrollPageDown => fx.repaint = self.scroll_focused(Scroll::Pages(-1)),
            Command::ScrollToTop => fx.repaint = self.scroll_focused(Scroll::Lines(SCROLL_ALL)),
            Command::ScrollToBottom => {
                fx.repaint = self.scroll_focused(Scroll::Lines(-SCROLL_ALL));
            }
            Command::ResetFontSize => {
                let mut settings = lock_settings(&self.settings);
                let old = settings.font_size;
                if settings.reset_font_size() {
                    let step = settings.font_size - old;
                    drop(settings);
                    self.settings_changed();
                    fx.font_step = Some(step);
                }
            }
            Command::ToggleFullScreen => fx.toggle_fullscreen = true,
            Command::SelectAllInPane => fx.repaint = self.select_all_in_pane(),
            Command::RenameTab => fx.open_launcher = self.open_rename(false),
            Command::RenamePane => fx.open_launcher = self.open_rename(true),
            Command::NewWorktree => {
                let repo = self
                    .layout
                    .selected
                    .as_ref()
                    .and_then(|s| self.snapshot.find(s))
                    .map(|(r, _)| r.repo.clone())
                    // A plain folder selected: fall back to the first git repo, as with none.
                    .filter(|r| r.kind == RepoKind::Git)
                    .or_else(|| {
                        self.snapshot
                            .repos
                            .iter()
                            .find(|r| r.repo.kind == RepoKind::Git)
                            .map(|r| r.repo.clone())
                    });
                if let Some(repo) = repo.filter(|r| r.kind == RepoKind::Git) {
                    self.open_new_worktree(&repo.root);
                }
            }
        }
        fx
    }

    /// Enter copy mode on the focused terminal, or leave it (F3): the find bar and the mouse
    /// selection go; the view starts the cursor at the terminal cursor on its next frame.
    /// True when a terminal changed.
    fn toggle_copy_mode(&mut self) -> bool {
        let Some(st) = self
            .focused_session_now()
            .and_then(|id| self.terminal_mut(id))
        else {
            return false;
        };
        if st.copy.take().is_none() {
            st.copy = Some(CopyMode::new());
            st.find = None;
            st.selection = None;
        }
        true
    }

    /// G5: scroll the focused terminal's viewport; copy mode (F3), which keeps its own
    /// cursor in view, leaves first. True when a terminal was asked to move.
    fn scroll_focused(&mut self, by: Scroll) -> bool {
        let Some(id) = self.focused_session_now() else {
            return false;
        };
        let st = self.terminal_mut(id);
        let drawn_rows = st.as_ref().and_then(|t| t.last_size).map(|s| s.rows);
        if let Some(st) = st {
            st.copy = None;
            // The find bar must not take this move for output (it would search again).
            if let Some(find) = &mut st.find {
                find.note_user_input();
            }
        }
        let lines = match by {
            Scroll::Lines(n) => n,
            Scroll::Pages(n) => {
                let Some(rows) = drawn_rows.or_else(|| self.scoped.screen(id).map(|s| s.size.rows))
                else {
                    return false;
                };
                n * i32::from(rows.max(1))
            }
        };
        let _ = self.scoped.scroll(id, lines);
        true
    }

    /// G5: select the focused terminal's visible screen as a mouse selection (Rex's Select All
    /// in Pane; scrollback is left out: the selection model follows what it has seen). Copy
    /// mode and the selection exclude each other, so copy mode leaves. True when selected.
    fn select_all_in_pane(&mut self) -> bool {
        let Some(id) = self.focused_session_now() else {
            return false;
        };
        let screen = self.scoped.screen(id);
        let (Some(st), Some(screen)) = (self.terminal_mut(id), screen) else {
            return false;
        };
        st.copy = None;
        st.selection = Some(Anchored::all(&screen));
        true
    }

    /// An app shortcut pressed in the window: run it unless the daemon's epoch is unknown
    /// (only Settings and the font size name no session) or the launcher is open (it keeps
    /// the keys: the palette's chord (⇧⌘P) and the picker's (⌘K) close it, the rest do
    /// nothing).
    pub fn run_shortcut(&mut self, command: Command) -> Effects {
        // Settings, the font size and the debug report name no session: they work while
        // reconnecting.
        let sessionless = matches!(
            command,
            Command::OpenSettings
                | Command::TermFontBigger
                | Command::TermFontSmaller
                | Command::ReloadKeybindings
                | Command::CopyDebugInfo
                | Command::ToggleSidebarTabs
                | Command::ResetFontSize
                | Command::ToggleFullScreen
                | Command::ToggleToolbarLayout
        );
        if self.epoch_pending && !sessionless {
            return Effects::default();
        }
        if self.launcher.is_some() {
            if matches!(command, Command::OpenLauncher | Command::ChangeWorktree) {
                self.launcher = None;
            }
            return Effects::default();
        }
        self.run(command)
    }

    /// Open the launcher under group `group`'s `+` (default: the focused group's).
    pub fn open_launcher(&mut self, group: Option<GroupId>) {
        if self.epoch_pending {
            return;
        }
        let (group, anchor) = self.launcher_anchor(group);
        self.launcher_group = group;
        self.launcher = Some(Launcher::new(anchor));
    }

    /// Open the launcher as the worktree picker (⌘K, Rex's Change Session…, G15), where the
    /// launcher would hang.
    pub fn open_picker(&mut self) {
        if self.epoch_pending {
            return;
        }
        let (group, anchor) = self.launcher_anchor(None);
        self.launcher_group = group;
        self.launcher = Some(Launcher::picker(anchor));
        // The highlight starts on the current worktree (the best row of the empty query).
        let rows = self.launcher_rows();
        if let Some(l) = &mut self.launcher {
            l.select(launcher::best(&rows));
        }
    }

    /// Rex's Toggle Toolbar Layout (⇧⌘S, G17): the sidebar layout (tabs Left or Right) goes
    /// to the horizontal tabs (Above), anything else to the sidebar layout (Left), saved as
    /// the Settings window would save it.
    pub fn toggle_toolbar_layout(&mut self) -> Effects {
        use crate::prefs::actions::{EnumValue, SettingAction};
        let now = lock_settings(&self.settings).tab_bar_position;
        let next = match now {
            TabBarPosition::Left | TabBarPosition::Right => TabBarPosition::Above,
            TabBarPosition::Above | TabBarPosition::Below => TabBarPosition::Left,
        };
        self.apply_setting(SettingAction::Set(EnumValue::TabBarPosition(next)))
    }

    /// Where the launcher for group `group` (default: the focused group) hangs, from last
    /// frame's layout: under the group's `+` plate in a top bar, else from the top of the
    /// group's panes, else from the top of the column.
    pub fn launcher_anchor(&self, group: Option<GroupId>) -> (Option<GroupId>, Rect) {
        let group = group.or_else(|| {
            self.layout
                .selected
                .as_ref()
                .and_then(|s| self.layout.worktrees.get(s))
                .map(|w| w.focused)
        });
        let plate = group.and_then(|g| self.cache.tab_rects.get(&g).and_then(|r| r.new_plate));
        // The `+` sits in a bar at the group's top: hang the list under it. A bar Below, a
        // side column or a lower group's bar would leave a cramped list at the bottom or in
        // the column (review B2): hang it from the top of the group's panes instead.
        let vertical = matches!(
            self.prefs.tab_bar_position,
            TabBarPosition::Left | TabBarPosition::Right
        );
        let hidden_bars = self.prefs.tab_bar_behaviour == Visibility::Hidden;
        let groups_area = self.cache.groups_area;
        let plate =
            plate.filter(|p| !vertical && !hidden_bars && p.center().y <= groups_area.center().y);
        let body = group.and_then(|g| {
            self.cache
                .group_bodies
                .iter()
                .find(|(id, _)| *id == g)
                .map(|(_, body)| *body)
        });
        let anchor = plate.unwrap_or_else(|| match body {
            Some(body) => Rect::from_min_size(
                body.min + vec2(LAUNCHER_INSET, 0.0),
                vec2(28.0, LAUNCHER_INSET),
            ),
            // Not drawn yet (or CHANGES covers the bars): hang it from the top of the column.
            None => Rect::from_min_size(groups_area.min + vec2(160.0, 0.0), vec2(28.0, BAR_H)),
        });
        (group, anchor)
    }

    /// The launcher may stay open only while nothing else takes the keyboard (a dialog, an
    /// accounts band here) and the daemon's epoch is known; otherwise it closes. True while
    /// it is open.
    pub fn launcher_live(&mut self) -> bool {
        if self.launcher.is_none() {
            return false;
        }
        if self.dialog.is_some() || self.accounts_band_here() || self.epoch_pending {
            self.launcher = None;
            return false;
        }
        true
    }

    /// Act on what the open launcher reported this frame.
    pub fn launcher_outcome(&mut self, outcome: Option<launcher::Outcome>) -> Effects {
        match outcome {
            None => Effects::default(),
            Some(launcher::Outcome::Close) => {
                self.launcher = None;
                Effects::default()
            }
            Some(launcher::Outcome::Pick(pick)) => {
                self.launcher = None;
                self.launcher_pick(pick)
            }
        }
    }

    /// What the launcher lists: today's rows, or with `Features::full_palette` every command,
    /// the settings and tabs needing the owner first. The one place the rows are configured,
    /// so ranking, keys and accept all index the same list.
    fn rows_options(&self) -> launcher::RowsOptions {
        if !self.features.full_palette {
            return launcher::RowsOptions::default();
        }
        let relabel = if self.focused_tab_muted() {
            vec![(Command::MuteTab, crate::commands::UNMUTE_TAB)]
        } else {
            Vec::new()
        };
        launcher::RowsOptions {
            commands: crate::commands::PALETTE,
            settings: crate::prefs::actions::setting_entries(&lock_settings(&self.settings)),
            status_first: true,
            keymap: Some(Arc::clone(&self.keymap)),
            relabel,
            picker: self.launcher.as_ref().is_some_and(|l| l.is_picker()),
        }
    }

    /// The open launcher's rows for its query (none while closed or open as a prompt).
    pub fn launcher_rows(&self) -> Vec<launcher::Row> {
        match &self.launcher {
            Some(l) if l.prompt().is_none() => {
                launcher::rows_with(l.query(), &self.launcher_input(), &self.rows_options())
            }
            _ => Vec::new(),
        }
    }

    /// Type into the open launcher: the query changes and the selection is ranked for it at
    /// once, so a key or Enter that follows acts on the new rows.
    pub fn launcher_set_query(&mut self, q: &str) {
        let input = self.launcher_input();
        let options = self.rows_options();
        if let Some(l) = &mut self.launcher {
            l.set_query(q);
            if l.prompt().is_none() {
                let rows = launcher::rows_with(l.query(), &input, &options);
                l.rank(&rows);
            }
        }
    }

    /// A key the open launcher takes before its field (ranked for the query first, as
    /// [`Launcher::key`] requires). Escape closes it.
    pub fn launcher_key(&mut self, key: launcher::LauncherKey, caret_at_end: bool) -> Effects {
        let input = self.launcher_input();
        let options = self.rows_options();
        let Some(l) = &mut self.launcher else {
            return Effects::default();
        };
        let rows = if l.prompt().is_some() {
            Vec::new()
        } else {
            launcher::rows_with(l.query(), &input, &options)
        };
        l.rank(&rows);
        let out = l.key(key, caret_at_end, &rows, &input);
        self.launcher_outcome(out)
    }

    /// Enter in the open launcher: the submenu's account, else the selected row (ranked for
    /// the query first, as [`Launcher::accept`] requires).
    pub fn launcher_accept(&mut self) -> Effects {
        // A prompt (G6) answers with its text.
        if let Some((confirm, text)) = self.launcher.as_ref().and_then(|l| l.answer()) {
            self.launcher = None;
            return self.rename(confirm, &text);
        }
        let input = self.launcher_input();
        let options = self.rows_options();
        let Some(l) = &mut self.launcher else {
            return Effects::default();
        };
        let rows = launcher::rows_with(l.query(), &input, &options);
        l.rank(&rows);
        let out = l.accept(&rows, &input).map(launcher::Outcome::Pick);
        self.launcher_outcome(out)
    }

    pub fn launcher_pick(&mut self, pick: launcher::Pick) -> Effects {
        use launcher::{Pick, Quick, Target};
        let gen = self.changes_gen;
        let mut fx = Effects::default();
        match pick {
            Pick::Target(Target::Command(c)) => fx.merge(self.run(c)),
            Pick::Target(Target::Worktree(path)) => {
                self.select(&path);
                self.reveal_selected = true;
            }
            Pick::Target(Target::Tab { worktree, pane }) => {
                self.close_changes();
                self.focus_tab(&worktree, pane);
            }
            Pick::Target(Target::Quick(Quick::Terminal)) => {
                self.close_changes();
                self.new_tab();
            }
            Pick::Target(Target::Quick(Quick::Agent(tool))) => self.launch_agent(tool, None),
            Pick::Target(Target::Setting(a)) => fx.merge(self.apply_setting(a)),
            Pick::Account(tool, account) => self.launch_agent(tool, Some(account)),
        }
        fx.toggle_changes |= self.changes_gen != gen;
        fx
    }

    /// Show the changes of the selected worktree over the main column.
    pub fn open_changes(&mut self) {
        let Some(wt) = self.layout.selected.clone() else {
            return;
        };
        if self.changes.as_ref().map(|c| c.worktree.as_path()) == Some(wt.as_path()) {
            return;
        }
        let (_, branch, _) = self.header_parts(&wt);
        let label = branch.unwrap_or_else(|| wt.display().to_string());
        let jobs = self
            .changes_jobs
            .get_or_insert_with(|| self.jobs.sibling())
            .clone();
        self.changes_opens += 1;
        self.changes = Some(ChangesTarget {
            worktree: wt,
            label,
            jobs,
        });
        self.changes_gen += 1;
    }

    /// Close CHANGES (it drops its buffers).
    pub fn close_changes(&mut self) {
        self.changes = None;
        self.changes_gen += 1;
    }

    /// An open CHANGES follows the selected worktree once the selection has rested for
    /// `CHANGES_DEBOUNCE` (stepping through worktrees reads no git); with nothing selected it
    /// closes. Returns when to look again while it waits.
    pub fn changes_follow(&mut self, now: Instant) -> Option<Duration> {
        let shown = self.changes.as_ref()?.worktree.clone();
        if self.layout.selected.as_deref() != Some(shown.as_path()) {
            // Wait for the selection to rest: each step would otherwise start a git run.
            let Some(target) = self.layout.selected.clone() else {
                self.close_changes();
                return None;
            };
            let since = match &self.changes_retarget {
                Some((p, t)) if *p == target => *t,
                _ => {
                    self.changes_retarget = Some((target, now));
                    now
                }
            };
            if now.saturating_duration_since(since) >= CHANGES_DEBOUNCE {
                self.changes_retarget = None;
                self.close_changes();
                self.open_changes();
            } else {
                return Some(CHANGES_DEBOUNCE - now.saturating_duration_since(since));
            }
        } else {
            self.changes_retarget = None;
        }
        None
    }

    pub fn sidebar_action(&mut self, action: SidebarAction) -> Effects {
        let gen = self.changes_gen;
        let mut fx = Effects::default();
        match action {
            SidebarAction::Select(path) => self.select(&path),
            // F2: as the launcher's tab rows, the tab is shown (CHANGES closes).
            SidebarAction::SelectTab { worktree, pane } => {
                self.close_changes();
                self.focus_tab(&worktree, pane);
            }
            SidebarAction::ToggleCollapse(root) => {
                if let Some(i) = self.layout.collapsed.iter().position(|p| *p == root) {
                    self.layout.collapsed.remove(i);
                } else {
                    self.layout.collapsed.push(root);
                }
                self.mark_changed();
            }
            SidebarAction::NewWorktree(root) => self.open_new_worktree(&root),
            SidebarAction::DeleteWorktree { repo, worktree } => self.open_delete(&repo, &worktree),
            SidebarAction::OpenChanges(path) => {
                self.select(&path);
                self.open_changes();
            }
            SidebarAction::RemoveRepo(root) => {
                let ws = Arc::clone(&self.ws);
                self.removing = Some(self.jobs.spawn(move || ws.remove_repo(&root)));
            }
            SidebarAction::AddRepo => fx.pick_folders = self.add_repo_asked(),
            SidebarAction::Refresh => {
                if self.refreshing.is_none() {
                    self.start_refresh();
                }
            }
            SidebarAction::OpenSettingsPopover => fx.toggle_popover = true,
            // The launcher lists every command with its shortcut.
            SidebarAction::Help => {
                if self.launcher.is_none() {
                    fx.merge(self.run(Command::OpenLauncher));
                }
            }
            SidebarAction::CloseWorktreeTabs(path) => self.request_close_worktree_tabs(&path),
            SidebarAction::MoveTab { pane, worktree, at } => {
                if self.drop_tab_row(pane, &worktree, at) {
                    self.close_changes();
                }
            }
            SidebarAction::SelectWorktree(path) => self.select_worktree(&path),
            SidebarAction::NewTabIn(path) => self.new_tab_in(&path),
            SidebarAction::RenameWorktree(path) => {
                fx.open_launcher = self.open_rename_worktree(&path);
            }
            SidebarAction::ToggleWorktreeCollapse(path) => self.toggle_worktree_collapse(&path),
            SidebarAction::Tab { worktree, pane, op } => fx.merge(self.tab_op(&worktree, pane, op)),
        }
        fx.toggle_changes |= self.changes_gen != gen;
        fx
    }

    /// The Settings window as the frontend shows it this frame: `sheet` when it is a sheet
    /// over this window (its accounts bands then take this window's keys), `page` the page it
    /// shows (`None`: closed). The accounts bands belong to the Accounts page: leaving the page
    /// or closing Settings cancels an open one.
    pub fn settings_shown(&mut self, sheet: bool, page: Option<Page>) {
        self.settings_sheet = sheet;
        if self.accounts.has_dialog() && page != Some(Page::Accounts) {
            self.accounts.cancel_dialog();
        }
    }

    /// Take the pending "scroll the sidebar to the selection" (the selection moved by
    /// keyboard): true once, for the frame that draws the sidebar model, so the sidebar does
    /// not scroll again every frame. Dropped too while the sidebar is hidden.
    pub fn take_reveal(&mut self) -> bool {
        std::mem::take(&mut self.reveal_selected)
    }

    /// The ⚙ popover opened: it opens with every picker folded, over a closed launcher.
    pub fn popover_opened(&mut self) {
        self.accounts.close_picker();
        self.launcher = None;
    }

    /// Tell the accounts how many running agents use each account (the picker shows it).
    pub fn sync_agent_counts(&mut self) {
        self.accounts.set_agent_counts(
            self.agent_accounts.counts(),
            self.agent_accounts.unknown_counts(),
        );
    }

    /// Accounts for this run (default: none, shells are plain login shells).
    pub fn set_accounts(&mut self, accounts: AccountsPanel) {
        self.accounts = accounts;
        self.start_agent_hooks();
    }

    /// An accounts band (add, remove, log out) is open over this window, so it takes the
    /// keyboard. The bands live on the Settings Accounts page: in Settings' own native window
    /// they leave the main window's keys alone; the in-window sheet covers this window.
    pub fn accounts_band_here(&self) -> bool {
        self.accounts.has_dialog() && self.settings_sheet
    }

    /// Poll the accounts: their messages go to the status line, and each accepted login opens
    /// its tab (CHANGES closes so its prompts show, and the window comes forward).
    pub fn poll_accounts(&mut self) -> Effects {
        let gen = self.changes_gen;
        let mut fx = Effects::default();
        self.accounts.poll();
        if let Some(m) = self.accounts.take_messages().pop() {
            self.message = Some(m);
        }
        for (tool, id) in self.accounts.take_logins() {
            // An accepted login brings the main window (its new tab) in front of Settings,
            // which stays open; a refusal leaves the reason on the Accounts page.
            match self.login_tab(tool, id) {
                Ok(()) => {
                    self.accounts.login_started();
                    self.close_changes(); // the login tab's prompts must be visible
                    fx.focus_window = true;
                }
                Err(why) => {
                    self.message = Some(why.clone());
                    self.accounts.login_failed(why);
                }
            }
        }
        fx.toggle_changes |= self.changes_gen != gen;
        fx
    }

    /// A new, focused tab in the selected worktree (no worktree: `$HOME`) that types the
    /// account's login command.
    pub fn login_tab(&mut self, tool: Tool, id: AccountId) -> Result<(), String> {
        if self.epoch_pending {
            return Err("waiting for the daemon".to_owned());
        }
        if self.accounts.source().installed_home().is_none() {
            return Err(format!("{UNAVAILABLE}: cannot log in"));
        }
        let Some(cwd) = self.layout.selected.clone().or_else(|| self.home.clone()) else {
            return Err("no folder to open the login tab in".to_owned());
        };
        let source = self.accounts.source().clone();
        let tag = tag_of(&cwd);
        let dir = cwd.clone();
        let mut env = self.feature_env();
        env.extend(self.codex_hook_env());
        let placeholder = self.spawn_session(tag.clone(), move |backend| {
            let home = source
                .installed_home()
                .ok_or_else(|| anyhow::anyhow!(UNAVAILABLE))?;
            let path = source.user_path();
            login_in_new_tab(backend, home, path, tool, &id, &dir, &tag, env)
        });
        let pane = self.layout.alloc_pane();
        self.layout
            .worktrees
            .entry(cwd.clone())
            .or_default()
            .open_tab(Tab::new(pane, placeholder));
        self.mark_changed();
        if self.layout.selected.as_deref() != Some(cwd.as_path()) {
            self.select(&cwd);
        }
        Ok(())
    }

    /// The sidebar is hidden (saved in `layout.json`), unless Activity mode shows it (G7).
    pub fn sidebar_hidden(&self) -> bool {
        self.layout.sidebar_hidden && !self.activity_shows_sidebar()
    }

    /// Use `settings` (loaded from `root/settings.json`) from the next frame on.
    pub fn set_settings(&mut self, settings: SharedSettings, root: PathBuf) {
        self.settings = settings;
        self.settings_root = Some(root);
    }

    /// The settings as of now (the scheme resolved through `scheme_override`), for this frame.
    pub fn refresh_prefs(&mut self) {
        self.prefs = lock_settings(&self.settings).prefs(self.scheme_override);
    }

    /// Use `updates` (the app's checker over `curl`; tests pass a fake source).
    pub fn set_updates(&mut self, updates: UpdateChecker) {
        self.updates = updates;
    }

    /// At launch, after `set_settings`: run the check when automatic checks are on and one is
    /// due, else show the stored result without a request (only a result for the chosen
    /// channel counts). `wake` runs when the check finishes.
    pub fn start_update_check(&mut self, now_unix: u64, wake: impl Fn() + Send + 'static) {
        let (auto, channel, last) = {
            let s = lock_settings(&self.settings);
            (
                s.auto_update_check,
                s.update_channel,
                s.last_update_check.clone(),
            )
        };
        match update_check::launch_action(auto, last.as_ref(), channel, now_unix) {
            update_check::LaunchAction::Check => {
                self.updates.check(channel, now_unix, wake);
            }
            update_check::LaunchAction::Restore => {
                self.updates.restore_for(last.as_ref(), channel);
            }
        }
    }

    /// A finished check goes into `settings.json` (once, never a failure).
    pub fn save_finished_update_check(&mut self) {
        if let Some(done) = self.updates.take_finished() {
            lock_settings(&self.settings).last_update_check = Some(done);
            self.settings_changed();
        }
    }

    /// The terminals run in this process (`--in-process`, Windows today).
    pub fn set_in_process(&mut self, in_process: bool) {
        self.in_process = in_process;
    }

    /// A setting changed: save `settings.json` after `SETTINGS_SAVE_DEBOUNCE` of quiet.
    pub fn settings_changed(&mut self) {
        self.settings_changed_at = Some(Instant::now());
    }

    pub fn save_settings_now(&mut self) {
        self.settings_changed_at = None;
        let Some(root) = &self.settings_root else {
            return;
        };
        let settings = lock_settings(&self.settings).clone();
        if settings.unreadable {
            // The owner's file could not be read at launch: these are defaults, and writing
            // them would replace it (review A1).
            return;
        }
        if let Err(e) = settings.save(root) {
            eprintln!("22nd: saving settings failed: {e}; trying again shortly");
            // Due again `SETTINGS_SAVE_RETRY` from now (review A8).
            self.settings_changed_at =
                Some(Instant::now() + SETTINGS_SAVE_RETRY - SETTINGS_SAVE_DEBOUNCE);
        }
    }

    /// Save `settings.json` once a change has rested for `SETTINGS_SAVE_DEBOUNCE`; until then,
    /// returns when it is due.
    pub fn maybe_save_settings(&mut self, now: Instant) -> Option<Duration> {
        if let Some(at) = self.settings_changed_at {
            let due = at + SETTINGS_SAVE_DEBOUNCE;
            if now >= due {
                self.save_settings_now();
            } else {
                return Some(due - now);
            }
        }
        None
    }

    /// Draw the frame for Glass (`on`: the window clears to transparent this frame) or
    /// Classic.
    pub fn set_glass(&mut self, on: bool) {
        self.glass = on;
    }

    /// The owner chose Glass (as of the last frame's settings; the app gates it on support).
    pub fn glass_wanted(&self) -> bool {
        self.prefs.interface_style == InterfaceStyle::Glass
    }
}
