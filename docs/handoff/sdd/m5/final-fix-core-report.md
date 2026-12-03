# Final fix wave (core): M4+M5 review

Worktree `/Users/admin/WebstormProjects/22nd-fixcore`, branch `fix/final-m5-core` (from `m4`). There is one commit per item. Each item was done test-first (or the test landed with the fix in the same commit). Crates/app edits are kept small and are listed under "App edits" below.

| # | Commit | Item |
|---|---|---|
| 1 | `ea481ca` | MUST M2: the in-process ticker follows exited leaders' groups |
| 2 | `c3b07e1` | MUST M3: git tests isolated from the owner's git config |
| 3 | `6e5f359` | S7/S8/S9/S10: search answer on takeover, client timeout, cell-bounded chunks, symmetric accents |
| 4 | `99a8fda` | S6: stable search anchors once scrollback is full |
| 5 | `c6031e5` | S11/S12/S13: Keychain denial, curl proxies, login PATH retry |
| 6 | `52061f4` | S15: `/usr/bin/osascript` by absolute path; Script Editor click documented |
| 7 | `dabc006` | S16/S17: one hardened git runner for diff and cmd; readers joined in bounded time |

## 1. In-process kill and pid reuse (`crates/client/src/in_process.rs`)
- `tick_loop` now calls `leader_group_owned()` on every tick for exited sessions, as `Registry::tick_one` does.
- It keeps ticking while any exited session's group is still owned. It stops only when there are no live sessions and no group left to follow. A group seen empty is never owned again.
- Test `ticker_follows_an_exited_leaders_group_until_it_empties`: the shell exits and leaves a background job that ignores HUP. The ticker keeps running while the group lives and stops after the group empties. `leader_group_owned()` is then false.

## 2. Git tests vs the owner's git config
- `crates/git/tests/common/mod.rs`:
  - `isolate_git()` runs once, from `tmp()` and from `sh()`, before any git runs. It sets `HOME=<CARGO_TARGET_TMPDIR>/git-test-home`, `GIT_CONFIG_GLOBAL=/dev/null` and `GIT_CONFIG_NOSYSTEM=1`, and removes `XDG_CONFIG_HOME`.
  - These are set process-wide because the library's own git calls under test inherit the environment.
  - `sh()` also sets both `GIT_CONFIG_*` variables explicitly.
- `crates/git/src/cmd.rs`: `git()` calls `isolate()` under `#[cfg(test)]`, with `HOME` = `$TMPDIR/22nd-git-test-home`. Both the unit-test helper and the library's calls in the git crate's unit tests are therefore isolated. Production builds are unchanged.
- `crates/git/src/diff.rs`: both test `Command::new("git")` sites use `isolate`.
- `crates/app/src/diff_view.rs`: the test `git()` helper sets `GIT_CONFIG_GLOBAL=/dev/null` and `GIT_CONFIG_NOSYSTEM=1` (4 lines after rustfmt).
- Residual risk: the app diff-view tests call the library's read-only `status`/`diff`, which still read the owner's config. That is no commit, so no hooks or signing run, but an fsmonitor setting would apply. A process-wide fix would need `set_var` in the app test binary, which I left alone because of the parallel app work.
- Other crates:
  - The accounts, daemon, usage, notify and term tests contain no git invocations. I grepped for `Command::new("git")`, `git init/commit` strings and `cmd::git`.
  - The app's other git users (`wiring.rs`, `visual_check.rs`) use fakes.
- Tests:
  - `registry.rs::tests_never_read_the_owners_git_config` checks that `git config --list --show-scope` through the library shows only `local` entries, and that `HOME` is not the passwd home.
  - `diff.rs::tests_never_read_the_owners_git_config` runs the same check through the helper and through `cmd::git`.
- Finding: Apple git has a built-in `/Library/Developer/CommandLineTools/.../gitconfig` (`credential.helper=osxkeychain`). Only `GIT_CONFIG_NOSYSTEM` removes it, and the test caught it.

## 3. Daemon and client search
- **Takeover rollback:** `run_search` used to return no answer (`self.get(id)?`) when `freeze_all` had taken the session before the scan began. It also gave no answer when the session was taken right after the last chunk.
  - Both cases now answer `Interrupted` (the server turns that into `Error`) when the daemon is draining and the request is still current.
  - Test: `a_search_frozen_before_it_started_is_interrupted`, using a new `search_begin_hook`.
  - The existing `a_takeover_interrupts_a_running_search` was made slower per chunk (60 ms) because chunks are now larger.
