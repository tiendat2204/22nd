# M5 usage report: crate `twenty2nd-usage`

Status: DONE. Branch `m5-usage` (worktree `/Users/admin/WebstormProjects/22nd-m5-usage`), commit `f014564 feat(usage): Claude/Codex quota per account (twenty2nd-usage)`, not pushed.
Changes: new `crates/usage/**`; root `Cargo.toml` members += `crates/usage`; `Cargo.lock` gains only the crate entry. Deps: `twenty2nd-accounts`, `serde`, `serde_json` (dev `tempfile`); no new third-party crates (SHA-256, RFC 3339 parsing and the zeroizing buffer are std-only).

Verification: RED seen first (tests did not compile against an empty crate), then GREEN. `cargo fmt --all --check` clean; `cargo clippy --workspace --all-targets -- -D warnings` clean; `cargo test -p twenty2nd-usage` x3: 36 passed, 0 failed each run (unit 6, parse 9, claude 8, codex 5, service 8). Tests use fake `security`/`curl`/`codex` scripts only; no real Keychain, endpoint, `codex`, `~/.claude`, `~/.codex` or real data root. The real fetch was never run on this machine.

## Where the protocol details come from
Research doc §1.2, cross-checked against the installed Orca bundle (`/Applications/Orca.app/.../app.asar`, read-only):
- Claude: `GET https://api.anthropic.com/api/oauth/usage`, headers `Authorization: Bearer <token>`, `anthropic-beta: oauth-2025-04-20`, `User-Agent: claude-code/2.1.0`. Window = `{utilization | used_percentage, resets_at}` (`resets_at` epoch s/ms or ISO string). `five_hour` → `5h`, `seven_day` → `week`, `limits[]` entries with `kind == "weekly_scoped"`, numeric `percent` and `scope.model.display_name` → a window labelled with that name (e.g. `Fable`).
- Keychain item: Claude Code JSON `{"claudeAiOauth":{"accessToken":...}}`; service `Claude Code-credentials` (default login) or `Claude Code-credentials-<first 8 hex of sha256(CLAUDE_CONFIG_DIR as given)>`.
- Codex: `codex -c approval_policy=never -c features.plugins=false app-server`, JSON-RPC `initialize` (id 1) → `initialized` → `account/rateLimits/read` (id 2, params `{}`); result `rateLimits.primary/secondary = {usedPercent, windowDurationMins, resetsAt (epoch s)}`; timeouts 30 s init / 10 s read.

## Secret handling (spec "Quota Claude" exception)
- `/usr/bin/security find-generic-password -s <service> -w` (absolute path, env cleared except PATH=/usr/bin:/bin, HOME, USER, LOGNAME; stderr discarded). Stdout goes into a fixed-capacity `SecretBuf` (never reallocates, volatile-zeroed on drop, no Debug). Only `claudeAiOauth.accessToken` is copied out by a byte scanner (no `String`/`serde_json::Value` of the item); escaped/odd tokens are refused.
- Headers built in another `SecretBuf`, written to `/usr/bin/curl -q --silent --proto =https --max-time N --max-filesize 1MiB -H @- --write-out '\n%{http_code}' <USAGE_URL>` stdin. `-q` ignores `~/.curlrc`; no `-L`; env cleared (note: no proxy env is passed). `USAGE_URL` is a constant, not configurable.
- Errors are fixed phrases only: `no credentials`, `keychain unavailable`, `keychain timeout`, `network error`, `unauthorized`, `rate limited`, `http 4xx|500|502|503|504|error`, `malformed response`; Codex: `codex unavailable`, `codex exited`, `codex timeout`, `codex error`, `malformed response`. The crate never logs.
- Redaction tests assert the fake token/refresh token never appear in: report `Debug` (`{:?}`/`{:#?}`), Unknown reasons, `security`/`curl` argv, snapshot `Debug`, or any file under the temp data root, including a hostile curl that echoes its stdin to stdout and stderr, and HTTP 401/403/429/500 bodies that contain the token.
- Codex never touches `auth.json`; it runs via the 22nd `codex` shim with `TWENTY2ND_CODEX_ACCOUNT=<id|system>` and `CODEX_HOME` removed (the shim sets it for accounts).

