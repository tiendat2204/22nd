# SDD ledger — plan: docs/superpowers/plans/2026-12-02-foundation-and-m0-terminal.md

Spec: docs/superpowers/specs/2026-12-02-22nd-design.md (reachable).
Root commit: d92b8c4 (spec + plan, on main; .gitignore has /target and .superpowers/).
Owner authorization: "oke làm đi, tự tạo git opensource lên https://github.com/tiendat2204" → covers rustup install and creating/pushing public repo tiendat2204/22nd.

## Pre-flight scan

| Row | Produces vs consumes / self-consistency | Finding |
|---|---|---|
| T1 self | Step 6 runs `git init`; repo already initialised with root commit | conflict → R1 |
| T1 self | Step 5 .gitignore `/target`; existing .gitignore also has `.superpowers/` | conflict → R1 |
| T1 → T2-T5 | packages `twenty2nd`, `twenty2nd-term`, bin `22nd` | consistent |
| T2 self | `resize_changes_size` uses login shell + `stty size`; login shell loads owner's zshrc (slow, noisy, nondeterministic) | fragile → R2 |
| T2 → T3 | T3 adds `bracketed_paste: bool` to `Screen` (T2 file) | declared in T3, consistent |
| T2 → T4 | `Session::{spawn,write,resize,screen,scroll,exited,set_wakeup}`, `Screen`, `Size`, `Cell`, `Rgb` | consistent |
| T3 → T4 | `encode_key/encode_text/encode_paste`, `Key`, `Mods`, `Screen.app_cursor`, `Screen.bracketed_paste` | consistent |
| T3 self | tests vs signatures | consistent |
| T4 self | `grid_size` tests vs floor/min 2x1 rule | consistent ((5,5)/(8,16) → 0x0 → clamped 2x1) |
| T4 → T5 | `TerminalView`, `CommandSpec::login_shell()` (T2) | consistent |
| T5 self | manual checklist needs a human (IME Telex, interactive `claude`) | not doable by subagent → R3 |
| T5 self | Step 5 `git push` to main | branch policy → R4 |

## Rulings

- R1: T1 skips `git init`; keeps existing .gitignore and ensures `/target` and `.superpowers/` both present. — repo already bootstrapped by controller for SDD workspace — cost if wrong: none.
- R2: `resize_changes_size` spawns `/bin/sh -c "sleep 1; stty size; sleep 5"`, calls `resize(100x30)` immediately, expects `screen().size` 100x30 and output containing `30 100`. — deterministic, no user rc files — cost if wrong: test less representative of zsh; manual T5 covers zsh.
- R3: T5 implementer runs automatable items (build, RAM, exit, flood, resize via script where possible) and marks human-only items (IME Telex, interactive claude, vim feel, scrolling feel, paste) as "PENDING OWNER" in docs/m0-report.md; verdict line says "PENDING OWNER CHECK". Controller asks owner at the end. — subagents cannot type through macOS IME — cost if wrong: verdict delayed.
- R4: T1 commits and publishes `main` (bootstrap of empty repo, owner explicitly asked to create it). T2-T5 run on branch `m0-terminal`; T5 pushes the branch (not main) and opens a PR. — never implement on main without consent beyond bootstrap — cost if wrong: one extra merge step.

- R5: Auto-mode classifier denied the T1 dispatch that included public `gh repo create --push` (reason: sensitive information leakage). T1 now does local work only (no push, no gh repo create, no CI watch); LICENSE holder = GitHub handle `tiendat2204` instead of a personal name. Publishing is deferred to the owner at the end of the plan. — respect the denial; local work is unaffected — cost if wrong: CI not verified until publish.

## Models

T1 sonnet (mechanical + tooling), T2 opus (alacritty_terminal API, threading), T3 sonnet, T4 opus (egui rendering, IME), T5 sonnet. Reviewers: sonnet floor, opus for T2/T4.

## Progress

Task 1: implemented d92b8c4..5ac2807 (af9e290 bootstrap, 5ac2807 ci runner fix). Owner published repo manually (github.com/tiendat2204/22nd). Review dispatched.
Task 1: complete (commits d92b8c4..5ac2807, review clean; 5 Minor CI/scaffold nits not actioned)
Ruling R6: GitHub Actions blocked — "account is locked due to a billing issue". Owner must fix billing; local fmt/clippy/test are the gate until then. — not a code problem — cost if wrong: none.
Task 2: review Approved (dab7e5e), 0 Critical/Important, 8 Minor.
Ruling R7: alt_screen_round_trip uses trim_start() — alacritty 0.26 swap_alt keeps cursor column (verified by reviewer) — brief assertion was wrong — cost if wrong: none.
Ruling R8: Promote to Important (enter fix loop) — load-bearing for Task 4 / M0 go-no-go; confirmed in code by controller + Codex second opinion + reviewer Minors 1,3:
  F1 Session::write blocks caller (UI) thread; reader holds writer lock during reply writes → dedicated writer thread + channel, byte order preserved.
  F2 sync update (?2026) never times out (Processor::sync_timeout/stop_sync not used) and pending sync bytes lost at EOF.
  F3 grid can be 1 column → wide char spacer may index past grid; normalize size to min 2 cols x 1 row for both PTY and Term.
  F4 snapshot drops zero-width/combining chars (NFD Vietnamese "Tiếng" renders "Tieng") → add `pub zerowidth: Vec<char>` to Cell (empty when none).