- **Client timeout:** `SearchSlot.sent` was added, with `SEARCH_TIMEOUT` = 10 s. A pending search with no answer by then is removed, and `search_poll` returns `Lost`.
  - This also covers S8: another client's request replacing this one in the daemon slot.
  - Test: `client_search_times_out`.
- **Chunks bounded by cells:**
  - The budget is `CHUNK_CELLS` = 64 Ki cells, so rows per chunk = budget / cols.
  - A logical line may extend a chunk to at most 2× the budget. A longer line is cut.
  - The next chunk then ends `overlap` rows below the cut and keeps only matches that start above the cut. `overlap` = ceil(2·needle/cols) + 2 rows, which covers wide characters and keeps a margin.
  - A line that goes on below a chunk's end keeps its trailing blanks.
  - Every match is found exactly once.
  - Test: `a_huge_wrapped_line_is_copied_in_bounded_chunks`. It uses a single line wrapped over about 1000 rows with several budgets and a needle longer than a row. It checks that the results equal the unbounded scan and that the cells copied per chunk stay bounded.
- **Symmetric accents:** a match must end where its last cell's combining marks end. "e" no longer matches the "e" of "é" (NFC or NFD), just as "é" never matched "e". A partial mark stack does not match either.
  - Test: `accent_matching_is_symmetric`. The existing NFC/NFD tests still pass.

## 4. Search line drift once scrollback is full
- **Counter:** a `Session` now keeps `scrolled: AtomicU64`, the rows ever pushed into history. It starts at the history size, so an adopted session starts at its scrollback.
- **How it is counted:** the parser counts under the term lock, through `search::advance_counted` and `count_scrolled`.
  - alacritty rotates its row ring and, once the ring is full, recycles the oldest row in place. Cells never move between rows.
  - So the counter records the cell address of the screen's top row before `advance` and looks for that row afterwards. Found at `-k` means `k` rows scrolled. Found on screen means 0 (for example after a reverse index).
  - If the top row went with an erased history (`CSI 3 J`), the bottom row's move gives the count.
  - Input is fed in pieces of at most min(scrollback, 4096) bytes, so one piece cannot scroll more rows than the history holds.
- **Search:** the search samples the counter with its first chunk and returns it as the base. The conversion between chunks uses the counter too, so a scan at the cap no longer drifts or repeats matches.
- **Wire:**
  - `Matches.history` keeps its name and `u32` type. It now carries the counter mod 2^32.
  - Old and new peers only ever compute `line + history` as an anchor, so both directions stay compatible: an old daemon sends the history size, which is the same value until the cap.
  - There is no protocol bump. `HANDOFF` is unchanged, and the pinned and upgrade tests pass untouched. Doc comments were updated in proto `msg.rs`, client `backend.rs`, the daemon `SearchOutcome` and the term.
- **In-process backend:** now uses `search_until` too, so the base is taken atomically with the matches.
- **Tests:**
  - `scrolled_rows_are_counted_past_the_scrollback_cap` uses a terminal with a 50-row cap fed scroll regions, reverse index, `2J`, `3J` and bursts in 16-byte pieces. The count must equal an uncapped terminal's history.
  - `anchors_are_stable_once_scrollback_is_full` uses a real session with 6000 lines then 300 more. `line + base` of the same text is unchanged.
- **Known limits (documented on `advance_counted`):**
  - Rows pushed on the alternate screen, or in the piece that switches screens, are not counted.
  - A resize is not counted, since reflow moves rows anyway.
  - A burst of more rows than the history inside one piece counts as history + screen. That happens with a synchronized update holding many screens, or many `CSI n S` in 4 KiB.
  - The `u32` wraps after 4 G rows: the anchor jumps once and the find bar re-selects.
- **Other notes:**
  - Session handoff does not carry the counter. After a takeover it restarts at the history size, so an open find bar may re-select once.
  - The approach relies on alacritty 0.26 keeping row buffers in place. The tests above will catch a change on upgrade.

## 5. Usage: Keychain, proxies, login PATH
- **Exit codes:** `security` exits with the low byte of the OSStatus.
  - 44 (`errSecItemNotFound`) → "no credentials".
  - 128 (user cancel), 51 (auth failed / Deny) and 36 (interaction not allowed) → "keychain access denied".
  - Any other non-zero exit → "keychain error". It used to be "no credentials".
