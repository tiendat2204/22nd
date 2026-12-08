# Rex parity batch G progress
Research 60466cd (research.md). Controller calls + waves: g-batch.md. Base: gpui-port after F1/F7 (F3, F5 still in fix/review on rx-f3/rx-f5).
G1 done 831bc12 → review Ready (minors: no opt-out for ^A in vim/tmux → owner; copy-mode precedence untested; raw bytes in test; stale docs) → merged (conflicts features 0..16, state.rs, core.rs set_features; controller gate fmt, clippy, core 945/8 G30, gpui cross-clippy) + rx-g1b minors 3/4 merged.
G4 done 79167c5 → review dispatched. G7 dispatched (rx-g7 off 0dbfa26).
Codex round 2: #1 copy mode `g V G y` before g's frame → anchor at old top, short yank silently → CONFIRMED → F3 fix round 3 on rx-f3b (queue keys while scroll target unconfirmed). #2 QuickView reused view by id across lineages → CONFIRMED, fixed rx-f5c (fresh state → new view, like shell panes; gpui test, Mac-only) merged.
Codex round 3: #1 = round 2 #1 (fixed on rx-f3b 0fbe421: keys queue while a scroll target is unconfirmed). #2 copy mode exits at once on an already-exited pane → CONFIRMED (spec meant live→ended) → F3 round 4 on rx-f3b.
G4 review Ready (M1 pre-existing drag uses live screen → follow first; M2 unit lost on drop; M3/M4 tests) → fix round 1 + merge gpui-port sent.
G7 done 0ae58b5 (SettingAction::Theme; rows behind full_palette) → review dispatched.
F3 round 4 e170e40 (copy an exited pane) → rx-f3b merged 487e8d0; controller gate fmt, clippy, core 954/8 G30, gpui cross-clippy.
G4 fix round 1 (dd21df5 merge + 14ffcdb: follow before drag_to, unit kept on drop, copy-mode double-click test, 4+ clicks) → merged.
G7 review Needs fixes (I1 "Dark theme:" rows outscore "Colour scheme" for dark/light) → fix round 1 sent (relabel "Theme: <name> (dark)").
G5 dispatched (rx-g5). G6 dispatched (rx-g6).
G7 fix round 1 (63adb06 merge + dff11df: relabel + THEME_PENALTY, no-op pick) → merged (tree == rx-g7). G2 dispatched.
G6 review Ready (M1 palette alias, M2 tab target, M3 tests, M4 ZWJ cut) → fix round 1 967cd48 (+ merge c4fcc67); waits for G5 (append order).
G2 review → fix round 1 f752185 (M1 0700/owner/symlink/sticky parent, M3 no save when pane can't take it, M4 tests, M6 wording; M2/M5 later) → merged c61bb9e.
G5 review Needs fixes (I1 duplicate macOS "Enter Full Screen" in View menu; M2-M4) → fix round 1 sent. G3 dispatched (rx-g3 off c61bb9e). G8 dispatched (rx-g8 off c61bb9e).
G5 fix round 1 43f37a6 (+ merge 972c779): menu Full Screen item dropped (macOS supplies it), ⌘0 no-op test, find bar user input on scroll, Select All live_cursor → merged (tree == rx-g5).
G6 merged after G5: controller resolved append conflicts in rx-g6 (G5 then G6, PALETTE_ONLY 11); gate fmt, clippy, core 1028/8 G30, gpui cross-clippy → merged (tree == rx-g6).
Docs 3ad6eaa (handoff F3/F5 filled, batch G section, KNOWN-GAPS G86-G117; G3/G8 TODO(controller)) → merged. Usage limit hit: G3 (rx-g3) and G8 (rx-g8) agents stopped mid-implementation; resume from their worktrees.
G8 resumed → done 46a2878 (+ merge 07fa3fe; Features flag autobalance_splits → 18; user_sized on splits; manual Balance clears) → review dispatched.
G3 resumed → done ffa2d55 (+ merge 88bd98d; links.rs, links_open_apps Ask/Always/Never, Dialog::OpenLink band, egui 3 unreachable arms) → review dispatched.
G3 review Ready (minors) → fix round 1 e97f48c (hover input-modality independent + shell forwards modifiers, opens underlined link, decoded file path + runs-code warning, ⌘ double-click, cheap pointer moves, linear trim; 7/8 later) → merged.
G8 review Needs fixes (I1 nested dragged divider moves) → fix round 1 9872252 (row-wise balance, pinned dividers, autobalance_from on close, M3 poll) → re-review.
G8 re-review Needs fixes (R1 Undo Close moved dragged divider; R2 clamp panic) → fix round 2 801742b (+ merge 3b17c78) → merged.
Codex R2: #1 hover link cache from a newer screen than painted → REJECTED (one-frame window, programs get no pointer events, web links are what the program could print anyway; file/mailto still Ask with exact URL) → gap. #2 file link fragment hid .command warning → CONFIRMED, fixed rx-g3b 2c77f02, merged.
Controller gate after G8: fmt, clippy, core 1066/8 G30, egui 373/2 known, gpui + daemon/client/agent cross-clippy clean.
Docs2 8b37508 (G3/G8 filled, G118-G129) → merged. Batch G complete; push/main merge wait for owner OK.

## Mac run 2026-12-08 (controller on the Mac)
- daemon `stalled_client_memory_is_bounded`: test bound outdated (F1 adds a Report per exiting session) → bound per kind per session (df7af11, 6182962).
- core paste: fixtures were 0755 (tempdir) → 0700 subdir (cea094c); plus refuse group-writable non-sticky parent (8c2b0b0, from Codex review).
- Ghostty: 3 test assumptions pinned to Mac-captured bytes; real gap fixed: alt-screen resize kept prompt marks (f010537, review Ready). Lows L1–L4, N1 (test name), N2 (SGR 21 differs per engine, GE5 report wrong) → KNOWN-GAPS.
- Codex #1 (not fixed, owner call): deleting a worktree after an app restart misses sessions parked by the previous app run (daemon has no parked-list API); they run in the deleted dir until the undo TTL (≤600 s).
- Workspace: no other failures; G30 8 tests pass on Mac. measure-rss skipped (drives GUI via System Events).
