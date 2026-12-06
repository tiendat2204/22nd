# Find (Cmd+F) deferred edge cases: audit

Code read: branch ui-refresh-p3 (/Users/admin/WebstormProjects/22nd-p3), crates/app/src/find_bar.rs,
crates/client/src/{in_process,daemon,backend}.rs, crates/daemon/src/conn.rs, crates/proto/src/{msg,diff}.rs.
Read-only; nothing built or run. Findings below come from reading the code, so each "STILL OPEN" repro is
derived, not observed.

Sources: docs/handoff/sdd/m5/progress.md lines 23-26 (Codex round groups+find) and 30 (Codex find, deferred);
f7b2eeb only added the line-30 note. Fix commits: 4df6ff6 (find bar follows scrolled-rows counter),
8e2d6d0 (find bar follows pane focus), 6fab5ff (async daemon search, anchors).

## Summary: 2 FIXED, 1 partly fixed (residual open), 2 STILL OPEN

| # | Item | Status |
|---|------|--------|
| A | Inactive group's find field keeps egui focus after group switch | FIXED |
| B | Highlights drift while scrolled back, in-process | FIXED |
| C | Highlights drift while scrolled back, daemon mode (Codex "#2": off-screen match, identical rows) | STILL OPEN (heuristic only) |
| D | In-process one-row shift, output between last tracker update and Enter | STILL OPEN |
| E | Daemon `ScrollTo` uses a live-relative line that output can make stale | STILL OPEN (same root as C, minor) |

## A. Inactive group's find field keeps egui focus: FIXED
- 8e2d6d0 "find bar follows pane focus". find_bar.rs `show()`: `if !focused { if field.has_focus() { field.surrender_focus(); } }`
  (around line 570); `track_focus()` (around line 340) sets `restore_field` when the pane loses the keyboard or was
  not drawn for more than one pass (`pass > last_pass + 1`) and gives the field back on return.
- A hidden group is not drawn at all, so egui itself drops focus for an id missing from `used_ids`
  (egui 0.38 memory/mod.rs:660-662). `track_focus` restores it on return.
- Tests: `a_pane_that_loses_the_keyboard_lets_go_of_the_field_and_gets_it_back` (find_bar.rs:1093),
  `a_pane_that_was_not_drawn_meanwhile_also_gets_the_field_back` (:1120). They model "not drawn" with empty
  frames, not a real group switch through the app shell. Optional: one app-level test that switches groups.

## B. Drift while scrolled back, in-process: FIXED
- 4df6ff6. `Backend::scrolled_rows` (in_process.rs:286) returns the rows ever scrolled into history, which
  keeps growing at the scrollback cap. `track_output()` (find_bar.rs ~388) rebases hits by the delta and
  bumps `output_rev` to force a re-search; `apply()` anchors the selection on `line + history`.
- Tests: `output_while_scrolled_back_rebases_the_hits_and_searches_again` (:1181),
  `highlights_stay_on_their_text_at_the_scrollback_cap` (:1795, unix, real session).

## C. Drift while scrolled back, daemon mode: STILL OPEN
Where: the daemon mirror backend returns `scrolled_rows() == None` (backend.rs:69 default; daemon.rs has no
override), so `track_output` falls to the heuristic branch (find_bar.rs ~395-410). It detects output only as
(1) a rise of `display_offset` or (2) a change of `view_hash(screen)`, and only when `quiet`
(no user input in the last 3 frames).
Why a gap remains: the daemon sends a screen frame only when the mirrored `Screen` changed
(`if base == Some(&screen) { return true; }`, daemon/src/conn.rs:~396). `Screen` carries the viewport
only, so output that leaves the viewport cells identical sends no frame at all.
Repro (daemon mode):
1. Run `yes foo | head -50` style output so history exists; or print "AAA" 200 times.
2. Scroll back (e.g. Shift+PageUp) into a region of identical rows (all "AAA").
3. Cmd+F, search "BBB" (or any text not currently shown). No match yet.
4. In another way, make the program print "BBB" (it lands off-screen below, in history/live rows).
5. Expected: counter updates to 1 match after the debounce. Actual: stays "0 results"; no mirror update,
   no output_rev bump, no re-search.
Also affected: output arriving within 3 frames of any user input is ignored by the `quiet` gate and never
retried unless the view changes again; at the scrollback cap with identical rows the offset also stops
growing, so same blind spot.

Smallest fix (needs a protocol change): mirror the "rows ever scrolled" counter.
- proto: add `scrolled: u32` (mod 2^32, same value as `Matches.history`) to `ScreenUpdate` (proto/src/diff.rs:32),
  appended last; daemon compares `(screen, scrolled)` instead of `screen` in conn.rs so a counter-only change
  still emits a frame (a frame with no row changes is cheap). Alternative: append `DaemonMsg::Scrolled { session, rows }`
  sent only on change; a field is simpler because it arrives atomically with the viewport.
- client/daemon.rs: store it per mirrored session, return `Some(n)` from the daemon backend's `scrolled_rows`.
  `track_output` then takes the exact branch it already uses for in-process (rebase + output_rev), the
  heuristic branch can stay as the fallback for a daemon that does not send it.
- Protocol bump: yes, PROTOCOL_VERSION 5 -> 6 (and `wire_layout_is_pinned` golden bytes, proto/tests/proto.rs:296).
  HANDOFF_VERSION unchanged (`ScreenUpdate`/`Screen` are not reachable from `HandoffMsg`).
