# Task A0 report: core scaffold

Branch `rx-a0` (worktree `/Users/admin/WebstormProjects/22nd-rx-a0`), base 408fac1.

Commits:
- `210048e` core: Rex-adopt scaffold (features, commands, status variants, fields, stubs)
- `ab6837d` Merge rx-a1 (as the controller asked; A1 before A0)
- `2096c57` core: link forwards the protocol-7 Backend calls (report, notices, park, unpark, prompt jump), the scope the controller added
- `f0c1f32` Merge gpui-port (b15f843 + S4 note)
- `0d0c69b` Merge gpui-port (a17f77b: S1, S2, A1b, hook transport ruling)
- `6063dcc` core: feature_env follows the hook transport ruling. `feature_env` was already empty; this adds a doc line saying the hook socket and token are the shim's, and the test now also asserts `TWENTY2ND_HOOK_SOCKET` / `TWENTY2ND_HOOK_TOKEN` are absent

## What was done

- **`core::features::Features`**: the ten flags; `NONE` (= `Default`), `GPUI` (all on), plus `Features::enables(Command) -> bool`, which maps each gpui-only command to its flag.
- **Commands** (`crates/core/src/commands.rs`): `UndoClose`, `ToggleActivity`, `PrevPrompt`, `NextPrompt`, `NavigateBack`, `NavigateForward`. Mac chords are in `chord_for` and `hint` (⇧⌘T, ⌘., ⌘↑, ⌘↓, ⌥⌘[, ⌥⌘]). On Windows, `chord_for` returns `None` and `hint` returns `""`. `GPUI_ONLY` and `PALETTE` (= `LISTED` + the six) are added. `mac_command` and `windows_command` are unchanged.
- **Dispatch** (`workspace/commands.rs`):
  - `run_inner` returns at once when `!features.enables(command)`, so with `Features::NONE` it does not even close CHANGES.
  - Arms call `undo_close()`, `toggle_activity()`, `prompt_jump(±1)` and `navigate(±1)`.
  - `ToggleActivity` joins the list of commands that keep CHANGES open.
  - The launcher `pick` arm for `Target::Setting(a)` calls `apply_setting(a)`.
- **`Target::Setting(SettingAction)`**: `SettingAction` is an empty enum in `prefs/actions.rs`, and `apply_setting` is `match a {}`.
- **`WorkspaceCore`** (`core.rs`):
  - New fields: `features`, plus per-module state structs `program: ProgramTrack`, `undo: UndoState`, `focus_track: FocusTrack`, `activity: ActivityState`. These are empty and defined in their owner files.
  - New methods: `set_features` and `feature_env()`, which returns an empty `Vec`.
  - `tick` now calls `poll_program(now)` before `update_pane_statuses`, then `track_focus()` and `expire_undo(now)` (its deadline feeds `repaint_after`).
  - `spawn_shell_typing` appends `feature_env()` to `SpawnSpec.command.env`.
- **Stub modules**, with module docs and no-op stubs matching the brief's signatures:
  - `workspace/{program, undo_close, rebuild, focus_history}.rs`
  - `models/activity.rs`
  - `prefs/actions.rs`
  - `accounts/src/hooks.rs`, behind `#[cfg(unix)] pub mod hooks`
- **`settings_nav::extra_labels(page)`**: empty for every page.
- **`Settings::undo_close_secs`**: default 30, clamped to 0..=600, one `from_map` line.
- **`LayoutFile::pane_cwd: BTreeMap<u64, PathBuf>`**: `#[serde(default, skip_serializing_if = "BTreeMap::is_empty")]`.
- **`notify::config`**:
  - `Channels`, `StateMatrix` and `OscNotify` (default `Agents`).
  - `NotifyConfig::{matrix, osc_notify}`.
  - Loading is per field down to each switch: a wrong-typed switch or row keeps its default.
  - `save` writes every key (serde).
- **Status**:
  - `MarkKind::Error`, `AgentState::Error`: the badge reads `ERR` and uses `theme.error`, `ink_on(error)` and `OctagonX`.
  - `PaneStatus::Error`: maps to `MarkKind::Error`, `shows_mark` is true, urgency is Waiting > Error > Running > Done > Idle > None.
  - Core arms: `agent_badge` gives `ERR`; `pane_header_right` gives "error" in `theme.error`; `status_counts` does not count Error (S8 adds the Error count).
- **egui compile-only changes**, each carrying the comment "unreachable in egui: Features::NONE":
  - `crates/ui/src/status_mark.rs`: `MarkKind::Waiting | MarkKind::Error`.
  - `crates/ui/tests/badges.rs` (three places) and `crates/ui/examples/gallery/sheet.rs`: an explicit `use BadgeKind::Error;` after `use AgentState::*; use BadgeKind::*;`. The new `AgentState::Error` made the glob import of `Error` ambiguous, and the explicit import wins over the globs.
  - `git diff --stat gpui-port -- crates/app crates/ui`: 3 files, +10 / −1.
- **gpui compile-only arms**, needed because app-gpui matches exhaustively:
  - `kit/status_mark.rs`: `MarkKind::Error` is drawn as a plain `theme.error` dot; G1 adds the ring.
  - `badge.rs`: the glyph of `AgentState::Error` uses `theme.error`.
