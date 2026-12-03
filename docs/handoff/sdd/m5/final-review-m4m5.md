# Final integration review: M4 restyle + M1-M3 fix wave + M5 (e6162ed..m4)

Worktree `/Users/admin/WebstormProjects/22nd-m4`, branch `m4` (50 commits). The review was read-only and made no code edits. The launcher track was ignored.
`CARGO_INCREMENTAL=0 cargo test --workspace`: **890 passed, 0 failed, 6 ignored**. Focused reruns also passed: daemon, client and term 170/4 ignored; usage, notify and git 151/1 ignored.
Method: I reviewed the cross-feature routing and lifecycle myself. Two parallel deep dives covered (a) protocol 5, search and handoff, and (b) usage, accounts, notify and git against the spec rules. I re-checked every finding listed here against the code.

## Verdict: **With fixes**

There are 3 MUST items. Each one is small and local. Nothing here blocks the design. Key routing, the destructive shortcuts, the credential exception, protocol 5 and the N-1 handoff all hold up.

---

## MUST fix

### M1. A confirmed Close can stop the wrong tab or pane (and an agent in it)
- **Where:**
  - `crates/app/src/workspace_view.rs:317-321`: `Dialog::Close { tab: Option<usize> }`
  - `:1404-1427` (`request_close_tab`), `:1391-1401` (`request_close_pane`)
  - `:2679-2680` → `close_tab(Some(i))` / `close_pane()` at `:1438-1476`
- **Problem:** The dialog stores only a tab *index*, or nothing for a pane. At confirm time that index is resolved against the focused group's tab list as it is *then*.
- **Trigger:** The band is modal for pointer and commands, but the layout still changes underneath it:
  - A confirmed kill finishes (`poll_closing` → `forget_pane`). With `KILL_GRACE` = 1 s, a kill takes up to about 3 s.
  - A reconcile drops a vanished session (`layout.rs:151-181`).
  - `collapse_empty` moves the group focus when the focused group empties (`groups.rs:655`).

  Typical sequence: close agent tab A and confirm (the kill is in flight). Then click X on agent tab C at index 2, and the band opens. A's kill completes, so the tabs shift. Enter now stops tab D, which may not be the active tab. Its agent dies without its own confirmation.
- **Fix:** Store the identity, not the position:
  - `Dialog::Close { target: CloseTarget::Tab { key: PaneId } | Pane { session } }`, where `key` is the tab's first pane, which `TabInfo.key` already uses.
  - At confirm, resolve it with `locate_pane(key)` (any group) or by session id. If it is gone, do nothing.
  - Recount the agents at confirm as well.
  - Test: two agent tabs, open the band for the second, `forget_pane` the first, confirm → only the second is killed.
  - This is pre-existing (M2), but tab groups added the focus-move path, and it is a destructive action on a target the user did not confirm.

### M2. In-process mode can SIGHUP/SIGKILL a process group 22nd did not start (pid reuse)
- **Where:** `crates/client/src/in_process.rs:243` (`kill` → `term::kill::terminate`), the ticker at `:89-97`, and `crates/term/src/session.rs:916-928`.
- **Problem:** The fix-wave I3 change makes the in-process kill call `terminate`. That signals the leader's pgid whenever `leader_group_owned()` is true. That flag stays correct only if it is polled while the group lives. The daemon polls it every tick (`daemon/src/registry.rs:738`). The in-process ticker filters out exited sessions and never calls it.
- **Trigger:** In opt-in "run without daemon" mode:
  1. The shell exits while a background job keeps its group alive.
  2. The job exits later.
  3. Hours later that pid is reused as a group leader by an unrelated process.
  4. The user closes the tab, and `group_exists(pid)` is true.
  5. The unrelated group gets HUP, then KILL.
- **Impact:** This breaks the spec rule "never kill processes 22nd didn't start".
- **Fix:** Call `e.session.leader_group_owned()` for exited sessions on each in-process tick, as `Registry::tick_one` does. Alternatively, in `kill`, skip the leader group when `exited().is_some()` and ownership has not been tracked. Add a unit test like `registry.rs:961`.

### M3. Git tests run with the owner's real `~/.gitconfig` (hooks, signing)
- **Where:**
  - `crates/git/tests/common/mod.rs:15-41` (`sh`, `init_repo`, `commit_file`), used by the new `tests/delete.rs:296-340` and `tests/timeout.rs`
  - the test `git()` helper in `crates/git/src/diff.rs:~424`
