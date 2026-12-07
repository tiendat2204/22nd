# Task S2 report: scanner events (OSC 9 / 777 / 9;4, 7501 dispatch, RIS)

Worktree `/Users/admin/WebstormProjects/22nd-rx-s2`, branch `rx-s2`, commit `f91ce76` (`term: scanner events for OSC 9, 777, 9;4 and RIS`). Only `crates/term/src/osc.rs` changed. `program.rs` untouched.

## What was done

- `parse_payload`: shell marks first (OSC 7 / 133 / 9;9 code path unchanged), then on the `ps` field:
  - `7501;body` → `program::parse_report(body).ok().map(ScanEvent::Program)` (rejects dropped silently).
  - `9;4;st[;pr[;…]]` → `Progress`: st `0` Remove, `1` Set, `2` Error, `3` Indeterminate, `4` Paused; any other st → nothing. pr must be all ASCII digits, clamped to 100 (overflowing digit strings → 100). Missing or non-numeric pr: `Set(0)` / `Paused(0)` / `Error(None)` (Windows Terminal treats a missing pr as 0). Extra fields ignored.
  - `9;<n>` / `9;<n>;…` with an all-digit first field → nothing (ConEmu codes; this includes `9;9` and an empty `9;9;`, and `9;4` with a bad or missing state).
  - other `9;text` → `Notice { title: None, body: text }` (the body keeps its `;`). Empty → nothing.
  - `777;notify;title;body` → `Notice` (the body is everything after the second `;`). An empty title becomes `None`. `777;notify;title` gives an empty body. Both empty → nothing. Other 777 commands, or `Notify` in another case → nothing.
  - Notice title and body each go through `program::sanitize`. If either part holds a control char, the whole notice is dropped. Each part is then cut to 80 chars (`MAX_NOTICE_CHARS`, which mirrors `twenty2nd_notify::notifier::MAX_TEXT`; term does not depend on notify). The notifier still adds its own ellipsis downstream. Invalid UTF-8 → nothing.
- State machine: a new arm `(St::Esc, b'c')` emits `Reset` (offset just past the `c`) and returns to Ground, with the buffer cleared. `St::Esc` is reachable only from Ground or Esc, so this is "ESC c in ground". `ESC ESC c` is RIS too.
- `feed` (Windows port) still filters to `Shell`, so its output is byte-identical. Every existing test passes unchanged.

## Tests (in `osc.rs`)

New: `osc9_text_is_notice`, `osc9_numeric_codes_are_ignored`, `osc9_4_states_and_clamp`, `osc777_notify_title_body`, `ris_emits_reset_only_in_ground`, `notice_text_sanitized_and_cut`, `osc7501_rejects_are_dropped_and_scanner_continues` (extra, passes on the stub), `fuzz_events_never_panic_and_stay_bounded`. The fuzz test runs 300 rounds of junk up to 6000 B, salted with `9;` / `9;4;` / `777;notify;` / `7501;` / `133;` prefixes and random chunking. On every chunk it checks:
- `buf ≤ MAX_PAYLOAD`;
- at most 1 event per byte, and each offset falls within the chunk;
- notice title and body are ≤ 80 chars and hold no control chars;
- progress ≤ 100;
- the last event is the one the valid tail produced.

**Pending (after S1 merges):** `osc7501_dispatches_to_parser` is written but marked `#[ignore = "needs S1's parse_report (the A1 stub refuses everything)"]`. It feeds `7501;state=working:progress=40`, `7501;state=clear` and `7501;?` and expects `Program(parse_report(body).unwrap())`. To finish: remove the `#[ignore]` line and run `cargo test -p twenty2nd-term osc`. The dispatch code is already in place, so no code change should be needed.

Red check: with the tests on the pre-change `osc.rs`, 6 failed (text, 9;4, 777, RIS, sanitize/cut, fuzz). `osc9_numeric_codes_are_ignored` and the reject-drop test pass trivially there, as expected. Green: `cargo test -p twenty2nd-term --lib osc` gives 32 passed, 1 ignored.

Main Gate: these all passed on the first run:
- fmt check;
- clippy `--workspace --all-targets`, `--workspace`, and Windows `--all-targets`, all with `-D warnings`;
- `check-standalone.sh`.

`cargo test --workspace --no-fail-fast` was green except two egui-bin tests on the first run: `diff_view::tests::list_shows_statuses_paths_and_counts` and `workspace_view::tests::visual_check::title_row_shows_tab_capsules`. That code is untouched by this task. After a touch and rerun, `-p twenty2nd --bin 22nd` gave 423 passed, so this is a flake, likely from load by the parallel tasks. `TWENTY2ND_SCHEME=light cargo test -p twenty2nd` gave 423 passed. app-gpui was not touched and no core API changed, so the GPUI gate was not run.

