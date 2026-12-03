# M5 find (branch m5-find, worktree 22nd-m5-find)

## What
- `crates/app/src/find_bar.rs` (new): FindBar state, bar UI, debounced search, `spans()` highlight geometry, `search_screen()` fallback, 16 tests.
- `terminal_view.rs`: owns `Option<FindBar>`; Cmd+F opens/refocuses, bar drawn top-right of the pane, match highlights (token `COLOR_WAITING`: tint for all, solid + BG glyphs for current), terminal input gated while the field has the keys.
- `client` `Backend` trait: new default methods `search()` (None = cannot see scrollback) and `scroll_to()`; `InProcessBackend` forwards to `Session`. No daemon protocol change. In daemon (mirrored) mode search falls back to the visible mirrored screen only (no scrollback; scroll_to no-op).
- No edits to workspace_view.rs / shortcuts.rs: Cmd+F/G are not app Commands, so TerminalView consumes them itself (no clash).
- app dev-dependency `egui = "0.38"` (already in lockfile) so tests can include the gallery's software rasteriser.

## Behaviour
- Cmd+F opens + focuses field; Cmd+F again refocuses. Esc (field focused) closes and returns keys to PTY. Enter/Cmd+G next, Shift+Enter/Cmd+Shift+G prev, wrap-around. Clicking the terminal gives it the keys while the bar stays open.
- Counter: "3/41", "0 results", "1000+" (capped), empty for empty query. Initial current match = nearest the live screen.
- Search debounced 150 ms (egui input time) on query/case change and on screen change (hash of visible cells + offset) while open; `request_repaint_after` only while pending. Re-search due to output keeps the match position (counted from newest) and never scrolls; scrolling only on query change, next/prev, toggle.
- Typing/Paste/IME in the field never reach the PTY (tests incl. Preedit/Commit "ệ").

## Tests (all green): 234 app + 29 term etc; clippy -D warnings clean; fmt clean.
cmd_f opens+focuses, typing/keys/paste not written, IME, counter forms/follows query, next/prev wrap (Enter, Shift+Enter, Cmd+G, Cmd+Shift+G), case toggle, Esc closes then typing reaches PTY, debounce + no re-search while idle + re-search on output, scroll_to on navigation (scrollback from probe backend), fallback search incl. NFC/NFD, spans geometry (scrolled grid, wrap), painted highlight rects.
Screenshots: `FIND_SCREENSHOT_DIR=<dir> cargo test -p twenty2nd find_bar::tests::screenshots` -> `.superpowers/sdd/m5/find-screens/find-{matches,next,no-results}.png`.

## Known limitations
- Daemon mode: visible-screen search only (needs a protocol op for scrollback).
- Search runs on the UI thread (Session::search spec: <500 ms for 5000 lines); output-triggered re-search every >=150 ms while open and output streams.
- The field's blinking block cursor (design-system `field`) repaints ~every 530 ms while focused; no repaint otherwise.
- Clicking the bar in an unfocused pane does not focus that pane (needs a hook in workspace_view).

## Fix round 1
Merged m4 (clean). Workspace: fmt, clippy -D warnings, `cargo test --workspace` all green (incl. daemon handoff and `upgrade_across_protocol_versions_keeps_sessions`).

- **A. Daemon scrollback search.** PROTOCOL_VERSION 4 -> 5, wire pinned in `proto/tests/proto.rs`. Appended `ClientMsg::Search{req,session,query,case_sensitive}` (12), `ClientMsg::ScrollTo{session,line}` (13), `DaemonMsg::Matches{req,session,matches,history}` (10). `Match` is now serde. HANDOFF_VERSION stays 3. Daemon runs each search on a short-lived `22nd-search` thread (chunked `Session::search`), so tick loop and other sessions are not stalled; takeover waits for it via `unwrap_entry`. Query is redacted in `Debug`. Client keeps only the newest search per session; stale request ids and a lost connection end the wait. `Backend` API replaced: `search_start() -> Option<ticket>`, `search_poll() -> Pending|Ready|Lost`, `scroll_to() -> bool` (in-process answers synchronously; `DaemonClient`/`ScopedLink`/`DaemonLink` forward). Find bar shows "…" until the reply. No separate protocol-4 path: a v4 daemon is replaced through the existing takeover on connect, so it never talks to a v5 app.
- **B/E.** Fingerprint excludes `display_offset` for full-buffer search (scrolled-back view = unchanged; re-checked at the live screen); the offset counts only in the visible-only fallback. That fallback remains only for backends without `search_start` (test fakes); its counter gets a `*` suffix. `scroll_to_current` returns the backend's bool (in-process: whether display_offset changed).
- **C.** Real debounce: every query/screen change restarts the 150 ms quiet period; a search runs at most ~1 s (MAX_WAIT) after the first unsearched change. Test: 2.5 s of per-frame output gives 1-3 searches.
- **D.** Current match is anchored to `line + history` (history reported with each result); a refresh picks the match nearest that position. Test covers 5 lines of output and a first match falling off the scrollback.
- Tests: `daemon/tests/search.rs` (matches+history, unknown session error, ScrollTo moves viewport), client stale-reply test, find_bar tests for "…", `*`, max-wait, scroll-no-search, anchor drift.
- Limitations: while scrolled back, output arriving is not noticed until the view returns to the live screen (the mirror only shows the viewport); scrollback-limit truncation shifts the anchor approximately.

## Fix round 2
- **1. Bounded search threads.** `Registry::search_then`: one worker per session; a new Search bumps the session's generation, replaces the waiting one (dropped silently) and stops the running scan at its next chunk; the worker then runs the newest. Global cap `MAX_SEARCH_THREADS = 4`; over it the request gets `Error{req}` (client treats it as no matches). Tests: 50 rapid searches -> peak 1 thread, only request 49 answered; fifth concurrent session refused.
- **2. Takeover.** The scan asks before every chunk (256 rows) whether a freeze is draining, the generation moved or the session is gone, and drops its `Arc<Entry>` before answering; so `unwrap_entry` waits at most one chunk. Interrupted scans answer `Error{req}` ("interrupted by a daemon upgrade"). Test: freeze_all with a deliberately slow scan returns < 500 ms and the search answers `Interrupted`.
- **3. Consistent history.** New `Session::search_until(query, opts, cancelled) -> Option<(matches, history)>`: history is read under the same lock as the first chunk; later chunks are converted to it (end cursor and match lines shifted by history growth). Term tests: cancellation between chunks, history reported.
- **4.** No `Matches` when the session was removed during the scan (test: kill mid-scan, no frame).
- **5.** Client drops `searches[session]` on `Removed` (and `Killed`).
- **6.** `search_start` returns `None` when the send fails (doc updated); the find bar then falls back to the visible-screen search (`*` hint).
