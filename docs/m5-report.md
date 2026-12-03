# M5 report: groups, launcher, find, CHANGES, quota, notifications

Status: **code complete and merged into `m4` (the integration branch for M4 + M5); final integration review done and its MUST items fixed; owner hand-checks pending.** Tests: `cargo test --workspace` **956 passed, 0 failed, 7 ignored** (run with `RUST_TEST_THREADS=4`; see the flakiness note in `docs/m4-report.md`); clippy `-D warnings` clean. Nothing here was tried with a real Claude or Codex login.

## What was built

- **Tab groups (⌘\ , ⌘⇧\ ).** Orca-style split groups per worktree: each group has its own tab bar; in-tab pane splits stay on ⌘D / ⌘⇧D. Tabs drag between groups and onto an edge (drop zone) to make a new group. `layout.json` is v2 (v1 migrates to one group and keeps its epoch; a newer file is backed up before any write). **Closing a group merges its tabs into the neighbour and kills nothing** (owner decision 2026-12-03). The close band stores sessions by identity and epoch, not by tab index.
- **Launcher (⌘T, ⌘K, or the `+`).** Fuzzy quick-open over QUICK OPEN (Terminal, Claude, Codex), TABS, WORKTREES, COMMANDS. `›` opens an account submenu. ⌘⌥T / ⌘⌥C start Claude / Codex with the selected account (a one-shot `TWENTY2ND_<TOOL>_ACCOUNT=` override typed into the new shell).
- **Find (⌘F).** Per-pane bar, debounced search over the whole scrollback done in the daemon (protocol 5: `Search` / `ScrollTo` / `Matches`), highlights, counter, Enter / ⌘G next, ⇧ previous, case toggle, Esc closes. Searches are cancellable, bounded in threads, and interrupted by a daemon takeover.
- **CHANGES (⌘⇧C).** Changed files and a read-only unified diff of the selected worktree (staged then unstaged hunks), binary / truncated notices, hardened git runner (process group, timeouts, no textconv).
- **Accounts screen (⌘,).** Full window: account rows with sign-in status, set default, log in, log out, re-share, remove (the bands say how many running agents use the account), add account, **quota** per account (Claude 5h / weekly / per-model, Codex primary / secondary), settings switches. Status line shows the tightest window of the account the agent was launched with (yellow from 80 %).
- **Notifications and keep-awake.** A new crate `twenty2nd-notify`: a policy (running to waiting held 1.5 s, done, bell; 10 s debounce; suppressed while the window and that session are focused; per tool and master switches), delivery with `/usr/bin/osascript` (no shell; text sanitised), and an IOKit `PreventUserIdleSystemSleep` assertion while any agent runs. Settings in `<root>/notify.json`, menu on the `NOTIFY` chip in the status line. Unread worktrees get a yellow square in the sidebar.
- **Quota crate (`twenty2nd-usage`).** Claude: Keychain token to the usage endpoint; Codex: `codex app-server` `account/rateLimits/read` through the shim, never touching `auth.json`.

## Decisions

- The Claude token read is the one scoped exception to "never touch credentials". The token is read with `/usr/bin/security` into a zeroed buffer, only `claudeAiOauth.accessToken` is used, it goes to `/usr/bin/curl` only through stdin to a constant `https://api.anthropic.com/api/oauth/usage` URL with no redirects, and is never stored or logged. Two switches (usage quota, Keychain read) are re-checked before `security` and before `curl`; turning one off kills a fetch in flight. A Keychain denial pauses fetching instead of retrying. The UI asks for **Allow**, not "Always Allow".
- Search lives in the daemon (the app mirrors only the viewport), protocol bumped to 5 with appended variants; handoff version unchanged.
- Close-group merges, it does not kill.
- Cmd+W / ⌘⇧W under CHANGES only dismisses it; the Accounts screen returns before commands run, so no pane command runs behind it.

## Final integration review and fix wave

