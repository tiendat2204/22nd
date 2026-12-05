# Task 1 report: display titles
What: added `display_title` and `strip_status_glyphs` in crates/app/src/tabs.rs (next to session_name), dead_code allowed narrowly via cfg_attr(not(test)).
Tests: strips_spinner_and_status_glyphs, agent_uses_trimmed_osc_title, shell_keeps_last_path_component, empty_agent_title_falls_back_to_session_name.
RED: stubs compiled, 4 of 4 new tests failed. GREEN: tabs:: 15 passed. Workspace tests ok (533 app tests pass; no flakes hit). Clippy (3 variants) and fmt clean.
Files: crates/app/src/tabs.rs
Concerns: a glyph is stripped only when followed by whitespace or end of string ("*foo" kept); one glyph only, not repeated. Crate is edition 2021 (no let-chains).