- N-1 compatibility: this is how bumps 2-5 worked (msg.rs docs lines 8-26). A new app meets the previous
  release's daemon, which rejects `Hello` on version mismatch; the app launches `22nd-daemon --takeover`, which
  speaks only Hello/Takeover (variants 0/1) plus the handoff, and sessions survive. Covered by
  `upgrade_across_protocol_versions_keeps_sessions` (daemon/tests/handoff.rs). No special compat code is needed
  as long as variants 0/1 and `Welcome`/`Error` indices stay put. Precedent for avoiding a bump:
  `Matches.history` changed meaning (scrollback size -> rows ever scrolled) without a type change.
- Zero-protocol fallback: while scrolled back with a non-empty query and an idle bar, re-search every ~1 s in
  daemon mode and treat a changed `history` in the answer as output (rebase + apply). No wire change, but
  a periodic 5000-row search per visible bar costs CPU and lags up to 1 s. Not recommended unless a bump is refused.

Tests that prove it:
- Daemon (crates/daemon/tests/client.rs or a new one, unix): spawn `sh -c 'cat'`, attach through `DaemonLink`/client
  backend, feed identical rows, `scroll` back, snapshot `scrolled_rows()`, write more lines, assert the counter
  rose with the viewport cells unchanged and that a frame was sent (`daemon/tests/daemon.rs` style raw client:
  assert a `Screen` message arrives with a larger `scrolled`). Plus proto round-trip + updated golden bytes.
- App unit (find_bar.rs test module): make `Probe::scrolled_rows` return `Some` through the daemon path is not needed;
  extend the rig with a daemon-like probe whose `scrolled_rows` rises while the screen is byte-identical, query
  "BBB", assert a re-search happens and the new hit appears (mirror of the test at :1181 without `set_offset`).

## D. In-process one-row shift on Enter: STILL OPEN
Where: find_bar.rs `update()`: keys are consumed and `navigate()` runs (about line 469) BEFORE `track_output()`
(about line 473) in the same frame. `last_scrolled` is only advanced inside `track_output`.
Two mechanisms, same root:
1. Fresh search on Enter (`navigate` -> `begin_search` -> `search_start` -> `poll`): in-process `search_until`
   returns matches relative to the live screen with `history = base` sampled at that instant (in_process.rs:290-302).
   `last_scrolled` still holds the older sample N, so the next `track_output` sees `now - N = k > 0` and calls
   `rebase(k)`, shifting the fresh matches up k rows although they already include those k rows. Result: highlight
   one (or k) rows too high after the search, until a later re-search.
2. Step path (Enter with unchanged query, `step()` + `scroll_to_current`): the stored lines have not yet been
   rebased by rows that landed since the last frame, so `scroll_to(line)` lands k rows off.
Repro (in-process):
1. In a tab with a busy program (e.g. `yes | head -100000` with a short sleep, or a build log), Cmd+F, type a
   query that matches an old line, wait for the first result.
2. While output is still streaming, press Enter (next) repeatedly, or edit the query and press Enter immediately
   so the search runs from the key press instead of the debounce.
3. Expected: the selected match is the highlighted row. Actual: highlight (and the scroll target) sits k rows
   off, where k = rows scrolled since the last frame's tracker run (1 row at modest speed). It self-heals at
   the next re-search (output_rev bump needs offset > 0, so a live-following view may stay shifted).
Smallest fix (find_bar.rs only, no protocol change):
- In `update()`, call `track_output(...)` before the key-driven `navigate()` (fixes mechanism 2).
- When a search result is applied (`poll` Ready branch / in-process immediate answer), set
  `self.last_scrolled = Some(result.history)` for backends that report `scrolled_rows` (history is the same
  counter mod 2^32), so the next tracker run rebases only by rows that landed after the search sampled
  (fixes mechanism 1). Equivalent: rebase by `scrolled_now.wrapping_sub(result.history)` inside `apply`.
- Same race exists in the debounce path between `track_output` and `search_start` in one frame (the reader thread
  runs concurrently); the `last_scrolled = history` rule covers it too.
Test (in-process, deterministic, find_bar.rs rig): use `Probe` with `history` atomic. Type "foo" (hit at line -5),
settle. Then `probe.history.store(history + 1)` and set scrollback to `hit(-6)` with NO frame in between, press Enter
with a changed query (and a second variant with unchanged query), then run a frame and assert
`matches()[0].line == -6` (not -7) and `scrolled_to` got -6. Also a real-session test in the style of
:1795 (unix) feeding rows during an Enter press.
Daemon mode: the search answer's `history` is sampled by the daemon at search time; mechanism 1 does not apply
the same way (no local counter). The heuristics in C govern it; after fix C the same `last_scrolled = history` rule
applies.

## E. Daemon ScrollTo with stale line: STILL OPEN (minor)
`DaemonLink::scroll_to` (client/daemon.rs:~935) sends `ScrollTo { line }` where `line` is live-relative as of
the last search/rebase; the daemon applies it against its current state, so output in flight shifts the target.
Fix after C: the client knows `scrolled_rows` then, and can send `line - (now - history)` rebased; or (a protocol
change in the same bump) send an absolute `line + history` and let the daemon convert. Do it in the same 5 -> 6
bump if C is done. Test: daemon/tests/search.rs `scroll_to_moves_the_viewport_to_a_history_line` plus a variant
that writes rows between the search and the ScrollTo.

## Other deferred, not in the asked list
- HANDOFF.md item 4: "find accent matching is one-sided" (fold in find_bar.rs `fold()` NFD-folds both query and
  text, so look in term/src/search.rs for the asymmetry). Not investigated here: UNCLEAR.

## Recommended order
1. D (small, find_bar.rs only, no protocol change).
2. C + E together in one protocol 6 bump, with the daemon, proto and client tests above.
