//! `run`, the launcher's picks and keys, CHANGES, the settings and update check through
//! `WorkspaceCore`, and what `tick` does for a frontend that calls nothing else.

use std::path::Path;
use std::time::{Duration, Instant};

use twenty2nd_accounts::Tool;

use super::rig::Rig;
use crate::commands::Command;
use crate::fake_backend::Call;
use crate::launcher::{LauncherKey, Pick, Quick, Target};
use crate::models::sidebar::SidebarAction;
use crate::prefs::settings::Settings;
use crate::prefs::update_check::fake::{settle, FakeSource};
use crate::prefs::update_check::{
    endpoint, now_unix, LastCheck, UpdateChannel, UpdateChecker, UpdateState,
};
use crate::settings_nav::Page;
use crate::workspace::commands::{
    lock_settings, Effects, CHANGES_DEBOUNCE, SETTINGS_SAVE_DEBOUNCE,
};
use crate::workspace::dialogs_flow::Dialog;

#[test]
fn close_shortcuts_only_dismiss_changes_never_the_hidden_pane() {
    let mut r = Rig::new();
    let calls_before = r.backend.calls();
    let tab = r.tab();
    let fx = r.run(Command::ToggleChanges);
    assert!(fx.toggle_changes);
    assert!(r.core.changes.is_some());
    let fx = r.run(Command::ClosePane);
    assert!(fx.toggle_changes);
    assert!(r.core.changes.is_none(), "Cmd+W dismisses CHANGES");
    assert!(r.core.closing.is_empty(), "no kill was started");
    r.settle();
    assert_eq!(r.backend.calls(), calls_before, "no pane was closed");
    assert_eq!(r.tab().leaves(), tab.leaves());
}

#[test]
fn changes_view_follows_the_selected_worktree() {
    let mut r = Rig::new();
    r.run(Command::ToggleChanges);
    r.core.select(Path::new("/r/app-x"));
    let now = Instant::now();
    assert!(
        r.core.changes_follow(now).is_some(),
        "waits for the selection to rest"
    );
    // It follows once the selection has rested (see the debounce).
    assert_eq!(r.core.changes_follow(now + CHANGES_DEBOUNCE), None);
    let open = r.core.changes.as_ref().expect("still open");
    assert_eq!(open.worktree, Path::new("/r/app-x"));
    assert_eq!(open.label, "x");
}

#[test]
fn stepping_worktrees_under_changes_reads_git_once_after_the_selection_rests() {
    let mut r = Rig::new();
    r.run(Command::ToggleChanges);
    assert_eq!(r.core.changes_opens, 1);
    let first = r.core.layout.selected.clone().unwrap();
    let start = Instant::now();
    // Hold ⌘⌥↓: five steps, a frame each, far inside the debounce.
    for _ in 0..5 {
        r.run(Command::NextWorktree);
        r.core.changes_follow(start);
    }
    let last = r.core.layout.selected.clone().unwrap();
    assert_ne!(first, last);
    assert_eq!(
        r.core.changes_opens, 1,
        "no view (thread, git run) per step"
    );
    assert_eq!(r.core.changes.as_ref().unwrap().worktree, first);
    // The selection rests: one retarget.
    r.core
        .changes_follow(start + CHANGES_DEBOUNCE + Duration::from_millis(60));
    assert_eq!(r.core.changes_opens, 2);
    assert_eq!(r.core.changes.as_ref().unwrap().worktree, last);
    // The worker is the one made for the first view.
    assert!(r.core.changes_jobs.is_some());
}

#[test]
fn changes_hide_the_watched_pane() {
    let mut r = Rig::new();
    let shell = r.tab_sessions()[0];
    assert_eq!(r.core.focused_session_now(), Some(shell));
    r.run(Command::ToggleChanges);
    assert_eq!(r.core.focused_session_now(), None);
    assert_eq!(r.core.focused_pane_session(), Some(shell));
    // A pane command reveals the panes it acts on.
    r.run(Command::NewTab);
    assert!(r.core.changes.is_none());
}

#[test]
fn font_chords_step_and_clamp() {
    let mut r = Rig::new();
    let font = |r: &Rig| lock_settings(&r.core.settings).font_size;
    assert_eq!(font(&r), 14.0);
    let fx = r.run(Command::TermFontBigger);
    assert_eq!(fx.font_step, Some(1.0));
    assert_eq!(font(&r), 15.0);
    assert!(r.core.settings_changed_at.is_some(), "the change is saved");
    for _ in 0..20 {
        r.run(Command::TermFontBigger);
    }
    assert_eq!(font(&r), 24.0);
    assert_eq!(
        r.run(Command::TermFontBigger).font_step,
        None,
        "at the ceiling"
    );
    for _ in 0..20 {
        r.run(Command::TermFontSmaller);
    }
    assert_eq!(font(&r), 10.0);
}

#[test]
fn cmd_comma_opens_settings_once_and_focuses_it() {
    let mut r = Rig::new();
    assert_eq!(
        r.run(Command::OpenSettings),
        Effects {
            open_settings: Some(None),
            ..Effects::default()
        }
    );
    // While reconnecting too (it names no session), unlike a session command.
    r.core.epoch_pending = true;
    assert_eq!(
        r.core.run_shortcut(Command::OpenSettings).open_settings,
        Some(None)
    );
    assert_eq!(r.core.run_shortcut(Command::NewTab), Effects::default());
    assert_eq!(r.tab_sessions().len(), 1);
}

#[test]
fn dialog_blocks_shortcuts_and_typing() {
    // The frontend takes no shortcuts while a dialog is up; the launcher a dialog opens over
    // closes on the next draw.
    let mut r = Rig::new();
    r.run(Command::OpenLauncher);
    assert!(r.core.launcher.is_some());
    r.core.open_add_repo();
    assert!(!r.core.launcher_live());
    assert!(r.core.launcher.is_none());
    assert!(matches!(r.core.dialog, Some(Dialog::AddRepo { .. })));
}

#[test]
fn cmd_t_cmd_k_and_plus_open_it_and_esc_closes_it() {
    let mut r = Rig::new();
    let fx = r.core.run_shortcut(Command::OpenLauncher);
    assert!(fx.open_launcher);
    assert!(r.core.launcher_live());
    // ⌘T again closes it; other shortcuts do nothing while it is open.
    assert_eq!(r.core.run_shortcut(Command::NewTab), Effects::default());
    assert!(r.core.launcher.is_some());
    r.core.run_shortcut(Command::OpenLauncher);
    assert!(r.core.launcher.is_none());
    // Esc.
    r.run(Command::OpenLauncher);
    r.core.launcher_key(LauncherKey::Escape, true);
    assert!(r.core.launcher.is_none());
    // The `+` of the focused group.
    let group = r.wt().focused;
    r.core
        .group_action(group, crate::models::tabs::TabAction::New);
    assert_eq!(r.core.launcher_group, Some(group));
    assert!(r.core.launcher.is_some());
}

#[test]
fn enter_on_terminal_spawns_one_shell_in_the_focused_group() {
    let mut r = Rig::new();
    r.run(Command::OpenLauncher);
    r.run(Command::ToggleChanges);
    let before = r.wt().tabs().count();
    let fx = r
        .core
        .launcher_outcome(Some(crate::launcher::Outcome::Pick(Pick::Target(
            Target::Quick(Quick::Terminal),
        ))));
    assert!(fx.toggle_changes, "CHANGES closes so the new tab shows");
    assert!(r.core.launcher.is_none());
    r.settle();
    assert_eq!(r.wt().tabs().count(), before + 1);
    let spawns = r
        .backend
        .calls()
        .iter()
        .filter(|c| matches!(c, Call::Spawn(_)))
        .count();
    assert_eq!(spawns, 2, "the first shell and this one");
}

#[test]
fn picking_a_tab_or_worktree_focuses_it() {
    let mut r = Rig::new();
    let first_pane = r.tab().focused;
    r.command(Command::NewTab);
    assert_eq!(r.wt().focused_group().active, 1);
    // A tab: its worktree, group and index.
    let sel = r.core.layout.selected.clone().unwrap();
    r.core.launcher_pick(Pick::Target(Target::Tab {
        worktree: sel,
        pane: first_pane,
    }));
    assert_eq!(r.wt().focused_group().active, 0);
    assert!(r.core.changed_at.is_some());
    // A worktree: selected, and the sidebar scrolls to it.
    r.core
        .launcher_pick(Pick::Target(Target::Worktree("/r/app-x".into())));
    assert_eq!(
        r.core.layout.selected.as_deref(),
        Some(Path::new("/r/app-x"))
    );
    assert!(r.core.reveal_selected);
    // A command runs.
    let fx = r
        .core
        .launcher_pick(Pick::Target(Target::Command(Command::OpenSettings)));
    assert_eq!(fx.open_settings, Some(None));
}

