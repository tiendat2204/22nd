# m5-notify report

Branch m5-notify, worktree /Users/admin/WebstormProjects/22nd-m5-notify. New crate `crates/notify` (`twenty2nd-notify`), added to workspace members. crates/app untouched. Deps: proto, serde, serde_json (+tempfile dev).

## Public API
- `NotifyConfig {notifications_enabled, notify_claude, notify_codex, keep_awake}` (all default true), `kind_enabled(kind)`, `load(root)` / `save(root)` -> `<root>/notify.json` (root = proto `Paths::root`; no existing settings struct existed, so own file; partial/corrupt file -> defaults).
- `Policy::new(cfg)`; `observe(now: Instant, Event, Context) -> Vec<Notification>`; `poll(now, ctx)`; `next_deadline() -> Option<Instant>`; `focus_worktree(&str)`; `forget(SessionId)`; `unread_count(wt)`, `has_unread(wt)`; pub `config` field (mutate on settings change).
- `Event::State{session, worktree, label, kind: Option<AgentKind>, state: AgentState}` and `Event::Bell{session, worktree, label, kind}`. `Context{focused_session, window_focused}`. `Notification{session, worktree, title, body, reason: Waiting|Done|Bell}`.
- Rules: RUN->WAIT notifies only after WAIT held 1.5 s (flap back to RUN cancels) and the RUN lasted >=1.5 s; RUN->NoAgent notifies immediately if RUN >=1.5 s; bell notifies (agent sessions only); 10 s per-session debounce; suppressed when window focused and session focused; per-kind and master switches; non-agent sessions never notify.
- `Notifier` trait; `OsascriptNotifier` (`osascript -e`, no shell, text sanitized to 80 chars with control chars stripped, quotes/backslashes escaped); `FakeNotifier` (records in `sent`); helpers `notifier::{sanitize, escape_applescript, script}`.
- `KeepAwake<B: PowerBackend>`: `new(backend, enabled)`, `set_running(session, bool)`, `set_enabled`, `is_held`; releases on drop. `IoKitBackend` (macOS, minimal FFI to IOKit/CoreFoundation, "PreventUserIdleSystemSleep").

## App wiring (not done)
- Where the app already receives session status (`SessionInfo.status: AgentStatus{agent,state,attention}`): on each status change call `policy.observe(Instant::now(), Event::State{..}, ctx)` and `keep_awake.set_running(id, state==Running)`; for a rising edge of `attention` send `Event::Bell`. Send results to `OsascriptNotifier.notify`.
- Build `Context` from the selected session and window focus state at call time.
- After observing, if `policy.next_deadline()` is Some, schedule a one-shot timer (gpui) to call `poll`; no threads needed.
- On selecting/focusing a worktree call `focus_worktree`; use `has_unread` for the sidebar badge. On session close call `forget` and `set_running(id,false)`. On settings change update `policy.config` and `keep_awake.set_enabled(cfg.keep_awake)`.
- Run osascript off the UI thread (it blocks for ~100 ms).

## Tests
21 passed, 1 ignored (real IOKit assertion smoke test: `cargo test -p twenty2nd-notify -- --ignored`). Clippy workspace with -D warnings clean, fmt applied. Tests post no real notifications and use temp dirs.

## Unverified
- Real osascript delivery was not exercised (macOS may need notification permission for Script Editor/osascript). Docs/spec files named in the task were not present in the worktree, so design rules were inferred from code.
- Full workspace test not run.

## Fix round 1
- Pending WAIT is kept (not lost) when debounced or focus-suppressed; dropped only when the session leaves WAIT, the kind/master switch is off, or it fires. API change: `next_deadline(ctx)` now takes a `Context` (focus-held waits have no deadline); the app must also call `poll(now, ctx)` on every focus change.
- Debounce is per (session, group): Waiting+Bell share "needs input", Done is separate (Done no longer eaten by a Waiting). Deferred Done/Bell are dropped, not queued.
- Unread keyed by worktree at fire time; worktree change removes the stale entry; `forget` clears under every key.
- Shell (kind None) bell stays silent by design, documented and tested.
- Notifier: strips Cf/format chars (bidi, zero-width, BOM, U+2028/9, tags); truncation never leaves a combining mark/variation selector dangling or split; osascript spawned with a 5 s kill timeout; doc says deliver off the UI thread.
- KeepAwake: acquire failure logged once via eprintln, retried on next state change (tested).
- Config: per-field parsing with default fallback; corrupt file moved to `notify.json.corrupt-<ts>` on next save; unique tmp (pid+counter), fsync, rename, tmp removed on failure.
- Tests: 33 pass, 1 ignored; clippy -D warnings and fmt clean (notify crate).
