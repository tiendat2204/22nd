### Task C9c: diff view state (S-M)

**Files:**
- Create: `crates/core/src/models/diff.rs`
- Modify: `crates/app/src/diff_view.rs` (keeps `ui`, `header`, `file_list`, `diff_pane`, the painters and `fit_left`; owns a `DiffState`)
- Test: diff_view's pure tests (~7)

**Interfaces:**
- Consumes: C1 `Jobs`, `JobHandle`, `JobPoll`; `twenty2nd_git`.
- Produces `twenty2nd_core::models::diff`:
  - `DiffSource` (trait), `GitSource`, `Row`, `DiffDoc` (`from_diff`), `Outcome`, `split_path`, `digits`, `display_text`, `MAX_LINE_CHARS = 1000`, `SCROLL_ROWS = 3.0`.
  - `pub struct DiffState` (today's `DiffView` fields minus egui ones): `open(jobs: Jobs, wt: PathBuf, label: String)`, `with_source(…)`, `set_leading`, `is_ready_for_test`, `worktree`, `refresh`, `list() -> &[ChangedFile]`, `current() -> Option<&ChangedFile>`, `poll()`, `step(by: isize, view_h: f32)`, `select(i: usize)`, `scroll()`/`set_scroll(f32)`, and `Drop` as today.
  - The app's `DiffView` wraps it, and the type name `DiffView` stays in app.

- [ ] **Step 1:** Move the tests (failing).
- [ ] **Step 2: Run** `cargo test -p twenty2nd-core models::diff`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** `cargo test -p twenty2nd diff_view` and the Gate.
- [ ] **Step 5: Commit** `core: diff view state`.

