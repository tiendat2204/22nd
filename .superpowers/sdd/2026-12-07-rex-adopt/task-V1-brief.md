### Task V1: Activity list model (S)

**Files:** Modify `crates/core/src/models/activity.rs` (pure part).

**Interfaces:**
- Produces: `pub struct ActivityItem { pub worktree: PathBuf, pub worktree_label: String, pub tab_label: String, pub pane: PaneId, pub session: SessionId, pub status: PaneStatus, pub msg: Option<String>, pub since: Option<f64> }`; `pub struct ActivityRow { pub item: ActivityItem, pub age: String }`; `pub fn activity_rows(items: Vec<ActivityItem>, now: f64) -> Vec<ActivityRow>`: Waiting (blocked) → Error → Done → Running; Idle and None left out; oldest `since` first within a state; `age` via `models::clock` short form ("now", "45s", "4m", "2h").
- [ ] **Step 1: Tests:** `orders_blocked_error_done_working`, `idle_and_none_excluded`, `oldest_first_within_state`, `age_text_short_forms`.
- [ ] **Step 2–5:** run, Main Gate, commit `core: activity list model`.