- **Service:**
  - A Claude "keychain access denied" sets `Slot.paused`. The account is not fetched again on its own.
  - `refresh` / `refresh_all` (the Accounts screen's Refresh button) clear the pause and ask once more.
  - A "keychain timeout" now waits the full poll interval, as 401/429 do.
- **App text:** `reason_text` maps the new reason to "keychain access denied: Refresh to ask again" (1 line in `quota.rs`).
- **curl and proxies:**
  - The new `ProxyEnv` passes through only `HTTPS_PROXY`, `https_proxy`, `NO_PROXY` and `no_proxy`, read from the app's environment when the fetcher is built.
  - It never passes `ALL_PROXY`, `HTTP_PROXY`, `CURL_HOME`, `SSL_*` or anything else.
  - `-q` still keeps `~/.curlrc` out, and the token still goes only through stdin.
  - `Debug` prints the variable names only, because a proxy URL may contain a password.
  - `ClaudeFetcher` gained a public `proxy_env` field (`Default` reads the environment).
- **Login PATH:**
  - `ShellEnvSource::probe_user_path` no longer caches a failed probe. It used to keep `None` for the whole run.
  - `quota.rs` `LazyFetcher` keeps its `LiveFetcher` only once the PATH was read. Until then each fetch probes again and uses a one-off fetcher with an empty PATH.
  - Not done: mapping Codex exit 127 to "codex unavailable". It would need the exit status plumbed through `ChildGuard`. With the retry fixed, the root cause is gone.
- **Tests (all with fakes):**
  - `keychain_denial_is_not_missing_credentials`
  - `curl_gets_only_the_https_proxy_variables`: a fake curl dumps `env`.
  - `keychain_denial_pauses_until_a_manual_refresh`
  - `keychain_timeout_waits_the_full_interval`
  - an added assertion in `wiring.rs::shells_get_shim_env_only_after_install`

## 6. Notify
- `OsascriptNotifier` runs `/usr/bin/osascript` (`notifier::OSASCRIPT`) through the new `notifier::command`. Test: `runs_the_system_osascript_by_path`.
- **Script Editor on click: documented, not fixed.**
  - macOS attributes a `display notification` banner to the process that ran the script. A click therefore opens Script Editor.
  - Using a different AppleScript call does not change that.
  - Avoiding it needs the UserNotifications framework from 22nd's own signed bundle, which is not cheap here.
- Not done: a status-line notice on the first delivery failure. It would be app work.

## 7. Git runner
- **New `cmd::run_capture(cwd, args, timeout, max_stdout)`:**
  - git runs as the leader of its own process group.
  - On timeout, or when stdout passes the cap, the whole group gets SIGKILL while git is still unreaped.
  - A git that exited on its own never has its group signalled, so fsmonitor or `gc --auto` helpers survive. That is the existing rule.
  - A grandchild holding the pipes delays the result by at most `READER_GRACE` (2 s).
  - stderr keeps 64 KiB and drains the rest.
- **Readers:**
  - `Drain` readers now poll every 50 ms with a stop flag.
  - `finish` waits for EOF until its deadline, then stops the thread and **joins** it. No reader thread outlives a call.
- **Callers:**
  - `run_with_timeout` is now a thin wrapper.
  - `diff.rs::capped` (via `capped_within`) uses `run_capture`.
  - Kept behaviour: a timeout reads "timed out", exit status 0 or 1 is accepted, and truncation drops the partial last line.
- **Tests:**
  - `capped_kills_the_group_and_survives_held_pipes`: a hung alias's child is killed, and a held stdout still returns "hi" in under 3.5 s.
  - `capped_truncates_large_output`: `yes` is cut at a line end, under 3 s.
  - `cmd::tests::a_held_pipe_does_not_leak_its_reader`: `finish` returns, after joining, within 600 ms while the write end is held.
  - The existing `tests/timeout.rs` tests pass unchanged.

## App edits (crates/app; another agent is on the launcher)
- `diff_view.rs`: test helper env (item 2), 4 lines.
- `quota.rs`: one `reason_text` line and the `LazyFetcher::fetch` body (item 5, about 12 lines).
- `wiring.rs`: the `probe_user_path` body (about 6 lines), one doc line, and 2 test lines (item 5).
- No launcher files were touched.

## Verification
- `cargo fmt --all -- --check`: clean.
- `cargo clippy --workspace --all-targets -- -D warnings`: clean.
- `CARGO_INCREMENTAL=0 cargo test --workspace`: **971 passed, 0 failed, 6 ignored** (64 test binaries; the review baseline was 890 passed).
- Tests use temp dirs, fakes and their own children only. Nothing under the real home or app data is touched, and only processes the tests started are killed. The git test `HOME` is under `target/tmp` or `$TMPDIR`.