## Deviations

- One extra test (`osc7501_rejects_are_dropped_and_scanner_continues`).
- The 7501 end-to-end test is in place but ignored until S1 (as instructed).

## Concerns

- **RIS inside an aborted OSC.** vte (alacritty) treats ESC as "anywhere → Escape". So `ESC ] … ESC c` and an overflowed OSC followed by `ESC c` do reset the real terminal, but the brief says "ESC c in ground", so the scanner emits no `Reset` there. The effect: program records could survive a reset written in the middle of an OSC (rare and benign). Emitting `Reset` from `OscEsc` / `OverflowEsc` on `c` would be a one-line change if the controller prefers matching vte. Similarly, `ESC c` inside a DCS / APC string is seen as RIS by both vte and this scanner, which is consistent.
- `program::sanitize` today only rejects control chars. Bidi / invisible stripping arrives with S1, and notices pick it up automatically. Emptiness is checked after sanitizing, so a body that is all invisible characters becomes "nothing" once S1 lands.
- The 9;4 defaults for a missing pr (`Set(0)`, `Paused(0)`) are my reading of ConEmu / Windows Terminal. The brief only says "pr clamped 0–100".

## Owner hand checks

- In a gpui build with S6 wired: `printf '\e]9;hello\a'`, `printf '\e]777;notify;T;B\a'`, `printf '\e]9;4;1;40\a'` then `printf '\e]9;4;0\a'`, and `printf '\ec'`. Check that the notice, progress and reset reach the UI (S6 / N-tasks own the wiring; this task is scanner-only).

## Follow-up (after approval)

Commit `c9ae78c` on `rx-s2` (`term: RIS after an aborted OSC, as vte; pin bare 9;4;4 as Paused(0)`), `osc.rs` only.

1. **RIS after an aborted OSC now matches vte.** The arm is now `(St::Esc | St::OscEsc | St::OverflowEsc, b'c')`. It clears the buffer, emits `Reset` and returns to Ground. The payload being aborted is dropped. `ris_emits_reset_only_in_ground` was updated: both "not RIS" assertions flipped to expect `Reset`, the overflow case now also checks that the scanner resyncs, and a split `9;4;1;40 ESC | c` case was added. The RIS concern above is resolved.
2. **Bare `9;4;4` (no pr): left as `Paused(0)`. This is a gap for the controller.**
   - ConEmu and Ghostty keep the previous progress here.
   - `Progress94::Paused(u8)` (A1's type) cannot express "keep".
   - `Records::apply_progress94` lives in `program.rs`, which S1 owns, and it is still a stub. It receives only the event, so it can't tell a bare pause from `9;4;4;0`.
   - Possible fixes: change the A1 type to `Paused(Option<u8>)` and have S1 keep the previous value when it is `None`, or have the scanner remember the last 9;4 pr (osc.rs only; RIS and `9;4;0` would clear it).
   - Test: `osc9_4_pause_without_pr_is_paused_0` pins today's behaviour and documents the gap.
- **OSC 9 whose first field is all digits is ignored on purpose.** This is stricter than Ghostty, to avoid spurious notifications.
- `osc7501_dispatches_to_parser` is still `#[ignore]`.

Gate: these passed on the first run:
- fmt check;
- the three clippy runs;
- `check-standalone.sh`.

`cargo test --workspace` had two failures on the first run, both under parallel-task load. Both were rerun after a touch and passed:
- term `tests/session.rs`: `combining_marks_kept` and `cursor_position_reply` hit the 30 s PTY timeout. These are real-PTY Unix tests, and that path does not run the scanner. Rerun: 23 passed.
- `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 1 egui failure on the first run. Rerun: 423 passed.

`cargo test -p twenty2nd-term --lib osc`: 33 passed, 1 ignored.

## After S1 merged

`gpui-port` was merged into `rx-s2` with a clean merge commit. Then commit `1102349` removed the `#[ignore]` on `osc7501_dispatches_to_parser`. `cargo test -p twenty2nd-term osc` gives 34 passed, 0 ignored. The notice tests still hold with S1's stricter `sanitize`.

Gate: these passed:
- fmt check;
- the three clippy runs;
- `TWENTY2ND_SCHEME=light` (423 passed);
- `check-standalone.sh`.

The workspace tests passed after reruns. Each failure below passed when rerun once after a touch:
- the doctests of `twenty2nd-agent` and `twenty2nd-client` failed with "can't find crate", from the shared target dir being rebuilt in parallel. On the rerun the whole workspace was green apart from the next item.
- term `tests/session.rs` hit the 30 s PTY timeout, this time on `bracketed_paste_flag`. Rerun: 23 passed.
- daemon `tests/detail.rs` `detail_follows_foreground_change`. Rerun: 5 passed.
