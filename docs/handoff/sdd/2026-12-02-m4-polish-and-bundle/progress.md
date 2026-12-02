# SDD ledger — plan: docs/superpowers/plans/2026-12-02-m4-polish-and-bundle.md

Branch m4 from m1-m2; G1 done by controller (docs/design/m4 + generator src).
Ruling R1: per-track execution; ui agent does T0.1+S1-S4; K and B1-B2 parallel now; B3/P/R/V later.

## Progress
B1-B2: f23d128 9b0bb94, review Approved; Important: codesign --verify redirect order leaks to stdout → fix round dispatched. K: c78872a 0ae52f0 done, review dispatched.
ui: T0.1+S1-S4 done m4-ui 9f3f58a..ae86bfe (139 workspace tests, 51 ui). Review dispatched. B codesign redirect fix dispatched.
B: fix cf7dac7 verified by controller (redirect, die on codesign fail, re-verify install). B1-B2 complete. K complete. Merged m4-b, m4-k into m4.
ui (T0+S): Approved — merged into m4. Ruling R2: popup/menu keep 1px hairline in COLOR_RULE #27272a (matches portfolio hairlines; dialogs are bands anyway); harden audit (flag stroked filled rects/paths except that exact rule stroke; audit egui popup/scroll/combo at 1x/2x) folded into R5. Minors: snap rule endpoints + band rect; corner marks half outside rect; field blink reset on cursor move; dark visuals in light theme documented.