- **Link passthrough (controller scope)**, in `crates/core/src/daemon/link.rs`:
  - `ScopedLink` and `DaemonLink` forward `report`, `take_notices`, `park`, `unpark` and `jump_prompt`.
  - `ScopedLink` goes through `client().scoped(epoch)` for park, unpark and jump; `report` and `take_notices` return nothing off its epoch.
  - On a successful `park`, both types remove the id from `Attachments`.
  - Test `scoped_link_forwards_park_unpark_and_prompt_jump` runs a fake daemon on a temp socket. It checks forwarding, that park clears the attachment, and that off-epoch calls return nothing and send nothing.

## Tests (all named in the brief, plus extras)

- Core:
  - `commands::gpui_only_tests::{egui_chords_unchanged, gpui_only_commands_have_mac_chords, listed_is_unchanged, palette_is_listed_plus_gpui_only}`. The table in `egui_chords_unchanged` is all 80 `command_for_on` answers captured from 408fac1 (every key × 16 modifier sets, both platforms).
  - `features::tests::default_features_are_none`.
  - `workspace::tests::commands::{gpui_commands_do_nothing_without_features, feature_env_is_empty_without_features}`.
  - `prefs::settings::tests::undo_close_secs_defaults_and_clamps`.
  - `workspace::layout::tests::layout_pane_cwd_is_optional`.
  - `pane_status::tests::{error_is_more_urgent_than_running, error_maps_to_error_mark}`.
  - `daemon::link::tests::scoped_link_forwards_park_unpark_and_prompt_jump`.
- Notify: `notify_matrix_defaults`, `notify_matrix_loads_per_field`, `old_notify_json_round_trips`.
- Design: `error_badge_reads_err`.
- Main Gate, final run on 6063dcc (gpui-port a17f77b merged):
  - fmt: ok.
  - clippy ×3 (all-targets, workspace, Windows all-targets): clean.
  - `cargo test --workspace --no-fail-fast`: 1895 passed, 0 failed.
  - `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 423 passed.
  - `check-standalone`: ok.
- GPUI Gate:
  - Before the merges: fmt ok, clippy clean, tests 361 passed / 0 failed.
  - Final run on 6063dcc: fmt ok, clippy clean, tests 362 passed / 0 failed (23 targets). Tests are run one target at a time because of disk space; see below.

## Deviations

1. **`undo_close_secs` is not written while it equals 30** (`skip_serializing_if`). Without that, `settings_fixture_round_trips_bytes` (`settings-v1.json` saving back byte for byte) would fail. A changed value is written and read back (tested).
2. **Per-module state structs added as `WorkspaceCore` fields** (`program`, `undo`, `focus_track`, `activity`). Later tasks (R5, R7, G7, S8) can then keep state without editing `core.rs`.
3. **Stubs are plain no-ops.** The flag gate lives in `run_inner` (`Features::enables`), which is what makes the commands no-ops with `Features::NONE`. Fillers must check their flag inside `poll_program`, `track_focus` and `expire_undo`, which `tick` calls unconditionally.
4. **egui touches beyond `status_mark.rs`**: three `use BadgeKind::Error;` lines in `crates/ui/tests/badges.rs` and one in the gallery example. These are compile-only and fix name ambiguity, not match arms.
5. **gpui arms** in `kit/status_mark.rs` and `badge.rs` (compile-only; G1 replaces the Error mark).
6. **TDD red step not run separately**: tests and code went in together, and every test passed on the first green run. `egui_chords_unchanged` is a regression guard, not a red/green test.

## Concerns

- **Name clash for S8**: `WorkspaceCore::status_counts(&self) -> StatusCounts` already exists (`workspace/models.rs`). The plan's S8 produces `status_counts(&self) -> [u32; 4]`. S8 must rename one of them, or extend `StatusCounts`.
- **Contrast**: the new text pair "error" header text on `theme.error` (`pane_header_right`) and the ERR badge (`ink_on(error)` on `error`) need `contrast_pairs` rows. A2 owns that extension.
- **Shared target artefacts**: workspace test runs saw "protocol mismatch: daemon 7, client 6" while A1 was rebuilding `22nd-daemon` in the shared target. Touching the daemon/term tests and rerunning fixed it. A ui doctest once failed with "can't find crate twenty2nd_core"; it passes alone and in the later full runs.
- **Disk**: the disk filled (ENOSPC while linking the gpui tests). I deleted `/Users/admin/WebstormProjects/22nd/target/release` (939 MB of release artefacts; this plan does no release builds) and ran the gpui tests one target at a time, deleting each test binary after its run. The gpui target holds about 7.5 GB of `twenty2nd-gpui` artefacts across worktrees.

## Note for R4 / R5 (from the controller)

After `park`, the client forgets the session. The daemon sends the session's `Info` (and `Report`) **before** `Unparked` on the same connection. So when `unpark()` returns, the client already has the info, and a following `attach` succeeds. The link's park removes the id from `Attachments` (on Ok), so a rebuilt client does not re-attach a parked session. After unpark, R5 must `attach` it again.

## Owner hand checks

- egui: no visible change; ⇧⌘T, ⌘., ⌘↑/⌘↓ and ⌥⌘[/] behave as before (the terminal gets them or nothing happens).
- gpui: no change yet. It never calls `set_features`, and the six commands have no `command_table` rows until A2.