#[test]
fn enter_in_the_same_frame_as_typing_acts_on_the_new_rows() {
    let mut r = Rig::new();
    r.run(Command::OpenLauncher);
    // The selection moved down a query's rows...
    r.core.launcher_set_query("split");
    let best = r.core.launcher.as_ref().unwrap().selected();
    r.core.launcher_key(LauncherKey::Down, true);
    assert_ne!(r.core.launcher.as_ref().unwrap().selected(), best);
    // ...then typing ranks at once: the selection is the new query's best row.
    r.core.launcher_set_query("spli");
    let rows = r.core.launcher_rows();
    assert!(rows.len() > 1);
    assert_eq!(
        r.core.launcher.as_ref().unwrap().selected(),
        crate::launcher::best(&rows)
    );
    // Enter right after acts on the rows for the new query.
    r.core.launcher_set_query("settings");
    let fx = r.core.launcher_accept();
    assert_eq!(fx.open_settings, Some(None));
    assert!(r.core.launcher.is_none());
}

#[test]
fn only_installed_tools_are_offered() {
    // Without accounts no tool is installed: an agent launch says so and opens nothing.
    let mut r = Rig::new();
    let before = r.wt().tabs().count();
    r.core
        .launcher_pick(Pick::Target(Target::Quick(Quick::Agent(Tool::Claude))));
    assert_eq!(r.core.message.as_deref(), Some("claude is not installed"));
    assert_eq!(r.wt().tabs().count(), before);
}

#[test]
fn sidebar_actions_select_collapse_and_open_the_popover() {
    let mut r = Rig::new();
    r.core
        .sidebar_action(SidebarAction::Select("/r/app-x".into()));
    assert_eq!(
        r.core.layout.selected.as_deref(),
        Some(Path::new("/r/app-x"))
    );
    r.core
        .sidebar_action(SidebarAction::ToggleCollapse("/r/app".into()));
    assert_eq!(
        r.core.layout.collapsed,
        vec![Path::new("/r/app").to_owned()]
    );
    r.core
        .sidebar_action(SidebarAction::ToggleCollapse("/r/app".into()));
    assert!(r.core.layout.collapsed.is_empty());
    r.run(Command::OpenLauncher);
    let fx = r.core.sidebar_action(SidebarAction::OpenSettingsPopover);
    assert!(fx.toggle_popover);
    r.core.popover_opened();
    assert!(
        r.core.launcher.is_none(),
        "the popover opens over a closed launcher"
    );
    // Help opens the launcher (it lists every command).
    let fx = r.core.sidebar_action(SidebarAction::Help);
    assert!(fx.open_launcher && r.core.launcher.is_some());
    // CHANGES of a worktree.
    let fx = r
        .core
        .sidebar_action(SidebarAction::OpenChanges("/r/app".into()));
    assert!(fx.toggle_changes);
    assert_eq!(
        r.core.changes.as_ref().map(|c| c.worktree.clone()),
        Some("/r/app".into())
    );
    r.core.sidebar_action(SidebarAction::AddRepo);
    assert!(matches!(r.core.dialog, Some(Dialog::AddRepo { .. })));
}

fn with_source(r: &mut Rig, tag: &str) -> std::sync::Arc<FakeSource> {
    let source = FakeSource::new(tag);
    r.core.set_updates(UpdateChecker::new(source.clone()));
    source
}

fn stored(at_unix: u64, channel: UpdateChannel, tag: &str) -> LastCheck {
    LastCheck {
        at_unix,
        channel,
        latest_tag: tag.into(),
    }
}

#[test]
fn auto_off_skips_launch_check() {
    let mut r = Rig::new();
    let source = with_source(&mut r, "v999.0.0");
    lock_settings(&r.core.settings).auto_update_check = false;
    r.core.start_update_check(now_unix(), || {});
    r.tick();
    assert_eq!(r.core.updates.state(), UpdateState::NotChecked);
    assert!(source.urls().is_empty());
}

#[test]
fn due_launch_checks_once() {
    let mut r = Rig::new();
    let source = with_source(&mut r, "v999.0.0");
    r.core.start_update_check(now_unix(), || {});
    settle(&r.core.updates);
    for _ in 0..5 {
        r.tick();
    }
    assert_eq!(source.urls(), [endpoint(UpdateChannel::Stable)]);
    assert!(r.core.updates.update_available());
    assert!(r.core.sidebar_model().gear_badge, "the ⚙ badge lights");
}

#[test]
fn fresh_last_check_restores_without_a_request() {
    let mut r = Rig::new();
    let source = with_source(&mut r, "v0.0.1");
    let now = now_unix();
    lock_settings(&r.core.settings).last_update_check =
        Some(stored(now - 3600, UpdateChannel::Stable, "v999.0.0"));
    r.core.start_update_check(now, || {});
    r.tick();
    assert!(source.urls().is_empty(), "no request within a day");
    assert!(r.core.updates.update_available(), "the stored result shows");
}

#[test]
fn finished_check_is_saved_to_settings_json() {
    let mut r = Rig::new();
    with_source(&mut r, "v999.0.0");
    let root = r.core.settings_root.clone().expect("rig root");
    r.core.start_update_check(1_700_000_000, || {});
    settle(&r.core.updates);
    r.tick();
    assert!(r.core.settings_changed_at.is_some(), "a save is pending");
    r.core.save_settings_now();
    assert_eq!(
        Settings::load(&root).last_update_check,
        Some(stored(1_700_000_000, UpdateChannel::Stable, "v999.0.0"))
    );
}

#[test]
fn failed_check_is_not_saved() {
    let mut r = Rig::new();
    // The core's own source never reaches the network and always fails.
    r.core.start_update_check(now_unix(), || {});
    settle(&r.core.updates);
    r.tick();
    assert!(r.core.settings_changed_at.is_none());
    assert_eq!(lock_settings(&r.core.settings).last_update_check, None);
}

#[test]
fn pending_change_is_saved_on_drop() {
    let mut r = Rig::new();
    lock_settings(&r.core.settings).font_size = 18.5;
    r.core.settings_changed();
    let root = r.core.settings_root.clone().expect("rig root");
    assert!(!Settings::path(&root).exists(), "saved before the debounce");
    let Rig { core, dir, .. } = r;
    drop(core);
    assert_eq!(Settings::load(&root).font_size, 18.5);
    drop(dir);
}

#[test]
fn settings_change_is_saved_after_the_debounce() {
    let mut r = Rig::new();
    lock_settings(&r.core.settings).cursor_blink = true;
    r.core.settings_changed();
    let root = r.core.settings_root.clone().expect("rig root");
    std::thread::sleep(SETTINGS_SAVE_DEBOUNCE + Duration::from_millis(50));
    r.tick();
    assert!(Settings::load(&root).cursor_blink);
    assert!(r.core.settings_changed_at.is_none());
}

#[test]
fn unreadable_settings_file_is_never_overwritten() {
    let mut r = Rig::new();
    let root = r.core.settings_root.clone().expect("rig root");
    std::fs::write(Settings::path(&root), "the owner's file").unwrap();
    lock_settings(&r.core.settings).unreadable = true;
    lock_settings(&r.core.settings).cursor_blink = true;
    r.core.settings_changed();
    std::thread::sleep(SETTINGS_SAVE_DEBOUNCE + Duration::from_millis(50));
    r.tick();
    assert!(r.core.settings_changed_at.is_none(), "no retry either");
    r.core.settings_changed();
    let Rig { core, dir, .. } = r;
    drop(core);
    assert_eq!(
        std::fs::read_to_string(Settings::path(&root)).unwrap(),
        "the owner's file"
    );
    drop(dir);
}

#[test]
fn failed_settings_save_is_retried() {
    let mut r = Rig::new();
    let root = r.core.settings_root.clone().expect("rig root");
    let missing = root.join("not-yet");
    r.core.settings_root = Some(missing.clone());
    lock_settings(&r.core.settings).cursor_blink = true;
    r.core.settings_changed();
    std::thread::sleep(SETTINGS_SAVE_DEBOUNCE + Duration::from_millis(50));
    r.tick();
    assert!(
        r.core.settings_changed_at.is_some(),
        "the save is still pending"
    );
    std::fs::create_dir(&missing).unwrap();
    r.core.settings_changed_at = Some(Instant::now() - SETTINGS_SAVE_DEBOUNCE);
    r.tick();
    assert!(Settings::load(&missing).cursor_blink);
    assert!(r.core.settings_changed_at.is_none());
}

#[test]
fn popover_buttons_open_settings() {
    // The popover's own buttons are the frontend's; the ⚙ in the sidebar asks to toggle it.
    let mut r = Rig::new();
    let fx = r.core.sidebar_action(SidebarAction::OpenSettingsPopover);
    assert_eq!(
        fx,
        Effects {
            toggle_popover: true,
            ..Effects::default()
        }
    );
    let fx = r.run(Command::OpenSettings);
    assert_eq!(fx.open_settings, Some(None));
    let _ = Page::General;
}