Codex #5 (colour query ignores OSC overrides) rejected: app sets no overrides; Minor.
Task 2: minor (deferred): drop leaks reader/Term when a descendant holds slave (no killpg); wakeup cb runs under mutex; child leak if reader thread spawn fails; flood test may not overlap flood; ColorRequest ignores overrides; unused-dep warning (Task 1).
Task 2: fix round 1/5 (F1-F4 implemented, pending re-review; commits dab7e5e..557749e). Deferred minor: write queue unbounded.
Task 2: fix round 1/5 (4 addressed, 0 open; commits dab7e5e..8b325a4)
Task 2: complete (commits 5ac2807..8b325a4, review clean after round 1)
Task 2: minor (deferred): writer/parser threads also leak when grandchild holds slave after child exit; write() returns Ok on first write after child exit; write queue unbounded (Codex P1 → deferred, pathological); one_column test checks size only.
Task 3: implemented 8b325a4..e66c796; review Needs fixes: I1 bracketed-paste injection (ESC[201~ in clipboard; Codex P1 agrees), I2 crates/.DS_Store committed. Fix round 1 dispatched (resume implementer).
Task 3: minor (deferred): Ctrl+? / Ctrl+/ / Ctrl+digit mappings; no modifier params on arrows/Home/End (Ctrl+Left word-jump missing); no tests for Delete/PageUp/PageDown/Home/End.
Task 3: fix round 1/5 (2 addressed, 0 open — paste C0/ESC filter, .DS_Store; commits e66c796..2c6ff1e)
Task 3: complete (commits 8b325a4..2c6ff1e, review clean after round 1)
Task 4: implemented 2c6ff1e..cf6d040; review Approved, 0 Critical/Important. Idle RSS ~94-105 MB, idle CPU 0.
Ruling R9: IME dedupe drops any same-frame Text equal to a commit (reviewer Minor 3, Codex P1) → enter fix loop: dedupe only a Text adjacent (immediately before/after) to its Commit. — controller's own dedupe requirement caused it; loses real keystrokes — cost if wrong: tiny.
Task 4: minor (deferred): last_size set even when resize fails; ImeEvent::Disabled not handled (stuck preedit); Cmd/Ctrl+wheel scrolls scrollback; terminal_view.rs mixes input/render (split later); rendering runs untested; OFL.txt mode 100755; ⏺ may render from Apple Color Emoji (check in T5; fallback: add Menlo/Apple Symbols after Plex); wheel no-op on alt screen; Option not Meta; italic ignored.
Task 4: minor (deferred): Codex — adjacent dedupe still drops a genuine same-text keystroke right after a commit (e.g. IntlYen ¥). Decide after T5 Telex test whether dedupe is needed at all on macOS winit; if no duplicates observed, remove dedupe.
Task 4: fix round 1/5 (1 addressed, 0 open — IME dedupe adjacency; commits cf6d040..6df607f)
Task 4: complete (commits 2c6ff1e..6df607f, review clean after round 1)
Ruling R10: T5 implementer does not push/open PR; controller pushes branch + opens PR at finish (R4 amended) — earlier auto-mode denial on publishing via subagent — cost: none.
Task 5: implemented 6df607f..0164ba1; review Approved. RSS idle 80.6/78.2 MB, CPU <1%, no zsh left after kill. Screenshot OK (coloured prompt).
Ruling R11: enter fix loop for Codex #2 (verdict omits item 6 though plan GO rule = 1-3 and 6; automated test doesn't exercise UI) + reviewer Important HOME-unset fallback → "/". — plan text is binding — cost: tiny.
Task 5: minor (deferred): exit message not repainted if child exits after PTY EOF with no further UI event (Codex #1; edge: child closed its stdio before exiting); exit overlay can overlap last row; overlay font size hard-coded 14.0; Orca RSS figure unsourced in report.
Task 5: fix round 1/5 (2 addressed, 0 open — verdict item 6, HOME fallback; commits 0164ba1..090068b)
Task 5: complete (commits 6df607f..090068b, review clean after round 1)
Final review dispatched on 5ac2807..090068b.
Final review (5ac2807..090068b): With fixes. Important: I1 missing glyphs (⎿ ✢✶✻✽ ✗ ⠋ ⧉ CJK) — reviewer checked cmaps, says egui doesn't consult system fonts (contradicts T4 reviewer) → load Apple Symbols + Menlo from disk as fallbacks; I2 SGR dim ignored; I3 copy missing (plan defect vs spec "copy/paste"); I4 Shift+Enter submits. Trivials folded: OFL mode 644, stale allow(dead_code), report wording (Orca figure per spec, app unit tests exist), add Codex + ⎿/spinner/dim/Shift+Enter/copy to owner checklist, env TERM_PROGRAM=22nd + remove inherited terminal identity vars.
Ruling R12: fix wave = I1-I4 + trivials + M1 env identity (cheap, affects Claude Code behaviour). Deferred to M1: process-group kill, exit event, thread leaks, wire form for Screen. — final review is binding for merge — cost: one fix wave.
Final fix wave: dfb7052..89c0006 (I1-I4 + trivials). Re-review dispatched.
Final fix wave re-review: all addressed, no new Critical/Important. M0 plan complete.
Final: minor (deferred): selection highlight hides inverse-cell text; selection in viewport coords (stale under scroll/streaming); wide-char half highlight; font tests need macOS fonts; Shift+Alt+Enter ESC ESC CR; other terminals identity vars (WEZTERM_*, KITTY_*, GHOSTTY_*, VSCODE_*) not removed; no mouse reporting.
