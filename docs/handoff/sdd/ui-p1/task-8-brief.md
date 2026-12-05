### Task 8: Usage bars

**Files:**
- Modify: `crates/app/src/quota.rs`, `crates/app/src/status_line.rs`, `crates/app/src/accounts_panel.rs`
- Test: `crates/app/src/quota.rs`, `crates/app/src/status_line.rs` tests

**Interfaces:**
- Consumes: `twenty2nd_usage::{UsageEntry, UsageReport, Window, LABEL_5H, LABEL_WEEK}`, Task 5 `Logo`.
- Produces:
  - `pub const WARN_PCT: u8 = 60; pub const DANGER_PCT: u8 = 85; pub const BADGE_PCT: u8 = 80;` (replacing 80/95; ≥ 86 red, 60–85 yellow; BADGE_PCT lights the ⚙ dot).
  - `pub fn level_color(pct: u8) -> Color32` (Global Constraints levels).
  - `pub struct Bar { pub label: String, pub pct: Option<u8>, pub resets_at: Option<SystemTime> }` (`pct: None` = unknown → grey empty bar, "—").
  - `pub struct ProviderUsage { pub tool: Tool, pub five_h: Option<Bar>, pub week: Option<Bar>, pub all: Vec<Bar> }`.
  - `pub fn provider_usage(entry: &UsageEntry) -> Option<ProviderUsage>` — `None` when `latest` is `None` or `Disabled`; `Unknown` with a `last_ok` uses `last_ok`'s windows; `Unknown` without one gives bars with `pct: None`.
  - `AccountsPanel::active_usage(&self) -> Vec<ProviderUsage>` (one per installed provider, its selected account).
  - `status_line::Part::Usage(ProviderUsage)` drawn as: logo 13 px, 5 h bar 46×6 rounded + % (+ reset text `3h35m`), weekly bar + % (+ `2d7h`); groups separated like segments; the old `Part::Text` quota segment is removed. Priority `prio::QUOTA`; narrow windows drop reset texts first, then the weekly bar.
  - `pub fn draw_bar(painter, rect: Rect, pct: Option<u8>)` in `quota.rs` (track `surface`, fill `level_color`, radius 3).

- [ ] **Step 1: Write the failing tests**
  - `level_colors_at_59_60_85_86`
  - `picks_5h_and_week_by_label`
  - `disabled_or_no_report_gives_no_usage` (Review Focus 2)
  - `unknown_without_last_ok_is_dash`
  - `status_line_has_one_usage_part_per_provider`
- [ ] **Step 2: Run** `cargo test -p twenty2nd quota status_line` — FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test --workspace` — PASS.
- [ ] **Step 5: Commit** `status line and popover: usage bars per provider`.