#[test]
fn tick_polls_the_accounts_so_a_tick_only_frontend_starts() {
    // Real accounts settle only once polled: a frontend that calls nothing but `tick` must
    // still see them settle, and the workspace start.
    let mut r = super::rig::rig_on(super::rig::memory_ws());
    let dir = crate::test_env::tempdir();
    let home = std::sync::Arc::new(twenty2nd_accounts::AccountsHome::new(
        dir.path().join("root"),
        twenty2nd_accounts::SharedDirs::from_home(&dir.path().join("home")),
    ));
    let bin = dir.path().join("empty-bin");
    std::fs::create_dir_all(&bin).unwrap();
    let probe: crate::accounts::panel::PathProbe =
        std::sync::Arc::new(move || Some(bin.clone().into_os_string()));
    r.core
        .set_accounts(crate::accounts::panel::AccountsPanel::start_with(
            crate::waker::Waker::noop(),
            home,
            probe,
            crate::accounts::panel::Startup::default(),
        ));
    assert!(!r.core.accounts.settled());
    r.until(|c| c.started);
    assert!(r.core.accounts.settled());
    assert!(r.core.layout.selected.is_some());
}

#[test]
fn stored_result_of_another_channel_is_not_shown() {
    let mut r = Rig::new();
    let source = with_source(&mut r, "v0.0.1");
    let now = now_unix();
    {
        let mut s = lock_settings(&r.core.settings);
        s.auto_update_check = false;
        s.last_update_check = Some(stored(now - 60, UpdateChannel::Preview, "v999.0.0"));
    }
    r.core.start_update_check(now, || {});
    assert_eq!(r.core.updates.state(), UpdateState::NotChecked);
    assert!(!r.core.updates.update_available());
    assert!(source.urls().is_empty());
}

#[test]
fn gear_badge_lights_for_update() {
    let mut r = Rig::new();
    with_source(&mut r, "v0.0.1");
    r.core.start_update_check(now_unix(), || {});
    settle(&r.core.updates);
    assert!(!r.core.sidebar_model().gear_badge, "up to date: no badge");
    with_source(&mut r, "v999.0.0");
    r.core.start_update_check(now_unix() + 2 * 86_400, || {});
    settle(&r.core.updates);
    assert!(r.core.sidebar_model().gear_badge);
}

#[test]
fn exited_zoomed_session_clears_zoom() {
    let mut r = Rig::new();
    r.command(Command::SplitRight);
    r.run(Command::ZoomPane);
    let session = r.tab().focused_session().unwrap();
    assert!(r.tab().zoomed.is_some());
    if let Some(i) = crate::fake_backend::lock(&r.backend.infos).get_mut(&session) {
        i.exit = Some(twenty2nd_term::Exit { code: Some(0) });
    }
    r.until(|c| {
        let sel = c.layout.selected.as_ref().unwrap();
        c.layout.worktrees[sel]
            .active_tab()
            .unwrap()
            .zoomed
            .is_none()
    });
    // A zoomed session that disappears (its pane goes) clears it too.
    r.run(Command::FocusPrevPane);
    r.run(Command::ZoomPane);
    let other = r.tab().focused_session().unwrap();
    assert!(r.tab().zoomed.is_some());
    crate::fake_backend::lock(&r.backend.infos).remove(&other);
    r.until(|c| {
        let sel = c.layout.selected.as_ref().unwrap();
        c.layout.worktrees[sel]
            .active_tab()
            .is_some_and(|t| t.leaves().len() == 1)
    });
    // The tab is still there, down to its one pane, and unzoomed.
    assert_eq!(r.tab().leaves().len(), 1);
    assert_eq!(r.tab().zoomed, None);
}

#[test]
fn start_opens_one_shell_in_first_worktree() {
    let r = Rig::new();
    assert_eq!(r.core.layout.selected.as_deref(), Some(Path::new("/r/app")));
    assert_eq!(r.tab().leaves().len(), 1);
    let spawns: Vec<_> = r
        .backend
        .calls()
        .into_iter()
        .filter(|c| matches!(c, Call::Spawn(_)))
        .collect();
    assert_eq!(spawns, vec![Call::Spawn("/r/app".into())]);
}

/// Rex-adopt scaffold (A0): with `Features::NONE` (the egui app) the gpui-only commands leave
/// the layout, the focus, the backend and an open CHANGES exactly as they were.
#[test]
fn gpui_commands_do_nothing_without_features() {
    use crate::commands::GPUI_ONLY;
    use crate::features::Features;
    let mut r = Rig::new();
    r.settle();
    assert_eq!(r.core.features, Features::NONE);
    for &c in GPUI_ONLY {
        for changes in [false, true] {
            if changes && r.core.changes.is_none() {
                r.run(Command::ToggleChanges);
            }
            let layout = r.core.layout.clone();
            let focused = r.core.focused_pane_session();
            let calls = r.backend.calls();
            let gen = r.core.changes_gen;
            let fx = r.run(c);
            assert_eq!(fx, Effects::default(), "{c:?}");
            assert_eq!(r.core.layout, layout, "{c:?}");
            assert_eq!(r.core.focused_pane_session(), focused, "{c:?}");
            assert_eq!(r.core.changes_gen, gen, "{c:?}: CHANGES untouched");
            assert_eq!(r.core.changes.is_some(), changes, "{c:?}");
            assert!(!r.core.activity_mode(), "{c:?}");
            r.tick();
            assert_eq!(r.backend.calls(), calls, "{c:?}: no backend call");
        }
        r.core.close_changes();
    }
}

#[test]
fn feature_env_sets_shell_marks_only_when_on() {
    let mut r = Rig::new();
    r.core.set_features(crate::features::Features {
        shell_marks: true,
        ..crate::features::Features::NONE
    });
    assert_eq!(
        r.core.feature_env(),
        vec![("TWENTY2ND_SHELL_MARKS".to_owned(), "1".to_owned())]
    );
}

/// S9: `TWENTY2ND_AGENT_HOOKS` names `<root>/agent-hooks/claude-settings.json` of the accounts
/// home, only with `agent_hooks` on and accounts present; the core never sets the hook socket or
/// token (the daemon issues those per session).
#[cfg(unix)]
#[test]
fn feature_env_names_hook_file_only_when_on() {
    use crate::fake_backend::lock;
    use crate::features::Features;
    let hooks_of = |env: &[(String, String)]| {
        assert!(
            env.iter()
                .all(|(k, _)| k != "TWENTY2ND_HOOK_SOCKET" && k != "TWENTY2ND_HOOK_TOKEN"),
            "the core never sets the socket or token"
        );
        env.iter()
            .find(|(k, _)| k == "TWENTY2ND_AGENT_HOOKS")
            .map(|(_, v)| v.clone())
    };
    let (_dir, home) = super::rig::temp_accounts();
    let expected = twenty2nd_accounts::hooks::claude_settings_path(home.layout());
    let mut r = Rig::with_accounts(super::rig::memory_ws(), home);
    assert_eq!(hooks_of(&r.core.feature_env()), None, "off by default");
    r.core.set_features(Features {
        agent_hooks: false,
        ..Features::GPUI
    });
    assert_eq!(hooks_of(&r.core.feature_env()), None);
    r.core.set_features(Features {
        agent_hooks: true,
        ..Features::NONE
    });
    assert_eq!(
        hooks_of(&r.core.feature_env()).as_deref(),
        expected.to_str()
    );
    r.command(Command::NewTab);
    {
        let specs = lock(&r.backend.specs);
        let spec = specs.last().expect("a spawn");
        assert_eq!(
            hooks_of(&spec.command.env).as_deref(),
            expected.to_str(),
            "a new shell gets the hook file"
        );
    }
    // Without accounts there are no shims to read it.
    let mut r = Rig::new();
    r.core.set_features(Features::GPUI);
    assert_eq!(hooks_of(&r.core.feature_env()), None);
}

#[test]
fn feature_env_is_empty_without_features() {
    use crate::fake_backend::lock;
    let mut r = Rig::new();
    assert!(r.core.feature_env().is_empty());
    r.command(Command::NewTab);
    let specs = lock(&r.backend.specs);
    let spec = specs.last().expect("a spawn");
    for key in [
        "TWENTY2ND_SHELL_MARKS",
        "TWENTY2ND_AGENT_HOOKS",
        "TWENTY2ND_CODEX_HOOK",
        "TWENTY2ND_HOOK_SOCKET",
        "TWENTY2ND_HOOK_TOKEN",
    ] {
        assert!(
            spec.command.env.iter().all(|(k, _)| k != key),
            "{key} set without its feature"
        );
    }
}

