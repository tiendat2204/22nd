# X1 gap triage (Windows session, 2026-12-07)

Built by a read-only subagent from every KNOWN-GAPS section and gap note in the task reports, the `X1` lines in
progress.md, the handoff's pending hand checks and the X1 brief's Step 2 list. Checked against code at gpui-port 7efe02d.

- S9 lows 1–3 (progress:65: `_22_` shim prefix, `create_new`/`O_NOFOLLOW`, hooks after a failed shim install) are already
  fixed in 3e30a28. They are left out.
- Windows limits: every daemon module is `#[cfg(unix)]` (`crates/daemon/src/lib.rs:1-25`), as are `crates/daemon/tests/daemon.rs`
  and accounts' `hooks`, `shim`, `zsh`, `runner` and `link` modules. `PortSession::foreground_pgid()` is `None` on Windows
  (`term/src/port.rs:344`).

| ID | Source | Gap | Where | Kind | Cost | Windows |
|---|---|---|---|---|---|---|
| G01 | S1, progress:10 | ZWJ U+200D is stripped as invisible (by design), so emoji ZWJ sequences split in titles and messages | term/src/program.rs:490 | doc | S | doc |
| G02 | S2, progress:11 | A bare `OSC 9;4;4` becomes `Paused(0)`; ConEmu and Ghostty keep the previous value | term/src/osc.rs:238, test osc.rs:917-929 | fix | S | yes → X1b |
| G03 | progress:69 (S8) | A stale child Error shows after a prompt: `on_prompt` drops the root but keeps the child Error records | term/src/program.rs:173-176, 242 | fix | S | yes → X1a |
| G04 | progress:69 (S8) | The epoch-reset test still passes with the reset turned off | core/src/workspace/tests/program.rs:364 | test | S–M | yes → X1d |
| G05 | progress:73 (S7) | A reorder window remains on unpark | daemon park/registry | fix | M | no (Unix-only) |
| G06 | progress:73 (S7) | The hook token stays valid until the tick after a child exits while parked | daemon/src/report.rs:138, 158-168 | fix | S | no (Unix-only) |
| G07 | S7; X1 brief | Hook tokens and records are lost on a daemon takeover (handoff v3 carries no token) | proto/src/msg.rs:67, daemon/src/handoff.rs:197 | doc | L | doc |
| G08 | S7 | OSC 133 or RIS does not clear a hook record | daemon/src/report.rs | doc | M | doc |
| G09 | S7 | The in-process backend has no foreground-exit rule and no hooks | client/src/in_process.rs:197 | doc | — | doc |
| G10 | N2 | A deferred phase notification (10 s debounce) is dropped, not retried | core/src/notify.rs:559 | doc | S | doc |
| G11 | progress:65 (S9) | Translocated exe path: the hook settings name whichever `daemon_exe()` runs | accounts | hand check | — | no |
| G12 | progress:65 (S9) | `looks_like_ours` only checks the `" hook claude"` suffix | accounts/src/hooks.rs:200-222 | fix | S | no (Unix-only) |
| G13 | progress:65; handoff | Does Claude accept `PostToolUseFailure` / `StopFailure` / `Elicitation` in `--settings`? Hook events H1–H6 | accounts/src/hooks.rs:74-78 | hand check | — | no |
| G14 | progress:92 (G5) | Undo notices show in the warning colour with the triangle icon | core undo_close.rs:672, 788-791; workspace/models.rs:415-423; models/status.rs | fix | S | yes → X1c |
| G15 | progress:93 (G2) | Dock badge shown before its sink is attached; Error/Done row test missing | app-gpui | fix | S–M | Mac |
| G16 | progress:95 (P3) | An alt-screen resize at full scrollback clears marks; a width change rewraps history and shifts marks | term/src/engine/alacritty.rs:462-465 | GE + doc | L | doc |
| G17 | A0b:48; X1 brief | Login tabs skip `feature_env` / `codex_hook_env`: no shell marks or hooks while logging an account in | core/src/workspace/spawn.rs:78-98 | doc | S | doc |
| G18 | X1 brief | No bash or fish shell marks (only zsh emits OSC 133) | accounts/src/zsh.rs | doc | — | doc |
| G19 | X1 brief | Codex blocked state only through the detector | unverified | doc | — | doc |
| G20 | X1 brief; P3 | No program resume after restart or reboot; prompt marks are not handed over on takeover | term / daemon | doc | — | doc |
| G21 | G3 + hand check | Notification click on a cold app is dropped; with an old epoch the click only selects the worktree | app-gpui | hand check + doc | — | Mac |
| G22 | handoff | Real p10k / oh-my-zsh instant prompt, venv activate | — | hand check | — | no |
| G23 | handoff | Glass over white and black desktops; traffic lights on macOS 15 and 26 | app-gpui | hand check | — | no |
| G24 | handoff | Held ⌘T, physical drag, Telex input | app-gpui | hand check | — | no |
| G25 | handoff; G3 | Notification permission prompt, sounds (Ping / Basso / Glass), unbundled osascript path | app-gpui | hand check | — | no |
| G26 | handoff; P3 | A TUI with synchronized updates (?2026): no stall, no tearing; a mark inside ?2026 sees the cursor early (alacritty holds the bytes) | term / app-gpui | hand check + doc | — | doc |
| G27 | handoff | Hovering the worktree trash shows only "Delete worktree…" | app-gpui | hand check | — | no |
| G28 | handoff | Confirm the libghostty minisign key once against ghostty.org | scripts/ghostty | hand check (GE) | — | no |
| G29 | X1 brief Steps 1, 3 | Six flow tests in `app-gpui/tests/flows.rs`, parity rows P47–P58, RSS budgets, screenshots | app-gpui | fix | M | Mac |

