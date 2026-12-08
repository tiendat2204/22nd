# Task F3 review: copy mode (rx-f3, 6f39585)

Reviewed: `git diff 0576e5f...rx-f3` (18 files, +2494/-40), against `common.md`, `f-batch.md` F3 and
`task-F3-report.md`. I read app-gpui but did not run it, and I did not run cargo. The author's gate lines are
taken as reported. Pinned gpui (ce8287d) was read for key dispatch order and the macOS `function` modifier.

## Critical

1. **A yank can silently put blank lines in the clipboard, because its 1 s deadline uses the last frame's clock.**
   - Where: `crates/core/src/terminal/copy_mode.rs:473-476` and `:501-528`; `crates/app-gpui/src/terminal/view.rs:1068`.
   - The bug: `yank` sets `deadline = self.now + COLLECT_TIMEOUT`. `self.now` is only set in `observe`, from the
     last frame drawn. `key()` gets no clock (`copy_key_with` passes none). gpui draws nothing while a pane is idle,
     and `cursor_blink` is off by default (`settings.rs:276`). So by the time the user presses `y`, `self.now` is
     usually seconds old and the deadline has already passed.
   - Scenario (daemon backend, the Mac default):
     1. In a pane with a few thousand lines of scrollback, press ⇧⌘X, then `V`, then `g`. The view jumps to the top,
        and the rows in between are never shown.
     2. Read the screen for 2 s, then press `y`. `yank` → `collect_step` asks `scroll_to`; the daemon answers
        asynchronously (`client/daemon.rs:1057`).
     3. The frame that `copy_key_with`'s `cx.notify` causes is drawn at the next vsync. If the daemon's screen has not
        arrived yet, the frame has no new row, so `have == c.have`, and `now >= deadline`.
     4. `collect_step` gives up on that first frame and yanks. Every unseen row becomes `""` (`lines_text`: "Missing
        rows read as empty"), so the clipboard gets the top screen, then hundreds of empty lines, then the bottom
        screen. Copy mode exits as if it had succeeded.
     - This is a race between the daemon's round trip and vsync, so it fails some of the time on an ordinary
       "select to top, yank".
     - The in-process backend scrolls synchronously, so the core rig (in-process, `now` = 0) never shows it.
   - It is not signalled anywhere. Even when the timeout fires for real (daemon busy, rows trimmed, see I1), `CopyOut`
     has no way to say the text is incomplete. This is clipboard data loss the user cannot see.
   - Fix: start the deadline from the first `observe` after the yank (`Collect { deadline: None }`, set from `f.now`;
     or pass `now` to `key`). Add `CopyOut::missing: usize` and have the view either refuse a partial yank or post a
     Warning notice ("N lines could not be read"). Add a rig test where `now` jumps by 5 s between the last frame and
     `y`, with the scroll held (`hold`) for one frame.

## Important

1. **Rows trimmed at the scrollback limit are never detected. The cursor can rest invisibly on dropped lines, and a
   yank can wait indefinitely and then pad with blank lines.**
   - Where: `copy_mode.rs:248` (`seen_top` only ever goes down), `:253-259`, `:507-523`.
   - Background: the BR1 count keeps rising past the limit (`alacritty.rs:843` test), and a line keeps its number only
     "while it is still in history" (`engine/mod.rs:110`). Copy mode never learns where the history now starts.
   - Scenario: history is full (10,000 lines) and a build log keeps printing.
     1. Press ⇧⌘X, then `g`. The cursor is on the oldest line T0.
     2. New output trims T0. The view, already at its maximum offset, moves down.
     3. `observe` asks `scroll_to(T0)` once (`asked`); the engine clamps it. `cursor_point()` is now `None`, so no
        block is drawn. Every `j` moves through lines that no longer exist, still invisible, because `shown_line`
        only clamps at the stale `seen_top`.
     4. Now `V G y`. The first missing line is above the history. `collect_step` asks the same target once (`asked ==
        target`), so it never scrolls again. Each frame still brings new in-span rows at the moving top, so `have`
        grows and the deadline keeps resetting.
     5. While output flows, copy mode swallows every key except Esc/q/⌃C, with no sign of why. When output stops,
        1 s later it yanks the dropped lines as empty lines (Critical 1, again unsignalled).
   - No panic: all the math is clamped `i64`.
   - The fake `Term` in the tests has no history cap, so no test covers this.
   - Fix: when a frame shows the view still below a line it was asked to scroll to (`asked = Some(l)`, `l <
     view.top()`, and no new frame moves the view up), set `seen_top = view.top()` and clamp the cursor, the anchor
     and the collect span to it. Count the clipped lines in the missing count from Critical 1. Add a capped `Term` to
     the rig.

## Minor

1. **⇧⌘X while the find field has the keyboard leaves the keyboard on a dropped field.**
   - Where: `view.rs:1293-1297` and `workspace/commands.rs` `toggle_copy_mode`.
   - Scenario:
     1. Press ⌘F, type a query, then press ⇧⌘X. Core sets `st.find = None` and turns copy mode on.
     2. In that frame, the shell's keyboard sync (`shell/mod.rs:1083`) still sees the field focused inside the shell,
        so it does not refocus. Then `find_frame` drops `find_ui` without `window.focus(&self.focus)`. The close path
        at `:1348` does refocus.
     3. The window's focus now names a dead handle, so key events go to the root. `j`, `k` and Esc do nothing until
        something else redraws the window. With the blink off and an idle shell, nothing does.
   - Search, then step into copy mode around the match: that is the Rex workflow.
   - Fix: in the `!has_find()` branch, refocus `self.focus` when the field had the keyboard (as `:1348` does), and add
     a gpui test (⌘F, then ⇧⌘X, then `k`, then assert `copy_cursor` moved).
2. **`w`/`b`/`e` stop at rows copy mode has not kept.**
   - Where: `copy_mode.rs:649`, `:661`. `next_pos`/`prev_pos` return `None` when the next row is not in `rows`.
   - Scenario: `g`, then `G` (the view jumps to the live screen), then `H`, then `b`. The line above the view was never
     shown, so `b` does nothing and does not scroll, where vim would go to the previous word.
   - Fix: on `None` at a view edge with an unseen neighbour, ask `scroll_to(line ∓ 1)` and let the next key continue.
     At least, list it under "Left for later".

## Checked and holds

- **Motions.**
  - `h`/`l` skip a wide character's spacer, and `snap` keeps the cursor on its first cell.
  - `0`/`$`: `$` reaches a soft-wrapped row's last column, and `want = MAX` carries over `j`/`k`.
  - `w`/`b`/`e`: blank, word and punctuation classes. A soft wrap joins a word; a hard end splits it. Empty lines
    stop `w`/`b`; `e` skips them. CJK counts as `Word` (`is_alphanumeric`) and emoji as `Punct`. Both are one cell
    for words.
  - `H`/`M`/`L` use the last frame's `view.top()`, after the wheel clamp in `key`.
  - `⌃u`/`⌃d` move by `rows/2` and scroll by as much. `g` uses `-FAR`, clamped by `scroll_to`. `G` uses
    `view.bottom()`.
  - No overflow: `FAR = 2^30` fits `i32` in `scroll_term_to` (`rows/2 - line`), Ghostty uses `i64`, and every
    `cols - 1` has `cols ≥ 1`.
- **Selection and yank.** Anchors are absolute lines taken from the cursor as shown, never a provisional one. Line
  mode spans `0..cols-1`. The yank goes through the same `lines_text` as ⌘C's `copy_selection`, so soft wraps join,
  trailing spaces trim, wide characters and concealed cells are handled alike, and there is no trailing newline.
  `selection_points` covers a wide last character and clips correctly.
- **BR1.** The count is unwrapped with `wrapping_sub as i32` and tested at `u32::MAX - 1`. `ViewScroll::To` sends
  `line - count` with the matching `history`, which the daemon's `scroll_to_since` shifts. `copy_frame` rejects a
  screen whose count moved between its two reads. `alacritty` and `ghostty` centre the same way (`rows/2 - line`),
  so `collect_step`'s `ahead = line + rows/2` puts the missing line on row 0 on both engines.
- **Both engines.** Only `Screen`, `scrolled_rows`, `scroll` and `scroll_to` are used. There is no alacritty
  `vi_mode` and no engine API. `crates/term` is untouched.
- **Key routing (gpui ce8287d).**
  - Bindings run before key listeners (`window.rs:7111` before `finish_dispatch_key_event`). The only non-⌘ bindings
    are in other contexts (launcher, band, diff, dropdown), so every plain key reaches `on_key_down`, which swallows
    it.
  - ⌘ chords propagate and stay app commands. ⌘W/⌘T are safe: a hidden pane drops `st.copy` in `sync_views`, and a
    focus move leaves copy mode via `set_focused(false)`.
  - Arrows on macOS do not carry `function` (`gpui_macos/events.rs:361`), so `copy_key` gets them.
  - With no input handler and guarded `replace_*`, neither text nor IME composition arrives.
  - ⌘V (keymap or F7's Edit → Paste, both the `Paste` action) returns early. ⌘C and Edit → Copy yank.
  - F4's interceptor only marks fire-once chords, and `CopyMode` is in `fires_once`. F7's menu has no CopyMode item,
    so the `command_item` `unreachable!` is not hit.
  - E5 copy-on-select is not triggered: copy mode never sets `st.selection`, and a press leaves copy mode first.
- **Exits.**
  - Click (`take_keys`, also on drops) and focus loss leave copy mode.
  - ⌘F (`on_find`) and `/`/`?` leave it; `/`/`?` hand off to a focused field.
  - The pane hidden (`sync_views`), a resize or an alt-screen switch (core) and the session's end (`info.exit`)
    leave it.
  - Esc/q/⌃C always leave, including while collecting.
  - Copy mode never swallows keys forever; see I1 for "until output stops".
- **Rules.**
  - egui: `crates/app` is untouched, and `Features::NONE.copy_mode` is false.
  - SharedCore: the `with_state` closures only call the backend, the clipboard, `emit` and timers.
    `plan_header` reads core inside its existing `with`. The element reads the view outside any `with`.
  - Protocol is 7, and there is no new settings key.
  - `Command::CopyMode`, `GPUI_ONLY`, `PALETTE` and `IDS` are appended last, with the golden list updated. The
    flag-count test is now 14.
  - Core tests are pure, and there is no GPL code.
- **Merge seams.** `git merge-tree --write-tree gpui-port rx-f3` is clean (tree `b3a28a8`). F7 and F1 appended no
  `Command`, flag or id, so `CopyMode` stays last and the 14-flag count still holds after the merge. F7's `reserved`
  list does not include ⌘⇧X.
- **Tests.**
  - The 45 core tests are thorough on motions, selection, BR1 output and wrap, the daemon-held case and the exits.
  - Gaps: stale `now` (C1), a capped history (I1), and find → ⇧⌘X focus (M1).
  - The gpui tests cover no-PTY-write (keys, text, IME, ⌘V), the yank, the drawing, the exits, and ⇧⌘X with the
    header mark. They run on the Mac only.

## Verdict

Needs fixes. Fix C1 (the yank deadline and a signal for incomplete yanks) and I1 (trimmed history). M1 is cheap to
fix in the same round.

---

# Re-review: fix round 1 (`eda3c02`)

Reviewed: `git show eda3c02` (4 files, +469/-80) in full context of `copy_mode.rs`, `view.rs` and `shell/mod.rs`,
against the first review and the report's "Fix round 1". I read the code and did not run cargo or the app. The gpui
tests are Mac-only and were not run by the author either (Windows gate: cross-clippy only).

## C1: fixed

No path writes a clipboard with a line the yank did not read. `text()` runs only when no line of the span is missing
from `rows` (`copy_mode.rs:561-566`); every other end is `cancel` (`yank: None`, `missing` > 0) or a plain exit.

- **Idle pause:** the deadline starts at the first `observe` after the key (`Collect.deadline: None`, `:545-550`,
  `:575-581`). Pinned by `an_idle_pause_before_y_does_not_use_up_the_wait`.
- **Slow daemon:** the wait restarts on every new first-unread line, so each screen gets its own 1 s. Pinned by
  `a_slow_daemon_still_gives_the_whole_text`.
- **Output during the wait:** lines keep their absolute numbers. New rows outside the first-unread line do not stretch
  the wait (`:569-574`). Pinned for the trimmed case only.
- **Resize, alt-screen switch or session end mid-wait:** `observe` exits before `collect_step`. Nothing is copied, but
  nothing warns either (Minor 2).
- **Focus loss mid-wait:** `set_focused(false)` leads to `leave_copy_mode`. Nothing is copied, and the exit is silent.
  The user caused it, so this is fine.
- **⌘C and Enter:** both use the same `copy_key_with(Char('y'))` / `key` path (`view.rs:866`, `copy_mode.rs:367`).
- **Exactly the visible range:** every row is in `rows` from the last frame, so the yank completes on the key.
- **Warning route:** `copy_apply` emits `CopyIncomplete` (`view.rs:1139-1143`), which is queued, so it never runs
  inside `with_state`. The shell's subscription calls `warn`, which sets `info_message = None` and `message`, the same
  route as the dropped-files notice. Core is reached only through `with_mut`, so the SharedCore rules hold.
- **"Lines already read still copy after trim":** true. `remember` keeps every row under the span, whatever the engine
  later drops (`:506-510`). It does not cover rows read before the span reached them (`a_yank_over_lines_trimmed…` loses
  h2/h3 that way), but that loss is honest: those lines are counted missing.
- **Memory:** the cache is bounded by the span plus the view plus 3 rows, and freed on exit. It is not small: a
  `Cell` is about 48 B, so `g V G y` over 10,000 lines holds about 40 MB at 80 used columns, and about 100 MB for full
  200-column rows. Each frame also walks the span twice (`:561`, `:568`), O(span · log n). This predates the fix
  (Minor 4).

## I1: partly fixed

- **Detection:** a line asked for stays above the view for 1 s with no frame moving the view up, and the 0.1 s repaint
  keeps it running without output (`:296-299`, `:306-324`). This is correct for alacritty, whose history size is
  constant once full. The wheel clears `asked` (`:429-433`). Keys are swallowed only while a collect is running, for at
  most one wait without progress, given frames (Minor 3).
- **Problem:** following the top with `count - cap` assumes the history size never changes once full. That is false on
  the Mac default engine (Important 1).

## Important

1. **A valid yank is refused with "Copy cancelled: N lines were not available" when `cap` underestimates the history.
   This happens on Ghostty's page trims (the Mac default engine), and after a slow-daemon misdetection on any engine.**
   - Where: `copy_mode.rs:281-284` (`seen_top = max(seen_top, count - cap)`), `:318` (`cap = v.offset`), and `:582-585`
     (`first < seen_top`, which cancels at once).
   - Background: `cap` is only refreshed while the view sits at the top (`cap = max(cap, offset)`). Away from the top,
     `seen_top` rises one line per line of output, as if the history were trimming line by line.
   - Ghostty trims history by whole pages (`term/src/engine/ghostty/history.rs:5`, `conformance.rs:450`), which is
     hundreds of rows at 80 columns. Between page trims the history grows and its top does not move. `engine_for_new_
     sessions` picks Ghostty in the macOS bundle's daemon.
   - Scenario (Mac, history full, a build log streaming):
     1. Press ⇧⌘X, then `g`. A page trim moves the top, and 1 s later `cap` is learned.
     2. Press `V`, then `G`. The view leaves the top, so `cap` is frozen at the history size at that moment.
     3. More than one screen of output arrives before the next page trim. `seen_top` is now above lines that still
        exist.
     4. Press `y`. The first unread line (just below the top screen cached at `g`) is below `seen_top`, so the yank
        cancels at once and the Warning claims the lines are gone. Pressing `y` again gives the same result. Only `g`,
        `k` past the top, or the wheel (any frame with `offset > cap`) repairs `cap`.
   - Slow-daemon variant (any engine, history not full): `asked` is above the view and one `scroll_to` round trip
     takes ≥ 1 s. Example: `k` past the view top when rows above were seen earlier.
     1. `find_trimmed_top` learns `cap = offset`, which is too small, possibly 0.
     2. With the view away from the top, output then marks real lines as trimmed, with the same immediate false cancel.
     3. Recovery is the same as above. A late answer heals only to the offset it lands at.
   - Not data loss: the clipboard is untouched. But it is the very scenario I1 targets, the warning is wrong, and
     retrying `y` does not help.
   - Fix: cancel at once only when this frame's view is at the learned top (`v.offset >= cap`) and `first < v.top()`.
     Otherwise ask for `first` and let the 1 s rule (or the wait) decide. Add a Ghostty-like rig `Term` that trims k
     rows at a time, plus a test of `g`, trim, `V G`, then output < k, then `y` copying the full text.

## Minor

1. **The trimmed-path count overstates the loss.** `missing` counts every unread line in the span (`:568`), including
   lines that exist and simply were not scrolled to yet.
   - Example: `g V G y` with 4 lines trimmed over 10,000 says "~9,990 lines were not available".
   - Fix: on the `first < seen_top` path, count only the unread lines below `seen_top`. Or word it "Copy cancelled: the
     selection's first lines are gone" or "could not be read".
2. **A yank interrupted by a resize, an alt-screen switch or the session ending exits silently** (`:238-241`,
   `:262-265`).
   - The COPY mark goes away exactly as on success, and ⌘V pastes the old clipboard. This is the same class as the first
     review's "not signalled", now limited to a rare window.
   - Fix: when `self.collect.is_some()` on those exits, set `out.missing` to the unread count, so the view warns.
3. **"At most one wait" depends on frames being observed.**
   - `copy_frame` skips `observe` when the count moved between its two reads (`view.rs:1097-1100`). The in-process
     backend under very fast output (`yes`) may skip most frames.
   - `deadline` stays `None` and the trimmed-top clock does not run, so keys other than Esc/q/⌃C are swallowed until
     output pauses. Esc always works.
   - This predates the fix: the old deadline also ran only in `observe`.
   - Fix (optional): stamp the deadline from `self.clock` in `copy_key_with`'s frame as well, or cap consecutive skips.
4. **Cache footprint** (see Memory above).
   - A 10,000-line yank holds full `Cell`s, about 40-100 MB, transiently.
   - There is no progress sign during a long collect (about 250 round trips for 10,000 lines on a 40-row pane), and keys
     are swallowed throughout.
   - Fix (later): keep rows as slim (char, zerowidth, wide/spacer/hidden) records, or as text; optionally a "Copying…"
     header mark.
5. **`gVGy` typed before `g`'s scroll lands anchors on the stale top.** This predates the fix and is documented
   ("next key starts from the topmost row actually seen").
   - `key` replaces the provisional `-FAR` with `shown_line` before `V`/`y`. On a slow daemon, a fast `ggVGy` copies
     only from the last-seen top. Every line in it was read, so it is not a C1 breach, but it is not what was asked.
   - Fix (later): treat a pending ask above `seen_top` as unsettled, so `V`/`y` wait for that frame like a collect.

## M1 (find field to ⇧⌘X): fixed

`find_frame` refocuses the pane (or blurs it) when the dropped field had the keyboard, mirroring the bar's own close. It
is pinned by `shift_cmd_x_from_the_find_field_gives_the_keys_to_copy_mode` (Mac-only, not run).

## Tests

- **Present:** idle pause, slow daemon, timeout with `missing`, trimmed top followed, rows held after a trim, a trimmed
  yank under output, an instant cancel with a known top, and the notice text. gpui: an incomplete yank warns and keeps
  the clipboard; ⇧⌘X from find.
- **Gaps:**
  - The rig's `Term` trims exactly one line per line of output (alacritty only). No page trim, so Important 1 is
    invisible.
  - No misdetection test (a slow answer of 1 s or more on a non-full history) and no recovery test.
  - No test that the wheel clears `asked` (no detection after a wheel).
  - No output during a wait on a non-full history ending in a full yank.
  - No resize or alt-screen switch mid-collect.
  - No ⌘C or Enter driving an incomplete yank in gpui.
  - The gpui tests are unrun (Mac).

## Verdict

**Needs fixes.**
- Must fix: Important 1. A trimmed history on the Mac default engine refuses valid yanks with a wrong warning. Narrow
  the immediate cancel to a frame that actually shows the history's top, and add a page-trim rig test.
- Cheap to fix in the same round: Minor 1 (the count) and Minor 2 (warn on interrupted yanks).

---

# Re-review 2: fix round 2 (`4bc389b`)

Reviewed: `git show 4bc389b` (4 files, +337/-67), with `copy_mode.rs` read in full and the `view.rs` and `shell/mod.rs`
hunks in context, against "Re-review" above and the report's "Fix round 2". I ran `cargo test -p twenty2nd-core --lib
copy_mode` (62 passed, plus the 4 workspace copy-mode tests). The gpui tests are Mac-only and were not run.

## Important 1 (valid yank refused under page trims or a slow answer): fixed

- **No extrapolation.** `seen_top` is raised only by a frame whose offset equals `cap` (`copy_mode.rs:307-317`). A frame
  scrolled back further forgets `cap`. The `count - cap` rule is gone.
- **The review's Mac scenario, walked by hand.**
  1. `g`, then a page trim. 1 s later `cap` = the post-trim size, and `seen_top` = the new top.
  2. `V G` moves the view to offset 0. That is not `cap`, so `top_shown` is false and `seen_top` is unchanged.
  3. Output smaller than a page: line numbers hold, and nothing moves `seen_top`.
  4. `y`: `first` (just below the cached top screen) is not refused. `top_shown` is false, so the yank scrolls.
  5. Each answered collect scroll centres `ahead`, which puts `first` on row 0. Or it centres `first`, which puts it
     mid-screen. So an answered frame never has `first < v.top()`, even when its offset happens to equal `cap`. The yank
     completes. This is pinned by `a_history_trimmed_a_page_at_a_time_still_yanks_in_full`.
- **Other orderings.**
  - **A trim while the yank waits, view not at the top.** The engine clamps the scroll to the real top. That offset is
    not `cap` (Ghostty has grown since, or `cap` is unknown), so there is no immediate cancel. After 1 s without
    progress, the frame cancels with `NotShown`, or with `Gone(n)` if `find_trimmed_top` fires in the same frame. Both
    are honest, since the lines really are gone.
  - **The view at the real top (alacritty, full history).** The offset equals `cap`, so the yank cancels at once with
    `Gone(n)` counting only the unread lines above the top. This is correct.
  - **Ghostty at the top while the history grows.** The offset rises above `cap`, so `cap` is forgotten. After a page
    trim, the offset falls below `cap` and the 1 s rule finds the top again (listed in the report's "Still open").
  - **A wheel scroll during the yank.** `user_scrolled` clears `asked`, so `collect_step` asks for the same target
    again and pulls the view back each frame. The wait is not extended, and progress continues. There is no false
    cancel unless a wheel frame lands exactly on a stale `cap` (Minor 1).
  - **Slow daemon.** A wrong `cap` from a slow answer is forgotten by the frame that shows the answer. This is pinned
    by `a_wrongly_found_top_is_forgotten_when_the_view_goes_above_it`.

## C1 still holds

`out.yank` is set in one place only (`copy_mode.rs:627-631`), and only when no line of the span is missing from `rows`.
Every other end (`cancel`, `interrupted`, `TooLarge`, a plain exit) carries `yank: None`. Rows are keyed by the
absolute line from the same count the frame was checked against, so a read row is the right line.

## Minors from Re-review: fixed

- **Count and texts (`:108-118`).**
  - `Gone(n)` counts only unread lines above a shown top, clipped to the span (`:633-639`).
  - `NotShown` gives no count. `Interrupted` reads "Copy cancelled". `TooLarge` names the limit.
  - All are pinned by `the_notices` and routed through `CopyCancelled` to `warn`.
- **Interrupted yanks (`:265-267`, `:288-290`, `:337-343`).** A resize, a screen switch or the session ending warns
  only when a collect was waiting; otherwise it stays a plain exit. This is pinned for all three.
- **Skipped frames (`view.rs:1102-1110`, `copy_mode.rs:347-360`).**
  - `tick` uses `self.clock(cx)`, the executor's monotonic real time, and is called only from the skipped-frame branch.
  - No new loop: the `on_next_frame` redraw on a moving count predates this round, and `tick` adds only a 0.1 s timer.
    That timer replaces the previous one on each call, so it cannot pile up.
  - `tick` does nothing without a collect.
  - A deadline that `tick` stamps survives the next observed frame only if `first` did not move. That is right.
- **The 10,000-line cap (`:50`, `:565-568`, `:608-610`).**
  - `end - start >= MAX_YANK_LINES` refuses 10,001 lines (difference 10,000) and allows exactly 10,000 (difference
    9,999). `remember`'s `e - s < MAX` uses the same boundary.
  - Both sides are pinned by `a_selection_over_the_yank_limit_is_refused_at_once`, which also checks that at most 60
    rows are held.
  - The default scrollback is 5,000 lines (`term/src/lib.rs:35`), so `g V G y` over a full default history stays under
    the cap. Only the `TWENTY2ND_SCROLLBACK_LINES` override can pass it, and then the refusal is the documented
    behaviour.
- **Overflow and panics.**
  - All line math is `i64`. Counts are unwrapped through `wrapping_sub as i32`. `ViewScroll` values are clamped to
    `±FAR` before `as i32`.
  - The `Gone` range is `first..min(top, end+1)` with `first < top` and `first <= end`, so it is never reversed.
  - `as u16` casts sit behind `shows` or range checks. The new code has no `usize` subtraction. The test `Term`'s
    `pushed()` stays non-negative because `n = page.min(pushed)`.
- **Memory.** At most 10,000 rows of cells plus the view are held, and only during a yank. Slim rows are left for later,
  as documented.

## Minor

1. **A stale `cap` can still mark a mid-history frame as the history's top on Ghostty. A yank from that frame is refused
   with a false `Gone(n)`.**
   - Where: `copy_mode.rs:307-312` (`view.offset == cap`, so `top_shown` is set and `seen_top = view.top()`), and
     `:633-639`.
   - Why: `cap` is forgotten only when a frame is seen further back than it. On Ghostty the history grows between page
     trims. If the view is away from the top while it grows, `cap` stays and is now smaller than the real history. A
     frame at offset `cap` then shows a line `n` rows below the real top.
   - Scenario (traced on the round's rig: history 30, page 8):
     1. `g`, `o0`, wait 1 s. `cap` = 23 and the top is line 8.
     2. `V G`, then 6 lines of output. The count is 37 and the real history is 29.
     3. `k` up to line 18. The view is at offset 21 with top line 16.
     4. Wheel up 2 rows. The view is at offset 23, which equals `cap`, so `top_shown` is set and `seen_top` = 14.
     5. `y`. `first` = 12, which is less than 14, so the yank cancels with "Copy cancelled: 2 lines were not
        available". Lines 12 and 13 still exist.
   - The same can happen after a slow answer whose answer frame was never observed (coalesced). `cap` then stays wrong,
     possibly 0, which is the live view.
   - Rare: it needs a user-placed frame (key or wheel) at exactly the stale offset. Collect's own scrolls cannot trigger
     it.
   - Harm: no data loss, but a wrong warning. Re-entering copy mode clears `cap`. While it lasts, `seen_top` is raised
     too high, so the cursor's `k` above that line takes one extra frame to heal.
   - Fix: forget `cap` when a frame's count advanced while the previous frame was not `top_shown`, since the history
     size may have changed while unseen. Add a rig test of the scenario above.
2. **Notice wording (nit).** `TooLarge` prints "10000" without a separator, and `Interrupted` gives no reason ("Copy
   cancelled").
   - Fix (optional): "at most 10,000 lines"; "Copy cancelled: the pane changed" or "the session ended".

## Tests

- **Pinned:** the page-trim Mac scenario; a wrong top forgotten (mutation-checked); the wheel clearing `asked`
  (mutation-checked); all three interruptions plus the non-waiting exit; `tick` at the deadline (`>=`, with 0.01 s
  before); the limit at 10,000 and 10,001 with rows held; every notice text. The gpui test expects `NotShown`, and its
  scroll is downward, so it is deterministic.
- **Gaps (non-blocking):**
  - Minor 1 (a stale `cap` after Ghostty growth, with a frame placed at exactly that offset).
  - A wheel event during a waiting yank.
  - A page trim during a wait with the view away from the top.
  - A gpui test that a skipped frame ticks the wait.
  - The gpui tests are still unrun (Mac).

## Verdict

**Ready to merge.** Important 1 is fixed, and C1 holds. The round 1 minors are addressed and pinned. Minor 1 is a narrow
false-warning residue with no clipboard risk. It can go in a follow-up or ride along cheaply.