/// P2: the launcher as a full palette (`Features::full_palette`).
mod palette {
    use super::*;
    use crate::features::Features;
    use crate::launcher::{self, Section};
    use crate::prefs::actions::{BoolKey, EnumValue, SettingAction};
    use crate::prefs::settings::CursorStyle;
    use twenty2nd_proto::AgentState as ProtoState;
    use twenty2nd_term::program::{ProgramState, ProgramView, SessionReport};

    fn full(r: &mut Rig) {
        r.core.set_features(Features::GPUI);
    }

    fn section(rows: &[launcher::Row], s: Section) -> Vec<&launcher::Row> {
        rows.iter().filter(|r| r.section == s).collect()
    }

    #[test]
    fn palette_lists_settings_and_gpui_commands_when_on() {
        let mut r = Rig::new();
        full(&mut r);
        r.run(Command::OpenLauncher);
        r.core.launcher_set_query("undo close");
        let rows = r.core.launcher_rows();
        assert!(section(&rows, Section::Commands)
            .iter()
            .any(|x| x.entry.target == Target::Command(Command::UndoClose)));
        assert!(!section(&rows, Section::Settings).is_empty());
        r.core.launcher_set_query("pane header");
        assert_eq!(section(&r.core.launcher_rows(), Section::Settings).len(), 3);
    }

    #[test]
    fn palette_off_equals_today() {
        let mut r = Rig::new();
        assert_eq!(r.core.features, Features::NONE);
        r.run(Command::OpenLauncher);
        for q in [
            "",
            "undo close",
            "pane header",
            "split",
            "blink",
            "settings",
        ] {
            r.core.launcher_set_query(q);
            let rows = r.core.launcher_rows();
            let today = launcher::rows(q, &r.core.launcher_input());
            assert_eq!(rows.len(), today.len(), "{q}");
            for (a, b) in rows.iter().zip(&today) {
                assert_eq!((a.section, &a.entry.target), (b.section, &b.entry.target));
            }
            assert!(section(&rows, Section::Settings).is_empty(), "{q}");
        }
    }

    #[test]
    fn picking_a_setting_applies_and_saves() {
        let mut r = Rig::new();
        full(&mut r);
        r.run(Command::OpenLauncher);
        // Accept by index: ranking, keys and accept all see the same (SETTINGS-bearing) list.
        r.core.launcher_set_query("cursor underline");
        let rows = r.core.launcher_rows();
        let idx = rows
            .iter()
            .position(|x| {
                x.entry.target
                    == Target::Setting(SettingAction::Set(EnumValue::CursorStyle(
                        CursorStyle::Underline,
                    )))
            })
            .expect("a SETTINGS row for it");
        assert_eq!(rows[idx].section, Section::Settings);
        let mut guard = 0;
        while r.core.launcher.as_ref().unwrap().selected() != idx {
            r.core.launcher_key(LauncherKey::Down, true);
            guard += 1;
            assert!(guard < 200, "never reached the row");
        }
        r.core.launcher_accept();
        assert!(r.core.launcher.is_none());
        assert_eq!(
            lock_settings(&r.core.settings).cursor_style,
            CursorStyle::Underline
        );
        assert_eq!(r.core.prefs.cursor_style, CursorStyle::Underline);
        assert!(r.core.settings_changed_at.is_some(), "a save is pending");
        r.core.settings_changed_at = Some(Instant::now() - SETTINGS_SAVE_DEBOUNCE);
        r.core.maybe_save_settings(Instant::now());
        assert!(r.core.settings_changed_at.is_none());
    }

    #[test]
    fn picking_a_toggle_flips_it() {
        let mut r = Rig::new();
        full(&mut r);
        let before = lock_settings(&r.core.settings).cursor_blink;
        let fx = r
            .core
            .apply_setting(SettingAction::Toggle(BoolKey::CursorBlink));
        assert!(fx.repaint);
        assert_eq!(lock_settings(&r.core.settings).cursor_blink, !before);
    }

    /// G6 carry-over: a setting picked in the palette tells the frontend, which notifies its
    /// settings observers (gpui's `SettingsStore`); other picks do not.
    #[test]
    fn a_setting_pick_says_settings_touched() {
        let mut r = Rig::new();
        full(&mut r);
        let fx = r
            .core
            .apply_setting(SettingAction::Toggle(BoolKey::CursorBlink));
        assert!(fx.settings_touched);
        r.run(Command::OpenLauncher);
        let fx = r
            .core
            .launcher_outcome(Some(launcher::Outcome::Pick(launcher::Pick::Target(
                Target::Setting(SettingAction::Set(EnumValue::CursorStyle(CursorStyle::Bar))),
            ))));
        assert!(fx.settings_touched, "through the launcher's pick too");
        assert!(!r.run(Command::NewTab).settings_touched);
        let mut a = Effects::default();
        a.merge(Effects {
            settings_touched: true,
            ..Effects::default()
        });
        assert!(a.settings_touched, "merge keeps it");
    }

    /// Pick the row whose target is `target` for query `q` (by index, as Enter would).
    fn pick_row(r: &mut Rig, q: &str, target: &Target) {
        r.run(Command::OpenLauncher);
        r.core.launcher_set_query(q);
        let rows = r.core.launcher_rows();
        let idx = rows
            .iter()
            .position(|x| &x.entry.target == target)
            .unwrap_or_else(|| panic!("no row for {target:?} under {q:?}"));
        assert_eq!(rows[idx].section, Section::Settings);
        let mut guard = 0;
        while r.core.launcher.as_ref().unwrap().selected() != idx {
            r.core.launcher_key(LauncherKey::Down, true);
            guard += 1;
            assert!(guard < 400, "never reached the row");
        }
        let fx = r.core.launcher_accept();
        assert!(fx.settings_touched && fx.repaint);
        assert!(r.core.launcher.is_none());
    }

    /// G7: "Change Theme…" rows choose a theme for its list, refresh the prefs (the theme
    /// pair the frontend paints with) and save `settings.json`.
    #[test]
    fn picking_a_theme_row_applies_and_persists() {
        let mut r = Rig::new();
        full(&mut r);
        let root = r.core.settings_root.clone().expect("rig root");
        // A query lists at most `PER_SECTION` rows a section, so each list is typed for.
        r.run(Command::OpenLauncher);
        for (q, want) in [
            ("dark theme", "Theme: 22nd Dark (dark)"),
            ("light theme", "Theme: 22nd Light (light)"),
        ] {
            r.core.launcher_set_query(q);
            let rows = r.core.launcher_rows();
            let current: Vec<&str> = section(&rows, Section::Settings)
                .iter()
                .filter(|x| x.entry.detail == "current")
                .map(|x| x.entry.label.as_str())
                .collect();
            assert_eq!(current, [want], "{q}");
        }
        r.core.launcher = None;
        pick_row(
            &mut r,
            "dark theme moss",
            &Target::Setting(SettingAction::Theme {
                dark: true,
                id: "moss".to_owned(),
            }),
        );
        pick_row(
            &mut r,
            "light theme paper",
            &Target::Setting(SettingAction::Theme {
                dark: false,
                id: "paper".to_owned(),
            }),
        );
        {
            let s = lock_settings(&r.core.settings);
            assert_eq!(
                (s.dark_theme.as_str(), s.light_theme.as_str()),
                ("moss", "paper")
            );
        }
        let tint = lock_settings(&r.core.settings).tint_with_theme;
        let pair = twenty2nd_design::themes::pair("moss", "paper", tint);
        assert_eq!(r.core.prefs.themes, pair, "the prefs follow at once");
        assert!(r.core.settings_changed_at.is_some(), "a save is pending");
        r.core.save_settings_now();
        let saved = Settings::load(&root);
        assert_eq!(
            (saved.dark_theme.as_str(), saved.light_theme.as_str()),
            ("moss", "paper")
        );
        // The rows now mark the new themes.
        r.run(Command::OpenLauncher);
        for (q, label) in [
            ("dark theme moss", "Theme: Moss (dark)"),
            ("light theme paper", "Theme: Paper (light)"),
        ] {
            r.core.launcher_set_query(q);
            let rows = r.core.launcher_rows();
            let row = rows.iter().find(|x| x.entry.label == label).expect(label);
            assert_eq!(row.entry.detail, "current", "{q}");
        }
    }

    /// An imported theme is listed and chosen like a built-in; Copy Debug Info still shows
    /// only its `imported-<slug>` id (E6 M1), never the file's path.
    #[test]
    fn an_imported_theme_row_applies() {
        let mut r = Rig::new();
        full(&mut r);
        let src = crate::test_env::tempdir();
        let path = src.path().join("Palette G7 Dusk");
        std::fs::write(&path, "background = #14101a\n").unwrap();
        let root = r.core.settings_root.clone().expect("rig root");
        let got = crate::prefs::theme_store::ThemeStore::new(&root)
            .import(&path)
            .unwrap();
        assert_eq!(got.id, "imported-palette-g7-dusk");
        pick_row(
            &mut r,
            "dark theme palette g7 dusk",
            &Target::Setting(SettingAction::Theme {
                dark: true,
                id: got.id.clone(),
            }),
        );
        assert_eq!(lock_settings(&r.core.settings).dark_theme, got.id);
        r.core.save_settings_now();
        assert_eq!(Settings::load(&root).dark_theme, got.id);
        let info = r.core.debug_info();
        assert!(
            info.contains("dark_theme: imported-palette-g7-dusk"),
            "{info}"
        );
        assert!(!info.contains(&src.path().display().to_string()), "{info}");
        twenty2nd_design::themes::unregister_imported(&got.id);
    }

