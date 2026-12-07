# Session handoff — 2026-12-07

This file is the starting point for whoever continues the work, on any machine. It covers
where the work stands, what comes next, and the rules the work has followed. Read the
task-level detail under `.superpowers/sdd/` (force-added to git for this handoff). Each task
directory there has a `progress.md` ledger, one `task-<ID>-brief.md` per task, and one
`task-<ID>-report.md` per finished task, including its fix rounds.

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
