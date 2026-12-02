# M0 terminal spike report

Verdict: **PENDING OWNER CHECK**. Automated checks pass; the go/no-go rule (items 1-3 and 6 pass) needs the owner to confirm items 2 and 3 by hand.

## Checklist

| # | Item | Result |
|---|------|--------|
| 1 | zsh prompt, colours | PASS (automated launch; screenshot shows coloured prompt in `~`). Owner glance recommended. |
| 2 | `claude` UI, arrows, Ctrl+C | PENDING OWNER |
| 3 | Vietnamese Telex `Tiếng Việt có dấu` once, correct | PENDING OWNER |
| 4 | vim open/edit/`:q` restores screen | PENDING OWNER |
| 5 | Resize reflows, `tput cols` matches | PASS (automated: `resize_changes_size`); visual check PENDING OWNER |
| 6 | `yes \| head -200000` stays responsive | PASS (automated: `flood_does_not_block`); visual check PENDING OWNER |
| 7 | Wheel scrollback after long output | PENDING OWNER |
| 8 | Multi-line paste into `cat` | PENDING OWNER |
| 9 | `exit` shows "process exited (code N)", no crash | PASS (automated: `exit_is_reported`; message string unit-tested); visual check PENDING OWNER |

All automated tests are in `crates/term/tests/session.rs`.

## Resources (release build, idle at zsh prompt)

- RSS: 80.6 MB at ~3 s, 78.2 MB at ~10 s.
- CPU: 0.8% at 3 s, 0.4% at 10 s.
- stderr: empty (no panics).
- Quit: killing the process left no zsh child behind.
- Context: spec target is at most 150 MB total (daemon + 3 terminals). Orca measured about 983 MB on this machine. One terminal window alone uses about half the budget, so watch this at M1.

## Owner to try

2. Run `claude`. Check the UI is intact, arrows move in menus, Ctrl+C interrupts. Look at whether the bullet glyph renders at an odd size (Apple Color Emoji fallback).
3. Switch to Telex, type `Tiếng Việt có dấu` at the prompt (`echo ` first). Each character must appear exactly once (IME dedupe question).
4. Run `vim`, type some text, `:q!`. The previous screen must come back. Note: Option is not Meta.
7. Run `seq 1 5000`, scroll the wheel up. Known: the wheel does nothing on the alt screen (vim, claude).
8. Run `cat`, paste multi-line text, press Ctrl+D. Lines must arrive intact.
5/6/9 visual: drag-resize the window and run `tput cols`; run `yes | head -200000`; run `exit` and look for "process exited (code 0)" in dim text.
