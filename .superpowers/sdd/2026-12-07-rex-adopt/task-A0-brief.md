### Task A0: core scaffold: features, commands, status variants, settings / notify / layout fields, stub modules (M)

**Files:**
- Create (module doc + stubs only): `crates/core/src/features.rs`, `crates/core/src/workspace/{program.rs, undo_close.rs, rebuild.rs, focus_history.rs}`, `crates/core/src/models/activity.rs`, `crates/core/src/prefs/actions.rs`, `crates/accounts/src/hooks.rs`
- Modify:
  - `crates/core/src/{lib.rs, workspace/mod.rs, models/mod.rs, prefs/mod.rs}` (`pub mod` lines); `crates/accounts/src/lib.rs` (`#[cfg(unix)] pub mod hooks`)
  - `crates/core/src/commands.rs` (variants, `hint`, `chord_for`, `PALETTE`, `GPUI_ONLY`; `mac_command` / `windows_command` untouched)
  - `crates/core/src/workspace/commands.rs` (dispatch arms at `run`, line 215, calling stubs: `undo_close()`, `toggle_activity()`, `prompt_jump(dir)`, `navigate(dir)`; each a no-op unless its `Features` flag is on)
  - `crates/core/src/workspace/core.rs` (`features` field, `set_features`, `feature_env`; in `tick` (line 690) calls to `poll_program(now)`, `expire_undo(now)`, `track_focus()`; `feature_env` appended to `SpawnSpec.command.env` in `crates/core/src/workspace/spawn.rs`)
  - `crates/core/src/launcher.rs` (`Target::Setting(SettingAction)`; `pick` arm in `workspace/commands.rs:363` calls `self.apply_setting(a)` stub)
  - `crates/core/src/settings_nav.rs` (`pub fn extra_labels(page: Page) -> &'static [&'static str]`, empty for now; `Page` unchanged)
  - `crates/core/src/prefs/settings.rs` (`undo_close_secs`), `crates/core/src/workspace/layout.rs` (`pane_cwd`)
  - `crates/notify/src/config.rs` (`StateMatrix`, `Channels`, `OscNotify`, fields, per-field load, save)
  - `crates/design/src/status.rs` (`MarkKind::Error`, `AgentState::Error`, badge text), `crates/core/src/workspace/pane_status.rs` (`PaneStatus::Error`, `From`, urgency)
  - egui compile-only arms: `crates/ui/src/status_mark.rs:31` (`MarkKind::Error` drawn as `Waiting`, comment "unreachable in egui: Features::NONE") and any other exhaustive match the Main Gate reports, each with the same comment

**Interfaces:**
- Consumes: nothing new.
- Produces: everything listed under Shared names for A0; stubs `impl WorkspaceCore { pub fn undo_close(&mut self) -> Effects; pub fn toggle_activity(&mut self); pub fn prompt_jump(&mut self, dir: i8); pub fn navigate(&mut self, dir: i8); pub(crate) fn poll_program(&mut self, now: Instant); pub(crate) fn expire_undo(&mut self, now: Instant) -> Option<Duration>; pub(crate) fn track_focus(&mut self); pub fn apply_setting(&mut self, a: SettingAction) -> Effects; pub fn activity_mode(&self) -> bool }` in their owner files (`undo_close.rs`, `models/activity.rs`, `focus_history.rs`, `program.rs`, `prefs/actions.rs`).

- [ ] **Step 1: Write the failing tests** (core unless noted):
  - `egui_chords_unchanged`: for every `Key` × all 16 modifier combinations, `command_for_on(Mac | Windows, …)` never returns a `GPUI_ONLY` command, and returns exactly what it returned before (table captured in the test from today's `mac_command` / `windows_command` cases).
  - `gpui_only_commands_have_mac_chords`: `chord_for(Mac, UndoClose)` = `(T, cmd+shift)`, `ToggleActivity` = `(Period, cmd)`, `PrevPrompt` = `(ArrowUp, cmd)`, `NextPrompt` = `(ArrowDown, cmd)`, `NavigateBack` = `(OpenBracket, cmd+alt)`, `NavigateForward` = `(CloseBracket, cmd+alt)`; `chord_for(Windows, c)` is `None` for all six; `hint(Mac, UndoClose)` = `"⇧⌘T"`.
  - `palette_is_listed_plus_gpui_only` and `listed_is_unchanged` (`LISTED.len() == 23`).
  - `default_features_are_none`; `gpui_commands_do_nothing_without_features` (each of the six through `run` with `Features::NONE` leaves layout, focus and backend log unchanged).
  - `undo_close_secs_defaults_and_clamps` (missing → 30; 900 → 600; `"x"` → 30; unknown keys kept).
  - `notify_matrix_defaults` (working `{tab}`, blocked / error / done `{tab, notify, badge}`, no sound; `osc_notify` = `Agents`), `notify_matrix_loads_per_field` (a wrong-typed `blocked.sound` keeps the rest), `old_notify_json_round_trips` (a file with only today's four keys loads with defaults and saves all keys).
  - `layout_pane_cwd_is_optional` (a v2 layout without it loads; an empty map is not written; `crates/core/tests/fixtures/layout-v2.json` round-trips byte-identically).
  - `error_is_more_urgent_than_running`; `error_maps_to_error_mark`.
  - `feature_env_is_empty_without_features`.
- [ ] **Step 2: Run** `cargo test -p twenty2nd-core -p twenty2nd-notify -p twenty2nd-design`. Expected: FAIL (items missing).
- [ ] **Step 3: Implement** the variants, fields and stubs only; no behaviour behind any flag yet.
- [ ] **Step 4: Run** the tests (PASS) and the Main Gate (egui must compile with only the listed arms).
- [ ] **Step 5: Commit** `core: Rex-adopt scaffold (features, commands, status variants, fields, stubs)`.

