# Rex parity batch 2 progress
Owner 2026-12-07: "check còn task gì cho macOS để như Rex thì làm luôn; mai chỉ review + test".
Survey: ../rex-parity-survey.md (top-10 all DONE; batch (b) chosen; (c) waits: program resume/OSC 7577, sidebar tabs,
title-row dot, copy mode, rebindable keys, Quick Terminal, ports chip, Insert Path, bash/fish marks, daemon gaps,
G07, menu bar, low-value visuals, kitty).
Controller calls: new commands GPUI_ONLY palette-only (no chords; ⌘↩ best-fit = owner choice); stretch item 8 (themes
in palette) skipped. Dispatched E1–E7 off gpui-port 9e9c6dd, each with implementer → reviewer → ≤5 fix rounds.
Append-point conflict plan (Command/PALETTE): merge order E3 → E2 → E6; others any order.
OWNER: also build the (c) big items now (program resume, sidebar tabs, copy mode, rebindable shortcuts, Quick Terminal, ports chip, menu bar); Mac tomorrow = test+review only. Designs/controller calls: f-batch.md. F1/F2/F4/F6 dispatched off 9e9c6dd now; F7, F3, F5 after F4 merges.
OWNER: "chia lại sub agent tránh tràn ram" (RAM 1.9/15.7 GB free, 37 rust procs 6.4 GB). Stopped E1, E2, E4, E5, E6,
F1, F2, F6 (state kept in worktrees; resume via SendMessage). Running cap = 3 agents, CARGO_BUILD_JOBS=4, cargo
serial per agent. Running: E3, E7, F4. Queue (one in when one finishes): E4, E5, E6 (were at their gate) →
E1, E2 → F2 → F1 → F6 → F7 → F3 → F5. Reviews count toward the cap (reviewers mostly read; cargo only if needed).
E3 review Needs fixes (I1 no gpui test runs the palette-only commands) → fix round 1 2bbf1d3 controller-checked → merged 229f30a. NOTE for E2/E6/F*: no_keys_reach_ptys_from_new_chords asserts the chord-less skip list (BalanceSplits|SplitBestFit) — extend it for new palette-only commands. Owner Qs: ⌘↩ for best fit; M2 no fallback dir; M3 group splits.
E7 review Needs fixes (I1 held phase dropped when detector kind None; minors M3/M5 asked; M4 owner; M6 variation-selector channel + M7 subdivision flags → gap) → round 1 sent.
E4 review Needs fixes (C1 fish injection via single quotes → backslash-escape + refuse control chars; I1 drop leaves launcher/popover open but steals keys; I2 gpui internals undocumented) → round 1 sent.
F4 review Needs fixes (I1 flows guard panics on ReloadKeybindings; M2 doc moved; M1 alt chord; M3 tests) → round 1 sent incl. merging gpui-port into rx-f4 per review's instructions.
E7 re-review Ready → merged 05b371c. Gaps to log: E7 M1 (double banner windows), M2 (released banner old message), M4 (owner: kind.or(last)), M6 (variation selectors invisible channel), M7 (subdivision flags split); notify crate banner sanitize strips ZWJ.
Codex stop-hook (round 2) on E7: #1 notify_tick polls held phases before tick_phases cancels on change — CONFIRMED; #2 held phase judged under now_kind not stored kind — CONFIRMED. → E7 fix round 2 on rx-e7b off gpui-port. F4 round 1 (cd96e51 merge + a61ff17) and E4 round 1 (49021b2) → re-reviews. E5 done a303405 → review queued.
F4 re-review Ready → merged 1db53ea. F7/F3/F5 unblocked (effective_chord API: twenty2nd_gpui::keymap::effective_chord; new commands append to IDS end; menu::install re-run after rebind).
E7 fix round 2 (Codex #1 settle_phases before poll; #2 stored kind at release) 8630571 controller-checked → merged fccf7dc.
E5 review Ready → merged 13c85d6. Minors → gaps: no flows test for real panes (shell/mod.rs:933), mouse-up-outside untested, double/triple-click word/line select missing (Rex parity), toggle maybe below fold in test.
E4 re-review Ready → merged 7946017. Gaps: N1 fish noncharacter markers U+FDD0.. (refuse cheaply later), N2 bidi chars, N3 legacy multibyte locale; popover/menu close untested; hand check fish/zsh/tcsh injection names. E5 merged.
E6 merged gpui-port into rx-e6 (4eaadb8: CopyDebugInfo after ReloadKeybindings, IDS copy_debug_info, PALETTE_ONLY + flows guard) gate clean → review dispatched. E1 done 0b9a5b6 (OSC 7501 title names tab/header, flag program_status) → review dispatched. E2 resumed (merge gpui-port first, append after ReloadKeybindings/CopyDebugInfo).
E6 review Ready (M1 theme ids leak file names, M2 copy_on_select missing, M3 reconnecting, M4 test) → fix round 1 0b65d11 controller-checked → merged (tree == rx-e6 outside .superpowers). NOTE F1/F2/F5: diagnostics.rs destructures Settings exhaustively — add new settings fields there.
E1 review Ready (M1 Done title sticks → controller: title names tab only while record live; M3 flag-off test) → fix round 1 sent. Gaps: M2 blocked child title after root gone (needs proto), M4 ⌘K/Activity show session name not program title.
E2 done (e3a829c, merge a52bdab, dde8791) → review dispatched.
E1 fix round 1 96d130c (title only while record live; real flag-off test) → merged 978b175. Controller gate on 978b175: fmt OK, clippy OK, core 809 passed / 8 G30.
F1, F2 worktrees were clean → fast-forwarded to 978b175; F2 resumed, F1 resumed (running: E2 review, F2, F1). F6 has an uncommitted proto test (30 lines) — resume after one finishes.
E2 review Ready (M1 placeholder mute lost, M2 moved pane carries mute → controller: takes dest tab state, M3 late banner after unmute, M4 glyph Mac check, M5 tests) → fix round 1 (merge 48de5d5 of 978b175 + e7ffbeb) gate clean (core 824/8 G30, notify 66) → merged (tree == rx-e2). Order now …ReloadKeybindings, CopyDebugInfo, MuteTab, MarkTabUnread.
F6 resumed (running: F2, F1, F6).
F2 done b2e16fd → review Needs fixes (I1 static 3-field TabStatus in app-gpui sidebar.rs breaks after E2 merge silently; M1 mute mark in sidebar row; M2 tab_bar capsule_mark; M3/M4 tests) → fix round 1 sent (incl. merge gpui-port 15d42a7; order …MarkTabUnread, ToggleSidebarTabs).
F1 done 97d8815 (DaemonMsg::Resume at 15; resume_agents BoolKey) → review dispatched (security focus).
F6 done 1de6d89 (DaemonMsg::Ports at 15; proc_pidfdinfo hand-declared struct 792B) → review dispatched. Proto order F6 → F1: F1 must move Resume to 16 in its fix round/merge.
F2 fix round 1 9c7375e (merge 15d42a7 + I1 unwrap_or_default + M1 mute mark in row + M2 + tests) controller-checked (I1 line, IDS order) → merged (tree == rx-f2). Order now …MuteTab, MarkTabUnread, ToggleSidebarTabs; PALETTE_ONLY 7. Gaps: Settings window row for sidebar_tabs later.
F7 dispatched (rx-f7 off 48cf4d2).
F1 review Needs fixes (I1 resume typed before prompt/cwd confirmed → tmux in .zshrc gets it; I2 alias can add skip-permissions flag → `command claude`; I3 reopen erases account) → fix round 1 sent; merge with F6 later (Resume → 16).
F6 review Needs fixes (I1 old protocol-7 clients reconnect-loop on unknown variant 15 → client read_loop skips undecodable whole frames; struct layout verified vs proc_info.h) → fix round 1 sent. Gaps: servers outside session (setsid/tmux/brew/docker/sudo), non-loopback bind, pre-F6 apps must quit.
F6 fix round 1 fb907a7 (proto read_payload + client skips undecodable frames; listen_port pure + fixtures; 2000 cap) controller-read → merged 0576e5f (conflicts features.rs flags + tests/models.rs union; flag count test 13; controller gate: fmt, clippy, core 836/8 G30, proto/agent/client ok, gpui + daemon/client mac cross-clippy clean).
F1 fix round 1 6df4c7c (OSC 7 prompt gate, 10 s drop; `command claude`; account kept; takeover no wipe) → merging gpui-port (Resume → 16) → then re-review (security).
F7 done 17084bd → review dispatched. F3 dispatched (rx-f3 off 0576e5f).
F7 review Ready (key: window handles ⌘ chords before NSMenu in pinned gpui; M1 menu could show ⌘W/⇧⌘W/⌘. → Mac hand check; M2/M3 tests; M4 reserve ⌘H/⌥⌘H/⌘M) → fix round 1 26b60db + merge 7801660 → merged (tree == rx-f7).
F1 merge fa06f5d (Resume 16) → re-review Needs fixes (I: fish abbr expands after `command` → `/usr/bin/env 'claude'`; minors: takeover baseline, OSC 133 tie, symlink, account lost) → fix round 2 sent.
F5 dispatched (rx-f5 off gpui-port after F7).
F1 fix round 2 58e5448 (`/usr/bin/env 'claude'`; takeover baseline for unknown slots) → merged (clean with F7). Controller gate: fmt, clippy, core 851/8 G30, proto/agent/client ok, gpui + daemon/client/agent mac cross-clippy clean.
Docs agent dispatched: KNOWN-GAPS + handoff Mac run list for batch E + F1/F2/F4/F6/F7 (F3/F5 appended after they merge).
Docs f2536c9 (KNOWN-GAPS G44–G85, handoff "Night of 2026-12-07" Mac run list; F3/F5 TODO(controller) placeholders).
F3 done 6f39585 (copy mode; chord ⇧⌘X since ⇧⌘C = Show Changes — owner may rebind via keybindings.json; Features::copy_mode, flag count 14) → review dispatched.
Disk: D: was 2.8 GB free → deleted build caches of merged tasks in 22nd-targets (br*, d1, e1–e7, f1, f2, f4, f7, ge5–ge10, x1*, review-*) → 58 GB free. Kept controller, main, f6, ge11, ghostty-prefix, gpui-mac-check, mac-check.
F3 review Needs fixes (C1 big yank fills clipboard with blanks silently; I1 trimmed top undetected) → fix round 1 eda3c02 → re-review Needs fixes (I: learned top extrapolated count-cap wrong under Ghostty page trims → valid yank refused; minors) → fix round 2 sent.
F5 done 5ea1c55/e132103/305932f → review Needs fixes (I1 earlier quick shell killed at launch if toggled before take-back — data loss; I2 setFrame inside gpui update → stale size; I3 F1 merge needs Spawned.resume_cwd) → fix round 1 sent (incl. merge gpui-port).
OWNER (going to sleep 5 h): "cứ dựa theo rex mà làm đi"; "research xem rex còn gì áp dụng được nữa không (uiux)"; "research xong thì tự phân tích làm nhé" → research agent → rex-parity-3/research.md, then controller picks + builds batch G. Push/main merge still wait for owner OK.
F5 fix round 1 (42aa8ac merge + 7c118eb) → re-review Ready (minors) → fix round 2 6fd8ae3 → merged (tree == rx-f5).
F3 fix round 2 4bc389b (no count-cap extrapolation; cancel texts; interrupted-yank warnings; tick on skipped frames; 10k-line cap) → re-review 2 dispatched.
F3 re-review 2 Ready (minor: rare false "N lines not available" on Ghostty → gap) → merged 4d05990 (conflicts with F5 appends resolved: …ToggleSidebarTabs, ToggleQuickTerminal, CopyMode; flag count 15). Controller gate: fmt, clippy, core 936/8 G30, gpui cross-clippy clean.
Codex stop-hook round 1 on F5: #1 failed quick attach never retried → CONFIRMED, fixed rx-f5b (attach on each settled list; test red→green) merged 76aaa22. #2 hotkey uses ANSI key positions (AZERTY ctrl-a = Q) → REJECTED for now: documented limitation in F5 report; layout-aware lookup (TIS/UCKeyTranslate) is a Mac-only change to do after the Mac run → KNOWN-GAPS.