    /// The theme rows do not take the first place from the queries the gpui tests type, and
    /// a theme's name selects its row.
    #[test]
    fn theme_rows_leave_other_settings_first() {
        use crate::prefs::settings::Scheme;
        let mut r = Rig::new();
        full(&mut r);
        r.run(Command::OpenLauncher);
        for (q, want) in [
            (
                "colour scheme light",
                SettingAction::Set(EnumValue::Scheme(Scheme::Light)),
            ),
            (
                "cursor style underline",
                SettingAction::Set(EnumValue::CursorStyle(CursorStyle::Underline)),
            ),
            (
                "toggle tint with theme",
                SettingAction::Toggle(BoolKey::TintWithTheme),
            ),
            // And a theme's own name picks it first.
            (
                "dark theme moss",
                SettingAction::Theme {
                    dark: true,
                    id: "moss".to_owned(),
                },
            ),
            (
                "light theme paper",
                SettingAction::Theme {
                    dark: false,
                    id: "paper".to_owned(),
                },
            ),
        ] {
            r.core.launcher_set_query(q);
            let rows = r.core.launcher_rows();
            let at = r.core.launcher.as_ref().unwrap().selected();
            assert_eq!(rows[at].entry.target, Target::Setting(want), "{q}");
        }
    }

    /// Review I1: a one-word `dark` / `light` still switches the colour scheme (the quick swap
    /// before sharing a screen), even with an imported theme whose name starts with the word;
    /// a theme's name alone picks it, and `theme` lists theme rows.
    #[test]
    fn single_words_keep_their_winners() {
        use crate::prefs::settings::Scheme;
        let mut r = Rig::new();
        full(&mut r);
        let src = crate::test_env::tempdir();
        let path = src.path().join("Light G7 Owl");
        std::fs::write(&path, "background = #101010\n").unwrap();
        let root = r.core.settings_root.clone().expect("rig root");
        let owl = crate::prefs::theme_store::ThemeStore::new(&root)
            .import(&path)
            .unwrap();
        assert!(owl.dark, "a dark theme named Light…");
        for (q, scheme) in [("light", Scheme::Light), ("dark", Scheme::Dark)] {
            r.run(Command::OpenLauncher);
            r.core.launcher_set_query(q);
            let rows = r.core.launcher_rows();
            let at = r.core.launcher.as_ref().unwrap().selected();
            assert_eq!(
                rows[at].entry.target,
                Target::Setting(SettingAction::Set(EnumValue::Scheme(scheme))),
                "{q}"
            );
            r.core.launcher_accept();
            assert_eq!(
                lock_settings(&r.core.settings).scheme,
                scheme,
                "{q} + Enter"
            );
        }
        r.run(Command::OpenLauncher);
        r.core.launcher_set_query("moss");
        let rows = r.core.launcher_rows();
        let at = r.core.launcher.as_ref().unwrap().selected();
        assert_eq!(
            rows[at].entry.target,
            Target::Setting(SettingAction::Theme {
                dark: true,
                id: "moss".to_owned()
            })
        );
        r.core.launcher_set_query("theme");
        let rows = r.core.launcher_rows();
        let settings = section(&rows, Section::Settings);
        assert!(!settings.is_empty());
        assert!(settings
            .iter()
            .all(|x| matches!(x.entry.target, Target::Setting(SettingAction::Theme { .. }))));
        let at = r.core.launcher.as_ref().unwrap().selected();
        assert!(
            matches!(
                rows[at].entry.target,
                Target::Setting(SettingAction::Theme { .. })
            ),
            "{:?}",
            rows[at].entry
        );
        twenty2nd_design::themes::unregister_imported(&owl.id);
    }

    /// Review M3: picking the theme already in use changes nothing, so nothing is saved or
    /// redrawn.
    #[test]
    fn picking_the_current_theme_is_a_no_op() {
        let mut r = Rig::new();
        full(&mut r);
        let fx = r.core.apply_setting(SettingAction::Theme {
            dark: true,
            id: "22nd-dark".to_owned(),
        });
        assert!(!fx.settings_touched && !fx.repaint);
        assert!(r.core.settings_changed_at.is_none(), "no save");
        let fx = r.core.apply_setting(SettingAction::Theme {
            dark: true,
            id: "moss".to_owned(),
        });
        assert!(fx.settings_touched && fx.repaint);
        assert!(r.core.settings_changed_at.is_some());
    }

    /// egui (`Features::NONE`): no theme rows, nor any other setting row.
    #[test]
    fn egui_gets_no_theme_rows() {
        let mut r = Rig::new();
        assert_eq!(r.core.features, Features::NONE);
        r.run(Command::OpenLauncher);
        for q in ["theme", "dark theme", "light theme moss", "22nd"] {
            r.core.launcher_set_query(q);
            assert!(
                r.core
                    .launcher_rows()
                    .iter()
                    .all(|x| !matches!(x.entry.target, Target::Setting(_))),
                "{q}"
            );
        }
    }

    #[test]
    fn picking_the_update_channel_checks_now() {
        let mut r = Rig::new();
        full(&mut r);
        let source = with_source(&mut r, "v999.0.0");
        r.core
            .apply_setting(SettingAction::Set(EnumValue::UpdateChannel(
                UpdateChannel::Preview,
            )));
        settle(&r.core.updates);
        assert_eq!(source.urls().len(), 1);
        assert!(source.urls()[0].contains(endpoint(UpdateChannel::Preview)));
    }

    #[test]
    fn blocked_tab_row_shows_msg() {
        let mut r = Rig::new();
        full(&mut r);
        let id = r.core.focused_pane_session().unwrap();
        r.agent(id, ProtoState::Running);
        r.backend.set_report(
            id,
            SessionReport {
                program: Some(ProgramView {
                    state: ProgramState::Blocked,
                    kind: None,
                    progress: None,
                    app: None,
                    title: None,
                    msg: Some("Allow rm -rf?".into()),
                }),
                cwd: None,
            },
        );
        let mut status = r.core.infos[&id].status;
        status.attention = true;
        r.core.infos.get_mut(&id).unwrap().status = status;
        crate::fake_backend::lock(&r.backend.infos)
            .get_mut(&id)
            .unwrap()
            .status = status;
        r.tick();
        let tab = r
            .core
            .launcher_input()
            .tabs
            .into_iter()
            .find(|e| e.state.is_some())
            .expect("the waiting tab");
        assert_eq!(tab.detail, "Allow rm -rf?");
        // Off: the place stays.
        r.core.set_features(Features::NONE);
        let tab = r
            .core
            .launcher_input()
            .tabs
            .into_iter()
            .find(|e| e.state.is_some())
            .unwrap();
        assert_ne!(tab.detail, "Allow rm -rf?");
    }
}

/// Codex hooks are the owner's opt-in: `TWENTY2ND_CODEX_HOOK=1` reaches a new shell only with
/// `agent_hooks` on and `Settings::codex_hook` set, never with one of the two alone.
#[test]
fn codex_hook_env_needs_feature_and_opt_in() {
    use crate::fake_backend::lock;
    use crate::features::Features;
    let cases = [
        (Features::NONE, false, false),
        (Features::NONE, true, false),
        (Features::GPUI, false, false),
        (Features::GPUI, true, true),
    ];
    for (features, opted_in, expect) in cases {
        let mut r = Rig::new();
        r.core.set_features(features);
        lock_settings(&r.core.settings).codex_hook = opted_in;
        r.command(Command::NewTab);
        let specs = lock(&r.backend.specs);
        let spec = specs.last().expect("a spawn");
        let set = spec
            .command
            .env
            .iter()
            .any(|(k, v)| k == "TWENTY2ND_CODEX_HOOK" && v == "1");
        assert_eq!(set, expect, "{features:?} opted_in={opted_in}");
    }
}

