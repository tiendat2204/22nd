# Task 4 report
Status: DONE (sidebar.rs untouched per R9).
Changes: tokens (body 13, side 13, side_line 20, cap 11, state 11, term 14, term_line 22); draw::UI/CAPS from tokens; dim instead of faint for status_line pid/reset/tab list, pane header right label (workspace_view::pane_header_label_color), title-cell version (chrome), launcher/accounts_view/accounts_screen/band captions (cap size from token).
Test: status_and_header_labels_use_dim (status line via render shape colours; pane header via pure fn pane_header_label_color). RED confirmed first.
Expectation changed: find_bar test rig screen 800x600 -> 800x700 (22 px lines gave fewer rows; highlights_stay_on_their_text_at_the_scrollback_cap failed deterministically at 600).
Verification: cargo test --workspace green; light scheme green; clippy macOS + windows-msvc clean; fmt clean.
Concerns: terminal_view.rs not edited (its size constants come from tokens; header lives in workspace_view.rs). Other fixed px (accounts_screen mono(10.5/12.5), tabs) not retuned; no sidebar test numbers needed changing.

## Fix round 1
status_size 13 (height 24 fits, no test numbers changed); accounts_screen 10.5 -> FONT_CAP_SIZE; launcher fallback colour dim; token comments realigned. Workspace tests green, both clippy and fmt clean.
