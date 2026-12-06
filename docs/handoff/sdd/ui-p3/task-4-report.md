# Task 4 report: pane preferences applied

Status: DONE. Branch ui-p3-t4, one commit "panes: pane style, header, outline and dimming from settings".

Changes: workspace_view.rs (`PaneMetrics`, `pane_metrics`, `outline_pane(painter, rect, Outline)`, `panes` reads `self.prefs`; header Always/OnHover/Hidden; dimming via `Prefs::dim_level`; `inactive_text` removed), terminal_view.rs (`set_pane(surface, level, pad)`, `pad` field replaces PADDING_X/Y use; test accessors `last_size`, `text_level`), settings.rs (cfg_attr dead_code removed from `dim_level`), group_tests.rs (contrast test uses `Prefs::default().dim_level`; 8 new tests), terminal_view.rs test `pad_insets_the_grid`.

TDD: tests were written together with the implementation because they need the new API to compile. RED evidence by mutation: forcing `prefs = Prefs::default()` in `panes` made 5 of 6 behavioural tests fail (compact, hover, hidden, outline, dimming; compact-button test passes by design); restored, all pass.

Verification: three clippy runs clean, fmt clean, `cargo test --workspace` 1360 passed / 8 ignored, light run 624 passed. No flaky reruns needed.

Notes: OnHover = pointer inside the pane and that layer topmost. MIN_PANE still uses the Comfortable header (36). Header left padding (LAYOUT_PANE_PAD_X) unchanged in Compact.