## Codex review notes (2026-12-07, Windows session), for the owner

Controller verdicts. None was fixed in X1.

- C1 `rebuild.rs:108`: the first tab is taken whole even past the 32-pane cap. By design ("the first tab is always taken"), so the active tab is never half restored.
- C2 `term/src/session/mod.rs:674`: two OSC 133;A marks inside one ?2026 batch read the same early cursor. This is G26.
- C3 `app-gpui/src/notify_mac.rs:383`: the fallback branch of a notification click calls `select`, which opens a shell when the worktree has no tabs (`sessions.rs:205`). The owner decides whether a stale click may open a shell, as a sidebar click does.
- C4 `term/src/session/mod.rs:229`: alacritty replies are now dropped past the 64 KiB pending budget. By design (S6 review, progress:50/56).

## G30 (Windows, later per owner): core lib tests that fail on Windows at base 95ced4c

Found by X1d (reviewer-confirmed; none is a flake). Not touched now (macOS first).

| Test | Cause |
|---|---|
| `prefs::settings::tests::settings_fixture_round_trips_bytes` | CRLF fixture (`core.autocrlf=true`, no `.gitattributes`) |
| `workspace::layout::tests::layout_fixture_round_trips_bytes` | CRLF fixture |
| `workspace::layout::tests::layout_pane_cwd_is_optional` | CRLF fixture |
| `daemon::bundle_paths::tests::daemon_exe_is_sibling` | `.exe` name |
| `daemon::wiring::tests::shell_spec_adds_shim_env` | Unix-only zsh ZDOTDIR path |
| `accounts::panel::tests::a_tool_on_the_login_path_counts_as_installed_without_its_config_dir` | Unix-only login-path lookup |
| `workspace::rebuild::tests::plan_covers_every_leaf_in_order` | `/a` paths not absolute on Windows |
| `instance::tests::lock_refuses_second_holder` | Windows lock blocks reads from other handles (always fails, not a flake) |

Likely cheap fix for the three CRLF ones: a `.gitattributes` with `eol=lf` for fixtures.

Also failing on Windows at base (found by X1c, same at 95ced4c):
| `twenty2nd` (egui app) `whole_app_audit_at_scales` | `Unsupported("accounts on Windows arrive in W3")` (visual_check.rs:138) |
| `twenty2nd` `typing_filters_tabs_worktrees_and_commands_across_worktrees` | launcher filter count 2 vs 1 (launcher_tests.rs:230), cause unknown |
| `twenty2nd-ui` `tests/fonts.rs` `fallback_covers_vietnamese` | font fallback on this Windows host |
| `twenty2nd-git` `diff::tests::file_diff_untracked_binary_and_glob_chars` | file name `new [1] *.txt` is invalid on Windows (`*`); crates/git unchanged since 95ced4c |
