# Session handoff — 2026-12-07

This file is the starting point for whoever continues the work, on any machine. It covers
where the work stands, what comes next, and the rules the work has followed. Read the
task-level detail under `.superpowers/sdd/` (force-added to git for this handoff). Each task
directory there has a `progress.md` ledger, one `task-<ID>-brief.md` per task, and one
`task-<ID>-report.md` per finished task, including its fix rounds.

## Windows session, 2026-12-07 evening: read this first on the Mac

The owner chose to have macOS work written on a Windows machine and tested on the Mac the next day.
Everything below is merged into `gpui-port` (tip after this note), reviewed task by task, pushed to `origin/gpui-port` with the owner's OK (2026-12-07). On the Mac: `git fetch && git checkout gpui-port && git pull`.
Nothing gpui or ghostty has run yet: it is written and cross-checked only.

**Later the same evening: GE11, whole-branch review, merge to main** (owner: "làm đi")
- **GE11 merged without the planned A/B** (owner override). A macOS daemon built with `--features ghostty` (the bundle
  and every dev/RSS script, through `scripts/ghostty/daemon-build.sh`) runs new sessions on libghostty-vt;
  `TWENTY2ND_ENGINE=alacritty` is the fallback (build and run). Windows, in-process sessions and default builds stay
  on alacritty. `bundle.sh` needs the prefix and ships `Resources/licenses/LICENSE-libghostty-vt.txt`. CI: the bundle
  test moved into the `ghostty` job; gate line 3 now runs `TWENTY2ND_ENGINE=alacritty` (line 2 already runs Ghostty).
  README has the Finder-app fallback recipe. Report and review: `.superpowers/sdd/2026-12-07-ghostty-engine/task-GE11-*`.
- **Whole-branch review** of `main...gpui-port` in four areas (term/ghostty, core, app-gpui, daemon/proto/egui/CI): all
  "Ready to merge", no Critical/Important. Protocol append-only and handoff 4↔3 both ways were traced against
  main/v0.1.0. The minors were fixed in BR1 (term M1 live count during a hold, M3 signed search shift), BR2a (G33/G34
  undo close), BR2b (G35–G37 gpui), BR2c (G31/G32 prompt marks, adopt count); what is left is G38–G42 in
  KNOWN-GAPS. Reports: `.superpowers/sdd/branch-review/`.
