# M5 accounts report (branch m5-accounts, worktree 22nd-m5-accounts)

Commits: b40982e (accounts crate: log_out, tool_present), 1716404 (Accounts screen, quota, status line, per-session account), 5ceeb69 (merge m4, includes 4c123bc), fa7a716 (clippy + shape audit test).
Verification: cargo fmt clean, clippy --workspace --all-targets -D warnings clean, cargo test -p twenty2nd 240 passed. No real Keychain, ~/.claude, ~/.codex or data dir touched; fake fetcher and temp roots only.

## What was built
- accounts_screen.rs: full-window screen (Doto ACCOUNTS), per installed tool section (shared dir exists or has accounts), row per account: name, status badge, default marker, email/status, actions (Set default, Log in, Log out, Re-share, Remove with confirm band), Add account per tool, quota column (bars with used % and reset time, "—" plus tooltip/reason when unknown or disabled), settings (Usage quota switch, Keychain switch with the required note), refresh + "updated hh:mm".
- Open: sidebar MANAGE or Cmd+, (Command::OpenAccounts; no clash). Esc closes the band first, then the screen. Back plate too. Hook in workspace_view.rs ui(): one early branch.
- Sidebar picker is select-only now (log in, remove, add, re-share rows removed).
- quota.rs: starts UsageService once in main.rs (lazy fetcher reads login PATH on the service thread), on_update -> request_repaint, targets synced from loaded accounts (System + accounts not signed out, installed tools). Status-line quota segment (prio 47): "CLAUDE 5h 42%" tightest window, yellow at 80%+.
- Accounts backend: AccountsHome::log_out, tool_present.
- Coordinator item: status-line account badge and quota now use the account the agent was launched with (session_accounts.rs). Recorded when the sessions poll first sees an agent in a session (covers shell-typed `claude`), cleared when it exits; agents already running at attach are Unknown, shown as "—" with no quota. Not persisted in layout (adopted = unknown by design). Race: the shim reads the selection at exec, 22nd snapshots about one poll later; a pick inside that gap is misrecorded. The shim has no credential-free channel to report its choice.

## Tests
Screen sections, quota bars and "—", remove needs confirm, Esc/Cmd+, , back, switches call the service, refresh ignored by spacing, login opens tab, shape audit, status-line quota text, quota formatting, session account recording.

## Notes
- visual_check has no image output; no screenshots saved (accounts-screens/ is empty).
- Tab-group agent files untouched apart from workspace_view.rs hooks: ui() branch, Command::OpenAccounts arm, focus_facts account lines, status_line quota lines, agent_accounts field/adopt/observe, test include.
- Sidebar tests for inline login were replaced by screen tests.

## Fix round 1
Tests first for 1, 2, 3, 4, 5, 6. fmt, workspace clippy -D warnings clean; `cargo test -p twenty2nd -p twenty2nd-accounts` all green (twenty2nd 246).
1. `status_quota`: a focused agent with an unknown account (adopted) now returns no quota; it never borrows the picker's selection. Test `an_adopted_agent_gets_no_quota_not_the_pickers`.
2. `AgentAccounts::observe` takes `now`; a record is dropped only after 3 consecutive polls without the agent or 3 s, or when the session is gone. A re-sighted record (including Unknown) is kept. Tests: flicker A -> none -> picker B -> agent back stays A, 3-poll and 3-s drops, adopted stays Unknown.
3. MCP note re-added under the Claude section head on the screen.
4. A tool whose executable is on the login PATH counts as installed even without its config dir (a path job after install; `on_path`). Absent tools stay hidden. Test with a fake `codex` (and a non-executable `claude`).
5. Status-line quota uses the danger token at >= 95%.
6. Esc/back: the workspace is drawn in the same frame (test checks the Esc frame shows WORKTREES).
7. `log_out` doc comment explains it holds the accounts lock through the sign-out (like `remove`) and why it is not narrowed (a `remove` could race).

## Fix round 2 (branch m5-accounts-fix2, on m4)
1. `AgentAccounts` records now carry the agent tool. A session showing another tool than recorded (Claude then Codex in one terminal, with or without a gap) gets a fresh snapshot; gap tolerance applies only to the same tool. An adopted (Unknown) record binds to the first tool seen and replaces itself if the tool changes. No pid: `SessionInfo` has none (only the separate Detail). Test `another_tool_in_the_same_session_gets_a_fresh_record`.
2. An accepted login (Log in, or Add and log in) closes the Accounts screen and leaves the login tab active; a refusal keeps the screen up and shows the reason as a notice. `login_tab` now returns `Result`. Tests: `log_in_on_the_screen_opens_a_login_tab` (tab active, screen closed), `a_login_that_cannot_start_leaves_the_screen_up_with_the_reason`. One existing test was made race-free (no frames between its two observations).
Checks: fmt, workspace clippy -D warnings, `cargo test -p twenty2nd` 248 passed.