/// E6: Copy Debug Info (palette only, `full_palette`) hands the frontend the report to copy:
/// versions and counts, never a worktree path, the layout's temp dir or the home dir; an open
/// CHANGES stays open. Off (the egui app) it does nothing (`gpui_commands_do_nothing_...`).
#[test]
fn copy_debug_info_copies_a_report_without_paths() {
    use crate::features::Features;
    use twenty2nd_proto::{HANDOFF_VERSION, PROTOCOL_VERSION};
    let mut r = Rig::new();
    r.core.set_features(Features {
        full_palette: true,
        ..Features::NONE
    });
    let home = r.dir.path().join("home");
    r.core.home = Some(home.clone());
    // A theme id under the home dir: shown as `custom`, never as the path.
    lock_settings(&r.core.settings).dark_theme =
        home.join("themes").join("x").display().to_string();
    r.run(Command::ToggleChanges);
    let gen = r.core.changes_gen;
    let fx = r.run(Command::CopyDebugInfo);
    let text = fx.copy_text.expect("the report");
    assert_eq!(
        Effects {
            copy_text: None,
            ..fx
        },
        Effects::default(),
        "nothing but the text"
    );
    for want in [
        format!("protocol: {PROTOCOL_VERSION}"),
        format!("handoff: {HANDOFF_VERSION}"),
        "epoch: 1".to_owned(),
        "repos: 1, worktrees: 2".to_owned(),
        "full_palette: true".to_owned(),
        "dark_theme: custom".to_owned(),
    ] {
        assert!(text.contains(&want), "{want:?} missing from:\n{text}");
    }
    let dir = r.dir.path().to_string_lossy().into_owned();
    for bad in ["/r/app", "app-x", "main", dir.as_str()] {
        assert!(!text.contains(bad), "{bad:?} leaked into:\n{text}");
    }
    assert_eq!(r.core.changes_gen, gen, "CHANGES untouched");
    assert!(r.core.changes.is_some());
    // It names no session, so it works while the daemon's epoch is unknown (reconnecting).
    r.core.epoch_pending = true;
    let text = r
        .core
        .run_shortcut(Command::CopyDebugInfo)
        .copy_text
        .expect("the report while reconnecting");
    assert!(text.contains("daemon: reconnecting"), "{text}");
}

/// F4: `keybindings.json` in the settings root, read with `Features::keybindings` only.
mod keybindings {
    use super::*;
    use crate::commands::{chord_for, hint, Platform};
    use crate::features::Features;
    use crate::input::{Key, Modifiers};
    use crate::launcher::Section;
    use crate::models::status::Notice;

    const FILE: &str = r#"[{ "command": "split_right", "keys": "cmd-shift-y" },
                          { "command": "nope", "keys": "cmd-y" }]"#;

    fn write(r: &Rig, text: &str) {
        std::fs::write(r.dir.path().join(crate::keybindings::FILE), text).unwrap();
    }

    fn warnings(r: &Rig) -> Vec<Notice> {
        r.core
            .status_model(&r.core.sidebar_model())
            .notices
            .into_iter()
            .filter(|n| matches!(n, Notice::Warning(t) if t.starts_with("keybindings.json")))
            .collect()
    }

    fn split_right_hint(r: &mut Rig) -> String {
        r.run(Command::OpenLauncher);
        r.core.launcher_set_query("split pane right");
        let rows = r.core.launcher_rows();
        let row = rows
            .iter()
            .find(|x| {
                x.section == Section::Commands
                    && x.entry.target == Target::Command(Command::SplitRight)
            })
            .expect("listed");
        let h = row.entry.hint.clone();
        r.core.launcher = None;
        h
    }

    #[test]
    fn egui_never_reads_the_file() {
        let mut r = Rig::new();
        write(&r, FILE);
        assert!(!r.core.load_keymap());
        assert_eq!(r.run(Command::ReloadKeybindings), Effects::default());
        assert_eq!(*r.core.keymap, crate::keybindings::Keymap::default());
        assert!(warnings(&r).is_empty());
    }

    #[test]
    fn load_applies_the_file_and_warns_about_the_rest() {
        let mut r = Rig::new();
        r.core.set_features(Features::GPUI);
        let p = Platform::CURRENT;
        assert_eq!(split_right_hint(&mut r), hint(p, Command::SplitRight));
        write(&r, FILE);
        assert!(r.core.load_keymap());
        let cmd_shift = Modifiers {
            mac_cmd: true,
            command: true,
            shift: true,
            ..Modifiers::NONE
        };
        assert_eq!(
            r.core.keymap.chord(Command::SplitRight),
            Some((Key::Y, cmd_shift))
        );
        assert_eq!(
            r.core.keymap.chord(Command::SplitDown),
            chord_for(Platform::Mac, Command::SplitDown)
        );
        assert_eq!(split_right_hint(&mut r), "⇧⌘Y");
        let w = warnings(&r);
        assert_eq!(w.len(), 1, "{w:?}");
        assert!(
            matches!(&w[0], Notice::Warning(t) if t.contains("unknown command \"nope\"")),
            "{w:?}"
        );
        // The same file again changes nothing.
        assert!(!r.core.load_keymap());
    }

    #[test]
    fn reload_reads_the_file_again() {
        let mut r = Rig::new();
        r.core.set_features(Features::GPUI);
        r.core.load_keymap();
        write(
            &r,
            r#"[{ "command": "split_right", "keys": "cmd-shift-y" }]"#,
        );
        let fx = r.run(Command::ReloadKeybindings);
        assert!(fx.keybindings);
        assert_eq!(split_right_hint(&mut r), "⇧⌘Y");
        assert!(warnings(&r).is_empty());
        // Fixed or removed, the warning and the change go.
        std::fs::remove_file(r.dir.path().join(crate::keybindings::FILE)).unwrap();
        assert!(r.run(Command::ReloadKeybindings).keybindings);
        assert_eq!(*r.core.keymap, crate::keybindings::Keymap::default());
        // Palette-only, so it works while the epoch is unknown too.
        r.core.epoch_pending = true;
        assert!(r.core.run_shortcut(Command::ReloadKeybindings).keybindings);
    }

    /// G1: every terminal state carries the text-editing keys the effective table leaves
    /// free; a reload or a feature change updates states made before it. egui: none.
    #[test]
    fn terminals_follow_the_text_edit_keys() {
        use crate::keybindings::Keymap;
        use crate::terminal::input::EditKeys;
        let mut r = Rig::new();
        let egui = r
            .core
            .terminal_or_insert(7, Platform::Mac)
            .edit_keys
            .clone();
        assert_eq!(egui, EditKeys::NONE);
        r.core.set_features(Features::GPUI);
        let all = EditKeys::effective(Features::GPUI, &Keymap::default());
        assert_eq!(all.len(), 5);
        assert_eq!(r.core.terminal(7).unwrap().edit_keys, all);
        assert_eq!(r.core.terminal_or_insert(8, Platform::Mac).edit_keys, all);
        write(&r, r#"[{ "command": "split_right", "keys": "cmd-left" }]"#);
        r.run(Command::ReloadKeybindings);
        for id in [7, 8] {
            let keys = &r.core.terminal(id).unwrap().edit_keys;
            assert_eq!(keys.len(), 4, "session {id}");
            assert_eq!(*keys, EditKeys::effective(Features::GPUI, &r.core.keymap));
        }
        r.core.set_features(Features::NONE);
        assert_eq!(r.core.terminal(7).unwrap().edit_keys, EditKeys::NONE);
    }
}

/// F3: Copy Mode (⇧⌘X) on the focused terminal's state; the view does the rest.
mod copy_mode {
    use super::*;
    use crate::commands::Platform;
    use crate::features::Features;
    use crate::terminal::find::FindBar;

    fn gpui() -> Rig {
        let mut r = Rig::new();
        r.settle();
        r.core.set_features(Features::GPUI);
        r
    }

    #[test]
    fn copy_mode_toggles_on_the_focused_terminal() {
        let mut r = gpui();
        let id = r.core.focused_pane_session().unwrap();
        r.core.terminal_or_insert(id, Platform::CURRENT).find = Some(FindBar::new());
        let calls = r.backend.calls();
        let fx = r.run(Command::CopyMode);
        assert!(fx.repaint);
        let st = r.core.terminal(id).unwrap();
        assert!(st.copy.is_some());
        assert!(st.find.is_none(), "the find bar closes");
        let fx = r.run(Command::CopyMode);
        assert!(fx.repaint);
        assert!(r.core.terminal(id).unwrap().copy.is_none(), "again: leaves");
        assert_eq!(r.backend.calls(), calls, "no backend call");
    }

    #[test]
    fn copy_mode_needs_a_drawn_terminal() {
        let mut r = gpui();
        assert_eq!(r.run(Command::CopyMode), Effects::default());
        let id = r.core.focused_pane_session().unwrap();
        assert!(r.core.terminal(id).is_none());
    }

    #[test]
    fn copy_mode_reveals_the_panes_behind_changes() {
        let mut r = gpui();
        let id = r.core.focused_pane_session().unwrap();
        r.core.terminal_or_insert(id, Platform::CURRENT);
        r.run(Command::ToggleChanges);
        assert!(r.core.changes.is_some());
        r.run(Command::CopyMode);
        assert!(r.core.changes.is_none());
        assert!(r.core.terminal(id).unwrap().copy.is_some());
    }

