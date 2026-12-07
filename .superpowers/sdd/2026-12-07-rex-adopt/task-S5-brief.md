### Task S5: hook reporter: event → OSC 7501, `22nd-daemon hook` (S)

**Files:** Create `crates/agent/src/hook.rs`; modify `crates/agent/src/lib.rs`, `crates/daemon/src/main.rs` (subcommand), `crates/agent/Cargo.toml` (`serde_json`, `base64`).

**Interfaces:**
- Consumes: S4 event table; `term::program` encoding rules.
- Produces: `pub enum HookTool { Claude, Codex }`; `pub fn report_for(tool: HookTool, event: Option<&str>, payload: &[u8]) -> Option<Vec<u8>>` returning the full `ESC ] 7501 ; … ESC \` bytes; `pub const MAX_STDIN: usize = 65536`. Claude: `UserPromptSubmit` / `PreToolUse` → `state=working`; `Notification` permission → `state=blocked:kind=permission:msg=…`, idle prompt → `state=blocked:kind=question:msg=…`; `Stop` → `state=done`; failure event (if S4 found one) → `state=error:msg=…`; `SessionEnd` → `state=clear`; always `app=claude`. Codex `agent-turn-complete` → `state=done:app=codex`. `msg` is sanitized, cut to 2048 bytes on a char boundary, then base64. `22nd-daemon hook <claude|codex> [event]`: reads stdin (≤ 64 KiB, 1 s timeout) or the last argv (Codex), writes to `/dev/tty` (`O_WRONLY|O_NOCTTY|O_NONBLOCK`), prints nothing, exits 0 in every case.

- [ ] **Step 1: Write the failing tests:** `claude_events_map_to_states` (one per row), `permission_message_is_base64_and_sanitized`, `oversized_payload_gives_none`, `malformed_json_gives_none`, `report_parses_back` (every output through `program::parse_report` gives the intended `Record`), `hook_subcommand_is_silent_and_exits_zero` (spawn the built daemon with stdin garbage and no tty: empty stdout / stderr, status 0, under 1 s).
- [ ] **Step 2: Run** `cargo test -p twenty2nd-agent hook` and `cargo test -p twenty2nd-daemon --test daemon hook_subcommand`. Expected: FAIL.
- [ ] **Step 3: Implement.**
- [ ] **Step 4: Run** the tests (PASS) and the Main Gate.
- [ ] **Step 5: Commit** `agent: hook reporter and 22nd-daemon hook`.

