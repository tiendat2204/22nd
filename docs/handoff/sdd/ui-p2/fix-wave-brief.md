# Phase-2 final fix wave (base 06c9372, branch ui-refresh-p2)

Two sources, one wave. Section A = final whole-branch review findings (controller rulings applied).
Section B = owner's Rex-style changes: read `owner-rex-brief.md` in this directory — it is binding, verbatim.

## A. Final review findings to fix

1. **Run age from the real run start** (`workspace_view.rs` `run_since`, `pane_header`). Use
   `SessionDetail.fg_started_unix` (crates/proto/src/msg.rs:110; already fetched for the selected worktree's
   sessions, used for the status-line uptime near workspace_view.rs ~2878) for `running · 4m`. Fall back to
   first-seen time, else plain `running`, when no detail is cached. Test: a detail with fg_started_unix 2 h ago
   shows `running · 2h …` right after the view is created.
2. **Light inactive-pane dim meets 4.5:1** (`INACTIVE_TEXT = 0.55` + `theme::dim_toward`). Ruling: the binding
   Global Constraint R6 (≥ 4.5:1 for every text colour) wins over spec §5's 55 %. Make the level per theme:
   Dark stays 0.55, Light 0.62 (reviewer measured 0x18181b toward 0xf6f6f8: 0.55 → 3.86:1, 0.62 → 4.85:1).
   Add a test computing the default fg dimmed toward `pane_inactive` ≥ 4.5:1 in both themes.
3. `clear_exited_zooms`: clear zoom only when the zoomed session goes alive → exited while zoomed, so an
   already-exited pane can be zoomed (to read its output). Test both.
4. One-pane tabs: no Maximize button (leave `Zoom` out of `header_fit` when `tab.leaves().len() == 1`). Test.
5. Header button commands: collect and run them after every group is drawn, with the bar `actions`
   (restores the "no group changes mid-frame" invariant).
6. One logo painter: shared `paint_logo(painter, rect, program, size)` used by the pane header and by the
   capsule (which adds its plate — now the solid plate from owner change 4). Fix the false doc comment.
7. Header status text: reserve a fixed widest template (e.g. `running · 59m`) so the fit does not flip
   buttons as the age ticks.
8. Windows: keep the sidebar toggle reachable while the Changes view covers the tab-bar row (draw it in the
   Changes header's left slot, or don't cover that slot). Test on Platform::Windows.
9. Header button tooltips carry their shortcut via `shortcuts::hint` (Split right ⌘D, Split down ⌘⇧D,
   Maximize ⌘⇧↩, Close pane …).
10. `sidebar::assert_frame_shapes`: use the frame layout matching the frame's sidebar state (hidden vs shown)
    to decide what is sidebar, so hidden-sidebar frames aren't audited under sidebar rules.
11. Cheap deferred: `hidden_sidebar_keeps_traffic_lights_room` uses `HIDDEN_TITLE_WIDTH`/layout constants, not
    36.0; one non-test `chrome::bar_toggle_slot(bar)` replaces the three hand-built Windows toggle slots
    (`toggle_slot` cfg(test), workspace_view ~643, group_tests `toggle_center`).

NOT in this wave: launcher_tests flakes (a separate agent fixes them on branch ui-p2-flake; do not touch
launcher_tests.rs or the Harness's poll/settle logic).

## Checks (all must pass before commit)
`cargo clippy --workspace --all-targets -- -D warnings`, `cargo clippy --workspace -- -D warnings`,
`cargo clippy --workspace --target x86_64-pc-windows-msvc --all-targets -- -D warnings`,
`cargo fmt --all -- --check`, `cargo test --workspace`, `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`.
(If a launcher_tests flake hits, rerun once and note it.)