- **Problem:** `git commit` reads the global config.
- **Trigger:** `core.hooksPath`, `commit.gpgsign` (Keychain or agent signing prompt), `init.templateDir` or `core.fsmonitor` in the owner's config. Any of these runs the owner's hooks or touches signing keys from tests.
- **Impact:** This breaks the "tests never touch the real home" rule. The helper predates this range, but this diff adds new tests on top of it (nested repos commit too).
- **Fix:** In the test helpers only, set `GIT_CONFIG_GLOBAL=/dev/null`, `GIT_CONFIG_NOSYSTEM=1` (or `HOME=<tmp>`), and `-c commit.gpgsign=false`.

---

## SHOULD

**Focus and keyboard**
1. **The find bar loses the keys after a focus round-trip.**
   - Where: `terminal_view.rs:107-125`, `find_bar.rs:120-133, 386-392`.
   - Trigger: Pane B has its find field active. The user moves focus to pane A (⌘⌥→, ⌘], click, a tab switch or a worktree switch). A takes egui focus. Then the user comes back to B.
   - Result: B's `terminal_typing` is still false, so the terminal does not take keys. But `want_focus` is also false, so the field never re-takes focus. Typed letters go nowhere until the user clicks or presses ⌘F.
   - Related: a click in the find field of an *unfocused* pane is taken back within one frame by the focused pane's `request_focus()`. The find report lists this as a known limit, but groups make it common.
   - Fix: when the view becomes focused with the find bar open and `!terminal_typing`, set `want_focus`. A click on the bar should focus that pane, by returning `clicked` from `show` into `focus_to`.
   - I verified that no key reaches a hidden PTY. Only one view per frame gets `focused = true` (the focused group's active tab and focused pane). Terminal input is gated on that flag, not on egui focus. CHANGES and the Accounts screen do not draw terminals. Dialogs force `keyboard = false`.

**Lifecycle**
2. **Stepping worktrees with CHANGES open starts a new thread and git run each time.**
   - Where: `workspace_view.rs:1598-1601` → `DiffView::open(self.jobs.sibling(), …)`, and `diff_view.rs:250`.
   - Each change of selection drops the view, but its worker still drains the queued `changed_files` job (`for job in rx`).
   - Holding ⌘⌥↓ with key repeat starts about 30 threads per second, each running `git status --untracked-files=all` + `numstat` (up to 10 s each).
   - Fix: reuse one diff `Jobs` for the life of the view and retarget it. Or debounce the retarget (for example 200 ms), and have a list job skip itself through the existing ticket.
3. **`agent_accounts` survives an epoch change.**
   - Where: `workspace_view.rs:594-618` clears `infos`, `views` and `closing`, but not `agent_accounts`.
   - A new daemon lineage reuses ids, so a new session with the same id and tool can inherit the old launch account for the status line and quota until three polls without an agent. Clear it in `on_new_epoch`.
4. **Remove and Log out in the Accounts screen don't warn about running agents.**
   - Where: `accounts_view.rs:200`, `accounts_panel.rs:422-476`.
   - `session_accounts` now knows which agents were launched with each account. Remove deletes that `CLAUDE_CONFIG_DIR`/`CODEX_HOME` under a live agent, and Log out signs it out.
   - Fix: the band should say "N running agents use this account".
5. **After a daemon upgrade, an open find bar shows "0 results".** An interrupted search answers `Error` → `SearchPoll::Lost` (`find_bar.rs:244-247`), and the bar shows "0 results" until the query or screen changes. Fix: on `Lost`, keep the old matches and mark the search stale so the debounce retries.

**Protocol 5 and search** (from the daemon deep dive; I re-checked the cited code)
6. **Search line numbers drift once scrollback is full.**
   - Where: `term/src/search.rs:249-260`. The conversion between chunks assumes history grows. At the 5000-line cap, rows rotate but `history_size` stays the same.
   - Result: under output, the scan returns duplicate or offset matches, and the `line + history` anchor documented in `proto/src/msg.rs` is not stable. The selection jumps on refresh. Long agent sessions hit the cap.
   - Fix: a monotonic count of rows scrolled into history in `Session`, sent in place of `history`.
7. **Some searches never get an answer.**
   - Where: `daemon/src/registry.rs:575`. `self.get(id)?` returns `None` (no answer) when `freeze_all` took the entry before the worker ran.
   - If the takeover rolls back, the client stays `Pending` with no timeout.
   - Fix: return `Interrupted` while draining. Also add a client-side timeout of about 10 s → `Lost`.
8. **The search slot is per session, not per connection** (`registry.rs:165-177, 519-523`). Two clients (the old and new app during an upgrade) silently replace each other's request, and the loser waits forever. Fix: key the slot by (conn, session), or answer `Error` to the replaced request.
9. **One long wrapped line makes a chunk unbounded** (`search.rs:94-96`). For example, `cat` of minified JSON gives a chunk of history × cols cells copied under the terminal lock (about 30 MB and a 10-20 ms PTY stall at 5000×200). That chunk also can't be cancelled, which delays `unwrap_entry`. Fix: cap the extension and overlap by the needle length.
10. **Accent matching is one-sided** (`search.rs:181-195`). "e" matches "é", but "é" does not match "e". Fix: reject a match when the next haystack cell is a combining mark and the needle does not end with one.

**Usage, Keychain and notifications** (from the usage/accounts deep dive; re-checked)
11. **Keychain denial looks like "not signed in" and is retried.**
    - Where: `usage/src/claude.rs:300-302` maps every non-zero `security` exit to "no credentials".
    - `service.rs:484-496` then backs off 60 s → 15 min, forever. If macOS prompts (the UI says Allow, not Always Allow), that is a prompt per account every 15 min.
    - Fix: exit 44 → no credentials, otherwise → "keychain denied". Treat denied or timeout like 401/429, or pause until a manual refresh.
12. **The quota never loads behind a proxy** (`claude.rs:325`). `env_clear` on curl drops `HTTPS_PROXY`/`ALL_PROXY`/`NO_PROXY`, so the result is always "network error". Pass those variables through; the token still goes only through stdin.
13. **A failed login-PATH probe breaks Codex quota for the whole run** (`app/src/quota.rs:35-42`). The `OnceLock` caches a fetcher with an empty PATH, so the shim exits 127 and shows "codex exited". Fix: don't cache on failure, and map 127 → "codex unavailable".
14. **A corrupt `usage/settings.json` looks like the user's own "off"** (`service.rs:104-110`). Failing closed is right, but the UI should say "settings unreadable".
15. **osascript is run by name, and clicking a banner opens Script Editor.**
    - Where: `notify/src/notifier.rs:86` uses `Command::new("osascript")` via PATH. Use `/usr/bin/osascript`, as usage does for security and curl.
    - Also, `display notification` banners open Script Editor when clicked, and delivery errors only go to stderr.
    - Consider a status-line notice the first time delivery fails, and document the click behaviour.
16. **`diff.rs::capped` (`git/src/diff.rs:281-344`) doesn't follow the hardened `cmd.rs` pattern.**
    - There is no `process_group(0)`, so a timeout kills git but not its filter or fsmonitor children.
    - `err_thread.join()` (:337) has no bound, so the CHANGES diff can stay on "Loading" forever.
    - A grandchild holding stdout turns a successful diff into "timed out".
    - Fix: reuse `cmd::run_with_timeout`'s group kill (before the leader is reaped) and its bounded drains.
17. **`cmd.rs` drain threads can leak** (`git/src/cmd.rs:30-62, 139-144`). After the 2 s `READER_GRACE`, reader threads stay blocked as long as a daemonised helper holds the pipe. That is unbounded across many calls. Fix: use poll-based readers with a stop flag, like `PolledReader` in usage.

**RAM and CPU**
18. **Per-frame work in notify.**
    - Where: `notify_glue.rs:403-420`. On every frame, `tick` clones `worktree` and `label` into one `Event::State` per session, and allocates a `HashSet`, a `Vec` and the policy output.
    - At about 40 sessions and 60 fps while typing, that is thousands of allocations per second.
    - Fix: call `observe` only for sessions whose status changed since `seen` (the policy only needs edges and deadlines), and use `poll` for deadlines.
19. **RSS has not been re-measured since M3** (133 MB of the 150 MB budget). M4 and M5 add fonts and icons, unicode-normalization tables, about 5 more permanent app threads, and find-bar match buffers. Re-run `scripts/measure-rss.sh` with the success-criterion setup before release.
    - Permanent threads in the app when idle: UI; `jobs`, `session_jobs`, `kill_jobs`; accounts `jobs` and `status_jobs`; notify delivery; notify settings writer; the usage worker; the daemon client reader and link threads.
    - Transient threads: the diff view worker (while CHANGES is open), the usage `PolledReader` per fetch, git readers, and the daemon gate retry.
    - Daemon: accept, ticker, per-connection reader and writer, per-PTY reader, at most 4 `22nd-search`, and kill threads.
    - All of them block on a condvar or channel when idle. Idle repaint is unchanged: an agent present costs 1 fps, a focused clock costs 1/min, and the refresh runs every 10 s.
20. **In-process mode searches on the UI thread** (`in_process.rs` `search_start`). With the bar open and output streaming, the 5000-line rescan runs at least once per second on the UI thread. This only affects the opt-in mode. Acceptable, but worth a note.
21. **The first upgrade from an e6162ed daemon trims scrollback to 5000 lines.** `state.rs::import` now uses `term_config()` (FYI from the daemon dive). This matches the owner's 5000 decision; mention it in the release notes.

---

## Verified compliant / sound
- **Credentials:** the only exception is in `crates/usage`.
  - The token is read with `/usr/bin/security -w` into a zeroed `SecretBuf`, and only `claudeAiOauth.accessToken` is used.
  - It is passed to `/usr/bin/curl -q --proto =https` only through stdin, to the constant `USAGE_URL`, with no redirects.
  - Errors are fixed strings, and tests check that argv, Debug output and the data tree stay free of the token.
  - The master switch and the Keychain switch are re-checked before `security` and before `curl`. Turning one off kills the fetch in flight.
  - Codex quota runs `codex -c … app-server` through the shim and never touches `auth.json`.
- **No writes to Claude or Codex config:** nothing new writes under `~/.claude` or `~/.codex`. `log_out` runs the tool's own logout through the shim.
- **Process kills:**
  - The usage `ChildGuard`, `cmd.rs` and the notifier signal only their own children, and only before reaping.
  - The daemon kill code was moved without behaviour changes.
  - The exception is M2 (in-process mode only).
- **Tests and real data:**
  - The usage, notify, app and daemon search/panic tests use temp roots, fakes and `TWENTY2ND_HOME`.
  - `NotifyGlue::inert` is the default, and the real `OsascriptNotifier`/`IoKitBackend` are created only in `main`. The IOKit smoke test is `#[ignore]`.
  - The exception is M3.
- **Destructive shortcuts:**
  - ⌘W / ⌘⇧W under CHANGES only dismiss it.
  - The Accounts screen returns early, before `take_commands`, so no pane command runs behind it.
  - Group close merges tabs and kills nothing.
  - Held ⌘W repeats are ignored.
  - Every kill path still goes through the agent close band, apart from the M1 retarget issue.
- **Protocol 5:**
  - The new variants are appended. `HANDOFF_VERSION` stays 3, and search state is not part of the handoff.
  - A v5 app never talks to a v4 daemon (refused Hello → `--takeover`). A failed takeover leaves the old sessions untouched and reports an error through the daemon gate.
  - The search thread count is exact on every path. Panics are caught by `survive`, and all locks recover from poisoning.
  - The terminal lock is held only while cells are copied. `unwrap_entry` waits at most one chunk.
  - Client slots are cleared on Removed, Killed and disconnect.
- **Layout v2:**
  - v1 migrates to a single group and keeps its epoch, so sessions reattach.
  - A newer file is backed up before any write, and `save` refuses if the backup fails.
  - Load runs dedupe and normalize. `reconcile` collapses empty groups.

---

## Deferred / CODEX-REJECT items: re-assessed

| Item | Verdict |
|---|---|
| Handoff rollback restores trimmed scrollback (B2) | Keep deferred. Only affects rollback; it does not lose live state. |
| Oversized screen handed over blank (B2 design) | Keep deferred. A deliberate choice ("better blank than a failed upgrade"). |
| Delete preview omits ignored files | Closed: fixed in 25e169d and 9a84e38. |
| Spawn pending during delete (app race) | Keep deferred. Narrow window; the band blocks new spawns. Revisit with the launcher, which adds more spawn paths. |
| Background or nohup job groups not checked by terminate / survive delete | Keep deferred. zsh forwards HUP to its jobs, so only nohup or disowned jobs survive, the same as other terminals. Revisit if the owner runs dev servers through `nohup`. |
| Unconfirmed kill removed from registry | Keep deferred. Rare (D-state). |
| Daemon refuses login spawn after the Accounts screen closes during an upgrade drain | Keep deferred. The error shows on the status line and a retry works. |
| Concurrent second-client kill during grace sees NoSuchSession | Largely superseded by I4 (terminating sessions stay listed). Keep deferred. |
| Startup list-then-epoch race; pane removed by reconcile during a pending kill | Keep deferred, **but** the second one feeds M1 (index shift). Fixing M1 by key removes the dangerous consequence. |
| Takeover during a terminating kill → the app keeps the pane | Keep deferred. Safe failure: the pane stays and the user retries. |
| Tracker drops pre-detection spinner or BEL; adopted tracker ignores restored title | Keep deferred. Badge accuracy only. Note that notifications now depend on the tracker; watch for missed first "WAIT"s in daily use. |
| Partial escape across handoff (B1) | Keep deferred. |
| B2 minors (idle-recheck listener, input dropped while draining, freeze > 10 s, leaked session on re-adopt) | Keep deferred. |
| Dock Quit / logout bypass the in-process quit confirmation | Keep deferred. Opt-in mode only, and documented. |
| M3 minors (Unicode-equivalent relink names, registry quarantine race, `.bad` clobber, rc read swallowing login, mcp sync race) | Keep deferred. Single process, owner-only data. |
| Group close = merge, never kill (pending owner decision) | Acceptable as is; it is the safer default. Get the owner's confirmation. |

None of the deferred items is a must-fix now. M1 is the one place where a deferred race (reconcile during a pending kill) combines with new code into a user-visible destructive bug.
