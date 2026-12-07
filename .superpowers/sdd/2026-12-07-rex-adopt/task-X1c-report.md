# Task X1c report: undo notices are neutral, not warnings (G14)

- Branch `rx-x1c`, base `95ced4c` (gpui-port), worktree `D:/bai tap/22nd-rx-x1c`.
- Commit: `a3450d1 core: undo notices are Info, not Warning (X1c)`.

## What changed and why

- `crates/core/src/models/status.rs`: new `Notice::Info(String)`, appended last (owner OK 2026-12-07). `segments`
  draws it as one `Part::Text` in `t().dim` with no icon. It keeps `prio::NOTICE`, `sep_before` and the `NOTICE_MAX`
  ellipsis, like the other notices.
- `crates/core/src/workspace/core.rs`: new field `info_message: Option<String>`, which holds the `message` text when
  that text is an Undo Close notice.
- `crates/core/src/workspace/undo_close.rs`: `set_info(text)` sets both `message` and `info_message`. These writers
  now use it: "Closed … — ⇧⌘T to undo", "Nothing to undo", and the three "… is gone" writers. "could not reopen …: e"
  is a real failure, so it stays a Warning.
- `crates/core/src/workspace/models.rs` (`status_model`): `message` becomes `Notice::Info` only while it equals
  `info_message`, and `Notice::Warning` otherwise. Banners stay Warning.

Design choice: I kept the kind next to the text rather than adding a kind field. About 30 places write `message`
directly. A kind field would need each of them to reset it, or a stale Info would carry over to the next error. With
the tag held separately, any writer that replaces `message` turns it back into a Warning on its own, so none of those
writers changed. `message`, `tick.messages` and every test that reads `core.message` work as before. One limit: a later
non-undo message with the exact same text would also show as Info. Only undo code writes these texts, so this cannot
happen today.

egui: undo is gated on `features.undo_close`, which is off in egui, so egui never gets Info. Nothing outside
`status.rs` matches on `Notice` exhaustively, so no compile-only arm was needed. `crates/app` only builds
`Notice::Lost`, `Reconnecting` and `Warning` in tests (`app/src/status_line.rs:416, 439`).

## Tests (failed before / pass after)

- `models::status::tests::info_notice_is_dim_text_without_icon`: an Info segment is `[Text(dim)]` and a Warning is
  still `[Icon(TriangleAlert), Text(waiting)]`. Before the fix, Info drew with the triangle in the warning colour.
- `workspace::tests::undo_close::undo_notices_are_info_and_other_messages_stay_warnings` checks that:
  - the close notice, "Nothing to undo" and an expired "… is gone" are all Info;
  - "attach failed: boom" written to `message` afterwards is a Warning.

  Before the fix, the close notice was a Warning.
- Both first failed to compile (no variant). With a placeholder variant drawn as a Warning, they then failed on their
  assertions. They pass after the fix. I did not touch `tests/program.rs`.

## Gate (Windows host)

- `cargo fmt --all -- --check`: OK.
- `cargo clippy -p twenty2nd-core -p twenty2nd -p twenty2nd-ui --all-targets -- -D warnings`: clean.
- `cargo test --no-fail-fast -p twenty2nd-core -p twenty2nd -p twenty2nd-ui`:
  - `twenty2nd` (bin): `test result: FAILED. 373 passed; 2 failed; 1 ignored`
  - `twenty2nd-core` (lib): `test result: FAILED. 743 passed; 8 failed; 0 ignored`
  - `twenty2nd-ui` lib and tests: every `test result: ok`, except `tests/fonts.rs`:
    `test result: FAILED. 3 passed; 1 failed`
  - Doc-tests: ok.
  - Every failure is pre-existing on Windows. I stashed this change and reran on base 95ced4c, and the same tests
    fail the same way. The base core lib gives `741 passed; 8 failed`; the +2 here are the new tests.
    - core (8): `daemon::wiring::tests::shell_spec_adds_shim_env`, `daemon::bundle_paths::tests::daemon_exe_is_sibling`,
      `instance::tests::lock_refuses_second_holder`,
      `accounts::panel::tests::a_tool_on_the_login_path_counts_as_installed_without_its_config_dir`,
      `prefs::settings::tests::settings_fixture_round_trips_bytes`,
      `workspace::layout::tests::layout_fixture_round_trips_bytes`, `workspace::layout::tests::layout_pane_cwd_is_optional`,
      `workspace::rebuild::tests::plan_covers_every_leaf_in_order`.
    - app (2): `launcher_tests::typing_filters_tabs_worktrees_and_commands_across_worktrees`,
      `visual_check::whole_app_audit_at_scales`.
    - ui (1): `fallback_covers_vietnamese`.

    None of them are flakes: they fail the same way when run on their own.

## app-gpui (cross-checked, needs macOS gate)

- Ran in the worktree: `cd crates/app-gpui && CARGO_TARGET_DIR="D:/bai tap/22nd-targets/gpui-mac-check" cargo clippy
  --all-targets --target aarch64-apple-darwin -- -D warnings`. Result: `Finished`, no warnings or errors (after commit
  a3450d1).
- Places checked by reading:
  - `src/status_line.rs:117-130`: notice width fitting. It is generic over `Part`, and an Info segment has only Text,
    so `fixed` = 0.
  - `src/status_line.rs:366, 371`: part drawing. It handles `Part::Text` and `Part::Icon`; Info uses only `Part::Text`.
  - `src/shell/mod.rs:1271, 1414` and `src/shell/pump.rs:70`: `status_line_model` callers. The signature is unchanged.
  - `src/shell/pump.rs:191`: `tick.messages`. Unchanged.
  - `tests/status_line.rs:22, 191`: uses `Notice::Lost` only, with no exhaustive match.
  - `tests/undo_close.rs:122, 141, 149` and `tests/launcher.rs:332`: these read `core.message` text, which is
    unchanged.
  - `src/band/close.rs:30` and `src/diff_view.rs`: unrelated `message` fields.
- Still owed on the Mac: the GPUI gate, so the app-gpui tests run, and a look at the status line after ⇧⌘T
  (dim text, no triangle).