- `gpui-port` was then merged into `main` (local; push of `main` only with the owner's OK).
- **Owner decisions** ("phân tích và làm"; `.superpowers/sdd/owner-decisions/`, KNOWN-GAPS "Owner decisions"):
  C3 kept (a stale click acts like a sidebar click, D2); `osc_notify` defaults to `All` (D1; an existing
  `notify.json` that says `"agents"` keeps Agents); kitty keyboard not now (own design after the Mac run).

**Added to the Mac run** (on top of the list below; each report's "Run on the Mac" names every test)
- GE11: `default_engine_is_ghostty_when_built_with_it`; `scripts/tests/bundle-test.sh` and
  `scripts/tests/bundle-upgrade.sh` with the prefix (A = alacritty bundle, B = Ghostty bundle); `run.sh` both modes;
  `measure-rss.sh` prints `engine:` — compare Ghostty with `TWENTY2ND_ENGINE=alacritty`.
- Ghostty gate line 2 now runs everything on Ghostty by default; line 3 is the alacritty fallback.
- BR1/BR2c: the Ghostty hold tests (`shown_count_holds_still_during_a_synchronized_update`,
  `search::tests::ghostty::*`, `session::tests::ghostty::*` from `prompt_hold_conformance!`).
- BR2b: `--test flows dock_badge_follows_a_matrix_change_at_once`, `--test activity
  cmd_period_leaves_the_mode_while_changes_holds_the_keys` and `running_row_with_progress_draws_the_pie`.
- libghostty behaviours still unconfirmed (GE6 reviewer): pins don't follow IL/DL; a trimmed pin has no value;
  scrollback 0 erases the top row in place; setting the scrollback limit to 0 after init really disables it. A
  failure shows up in the count tests or as a `scroll_epoch()` change.
- D1/D2: `--test settings_window osc_dropdown_writes_notify_json`, `--test notify
  stale_click_for_a_worktree_with_no_tabs_opens_one_shell`.
- Hand checks for the flip: vim, htop, `claude`, CJK and emoji, `ls --color` in the bundle; take over the daemon
  from the previous release; RSS per terminal.

**What was checked on Windows**
- Host: `cargo fmt --all -- --check` and `cargo clippy --workspace --all-targets -- -D warnings` are clean.
- `cargo test --workspace` has 12 failures. All 12 are Windows-only and fail the same way at base 95ced4c (see G30 in
  `docs/handoff/KNOWN-GAPS.md`).
- Cross-clippy for `aarch64-apple-darwin` (type-checks, never links) is clean for all three of:
  - the workspace, `--all-targets`;
  - `-p twenty2nd-ghostty-vt-sys -p twenty2nd-term -p twenty2nd-daemon --features twenty2nd-term/ghostty`, against the
    real 1.0.2 headers;
  - `crates/app-gpui --all-targets`.
- How the cross-checks work: `.superpowers/sdd/mac-from-windows.md`.

**Merged (in order)**
- Rex-adopt X1:
  - X1h: parity rows P47–P58 and README.
  - X1g: six flow tests, and G15 (the Dock badge waits for its sink).
  - X1a: a prompt hides a stale child Error.
  - X1b: a bare OSC 9;4;4 keeps the last percentage.
  - X1d: an epoch-reset test that fails without the reset.
  - X1c: undo notices are `Notice::Info`.
  - X1e: `docs/handoff/KNOWN-GAPS.md`.
- Ghostty:
  - GE5: snapshot.
  - GE6: history, rows-scrolled count, hold-aware count, joined with GE5's write path.
  - GE7: state v2 envelope, seeding GE6's count.
  - GE9: `TWENTY2ND_ENGINE`.
  - GE8: handoff 4, still serving and taking v3.
  - GE10: replies match alacritty, and the kitty keyboard report is dropped.
- No `todo!()` is left in `GhosttyEngine`. `HANDOFF_VERSION` is 4, protocol is 7.

**Run on the Mac, in this order** (each task report's "Run on the Mac" section lists every test by name)
1. Build the libghostty prefix if it is missing (`scripts/ghostty/build-libghostty-vt.sh`).
2. **Main gate** (the full list under Gates). Watch especially:
   - `crates/term/tests/handoff.rs` (GE7);
   - `cargo test -p twenty2nd-daemon`, including handoff (GE8: v3/v4 pairings, and
     `upgrade_across_protocol_versions_keeps_sessions`).
3. **GPUI gate** in `crates/app-gpui`:
   - X1g's flow tests and three `app_icon` unit tests;
   - the changed `idle_renders_stay_flat`;
   - the `glass` tests;
   - a look at the status line after ⇧⌘T (X1c: dim text, no triangle).
4. **Ghostty gate lines 1–2** (`--features ghostty`): GE5 render, GE6 history and search, GE7 state, GE9's end-to-end
   test, GE10 replies.
   - Expect exactly one deliberate failure: GE10's DECRQSS row prints Ghostty's actual bytes. Pin them in
     `crates/term/src/engine/replies_tests.rs`.
   - Uncertain values. If one of these fails, the message shows the real bytes or count; check the code before
     calling it an engine bug:
     - GE10 rows: the origin-mode DSR 6, `?2027`, the XTVERSION framing, and DA1;
     - GE6/GE9 ranges: history kept after a page trim (4000–5000 rows);
     - the `caps_results_and_is_fast_on_big_history` 500 ms budget.
5. **Ghostty gate line 3** (`TWENTY2ND_ENGINE=ghostty`, whole session/contract/api_parity/daemon tests). The reviewers
   expect failures in tests that assume exact line numbers after a resize reflow, and in the sync-hold, alt-screen and
   reply timing tests. Those go back to GE5/GE6/GE7.
6. RSS budgets (`scripts/measure-rss.sh --idle 60 --app gpui`) and `crates/app-gpui/scripts/shots.sh` (still owed from
   X1).
7. Hand checks:
   - **v0.1.0 takeover:** take over a real `v0.1.0` daemon. Expect `refused handoff 4 … asking for 3`, with the screen
     and child kept.
   - **Owner A/B:** run with `TWENTY2ND_ENGINE=ghostty` and open vim, htop, `claude`, CJK and emoji, and
     `ls --color`. Try Esc, Enter, Ctrl-C and Alt-keys in fish 4, neovim and Claude Code.
   - **The rest:** the list in KNOWN-GAPS.md.

**Still to do after the Mac run**
- **GE11** (flip the macOS default to Ghostty): only after the owner's A/B passes.
- **Kitty keyboard:** it stays unannounced on both engines (GE10). Real kitty key encoding would be a separate feature.
  This is the owner's call.
- **Release order:** never release a GE7 build without GE8 (both are merged now).
- **Whole-branch review of `gpui-port`:** then merge into main, with the owner's OK.
- **Windows (later, macOS first):** G30.

## Branches

| Branch | Tip | State |
|---|---|---|
| `main` | 9e50beb | Phase 2 (gpui port) is done, and macOS bundles the gpui frontend by default. |
| `gpui-port` | this commit | The integration branch. It holds Rex-adopt batches 0–3 and Ghostty engine tasks GE1–GE4. Each task was reviewed and merged, but the branch as a whole has **not** had a final review and is **not** merged into main. |

## Plans

- Rex-adopt: `docs/superpowers/plans/2026-12-07-rex-adopt.md`. It has 38 tasks in batches 0–4.
  - Done: every task in batches 0–3, plus FU1 (the follow-ups from G3 and N3).
  - Left: **X1** (batch 4). X1 fixes the cheap KNOWN-GAPS, writes `docs/handoff/KNOWN-GAPS.md`, and runs the parity and idle-render checks. Its inputs are the lines tagged `X1:` in `.superpowers/sdd/2026-12-07-rex-adopt/progress.md` and every "KNOWN-GAPS" section in the task reports.
  - After X1: run a whole-branch review of `gpui-port`, then merge it into main **once the owner says OK**.
- Ghostty engine: `docs/superpowers/plans/2026-12-07-ghostty-engine.md`. It has 11 tasks. The spike behind it is `docs/research/2026-12-07-ghostty-vt-spike.md`.
  - Done: GE1 (offline libghostty-vt build and the `ghostty-vt-sys` crate), GE2 (the `TermEngine` trait and the alacritty backend), GE3 (the ghostty backend core) and GE4 (sessions, search and the port moved onto the trait).
  - Left:
    - GE5: snapshot. Its brief has controller amendments: turn kitty graphics off, cache the held screen, fix the CELL_PX comment.
    - GE6: history and the rows-scrolled pin. It must bump `scroll_epoch` when the pin is lost.
    - GE7: the engine-tagged state payload. Then GE8–GE11.
  - GE9 (`TWENTY2ND_ENGINE=ghostty`) must not merge until GE5, GE6 and GE7 have removed every `todo!()` in `GhosttyEngine`.
- Owner decisions on Ghostty:
  - Ghostty runs on **macOS only**. Windows keeps alacritty, and the Windows build never needs Zig or a DLL.
  - The engine flip is a runtime default, not a cargo default. `bundle.sh` builds with `--features ghostty`.

## Building libghostty (macOS only)

Run `scripts/ghostty/build-libghostty-vt.sh` once. It installs into
`~/.cache/22nd-ghostty/vt-1.0.2`, about 18 MB. It needs Zig 0.17.x, which it downloads and
checks against a pinned checksum, then deletes. The default build, the main gate, Windows and
`scripts/check-standalone.sh` never need it. To build with Ghostty, run
`cargo test -p twenty2nd-term --features ghostty`.

## Gates

Before reporting a task as done, run these.

- **Main:**
  - `cargo fmt --all -- --check`
  - `cargo clippy --workspace --all-targets -- -D warnings`
  - the same clippy run with `--target x86_64-pc-windows-msvc`
  - `cargo test --workspace`
  - `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`
  - `scripts/check-standalone.sh`
- **gpui** (in `crates/app-gpui`): fmt, clippy `--all-targets -D warnings`, and `cargo test`.
- **Ghostty:** `cargo clippy -p twenty2nd-term --all-targets --features ghostty -- -D warnings` and `cargo test -p twenty2nd-term --features ghostty`.

These tests are known to flake under load and pass when rerun on their own:

- `exited_zoomed_session_clears_zoom`
- `detail_follows_foreground_change`
- `popover_keeps_keys_from_the_terminal_and_idles`
- `delete_band_focuses_cancel`
- `run_to_wait_notifies_once_unread_dot_clears_on_select`
- `glass_fills_only_sidebar_and_title`
- term `echo_appears` and session timeouts
- `alt_screen_round_trip` ("open pty")
- `header_names_the_alacritty_version_in_cargo_lock`
- `lock_refuses_second_holder`

## Rules followed (binding)

- Never write to `~/.claude`, `~/.codex` or `~/.claude.json`. Hook files go only under `<data root>/agent-hooks`.
- Never log, print or store credentials or tokens. The hook token lives only in the session env that the daemon issues.
- Tests never touch the real data root (they use a temp `TWENTY2ND_HOME`/`HOME`) or the network.
- Never copy GPL code (Zed's terminal, terminal_view, workspace or editor). Rex is closed source: observe it as a black box only, and never decompile it or inspect its binaries. Ghostty and libghostty-vt are MIT; keep the notice.
- SharedCore rule (gpui): reach core only through `with` / `with_mut`, and never call `view.update` / `entity.read` inside them.
- egui (`Features::NONE`) behaviour stays the same; it only gets changes needed to compile.
- Protocol is 7, and changes to it are append-only. `HANDOFF_VERSION` is 3 until GE8, which moves it to 4 and still accepts a v3 takeover.
- Commit trailer: `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`. Push or merge to main only with the owner's OK.
- Workflow: one worktree and branch per task, then an implementer, then a reviewer, then a fix round (at most 5). Merge with `--no-ff` into `gpui-port`. Write each decision into the ledger.

## Decisions taken while the owner was away (the owner may revisit)

- Undo Close keeps a parked agent running for the undo window, as Rex does. The confirm text says "⇧⌘T within Ns to reopen".
- In Activity mode (⌘.), Enter or a click jumps to the session and hands the keys to that terminal.
- A sidebar Running mark goes still when the watched pane is the only Running session, like tabs. This saves idle CPU.
- An OSC notice within 5 s of a Waiting, Blocked or Bell banner from the same session is dropped. Error and Done are never suppressed.
- `osc_notify` defaults to "agents only", per the plan. Rex notifies for OSC 9 from any program. To match Rex, change one line of the default to `All`.

## Owner hand checks still pending

These go into KNOWN-GAPS.md during X1.

- Real p10k / oh-my-zsh instant prompt, and venv activate.
- Claude hook events H1–H6. Does Claude accept `PostToolUseFailure` / `StopFailure` / `Elicitation` in `--settings`?
- Glass over white and over black desktops. Traffic lights on macOS 15 and 26.
- Held ⌘T, physical drag, Telex input.
- Notification permission prompt, click routing, sounds (Ping/Basso/Glass).
- A TUI that uses synchronized updates (?2026): no stall, no tearing.
- Hovering the worktree trash shows only "Delete worktree…".
- Confirm the libghostty minisign key once against ghostty.org.

## Disk (macOS dev machine)

Shared targets:

- main workspace: `CARGO_TARGET_DIR=/Users/admin/WebstormProjects/22nd/target`
- app-gpui: `/Users/admin/WebstormProjects/22nd-gpui-target`

Parallel worktree builds pile up per-hash directories under `debug/build/<crate>/`, and twenty2nd-gpui grew past 20 GB. Prune by keeping the newest N hash directories per crate, and never while builds are running.
