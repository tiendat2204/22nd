# M5 backend ledger

Owner asked to parallelize. Backend-only pieces started before M4 UI lands (no conflicts with m4-r app drawing or fix wave):
- m5-usage: new crate twenty2nd-usage (Codex app-server rateLimits; Claude Keychain token → usage endpoint, scoped exception per spec)
- m5-search: term scrollback search + git changed-files/diff (new files only)
UI wiring later (status bar quota segment, Accounts screen quota, Cmd+F bar, diff view).

## 2026-12-03 controller
- m5-notify: review → fix round 1 → merged into m4. Codex #1 (Done lost when detector sends NoAgent with kind None) confirmed, fixed in m4 5a4f1fb + test.
- m5-search: review → fix round 1 → merged into m4 (044aa78).
- CODEX-REJECT #2 (handoff rollback restores trimmed scrollback): pre-existing B2 code, not in this diff; per ruling R12 goes to the daemon-hardening list for the final review.
- CODEX-REJECT #3 (oversized screen handed over blank): deliberate B2 design ("better a blank screen than a failed upgrade"); R12 → final review list.
- CODEX-REJECT #4 (delete preview omits ignored files): already fixed by fix wave item 1 (25e169d), pending merge.
- fix wave (rounds 1-2) merged fd8df47; m4-r (+fix round 1) merged 3d58c22 (workspace 699/0); m5-usage (+security fix round 1) merged.
- Codex round 2: #4 nested repos count all local branches, #5 --no-textconv in file_diff, #6 classify = socket accepts → fixed 4ea76b7.
- CODEX-REJECT #1 (spawn pending during delete): unsure; app-side race window narrow, logged for final review / deferred list.
- CODEX-REJECT #2 (background job groups not checked by terminate): scope; needs session-wide pgid enumeration, deferred list.
- CODEX-REJECT #3 (unconfirmed kill removed from registry): R12 daemon-hardening → final review.
- Merged into m4: m5-accounts fix2, m5-diffview (+fix1), m5-notifywire (+fix1). Workspace 798/0 before notifywire.
- Codex round (accounts/CHANGES): #1 Cmd+W under CHANGES, #2 login under CHANGES, #4 conflicted diff → fixed on m4. CODEX-REJECT #3 (daemon refuses login spawn after Accounts closed): narrow race during upgrade drain; error shown on status line, user retries; deferred list.
- Codex usage rounds: generation-gated publish, backoff over queued refresh → fixed.
- m5-find (+fix 1, 2) merged 85350b9; m5-groups (+fix 1) merged 2c0b315; workspace 890/0 x2.
- Codex round (groups+find), all confirmed, queued for the post-final-review fix wave (launcher track is editing the app now):
  1. close dialog stores tab index / uses current focus → capture session ids + epoch at open (MUST, destructive).
  2. find highlights drift while viewport scrolled back (mirror only carries viewport) → track content revision.
  3. inactive group's find field keeps egui focus after group switch.
  4. narrow group tab bar drops Close Group → compact/overflow controls.
- Owner decision 2026-12-03: closing a group merges its tabs into the neighbour, kills nothing (kept).
- 2026-12-04: full workspace 966/0 x2 on m4 4724ea9. Owner asked for a Windows version; brainstorming started (open question: native PowerShell vs WSL for claude/codex).
- Codex (find, deferred): #2 daemon-mode Find doesn't refresh when the match arrives off-screen while scrolled back over identical rows (needs a buffer revision on screen updates, protocol change); #3 in-process Find one-row shift when output lands between the last tracker update and an Enter-triggered search. Both narrow; queued for the next Find round.
