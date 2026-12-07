### Task S4: spike: Claude Code and Codex hook mechanics (S, research note only)

**Files:** Create `docs/research/2026-12-07-agent-hooks-spike.md`.

- [ ] **Step 1:** Under a temp `HOME` and temp data root, with the installed `claude` and `codex`, record:
  - `claude --settings <file>`: hooks in the file run alongside the owner's (merged, not replacing); whether folder trust or a prompt gates them; whether `claude --settings f <subcommand>` (e.g. `mcp list`, `--version`, `update`) still works, giving the shim's skip list;
  - the hook event names and payload fields of the installed version (`UserPromptSubmit`, `PreToolUse`, `Notification` with its type field, `Stop`, `SessionEnd`, and any failure event such as `StopFailure`) and which events add stdout to the conversation;
  - whether a hook process can open `/dev/tty` of the session;
  - Codex: `-c 'notify=[…]'` payload (`agent-turn-complete`), whether it overrides an owner `notify` setting, whether `tui.notifications` emits OSC 9 on approval requests, and whether Codex has hooks.
- [ ] **Step 2:** Write the note: the event → state table S5 implements, the shim skip list S9 implements, and any mechanism that failed. If `--settings` or `/dev/tty` fails, the note proposes the fallback (the hook connects to the daemon socket with a per-session token) and the controller asks the owner before S5 / S9 start.
- [ ] **Step 3: Commit** `docs: agent hook spike`.

