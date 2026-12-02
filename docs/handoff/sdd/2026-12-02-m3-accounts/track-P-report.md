# Track P report
Status: DONE. Branch m3/p in /Users/admin/WebstormProjects/22nd-m3p.
Commits: 7fd75ee (P1), bff51b3 (P2).
Tests: crates/accounts/tests/store.rs 18 pass (3 runs); fmt, clippy -D warnings, workspace tests green.
Deviations (additive, from Track S note): `system` id rejected on registry load (entry dropped), read_selection (-> System), write_selection (Err InvalidId); test reserved_system_id_is_rejected_on_load_and_select. Extra tests: unknown_version_is_backed_up, remove_refuses_symlinked_tool_dir (remove also requires accounts/ and accounts/<tool>/ to be real dirs). Plan said 15 tests; there are 18.
Files: crates/accounts/src/store.rs, crates/accounts/tests/store.rs.
