# Task G3 review: clickable URLs, MVP

Reviewer: read-only. Branch `rx-g3` (head 88bd98d; feature commit ffa2d55), diff `gpui-port...rx-g3`.
Ran here (temp HOME/USERPROFILE/TWENTY2ND_HOME, `CARGO_TARGET_DIR=D:/bai tap/22nd-targets/review-g3`):
`cargo test -p twenty2nd-core --lib -- links open_link links_open_apps every_bool_and_enum settings_fields_are_covered extra_labels nav_search report`
gave **52 passed, 0 failed** (the 14 `terminal::links` tests, both `dialogs::open_link_*`, the settings test,
palette, nav and diagnostics). The gpui tests were read but not run (Mac only).

## Critical

None.

## Important

None.

## Minor

1. **After typing, ⌘ shows no underline or pointing hand until the mouse moves.**
   `crates/app-gpui/src/terminal/view.rs:1778` (`.on_hover(...)`) and `:1038-1041` (`link_under` requires
   `self.hovered`).
   - gpui's default `HoverListenerMode::InputModalityAware` reports "not hovered" after any `KeyDown`
     (`gpui/src/window.rs:6551-6557`, `:805`), and `on_pane_hover(false)` then sets `hovered = false`.
   - Scenario: the user types `echo https://example.com` and presses Enter, with the pointer resting where the URL
     prints. Holding ⌘ shows nothing.
   - ⌘-click still opens the link, because `on_mouse_down` does not check `hovered`. So the link opens without the
     underline ever showing what it covers.
   - The same thing happens in an unfocused split pane, or while the sidebar has focus. `ModifiersChanged` goes only
     to the focused dispatch path (`window.rs:7271-7286`), so the hovered pane only catches up at the next mouse move
     or redraw. Releasing ⌘ there also leaves a stale underline and hand until then.
   - Fix: add `.hover_listener_mode(HoverListenerMode::InputModalityIndependent)` to the pane div. For the
     unfocused case, a window-level `on_modifiers_changed` (or `cx.observe_keystrokes`-style hook) can call
     `refresh_link`.

2. **⌘-click reads a newer screen than the one drawn and underlined.** `view.rs:1098-1102`.
   - `on_mouse_down` runs `link_at` on a fresh `backend.screen()`, not on the link the last frame underlined
     (`self.link`).
   - Scenario: during `tail -f` or a scrolling build log, output moves up one row between the last frame and the
     click. The click then opens the URL on the line that has just moved under the pointer, which the user never
     saw there. If that row has no link, the click falls through to a plain click.
   - A program cannot time this, because 22nd sends no mouse reports, so it is a ≤1-frame race and not a usable
     spoof. It still breaks "opens what is underlined".
   - Fix: when `self.link` contains the clicked cell, open `self.link.url`. Fall back to `link_at` only when nothing
     was underlined.

