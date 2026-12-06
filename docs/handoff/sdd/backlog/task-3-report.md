# Task 3 report: Find edge cases (find-audit.md items C, D, E)

Worktree /Users/admin/WebstormProjects/22nd-bl-t3, branch bl-t3, base 450d6ce. Not pushed or merged.

## Commits
- f6e4715 `find: no one-row shift when Enter follows output` (find_bar.rs only)
- 88a7d3c `proto: protocol 6, rows-scrolled count in screen updates, anchored ScrollTo`
- d917646 `find: track_output docs name the daemon mirror's count` (doc only)

## D. In-process one-row shift on Enter (FIXED)
Fix (crates/app/src/find_bar.rs):
- `update()` runs `track_output()` before `poll()`/`navigate()`, so Enter steps and scrolls with lines
  that already include the rows that landed since the last frame (mechanism 2).
- `apply(result, fresh, scrolled)`: when the backend reports `scrolled_rows`, the answer's lines move
  from the count they were found at (`result.history`) to the current count
  (`line += history - now`, signed), `history = now`, and `last_scrolled = now`. The next tracker run
  rebases only by rows that are new (mechanism 1). Same rule covers the debounce-path race and the
  daemon answer that is *ahead* of the mirrored screen.
- `track_output` uses a signed delta: a count that restarts lower (a takeover; the new daemon starts its
  count at its history size) shifts `history` (the anchor) rather than the lines, and re-searches.
  Before, `now - last` wrapped to ~2^32 and every hit was rebased to `i32::MIN`.
- The step path also gets the stable ScrollTo reference (below): `scroll_to(id, m.line, self.history)`.

Tests (find_bar.rs; `Probe` gained a mirrored `scrolled` and `count()`):
- `enter_right_after_output_does_not_shift_a_fresh_search`: RED (-7 vs -6), GREEN.
- `enter_right_after_output_scrolls_to_where_the_match_is_now`: RED (scroll aimed at -20 vs -21), GREEN.
- `a_search_answer_ahead_of_the_mirrored_screen_lines_up_with_it` (daemon-shaped): RED (-7 vs -5), GREEN.
- `a_counter_that_restarts_lower_leaves_the_hits_in_place`: RED (selection lost, "2/2" vs "1/2"), GREEN.
- `off_screen_output_while_scrolled_back_searches_again_by_the_counter`: passed from the start (the
  find_bar exact branch already re-searches once a counter is present); kept as the app-level
  regression for item C. C's RED is in the daemon/client layer below.

## C. Daemon mode: off-screen output while scrolled back (FIXED, ruling B1)
Fix:
- proto: `ScreenUpdate.scrolled: u32` appended as the last field (rows ever scrolled into history mod
  2^32, the base of `Matches::history`). `diff(prev, next, scrolled)`; `apply` leaves it to the caller.
- term: `Session::screen_counted() -> (Screen, u64)` takes the snapshot and the count under the one
  term lock the parser holds while it adds rows (unix and port/Windows; api_parity updated).
- daemon (conn.rs `Writer::send_screen` + new `Registry::screen_counted`): compares `(screen, scrolled)`
  with what was last sent, so a count-only change sends an update with no rows. No idle cost: nothing is
  sent unless output landed (the count changes only with output).
- client (daemon.rs): mirror is now `Mirror { screen, scrolled }`; `DaemonClient::scrolled_rows` and
  the `Backend` impl return it once the first update arrived. app/daemon_link.rs forwards it (scoped
  link checks the epoch). find_bar then takes its exact branch in daemon mode too.

