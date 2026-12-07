### Task P4: prompt-jump transport (S)

**Files:** Modify `crates/daemon/src/{report.rs, conn.rs}`, `crates/client/src/{daemon.rs, in_process.rs}`.
- Produces: `JumpPrompt` → `Session::jump_prompt` → a `Dirty` broadcast when it moved; `DaemonClient::jump_prompt` and `InProcessBackend::jump_prompt` return true when sent / moved.
- [ ] **Step 1: Tests:** `jump_prompt_moves_viewport_end_to_end` (daemon harness, after P3 merges), `jump_prompt_unknown_session_is_ignored`.
- [ ] **Step 2–5:** run, Main Gate, commit `daemon: prompt jump`.