The review of `e6162ed..m4` (890 tests then) returned "with fixes": 3 MUST items (close band could stop the wrong tab; in-process kill of a reused pid group; git tests reading the owner's `~/.gitconfig`) and 21 SHOULD items. The fix wave landed: close target by identity and epoch, in-process ticker follows leader groups, git tests isolated, find bar focus follows pane focus, CHANGES retargets once the selection rests on one shared worker, launch records cleared on epoch change, Remove / Log out warn about running agents, stable search anchors once scrollback is full, searches lost to takeover answered with a client timeout, Keychain denial pauses, proxy variables passed to curl, login-PATH probe retried, `/usr/bin/osascript` by absolute path, one hardened git runner for diff and cmd. The full tables are in `.superpowers/sdd/m5/` (`final-review-m4m5.md`, `final-fix-*.md`) in the main checkout.

## Measurements

See `docs/m4-report.md`: 84.4 MB app + daemon with 4 shells in 2 groups, 79.6 MB with 1 shell, against the 150 MB target; warm start about 0.5 s.

## Screenshots

`docs/screens/`: `workspace-groups.png`, `launcher.png`, `find-bar.png`, `changes.png`, `accounts.png`.

## Known limits

- **Clicking a notification banner opens Script Editor** (banners come from `display notification` via `osascript`). Delivery errors go to stderr only.
- **Proxy support is limited to `HTTPS_PROXY` / `ALL_PROXY` / `NO_PROXY`** passed to curl for the Claude quota; no PAC files or system proxy settings.
- **Find highlights can drift once the scrollback is full** (5000 lines) while output streams; the anchors were stabilised but long wrapped lines and heavy output are not fully covered. In daemon mode a scrolled-back view rebases on output; behaviour under constant streaming is unverified.
- Accent matching in find is one-sided ("e" matches "é", "é" does not match "e"), and one very long wrapped line makes a search chunk large.
- The ⌘⌥ shortcuts (⌘⌥T, ⌘⌥C, ⌘⌥←/→/↑/↓) are unit tested with physical keys but **unverified on hardware**.
- CHANGES: the sidebar Δ click does not work on deletable worktrees (the cell becomes the delete plate); use ⌘⇧C or the status line. One list for staged and unstaged files.
- Quota for agents already running at attach is unknown ("—"); there is no credential-free channel to learn which account a shim picked, so a pick inside the one-poll gap can be misrecorded.
- In-process mode (`--in-process`) searches on the UI thread; Dock Quit bypasses its quit confirmation.
- The first upgrade from an older daemon trims scrollback to 5000 lines.
- Deferred daemon-hardening items (rollback restores trimmed scrollback; oversized screen handed over blank; background `nohup` groups not checked by terminate; unconfirmed kill removed from the registry; takeover during a terminating kill) are listed in the review. Not release blockers.
- Two to three timing-sensitive tests fail under heavy machine load (see `docs/m4-report.md`).
- Group close is merge-only; the owner has not yet confirmed that this is final.

## Owner hand-checks still pending

1. M0: Telex typing, real `claude` UI, flood responsiveness, copy, Shift+Enter (`docs/m0-report.md`).
2. Agent-detection rule 4: spinner in the title means running, against a real logged-in `claude`.
3. M3 real-agent checks (`docs/m3-report.md`): shared `settings.json` link survives Claude / Codex rewrites; two Codex accounts signed in at once.
4. Real `claude` and `codex` through the launcher, ⌘⌥T and ⌘⌥C included.
5. Icon in Finder and the Dock.
6. macOS notification permission for `osascript` / Script Editor, and what the banner click does.
7. Keychain prompt: choose **Allow** (not Always Allow) and confirm quota appears; confirm the off switch stops reads.
8. ⌘⌥T and the ⌘⌥ arrows on a real keyboard.
9. Decide whether group close should stay merge-only.
10. CI: GitHub Actions is blocked by an account billing lock (ledger M0 R6); fix billing to get CI.