Tests:
- daemon/tests/search.rs `a_screen_update_carries_a_scrolled_count_that_moved_alone` (scrollback 100,
  viewport at the top of identical "AAA" rows, 62 rows land below): RED ("no screen update for output
  that only moved the count"), GREEN. Also asserts the cells never changed and that `Matches::history`
  equals the frame's `scrolled`.
- daemon/tests/client.rs `mirror_follows_the_scrolled_count_while_the_cells_stay` (DaemonClient end to
  end): written after the fix; RED verified by temporarily reverting the conn.rs comparison (timed out
  waiting for the count), GREEN with it.
- proto: `diff_no_change_is_empty` checks `scrolled` rides along.

## E. Daemon ScrollTo with a stale line (FIXED, same bump)
Fix: `ClientMsg::ScrollTo { session, line, history }` (history appended). The daemon calls
`Session::scroll_to_since(line, history)`, which under the term lock moves `line` by the rows scrolled
since `history` (`search::line_now`, wrapping, signed so a restarted count moves it down rather than far
away) and then scrolls. `Backend::scroll_to` takes `history` too; in-process uses the same
`scroll_to_since`, so the in-process step race is closed at the source as well.

Tests:
- daemon/tests/search.rs `scroll_to_lands_on_its_line_after_more_output` (17 rows land between the
  search and ScrollTo): RED ("row 3 is not in view (row -5)"), GREEN. The existing
  `scroll_to_moves_the_viewport_to_a_history_line` now passes the search's history.
- term/src/search.rs `line_now_moves_by_the_rows_scrolled_since` (wrap, restart, saturation) and
  `scroll_to_since_aims_where_the_line_is_after_more_output` (real session; also checks
  `screen_counted` matches `screen`/`scrolled_rows`).

## Protocol / compatibility
- `PROTOCOL_VERSION` 5 -> 6, documented in msg.rs. `HANDOFF_VERSION` stays 3: nothing reachable from
  `HandoffMsg` changed (`ScreenUpdate`/`ScrollTo` are not in the handoff). `Hello`/`Takeover`
  (variants 0/1), `Welcome` (0) and `Error` (6) unchanged.
- Upgrade path is the 4 -> 5 one (3fcaf5a did only the bump + golden bytes): new app meets a protocol-5
  daemon, which refuses `Hello`; the app launches `22nd-daemon --takeover`, which speaks only
  `Takeover` + handoff; sessions survive. The adopted session's count restarts at its history size;
  find_bar handles the drop (test above).
- `wire_layout_is_pinned`: version 6, new golden bytes for `DaemonMsg::Screen` (with `scrolled`) and the
  3-field `ScrollTo`; `ScrollTo` added to the round-trip list.
- `upgrade_across_protocol_versions_keeps_sessions` (daemon/tests/handoff.rs) now advertises
  `PROTOCOL_VERSION - 1` (a true N-1, was a hard-coded 3) and asserts the adopted session's mirror has a
  `scrolled_rows` after the upgrade. Passes.
- daemon/tests/daemon.rs: the two hard-coded "5" in `welcome_reports_protocol_and_build` and
  `protocol_mismatch_is_rejected` updated to 6.
- N-1 app with an N daemon: the N daemon refuses its Hello (as for every earlier bump); this is the
  existing behaviour, which the protocol does not allow to do better.

## Global-Constraints commands (all at d917646 / 88a7d3c)
- `cargo fmt --all -- --check`: clean.
- `cargo clippy --workspace --all-targets -- -D warnings`, `cargo clippy --workspace -- -D warnings`,
  `cargo clippy --workspace --target x86_64-pc-windows-msvc --all-targets -- -D warnings`: clean.
- `cargo test --workspace --no-fail-fast`: 1568 passed, 8 ignored, 74 suites, 0 failed.
- `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 796 passed, 3 ignored.
- CARGO_INCREMENTAL=0, debug builds only, this worktree only.

## Merge notes / concerns
- Files shared with other tracks: crates/daemon/src/registry.rs (only `scroll_to` signature and a new
  `screen_counted` next to `screen`), crates/daemon/src/conn.rs (`ScrollTo` arm, `Writer::send_screen`,
  `last_sent` type), crates/daemon/tests/handoff.rs (only `upgrade_across_protocol_versions_keeps_sessions`),
  crates/daemon/tests/daemon.rs (two version literals), crates/daemon/tests/client.rs (one appended test).
  Expect small textual conflicts at most.
- Any test another track adds that sends `ClientMsg::ScrollTo`, builds a `ScreenUpdate`, calls
  `proto::diff`, or `Backend::scroll_to` needs the new field/argument.
- The handoff does not carry the count, so after a takeover it restarts lower; handled client-side
  rather than with a HANDOFF_VERSION bump. Not done: the release-build manual check (Task 4).