    #[test]
    fn copy_mode_waits_for_the_epoch() {
        let mut r = gpui();
        let id = r.core.focused_pane_session().unwrap();
        r.core.terminal_or_insert(id, Platform::CURRENT);
        r.core.epoch_pending = true;
        assert_eq!(r.core.run_shortcut(Command::CopyMode), Effects::default());
        assert!(r.core.terminal(id).unwrap().copy.is_none());
    }
}

/// G5: keyboard scrollback, Reset Font Size, Full Screen and Select All in Pane.
mod standard_chords {
    use super::*;
    use crate::commands::Platform;
    use crate::features::Features;
    use crate::terminal::copy_mode::CopyMode;
    use crate::workspace::commands::SCROLL_ALL;
    use twenty2nd_term::Size;

    fn gpui() -> Rig {
        let mut r = Rig::new();
        r.settle();
        r.core.set_features(Features::GPUI);
        r
    }

    /// The focused session, drawn on a grid of `rows` rows.
    fn drawn(r: &mut Rig, rows: u16) -> u64 {
        let id = r.core.focused_pane_session().unwrap();
        r.core.terminal_or_insert(id, Platform::CURRENT).last_size = Some(Size { cols: 20, rows });
        id
    }

    fn screen_size(r: &Rig, id: u64) -> Size {
        use twenty2nd_client::Backend;
        r.backend.screen(id).expect("a screen").size
    }

    fn scrolls_since(r: &Rig, mark: usize) -> Vec<Call> {
        r.backend.calls()[mark..]
            .iter()
            .filter(|c| matches!(c, Call::Scroll(..) | Call::Write(..)))
            .cloned()
            .collect()
    }

    #[test]
    fn page_keys_scroll_the_focused_pane_by_a_screen() {
        let mut r = gpui();
        let id = drawn(&mut r, 30);
        let mark = r.backend.calls().len();
        r.run(Command::ScrollPageUp);
        r.run(Command::ScrollPageDown);
        assert_eq!(
            scrolls_since(&r, mark),
            vec![Call::Scroll(id, 30), Call::Scroll(id, -30)]
        );
    }

    #[test]
    fn top_and_bottom_scroll_all_the_way() {
        let mut r = gpui();
        let id = drawn(&mut r, 30);
        let mark = r.backend.calls().len();
        r.run(Command::ScrollToTop);
        r.run(Command::ScrollToBottom);
        assert_eq!(
            scrolls_since(&r, mark),
            vec![Call::Scroll(id, SCROLL_ALL), Call::Scroll(id, -SCROLL_ALL)]
        );
    }

    #[test]
    fn a_page_without_a_drawn_grid_uses_the_session_screen() {
        let mut r = gpui();
        let id = r.core.focused_pane_session().unwrap();
        let rows = i32::from(screen_size(&r, id).rows);
        let mark = r.backend.calls().len();
        r.run(Command::ScrollPageUp);
        assert_eq!(scrolls_since(&r, mark), vec![Call::Scroll(id, rows)]);
    }

    /// Copy mode (F3) owns the plain keys; these ⌘ chords leave it first, then scroll.
    #[test]
    fn scrolling_leaves_copy_mode() {
        let mut r = gpui();
        let id = drawn(&mut r, 10);
        for c in [
            Command::ScrollPageUp,
            Command::ScrollPageDown,
            Command::ScrollToTop,
            Command::ScrollToBottom,
        ] {
            r.core.terminal_mut(id).unwrap().copy = Some(CopyMode::new());
            let mark = r.backend.calls().len();
            let fx = r.run(c);
            assert!(fx.repaint, "{c:?}");
            assert!(r.core.terminal(id).unwrap().copy.is_none(), "{c:?}");
            assert_eq!(scrolls_since(&r, mark).len(), 1, "{c:?} still scrolls");
        }
    }

    /// A scroll chord with the find bar open is the user's move, not output (no new search).
    #[test]
    fn scrolling_is_user_input_for_the_find_bar() {
        use crate::terminal::find::FindBar;
        let mut r = gpui();
        let id = drawn(&mut r, 10);
        for c in [
            Command::ScrollPageUp,
            Command::ScrollPageDown,
            Command::ScrollToTop,
            Command::ScrollToBottom,
        ] {
            r.core.terminal_mut(id).unwrap().find = Some(FindBar::new());
            let input = |r: &Rig| {
                r.core
                    .terminal(id)
                    .unwrap()
                    .find
                    .as_ref()
                    .unwrap()
                    .recent_input()
            };
            assert_eq!(input(&r), 0, "{c:?}");
            r.run(c);
            assert_eq!(input(&r), 3, "{c:?}");
        }
    }

    #[test]
    fn scrolling_waits_for_the_epoch() {
        let mut r = gpui();
        drawn(&mut r, 10);
        r.core.epoch_pending = true;
        let mark = r.backend.calls().len();
        assert_eq!(
            r.core.run_shortcut(Command::ScrollPageUp),
            Effects::default()
        );
        assert_eq!(scrolls_since(&r, mark), vec![]);
    }

    #[test]
    fn reset_font_size_goes_back_to_the_default() {
        let mut r = gpui();
        let font = |r: &Rig| lock_settings(&r.core.settings).font_size;
        r.run(Command::TermFontBigger);
        r.run(Command::TermFontBigger);
        assert_eq!(font(&r), 16.0);
        r.core.settings_changed_at = None;
        let fx = r.run(Command::ResetFontSize);
        assert_eq!(fx.font_step, Some(-2.0));
        assert_eq!(font(&r), Settings::default().font_size);
        assert!(r.core.settings_changed_at.is_some(), "the change is saved");
        r.core.settings_changed_at = None;
        assert_eq!(
            r.run(Command::ResetFontSize).font_step,
            None,
            "already at the default"
        );
        assert!(
            r.core.settings_changed_at.is_none(),
            "a reset at the default saves nothing"
        );
        // Like the font steps, it names no session.
        r.run(Command::TermFontSmaller);
        r.core.epoch_pending = true;
        assert!(r
            .core
            .run_shortcut(Command::ResetFontSize)
            .font_step
            .is_some());
    }

    #[test]
    fn toggle_full_screen_asks_the_frontend() {
        let mut r = gpui();
        let calls = r.backend.calls();
        let fx = r.run(Command::ToggleFullScreen);
        assert_eq!(
            fx,
            Effects {
                toggle_fullscreen: true,
                ..Effects::default()
            }
        );
        assert_eq!(r.backend.calls(), calls, "no backend call");
        // It names no session, and CHANGES stays open under it.
        r.run(Command::ToggleChanges);
        r.core.epoch_pending = true;
        assert!(
            r.core
                .run_shortcut(Command::ToggleFullScreen)
                .toggle_fullscreen
        );
        assert!(r.core.changes.is_some());
    }

    #[test]
    fn select_all_in_pane_selects_the_visible_screen() {
        let mut r = gpui();
        let id = drawn(&mut r, 10);
        r.backend.show_text(id, "hello");
        r.core.terminal_mut(id).unwrap().copy = Some(CopyMode::new());
        let calls = r.backend.calls();
        let fx = r.run(Command::SelectAllInPane);
        assert!(fx.repaint);
        let st = r.core.terminal(id).unwrap();
        assert!(st.copy.is_none(), "copy mode leaves");
        let sel = st.selection.as_ref().expect("a selection");
        let cols = screen_size(&r, id).cols;
        // The text row (the cursor's too); the blank rows under it are left out.
        assert_eq!(sel.visible(), Some(((0, 0), (cols - 1, 0))));
        assert_eq!(sel.text(), "hello");
        assert_eq!(r.backend.calls(), calls, "nothing typed or scrolled");
    }

    #[test]
    fn select_all_needs_a_drawn_terminal() {
        let mut r = gpui();
        assert_eq!(r.run(Command::SelectAllInPane), Effects::default());
    }
}

/// G11 / Rex ⌘T: New Tab starts in the focused pane's directory (its last OSC 7 one, with
/// `Features::program_status`), at the end of the focused group, selected; a directory that
/// is gone, or the feature off (egui), starts it in the worktree as before.
#[test]
fn new_tab_inherits_the_focused_pane_cwd() {
    use crate::fake_backend::lock;
    let dir = crate::test_env::tempdir();
    let here = dir.path().to_path_buf();
    let last_cwd = |r: &Rig| {
        lock(&r.backend.specs)
            .last()
            .and_then(|s| s.command.cwd.clone())
    };
    for (features, saved, want_here) in [
        (crate::features::Features::GPUI, here.clone(), true),
        (crate::features::Features::GPUI, here.join("gone"), false),
        (crate::features::Features::NONE, here.clone(), false),
    ] {
        let mut r = Rig::new();
        r.core.set_features(features);
        let wt = r.core.layout.selected.clone().unwrap();
        let pane = r.tab().focused;
        r.core.layout.pane_cwd.insert(pane.0, saved.clone());
        let tabs = r.wt().tabs().count();
        r.command(Command::NewTab);
        let want = if want_here { here.clone() } else { wt.clone() };
        assert_eq!(last_cwd(&r), Some(want), "{saved:?}");
        assert_eq!(r.wt().tabs().count(), tabs + 1);
        let g = r.wt().group(r.wt().focused).unwrap().clone();
        assert_eq!(g.active + 1, g.tabs.len(), "the last tab, selected");
    }
}