3. **`file://` percent-escapes: what the Ask band shows is not what opens.**
   `crates/core/src/terminal/links.rs:256` (`ask_message`) and `crates/app-gpui/src/shell/mod.rs:1783`.
   - Scenario: a README prints `file:///Users/me/repo/setup%2Ecommand`. The band reads "Open
     file:///Users/me/repo/setup%2Ecommand in its app?", but NSWorkspace decodes the path to `setup.command`, and
     Terminal.app runs it. Under Always, nothing asks at all.
   - The file must already exist locally, and the user must confirm, or have chosen Always. So this is hardening,
     not a hole.
   - Fix: for `file:` links, put the percent-decoded path in `ask_message` (for example "Open /Users/me/repo/setup.command
     in its app?"). Optionally mention that `.app`, `.command` and `.terminal` targets run code.

4. **A ⌘-click soon after a plain click does nothing.** `view.rs:1106`.
   - Scenario: the user clicks a pane to focus it, then presses ⌘ and clicks the URL at the same spot within the
     double-click interval. macOS reports `click_count == 2`, so the handler returns early. Nothing opens and
     nothing is selected.
   - Fix: suppress only when the previous press was itself a ⌘-link open (keep a `last_link_open` flag), instead of
     keying on `click_count`.

5. **Every pointer move snapshots the whole screen, even without ⌘.** `view.rs:1046-1050`.
   - `refresh_link` calls `backend.screen(self.id)` before `link_under` checks `cmd`, `hovered` and `press`.
   - In-process, that rebuilds the grid under the session lock. On the daemon, it clones the mirror's cell `Vec`
     (about 15k cells on a large pane). It happens on every mouse move over every pane, at 120 Hz.
   - Fix: return early (clearing `self.link` if it was set) when `!cmd || !self.hovered || self.press.is_some()`,
     before fetching the screen.

6. **The trailing-paren trim is O(n²).** `links.rs:164-180`.
   - Each trimmed `)` or `]` recounts the parens over the whole URL.
   - Scenario: output with `https://x` followed by a full screen of `)` (about 15k cells). While ⌘ is held over it,
     each frame and each mouse move runs `link_at`, which costs about 4.5e8 comparisons. The UI stalls for hundreds
     of ms per frame.
   - The input has to be crafted, and nothing crashes.
   - Fix: count opens and closes once before the loop, and decrement as characters are trimmed.

7. **The Quick Terminal: with the default Ask, `file://` and `mailto:` ⌘-clicks do nothing, silently.**
   `crates/app-gpui/src/quick.rs:284`: the view's events are not subscribed.
   - This is documented, and it fails safe: nothing opens. Quick already drops `PasteRefused` and `CopyCancelled`
     the same way, so it matches the existing pattern.
   - For an MVP that is acceptable, but a user will hit it.
   - Fix (follow-up): subscribe in `QuickView`, and route `AskOpenLink` and `LinkRefused` to the main shell's band
     and notice. Or, as a stopgap, show a one-line notice in Quick.

8. **A URL cut off at the bottom of a scrolled-back view opens truncated.** `links.rs:223-226` (and the `link_at`
   loop).
   - A wrapped line that continues below the viewport is read only up to the last row. The report documents only
     the top-edge case.
   - Scenario: scrolled back, the bottom row shows `https://example.com/very/lo`, and ⌘-click opens that partial
     URL.
   - It matches what is visible, so it is not a spoof.
   - Fix: list it in KNOWN-GAPS alongside the top-edge case (both need history rows).

## Checked and fine

- **Security.**
  - Only ASCII RFC 3986 characters are taken. So there are no control characters, spaces, newlines or `"`, and
    no IDN or bidi homoglyphs.
  - `javascript:`, `ftp:` and other schemes are never detected, and `open_decision` refuses them anyway.
  - SGR 8 cells read as spaces. Both engines set `hidden`: alacritty `HIDDEN`, ghostty `INVISIBLE`.
  - `cx.open_url` goes to `NSURL URLWithString` and then `NSWorkspace openURL`. No shell is involved, so a `'` in
    the URL is inert.
  - Never really blocks: `Refuse` emits only `LinkRefused`. Ask shows the exact detected string: ASCII, with no
    ellipsis, in a wrapping body line.
  - `Dialog::OpenLink` is created only by `ask_open_link`. That is called only from the gpui shell on
    `AskOpenLink`, which the view emits only for `LinkOpen::Ask`.
  - Web links opening without asking matches Rex and iTerm2.
  - Text drawn in the background colour is still underlined in `term_fg` while ⌘ is held, so the link's extent
    shows.
  - 22nd logs no URLs. gpui logs the URL at error level only if NSURL parsing fails.
- **Detection.**
  - Wrap joining works from any row, and `link_at` walks back over `wrapped`.
  - Wide characters and the spacer head are handled.
  - Trimming repeats and keeps balanced parens. Several links per line are found.
  - `row_span` turns the inclusive end into an exclusive one. `cell_exact` does not clamp into the padding.
- **gpui.**
  - A ⌘-click on a link sets `press = None` and returns before any selection. `on_mouse_up` returns on
    `press == None`, so nothing reaches the pty.
  - Plain click, drag and G4 multi-click are unchanged, and a ⌘-click off a link falls through to them.
  - The find bar `occlude()`s, so hovering it clears the link. Copy mode is left on a ⌘-click, as on any press.
  - SharedCore is used correctly: `read_state` in `open_link` is not nested, `link_under` inside `with_state`
    does not touch core, and the shell calls `with_mut` alone, with `cx.open_url` outside it.
- **Settings.**
  - Not written at Ask (`skip_serializing_if`), and read per key. The diagnostics destructure is exhaustive.
  - It has its palette rows and a Terminal page "Links" row. `TERMINAL_EXTRA_LABELS` is not used by egui.
- **egui.** The three `workspace_view.rs` arms are unreachable, and egui load/save round-trips the field.
- **Protocol.** Untouched.
- **Tests.**
  - The core tests are thorough.
  - The gpui tests check `opened_url` cleverly: the second ⌘-click targets a different URL. They also cover no
    bytes written and no drag.
  - No test covers ⌘ pressed after a keystroke, or in an unfocused pane (Minor 1).

## Verdict

**Ready to merge.** None of the findings blocks the merge. Minor 1 (a one-line `hover_listener_mode`) and Minor 5
(check before fetching the screen) are cheap and worth folding in before the Mac run. Minor 2 and Minor 3 are small
hardening fixes.
