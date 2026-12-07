# Task A0b report: core scaffold patch after the A0 review

Branch `rx-a0b` (worktree `/Users/admin/WebstormProjects/22nd-rx-a0b`). The branch head before this work was 6063dcc, which is 67a4f12 plus the commits merged into it; 67a4f12 is an ancestor.

Commits:
- `420afe0` core: Rex-adopt scaffold patch (phase_counts, codex_hook, notify/undo call sites)
- `27391b1` docs: Rex-adopt plan amendments after A0 review

Every change only adds code. Nothing that already existed is renamed or removed. `git diff 67a4f12 -- crates/app crates/ui` is empty.

## What was done (by item)

1. **`phase_counts`**
   - Added the stub `WorkspaceCore::phase_counts(&self) -> [u32; 4]` in `workspace/program.rs`, which is S8's file. The order is `[blocked, error, done-unseen, working]` and the stub returns zeros.
   - The comment in `models.rs` `status_counts` now reads "Error is counted by `phase_counts` (S8)."
   - In the plan, S8, N2 (`badge` counts), G2, the Shared names and the Self-review now say `phase_counts`. S8's test is renamed to `phase_counts_match_panes`. The plan now states that `StatusCounts` gets no `error` field.
2. **`codex_hook`**
   - Added `Settings::codex_hook: bool`, default false, written with `skip_serializing_if = "std::ops::Not::not"`, plus a `from_map` line using `take_as`. A wrong type falls back to the default.
   - The `settings-v1.json` byte round-trip test still passes.
   - **Decision:** the env var is set by a new method, `WorkspaceCore::codex_hook_env()` in `workspace/spawn.rs`, not inside `feature_env`. It returns `TWENTY2ND_CODEX_HOOK=1` only when `features.agent_hooks && settings.codex_hook`, and spawn appends it right after `feature_env`.
     - Why: S3 is rewriting the `feature_env` body (`Vec::new()`) in parallel, and any edit there would conflict with it.
     - The settings lock is only taken when `agent_hooks` is on (the `&&` short-circuits), so egui does no extra work.
   - Plan: S9 no longer adds this variable; G9's toggle saves `codex_hook` and then calls `settings_changed`.
   - P1's `settings_fields_are_covered` left-out list now includes `codex_hook`.
3. **Call sites**
   - **Notify glue:** added the stubs `NotifyGlue::set_features(&mut self, &Features)` and `NotifyGlue::tick_phases(now, focused_session, window_focused) -> Option<Instant>` in `notify.rs`.
     - `set_features` is called from `WorkspaceCore::set_features` and from `set_notify`, after the glue is replaced.
     - `notify_tick` calls `tick_phases` only when `program_status` is on, and returns the earlier of the two deadlines. With the flag off it returns exactly what it returned before.
     - N2 adds the facts parameter (`self.phase_facts()`) to `tick_phases`. N2's file list now includes `models.rs` and `core.rs`.
   - **Undo:** added the stub `undo_on_new_epoch()` in `undo_close.rs`, placed between the existing methods to avoid conflicting with R1.
     - `on_new_epoch` calls it only when `undo_close` is on.
     - The plan's "files more than one task edits" note now lists R5 for `core.rs` (with R6) and lists `models.rs` (A0b, N2, P2).
4. **`Features::enables`:** added `c if GPUI_ONLY.contains(&c) => false` before `_ => true`. Test: `gpui_only_commands_each_have_a_flag` (each gpui-only command is enabled by exactly one single-flag `Features`).
5. **Tick guards:** `poll_program` runs only with `program_status || osc_notices`, `track_focus` only with `focus_history`, and `expire_undo` only with `undo_close`. The plan's Global Constraints gain "Flags at egui-shared paths", which lists the paths that must check their flag inline.
6. **Plan amendments**
   - State-struct fields belong to their module's tasks (a note under Parallel batches).
   - G1's `tab_status::contrast_pairs` carries the "error" header text pair and the ERR badge pair.
   - G4 now uses `NotifyGlue::update_config` and `settings_changed`.
   - V1 now uses `workspace::models::short_age`.
7. **Link tests**
   - The fake daemon now answers `Attach` of session 7 with `Notice` and then `Report`.
   - `scoped_link_forwards_park_unpark_and_prompt_jump` now checks that `scoped(9)` gets the report and the notice (taken once). It also checks that `scoped(10)` gets nothing and does not take the notice away.
   - New test `daemon_link_forwards_reports_notices_park_unpark_and_prompt_jump` covers the unscoped `DaemonLink`.
8. **`pane_cwd`**
   - Added a lenient deserializer, `lenient_pane_cwd`: it reads the value as JSON and turns it into the map, using an empty map if that fails.
   - Test: `malformed_pane_cwd_loads_empty_and_keeps_layout` covers a number, a string, an array, a non-numeric key and a non-path value. In each case the rest of the layout is kept.
   - Plan: S8 prunes `pane_cwd` to live leaf ids, with the new test `pane_cwd_pruned_to_live_leaves`.
9. **Login tabs:** X1's KNOWN-GAPS list now says login tabs (`login_in_new_tab`) skip `feature_env` and `codex_hook_env`. This is plan text only.

## Tests
- New tests: `features::tests::gpui_only_commands_each_have_a_flag`, `prefs::settings::tests::codex_hook_defaults_off_and_is_not_written_off`, `workspace::tests::commands::codex_hook_env_needs_feature_and_opt_in`, `workspace::layout::tests::malformed_pane_cwd_loads_empty_and_keeps_layout`, `daemon::link::tests::daemon_link_forwards_reports_notices_park_unpark_and_prompt_jump`. `scoped_link_forwards_park_unpark_and_prompt_jump` was extended.
- Main Gate:
  - fmt ok; all three clippy runs (all-targets, workspace, Windows all-targets) clean.
  - `cargo test --workspace --no-fail-fast`: 1985 passed, 0 failed.
  - `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 423 passed.
  - `check-standalone`: ok.
- GPUI Gate: fmt ok, clippy clean, tests 384 passed / 0 failed across 24 targets, run one target at a time because disk space is low.

## Deviations
- The Codex env var is set by `codex_hook_env` (in spawn.rs) rather than inside the `feature_env` body, to keep S3's merge clean (item 2). Behaviour is as asked.
- The `tick_phases` stub signature leaves out the facts parameter, because `PhaseFact`/`Phase` come from N1/N2 and don't exist yet. N2 widens the signature and its single call site.
- TDD: the tests and code went in together; there was no separate red step.

## Concerns
- **P1 (running now, batch 1):** its planned `settings_fields_are_covered` test will fail after merge if it does not list `codex_hook` as left out or give it an entry. Tell P1, or fix it at merge.
- **S3:** after merging S3, check that `feature_env` and `codex_hook_env` both still reach the spawn env. They are on separate lines in spawn.rs, so the merge should be clean.
- The plan's Global Constraints "Hooks" bullet still describes writing to `/dev/tty`, which the transport ruling replaced. I left it as is because it was outside this patch.
- Disk is about 11 GB free.

## Owner hand checks
- None. There is no visible change in egui or gpui: gpui still never sets `codex_hook`, and every new stub does nothing.