// Rex batch 2 (G15, G17): ⌘K's worktree picker and ⇧⌘S's toolbar layout.

/// G15 (Rex's ⌘K Change Session…): Change Worktree opens the launcher as a picker that
/// lists the worktrees in sidebar order, each followed by its tabs, the current one marked
/// and highlighted, New worktree last. Picking a worktree selects it; picking a tab shows it;
/// its chord again closes it. Without the gpui features it does nothing.
#[test]
fn change_worktree_picks_a_worktree_and_a_tab() {
    use crate::launcher::{CURRENT_MARK, NEW_WORKTREE_LABEL};
    let mut r = Rig::new();
    assert_eq!(r.run(Command::ChangeWorktree), Effects::default());
    assert!(r.core.launcher.is_none(), "egui: no picker");
    r.core.set_features(crate::features::Features::GPUI);
    r.run(Command::NewTab);
    let app = r.core.layout.selected.clone().unwrap();
    r.select("/r/app-x");
    let x = r.core.layout.selected.clone().unwrap();
    let x_pane = r.wt().tabs().next().unwrap().leaves()[0].0;

    let fx = r.core.run_shortcut(Command::ChangeWorktree);
    assert!(fx.open_launcher);
    assert!(r.core.launcher.as_ref().unwrap().is_picker());
    let rows = r.core.launcher_rows();
    // Sidebar order, each worktree then its tabs.
    let order = r.core.worktree_order();
    let wts: Vec<&Target> = rows
        .iter()
        .map(|row| &row.entry.target)
        .filter(|t| matches!(t, Target::Worktree(_)))
        .collect();
    let want: Vec<Target> = order.iter().cloned().map(Target::Worktree).collect();
    assert_eq!(wts, want.iter().collect::<Vec<_>>());
    let mut owner = None;
    for row in &rows {
        match &row.entry.target {
            Target::Worktree(p) => owner = Some(p.clone()),
            Target::Tab { worktree, .. } => assert_eq!(Some(worktree), owner.as_ref()),
            Target::Command(Command::NewWorktree) => {}
            t => panic!("{t:?} in the picker"),
        }
    }
    let tabs_of = |p: &Path| {
        rows.iter()
            .filter(|r| matches!(&r.entry.target, Target::Tab { worktree, .. } if worktree == p))
            .count()
    };
    assert_eq!(tabs_of(&app), 2);
    assert_eq!(tabs_of(&x), 1);
    let last = rows.last().unwrap();
    assert_eq!(last.entry.target, Target::Command(Command::NewWorktree));
    assert_eq!(last.entry.label, NEW_WORKTREE_LABEL);
    assert_eq!(last.entry.hint, "⌘N");
    // The current worktree is marked and highlighted.
    let at = |rows: &[crate::launcher::Row], t: &Target| {
        rows.iter().position(|r| &r.entry.target == t).unwrap()
    };
    let cur = at(&rows, &Target::Worktree(x.clone()));
    assert_eq!(rows[cur].entry.hint, CURRENT_MARK);
    assert_eq!(
        rows[at(&rows, &Target::Worktree(app.clone()))].entry.hint,
        ""
    );
    r.core.launcher_set_query("");
    r.core.launcher_key(LauncherKey::Tab, true);
    assert_eq!(r.core.launcher.as_ref().unwrap().selected(), cur);

    // Pick the other worktree.
    let i = at(&rows, &Target::Worktree(app.clone()));
    r.core.launcher.as_mut().unwrap().select(i);
    r.core.launcher_accept();
    assert!(r.core.launcher.is_none());
    assert_eq!(r.core.layout.selected.as_ref(), Some(&app));

    // Reopen it and pick a tab of the other worktree.
    r.core.run_shortcut(Command::ChangeWorktree);
    let rows = r.core.launcher_rows();
    let tab = Target::Tab {
        worktree: x.clone(),
        pane: x_pane,
    };
    let i = at(&rows, &tab);
    r.core.launcher.as_mut().unwrap().select(i);
    r.core.launcher_accept();
    assert_eq!(r.core.layout.selected.as_ref(), Some(&x));
    assert_eq!(r.wt().active_tab().unwrap().leaves()[0].0, x_pane);

    // Its chord again closes it; the palette's too.
    r.core.run_shortcut(Command::ChangeWorktree);
    assert!(r.core.launcher.is_some());
    r.core.run_shortcut(Command::ChangeWorktree);
    assert!(r.core.launcher.is_none());
    r.core.run_shortcut(Command::ChangeWorktree);
    r.core.run_shortcut(Command::OpenLauncher);
    assert!(r.core.launcher.is_none());
    // The palette is no picker.
    r.core.run_shortcut(Command::OpenLauncher);
    assert!(!r.core.launcher.as_ref().unwrap().is_picker());
}

/// G15: the picker filters by name and keeps its order; a query nothing matches leaves New
/// worktree, which Enter runs ("Filter or create…").
#[test]
fn change_worktree_filters_and_offers_new_worktree() {
    let mut r = Rig::new();
    r.core.set_features(crate::features::Features::GPUI);
    r.run(Command::ChangeWorktree);
    let all = r.core.launcher_rows();
    // A worktree's own name finds it, ahead of New worktree.
    let name = all
        .iter()
        .find(|r| matches!(r.entry.target, Target::Worktree(_)))
        .map(|r| r.entry.label.clone())
        .unwrap();
    r.core.launcher_set_query(&name);
    let rows = r.core.launcher_rows();
    assert!(rows.len() >= 2 && rows.len() <= all.len(), "{rows:?}");
    let picked = r.core.launcher.as_ref().unwrap().selected();
    assert!(
        matches!(rows[picked].entry.target, Target::Worktree(_)),
        "{:?}",
        rows[picked]
    );
    assert_eq!(
        rows.last().unwrap().entry.target,
        Target::Command(Command::NewWorktree)
    );
    r.core.launcher_set_query("qqqzzz");
    let rows = r.core.launcher_rows();
    assert_eq!(rows.len(), 1);
    assert_eq!(rows[0].entry.target, Target::Command(Command::NewWorktree));
    r.core.launcher_accept();
    assert!(r.core.launcher.is_none());
    assert!(r.core.dialog.is_some(), "New worktree's band");
}

/// G17 (Rex's ⇧⌘S Toggle Toolbar Layout): the sidebar layout and the horizontal tabs swap,
/// and the choice is saved to `settings.json`. Without the gpui features it does nothing.
#[test]
fn toggle_toolbar_layout_swaps_and_persists() {
    use crate::prefs::settings::TabBarPosition;
    let mut r = Rig::new();
    let root = r.core.settings_root.clone().expect("rig root");
    lock_settings(&r.core.settings).tab_bar_position = TabBarPosition::Left;
    let fx = r.run(Command::ToggleToolbarLayout);
    assert!(!fx.settings_touched, "egui: nothing");
    assert_eq!(
        lock_settings(&r.core.settings).tab_bar_position,
        TabBarPosition::Left
    );
    r.core.set_features(crate::features::Features::GPUI);
    let fx = r.run(Command::ToggleToolbarLayout);
    assert!(fx.settings_touched && fx.repaint);
    assert_eq!(r.core.prefs.tab_bar_position, TabBarPosition::Above);
    assert!(r.core.settings_changed_at.is_some(), "a save is pending");
    r.core.save_settings_now();
    assert_eq!(
        Settings::load(&root).tab_bar_position,
        TabBarPosition::Above
    );
    r.run(Command::ToggleToolbarLayout);
    assert_eq!(r.core.prefs.tab_bar_position, TabBarPosition::Left);
    r.core.save_settings_now();
    assert_eq!(Settings::load(&root).tab_bar_position, TabBarPosition::Left);
    // Right is a sidebar-side layout too; Below a horizontal one.
    lock_settings(&r.core.settings).tab_bar_position = TabBarPosition::Right;
    r.run(Command::ToggleToolbarLayout);
    assert_eq!(r.core.prefs.tab_bar_position, TabBarPosition::Above);
    lock_settings(&r.core.settings).tab_bar_position = TabBarPosition::Below;
    r.run(Command::ToggleToolbarLayout);
    assert_eq!(r.core.prefs.tab_bar_position, TabBarPosition::Left);
    // It works while CHANGES shows, and leaves it open.
    r.run(Command::ToggleChanges);
    r.run(Command::ToggleToolbarLayout);
    assert!(r.core.changes.is_some());
}
