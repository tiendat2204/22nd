### Task C7: `core::terminal::find`: find model, debounce, search, spans (M)

**Files:**
- Create: `crates/core/src/terminal/find.rs`
- Modify: `crates/app/src/find_bar.rs` (keeps the bar consts `BAR_W` … `COUNTER_W`, `show`, and a thin `update(ui, backend, id, screen, focused) -> Outcome` that builds a `FindFrame` and requests the repaint); `crates/app/src/terminal_view.rs` (the `find` field moves into `TerminalState`)
- Test: find_bar's pure tests (~16: `counter_text`, `spans`, `search_screen`, `fold`, `rebase`, debounce), plus core twins of its frame tests whose assertions are about matches, current index, `Outcome` or the search calls on the fake backend

**Interfaces:**
- Consumes: C5 `commands::Platform`; C6 `TerminalState`; `twenty2nd_client::{Backend, SearchPoll, SearchResult}`; `twenty2nd_term::{Match, Screen, SearchOpts}`.
- Produces `twenty2nd_core::terminal::find`:
  - `DEBOUNCE = 0.15`, `MAX_WAIT = 1.0`, `CAP = 1000`, `LOST_RETRY = 1.0`, `LOST_RETRIES = 5`.
  - `Outcome { close, scrolled, pressed }`, `Inflight`, `FindBar` (every field and private method of today's `FindBar`), with the public API kept: `new`, `on(platform)`, `matches`, `current`, `focus_field`, `terminal_clicked`, `terminal_has_keys`, `counter`, `query_mut() -> &mut String`, `case_sensitive_mut()`, `visible_only_mut()`, `want_focus_take() -> bool`.
  - `pub struct FindFrame { pub now: f64, pub pass: u64, pub focused: bool, pub nav: Option<bool>, pub close: bool, pub user_input: bool }`.
  - `pub struct FindUpdate { pub outcome: Outcome, pub repaint_after: Option<Duration> }`.
  - `pub fn update(&mut self, frame: FindFrame, backend: &dyn Backend, id: SessionId, screen: &Screen) -> FindUpdate`. `track_focus` takes `(pass, focused)` and `track_output` takes `(user_input, backend, id, screen)`. When both the debounce and the lost-search retry want a repaint, `repaint_after` is the smaller of the two.
  - `counter_text`, `fingerprint`, `view_hash`, `Span`, `spans`, `search_screen`, `fold`.
- Produces the order of the app adapter `find_bar::update`, which must not change:
  1. If `focused`: run `consume_view_key` FindPrev/FindNext. Then, if `!bar.terminal_has_keys()`: Shift+Enter, Enter, Escape (sets `nav`/`close`).
  2. Then compute `user_input` from the remaining events (today's `matches!` set, plus `smooth_scroll_delta != 0` or `pointer.any_down()`).
  3. Then `pass = ctx.cumulative_pass_nr()` and `now = input.time`.
  4. Then `core.update`, then `request_repaint_after` when `repaint_after` is `Some`.

- [ ] **Step 1: Write the failing tests:** move the pure tests. Add core twins of the frame tests (same names) driving `FindFrame` sequences with `FakeBackend`. New:
  - `debounce_reports_repaint_after` (query typed at `now = 10.0` → `repaint_after ≈ 0.15 s`; at `10.2` the search starts; Review Focus 5).
  - `consumed_keys_do_not_count_as_user_input` (app-side: an Enter consumed for navigation leaves `user_input` false when it was the only event).
- [ ] **Step 2: Run** `cargo test -p twenty2nd-core terminal::find`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test -p twenty2nd find_bar` (all 33 still pass) and the Gate.
- [ ] **Step 5: Commit** `core: find model with explicit frame inputs`.