## API for UI wiring (`twenty2nd_usage`)
Types (re-exported at crate root, `Tool`/`AccountId` re-exported from accounts):
- `enum AccountRef { System, Account(AccountId) }`; `struct UsageTarget { tool: Tool, account: AccountRef }`.
- `struct Window { label: String /* "5h" | "week" | "month" | "<n>d"/"<n>h" | model name e.g. "Fable" */, used_pct: u8 /* 0..=100 */, resets_at: Option<SystemTime> }`; consts `LABEL_5H = "5h"`, `LABEL_WEEK = "week"`.
- `enum UsageStatus { Ok, Unknown(String), Disabled }`.
- `struct UsageReport { tool, account, windows: Vec<Window> /* empty unless Ok */, fetched_at: SystemTime, status }`; helpers `ok/unknown/disabled(&target, ..)`, `target()`, `window(label) -> Option<&Window>`.

Service (`twenty2nd_usage::service`, also at root):
```rust
let fetcher = Arc::new(LiveFetcher::new(Layout::new(data_root.clone()), login_shell_path));
let usage = UsageService::start(data_root, fetcher, ServiceConfig::default());
usage.set_on_update(move || ctx.request_repaint());       // called on the service thread
usage.set_targets(vec![UsageTarget { tool: Tool::Claude, account: AccountRef::System }, ...]);
for e in usage.snapshot() { /* e.target, e.latest: Option<UsageReport>, e.last_ok: Option<UsageReport> */ }
usage.entry(&target) -> Option<UsageEntry>;
usage.refresh(&target); usage.refresh_all();             // min 60 s apart; ignored while backing off
usage.settings() -> UsageSettings { enabled, claude_keychain };
usage.set_enabled(bool)?; usage.set_claude_keychain(bool)?; // persisted first, then applied
usage.shutdown();                                         // also on Drop; does not join
```
- `ServiceConfig { poll_interval: 15 min, retry_min: 60 s, min_spacing: 60 s }` (defaults; changed in fix round 1). Ok → next poll after `poll_interval`; Unknown → `retry_min * 2^n` capped at the interval; Claude `rate limited`/`unauthorized` → full interval.
- One worker thread, one fetch at a time, lock never held during a fetch: `snapshot()` is cheap and safe to call every frame.
- `latest == None` → not fetched yet; `Some(Disabled)` while the master switch is off (all) or `claude_keychain` is off (Claude targets); `Some(Unknown)` → show "—" and optionally `last_ok` with its age.
- Settings file: `<data_root>/usage/settings.json` = `{"enabled": bool, "claude_keychain": bool}` (missing → true/true; unreadable/corrupt → false/false, fail closed; atomic write).
- Lower level: `claude::ClaudeFetcher::{default(), fetch(&AccountRef, Option<&str>, &FetchControl)}`, `claude::claude_config_dir`, `claude::keychain_service(Option<&str>)`, `claude::parse_claude_usage`, `claude::USAGE_URL`; `codex::CodexFetcher::{new(shim, path_env), fetch(&AccountRef, &FetchControl)}`, `codex::parse_codex_rate_limits`, `codex::APP_SERVER_ARGS`; `time::parse_timestamp`.

Wiring hints: targets = `System` + each registered account per tool (skip accounts known signed out); pass the same login-shell `PATH` used for `AccountsHome::status`; the Claude config dir for an account is `Layout::account_dir(Tool::Claude, id)` verbatim (the fetcher does this).

## Caveats
- Claude endpoint is undocumented; any change → `Unknown("malformed response")`, never a panic.
- First Keychain read per account may show a macOS "allow access" prompt (keychain timeout is 60 s).
- Codex timeout: if the real `codex` spawned grandchildren that keep stdout open, the reader thread lingers until they exit (the fetch itself returns on time).
- curl gets no proxy env; behind a mandatory proxy the Claude fetch reads `network error`.

## Fix round 1 (security review)
Commit `80e95cf fix(usage): security review round 1` on `m5-usage`. Tests were written first (RED: compile failures against the old API), then GREEN. fmt and workspace clippy `-D warnings` are clean. `cargo test -p twenty2nd-usage` x3: 48 passed, 0 failed each run. New dependency line: `libc = "0.2"`, which was already in the workspace (agent/client/daemon) and adds no new package to Cargo.lock. It is used for process groups, `waitid` and `poll`.

