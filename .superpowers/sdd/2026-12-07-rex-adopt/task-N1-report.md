# Task N1 report
Status: DONE. Commit on rx-n1 (see `git log`): "notify: per-state matrix, error and notice policy". Files: crates/notify/src/policy.rs, crates/notify/src/lib.rs (re-export Phase). config.rs untouched (A0 fields sufficed, no helpers needed).

## What
- `Phase`, `Event::Phase`, `Event::Notice`, `Reason::{Blocked, Error, Notice}` (appended), `Policy::{set_matrix, wants_sound, badge_counts}`.
- Matrix off (default): Phase events ignored, no gating, rules byte-for-byte as before (all existing tests unchanged and pass).
- Matrix on: Blocked/Error/Done notifications require `config.matrix.<row>.notify`; unread (Dock badge) only if `.badge`; State-derived Waiting/Bell map to the blocked row, State Done to done row. Body = `msg` (else label). Error title "<Agent> hit an error"; own debounce group (10 s). Phase::Done fires immediately (no MIN_HOLD gate; hook-reported).
- Notice: obeys `osc_notify` (Off / Agents needs a kind / All), notifications_enabled, kind switches, focused-pane suppression (dropped, not deferred); limits NOTICE_PER_SESSION 10 s, NOTICE_GLOBAL 60 s x NOTICE_GLOBAL_MAX 6. Title = pane label, body = text, worktree in Notification. Notices independent of the matrix flag.
- Sounds off by default: StateMatrix default has sound=false everywhere; `wants_sound` is false with matrix off or notifications disabled.

## Tests
8 new (the brief's list + one global-cap check) in policy.rs; `cargo test -p twenty2nd-notify` 49 pass. Gate: fmt, 3x clippy -D warnings clean, workspace tests ok, check-standalone ok, light-scheme twenty2nd ok. Skipped red-first run (wrote tests with code).

## Concerns
- Working never notifies even if `matrix.working.notify` is set: no Working reason in the spec'd Reason list. Say if wanted.
- Flake: one concurrent full run saw 2 failures in twenty2nd workspace_view tests (split_group..., title_row_shows_tab_capsules); both pass on rerun and on baseline.
- Notice reuses the sound/badge decision as "counts as unread" always; N3 should decide sound for notices (wants_sound takes a Phase only).
- Test-first order not demonstrated.

## Owner hand checks
None (pure logic).

## Fix round 1
- Added `Reason::Working` ("<Agent> is working", debounce group 4, `last_notified` is `[_; 5]`, `phase()` = Working); early return removed. Off by default (`matrix.working.notify` false), so default behaviour is unchanged. `badge_counts`/`wants_sound` apply to Working like any row (matrix off: no badge for Working, no sound).
- `wants_sound_for(&Notification)`: maps `reason.phase().unwrap_or(Blocked)`. Call it only on Notifications returned by observe/poll. Notice counts as unread only if `badge_counts(Blocked)` when the matrix is on; with it off, as before (documented in code).
- `notice_flood_is_rate_limited` now `assert_eq!(got, 3)`; comment fixed (8 sessions).
- 7 new tests: state-derived Waiting/Bell vs `blocked.notify=false`, notice vs notifications_enabled / per-kind switch, focus-suppressed notice not consuming budget, per-session window expiring at +10 s, Phase with `kind: None` dropped, Notice with matrix off and sound/badge following Blocked when on, untyped notice keeps tracked kind, text caps. 56 notify tests pass; full gate green.
- Caps: title 128 chars, body 256 chars (char-boundary safe) on every Notification.
- Untyped notice (`kind: None`) no longer overwrites a tracked session's kind (gating still uses the event's kind).
- Note for N2: `Phase::Done` fires immediately and State-derived Done fires after MIN_HOLD, both in debounce group 1 (10 s). If they are more than 10 s apart the user gets two Done notifications.
