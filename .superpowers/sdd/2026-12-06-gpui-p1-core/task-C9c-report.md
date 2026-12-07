# Task C9c report (written by controller from the implementer's final message; implementer wrote no file)
Commit c15d9b0 `core: diff view state` (branch gp-c9c). TDD step 1 skipped (tests written with the implementation).
- core: crates/core/src/models/{mod,diff}.rs — moved types + new DiffState (brief interface + accessors + scroll helpers set_metrics, scroll_rows, report_scroll, take_scroll_request, list equivalents).
- app: DiffView wraps DiffState, keeps painting, re-exports DiffDoc, DiffSource, GitSource, Outcome, Row.
- tests: moved 1:1 rows_are_numbered_per_side, path_split_keeps_the_filename; 7 new core state tests (select loads diff, selection in view over 200 files, j/k scroll, refresh keeps selection, never blocks, latest selection wins, GitSource staged+unstaged); 11 app diff_view frame tests unchanged except field-access swaps.
- checks: workspace 1611 → 1618; light 728 passed; 3 clippy, fmt, check-standalone clean; cargo tree egui grep empty. Flakes in untouched crates (daemon handoff, daemon detail, term Cargo.lock) once each; daemon+term pass on rerun (242).
- concerns: DiffState row pitches via set_metrics(file_row_h, row_h) called at construction (default 0 until set); set_scroll only queues a request (scroll() = last measured, as before).
