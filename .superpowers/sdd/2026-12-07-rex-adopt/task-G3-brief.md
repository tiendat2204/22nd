### Task G3: UNUserNotificationCenter notifier, click routing, system sounds (M)

**Files:** Modify `crates/app-gpui/src/{notify_mac.rs, sound.rs}`, `crates/app-gpui/src/shell/{mod.rs, pump.rs}` (inside A2's mount points).

**Interfaces:**
- Consumes: N2 (`focus_session`, `take_sounds`), `twenty2nd_notify::Notifier`.
- Produces: `notify_mac::UnNotifier` (implements `Notifier`; `available() -> bool` true only inside a bundle with an identifier; otherwise the shell keeps today's `osascript` notifier); authorization requested once on first delivery; `userInfo` carries `session` and the epoch read from an `Arc<AtomicU64>` the pump keeps current; a delegate forwards clicks to a channel drained by the pump: same epoch → `with_mut(|c| c.focus_session(id))`, then `cx.activate(true)` and window focus; other epoch → select the worktree only. `sound::Player`: one coalescing slot; `NSSound soundNamed:` "Ping" (blocked), "Basso" (error), "Glass" (done), nothing for working; played on the main thread.
- [ ] **Step 1: Tests:** `unbundled_build_uses_osascript`, `click_focuses_pane_and_brings_window_front` (fake delegate input), `click_from_other_epoch_only_selects_worktree`, `click_for_closed_pane_selects_worktree`, `sounds_coalesce_to_one_slot`, `no_sound_when_matrix_off`. Hand check (X1 / parity): a bundled build, Claude blocked in a background worktree → notification → click opens that pane.
- [ ] **Step 2–5:** run, GPUI Gate, commit `app-gpui: native notifications that open their pane, sounds`.

