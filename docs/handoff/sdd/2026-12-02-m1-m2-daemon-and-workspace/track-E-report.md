# Track E report (agent detection)

Branch m1m2/e, worktree /Users/admin/WebstormProjects/22nd-e. Files: crates/agent/src/{probe,detector}.rs, crates/agent/tests/{probe,live}.rs.

## Initial round
- 9ed1ad6 E1 probe + classify (classify_table, process_info tests, probe_caches_by_pgid).
- 5334717 E2 Detector/AgentTracker/tracker_factory (7 detector tests).
- 85d14a5 E3 live fake-claude test; also fixed pgid cache caching None before the child exec'd.
- Rule 4 (braille spinner in title = running): PENDING OWNER. Needs an interactive logged-in real `claude`; not run. Rule and test kept.
- Unrelated: twenty2nd-term tests/session.rs::flood_does_not_block (50 ms latency) failed under load once; passes alone.

## Fix round 1
- I1: non-agent result is re-read every 250 ms for 3 s after a pgid appears, then every 2 s; agent results are cached while the pgid is unchanged. Test `exec_into_agent_is_detected` (fake image changes zsh -> claude, same pgid, 60 s later).
- I2: `AgentProbe::probe_at(pgid, now)`; `probe` delegates with `Instant::now()`. Lookup is injectable (`with_lookup`, pub(crate)); `probe_caches_by_pgid` is deterministic (counts lookups with injected clock).
- Minor: `set_agent` clears spinner_title on agent change (`new_agent_clears_stale_spinner_title`); live.rs uses a `KillGroup` drop guard so the child group is killed even if an assert fails.
- Note: implementation and tests were written together, so no separate RED run was recorded for this round.
- Verification: cargo fmt; `cargo clippy --workspace --all-targets -- -D warnings` clean; `cargo test -p twenty2nd-agent` x3 all pass (9 unit + 2 probe + 1 live), no leftover processes.
