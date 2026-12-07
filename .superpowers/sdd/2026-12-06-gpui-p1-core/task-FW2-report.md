# FW2 report
Commit on gp-fw2: "core: shared text-fit and status width helpers" (gp-g5a already merged, up to date).

## Moved to core
- models::measure: fit_left_by(s, max_w, width_fn) + fit_left(&dyn Measure, s, style, max_w) (same convention as fit_width/fit_width_by; egui diff_view uses a FontId so uses the closure form).
- models::status: text_width, item_width, part_width, segment_width over &dyn Measure. Badge width differs per frontend (egui painter vs gpui theme), so part/segment_width take `badge: &dyn Fn(&BadgeKind)->f32`.
- Deleted: egui diff_view::fit_left, egui status_line item_width/part_width body, gpui sidebar::fit_left, gpui status_line text/item widths. Frontends keep thin wrappers only to supply the badge closure.
- segment_width uses (n-1).max(0) (gpui form); egui had no clamp, differs only for a segment with zero parts, which segments() never yields.
- Tests: fit_left test moved 1:1 from gpui sidebar to core; twins added (fixed advance, Vietnamese, CJK); new core tests for item/part/segment widths (frontends had none directly).

## Not changed: egui sidebar::fit
Left as linear search. It is NOT identical to fit_width_by: (1) one-char string that does not fit: fit returns "…", fit_width_by returns the string itself (ellipsize(s,1) of a 1-char string is unchanged); (2) max_w narrower than "…": fit returns "", fit_width_by returns "…"; (3) binary search assumes monotone widths, linear does not. Callers pass room that can be tiny/negative, so (2) is reachable.

## Gate
Main: fmt, clippy x3 -D warnings, workspace tests (core 107 etc, all ok), light-scheme app tests, check-standalone ok. app-gpui: fmt (fixed one reflow), clippy clean, tests ok (75+17+...). No flakes.
