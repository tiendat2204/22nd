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