1. **Settings fail closed.** A missing `settings.json` gives the defaults (both on). An unreadable file, corrupt JSON, a missing field or an unknown field gives both switches off (`UsageSettings::CLOSED`). The file is left as it is until the user changes a switch; then both values are written. Tests: `missing_settings_give_defaults`, `corrupt_or_unreadable_settings_fail_closed_and_are_kept`.
2. **Re-check and abort.** `FetchControl` (exported) holds a cancel `AtomicBool` and a gate. The service's gate takes the lock and checks `settings.allows(tool)` (and not shut down). It runs before `security` and again before `curl`. `set_enabled(false)`, `set_claude_keychain(false)` and `shutdown()` set the cancel flag of the fetch in flight, under the lock. `proc::run` and the Codex wait loop check the flag every 10-50 ms and kill the child. A stopped fetch returns `Disabled`. It is stored as neither a result nor a failure. Tests: `cancelled_before_start_never_reads_the_keychain`, `gate_is_rechecked_before_the_http_call`, `cancel_kills_and_reaps_a_running_security`, `switching_off_kills_an_in_flight_keychain_read` (service + a fake `security` that sleeps), `cancel_stops_a_running_app_server`.
   **API change:** `Fetcher::fetch(&self, &UsageTarget, &FetchControl)`.
3. **Service name = the shim's string.** New `claude::claude_config_dir(root, id)` builds `format!("{}/accounts/claude/{}", root.to_string_lossy(), id)`, the same way the shim builds `dir=$root/accounts/claude/$id`. A root with a trailing slash therefore gives `//`, exactly as the shim exports it. `keychain_service` now takes `Option<&str>`, and `LiveFetcher` uses this function. Test `keychain_service_matches_the_shim_with_trailing_slash_root` runs the real shim with a fake `claude` that prints `CLAUDE_CONFIG_DIR`, and checks that the fake `security` was asked for `keychain_service(that string)`. Note: Claude Code 2.1.331 computes `"Claude Code" + "-credentials" + "-" + sha256(configDir).hex[..8]`. It NFC-normalises only the `CLAUDE_SECURESTORAGE_CONFIG_DIR` override, which does not matter for ASCII data roots.
4. **Every child is killed and reaped.** `proc::ChildGuard` owns each child. On drop (early return, `?` or panic) it kills the process group, then reaps. `proc::run` returns only through the guard.
5. **Process groups (security, curl and codex).** `process_group(0)` is set at spawn. Exit is detected with `waitid(P_PID, WEXITED|WNOHANG|WNOWAIT)`, which does not reap. On finish, timeout or cancel, the code sends `kill(-pgid, SIGKILL)` while the leader is still unreaped, then calls `wait()`. The group is never signalled after reaping. Readers are `PolledReader`s: they `poll()` every 100 ms and report EOF once the guard has dropped, so a grandchild that escapes and keeps the pipe open cannot pin a thread. Tests: `timeout_kills_the_whole_process_group` (curl), `timeout_kills_the_group_and_does_not_hang_on_inherited_stdout` (codex). Both check with `ps` that the leader (no zombie) and the grandchild are gone.
6. **Refresh cannot bypass backoff.** `ServiceConfig.min_spacing` (renamed from `refresh_min_spacing`, default 60 s) is a hard floor between any two fetches of a target. `retry_min` is now 60 s. `refresh()` / `refresh_all()` are ignored, and the state is unchanged, while a target is backing off (failures > 0 and next due in the future), e.g. after a Claude 429, which waits the full poll interval. Switching a tool back on keeps each target's schedule and backoff (no burst of requests). Tests: `refresh_is_ignored_while_backing_off_after_429`, `refresh_respects_min_spacing`.
7. **Why `security` gets no `-a`.** Documented on `ClaudeFetcher::read_token`. I read the installed Claude Code 2.1.331 binary (read-only, strings only). It reads and writes its item with `security find-generic-password -a "<account>" -w -s "<service>"`. Here `<account>` is `process.env.USER || os.userInfo().username`, replaced by `claude-code-user` if it does not match `^[A-Za-z0-9._-]+$`. Since the service name already identifies the item, passing a guessed `-a` could only make the lookup miss (for example, the app running with a different `USER`). Behaviour is unchanged. Also seen there: Claude Code can move some credential sections into encrypted `"<service>-overflow-<slot>"` items. If `claudeAiOauth.accessToken` is ever moved out of the main item, 22nd reports `Unknown("no credentials")` and never tries to decrypt.
8. **Note for the UI track (Keychain prompt).** Claude Code itself runs `security` by name through `PATH` (that is `/usr/bin/security`) to create and read its credentials item. So the item was made by `/usr/bin/security`, its access list should already trust it, and 22nd's `/usr/bin/security` read should normally not prompt. I did not read any real Keychain item to confirm this. If macOS does show a prompt naming `security`, the user should click **Allow** (this one time), **not "Always Allow"**. "Always Allow" would let any process that runs `/usr/bin/security` read the token without asking. The Accounts screen should say this next to the Claude quota switch, and should show "keychain timeout" (60 s) as "approval needed or denied", with the switch to turn Claude quota off.
