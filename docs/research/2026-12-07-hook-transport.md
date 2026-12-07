# Hook transport: how Rex and Orca get agent status, and what 22nd should copy

Date: 2026-12-07. Research only, no product code changed. Follows the S4 spike
(`docs/research/2026-12-07-agent-hooks-spike.md`), which found that Claude Code hooks run in their own
session with no controlling terminal, so `open("/dev/tty")` fails with `ENXIO`. The owner asked to
"follow how Orca or Rex does it". Inputs to the owner decision on fallback A (tty by path) vs
B (daemon socket + per-session token).

Method: Rex from its public docs only (`https://www.superlogical.com/rex/docs/`, local copy of
`llms-full.txt`), plus the hook *entries* `rex skill setup` wrote into config files on this machine.
No Rex binary was inspected. Orca from its installed, plain-text hook scripts and generated config
on this machine, read-only. Tokens and pane keys are redacted as `<redacted>`.

## Summary

- **Rex** does not document a per-turn status hook for Claude Code or Codex at all. Its only hook is a
  `SessionStart` hook that runs the **`rex` CLI** (`rex __internal session-start …`). It tells the agent
  it runs in Rex and reports the session for resume. Rex locates the terminal through env vars it sets
  in every terminal (`REX_BLOCK`, `REX_SERVER`). How that CLI reaches the server is not documented, but
  the CLI is a client of the server socket. **Inference:** the hook talks to the server over its socket
  and does not write to the tty.
- **Orca** reports every Claude Code and Codex hook event **out of band to the app**. A `/bin/sh` hook
  script `curl`s the raw hook JSON to `http://127.0.0.1:<port>/hook/claude` with a shared app token and
  a **per-pane key from the environment**. Timeouts are short, the hook always prints `{}` and exits 0,
  and when the app is down the event goes to a spool file. **It never touches the tty.**
- **Recommendation: B.** `22nd-daemon hook` sends one framed report to the daemon's existing Unix
  socket, with a per-session token. That matches what both products do (IPC to the owning process,
  identity from env, fail-open) and fits 22nd's socket, which already has mode 0600 and a same-uid peer
  check. Drop fallback A.

## 1. Rex (public docs + installed hook entries)

### What the docs say the hook does

- "This installs two things into each agent: a skill … and a hook (if the agent supports it), **to tell
  the agent at the start of each session the context of its Rex environment.**"
  (`docs/reference/cli`, `rex skill`)
- "A **hook** tells the agent, at the start of each session, that it is running in Rex and which session
  and terminal it is in, so it doesn't spend time or tokens finding out." (`docs/automate/agent-skill`,
  Agent Setup)
- Resume: "Claude Code | Yes | Rex's hook reports the session." and "The hook tells the terminal how to
  start the session again." Codex: "Rex ships a rule, but nothing reports yet."
  (`docs/features/session-restore`, Programs That Resume / Claude Code)
- Install location: Claude Code `~/.claude/settings.json`, Codex `~/.codex/hooks.json`. "Rex follows the
  environment variables that move an agent's directory, such as `CLAUDE_CONFIG_DIR` and `CODEX_HOME`."
  "Rex adds its hook to the agent's settings file and leaves the rest of the file as it was."
  (`docs/automate/agent-skill`, Supported Agents)
- Trust: "**Codex** asks before it runs a new or changed hook. Approve Rex's hook with `/hooks` … **Claude
  Code** doesn't ask about each hook, but it runs no hooks at all until you trust the folder."
  (`docs/automate/agent-skill`, Approving the Hook)

### What the installed hook is (observed in config, not a binary)

`rex skill setup` had written this entry into both Orca-managed config dirs on this machine:

```
SessionStart  /bin/sh -c 'rex __internal session-start --agent claude --feature-session-naming=false 2>/dev/null || true'   timeout 5
SessionStart  /bin/sh -c 'rex __internal session-start --agent codex  --feature-session-naming=false 2>/dev/null || true'   timeout 5
```

It is **SessionStart only**. No `PreToolUse`, `PermissionRequest`, `Stop` or `Notification` entry exists.
So Rex's hook carries no turn-level status. Errors are swallowed (`2>/dev/null || true`).

### Status and transport

- Program status comes from OSC 7501 that **the program itself** writes. The protocol page lists no
  Claude or Codex integration (`docs/build/program-status`, "In Rex"). The earlier note's line
  "hooks installed into Claude Code and Codex send the reports" (`2026-12-07-rex-adopt.md`, Summary
  and A1 row 2) is **not supported by the docs** and should be read as inference.
  Unverified: Rex may still show "working" for Claude from Claude's own OSC 9;4 progress, which it maps
  to the root record (`docs/build/program-status`, "Relationship to other sequences").
- The terminal API exposes status read-only: block methods `program_status` "Return the status records
  programs have reported" and `program_resume_records` (`docs/automate/lua-api`, `rex.block.call`). No
  documented server method sets status.
- Identity env vars (`docs/automate/cli`, Command Targets): "Rex knows where you are from two environment
  variables it sets in every terminal: `REX_BLOCK` The ID of the terminal's own block; `REX_SERVER` The
  address of the server that runs the terminal." Also `REX_SESSION` (a fallback in `rex` session
  commands), `REX_CLIENT`, `REX_BIN_DIR`, and `OSC7577_TOKEN` for resume.
- The resume spec allows a hook to report for its parent: "a helper such as a wrapper script or a hook
  can send a report on behalf of another program by using that program's pid"
  (`docs/build/program-resume`, `pid` Key). Its example wrapper writes `> /dev/tty`, which a Claude hook
  cannot open (spike). The hook is `rex __internal`, a CLI that knows `REX_SERVER` and `REX_BLOCK`.
  **Inference:** Rex's Claude hook reports over the server socket, keyed by `REX_BLOCK`. This is not
  documented, and the binary was not inspected.
- Token rules worth copying (`docs/build/program-resume`, Token environment variable): it must be random,
  22–64 chars of `[A-Za-z0-9_-]`, set per pty. "Environment variables are readable … by other processes
  running as the same user … The threat model does not cover this case." Compute the MAC with the token
  on stdin, never on a command line ("puts the token on a command line, where other users can see it").
  "A program SHOULD NOT forward the token off the machine."

## 2. Orca 1.4.291 (installed config and scripts, read-only)

### Where the hooks live and how they avoid the user's own hooks

- Orca runs Claude with `CLAUDE_CONFIG_DIR` set to an **Orca-managed profile dir**:
  `~/Library/Application Support/orca/claude-profiles/<id>/home/`. Most of its contents are symlinks to
  `~/.claude/…` (`hooks`, `skills`, `plugins`, `projects`, …). Its `settings.json` holds the user's own
  hooks (caveman, rtk, codegraph, codex-review, Rex's) **plus** Orca's entries, side by side in one
  list. Claude runs them all.
- Orca hooks 17 events: `SessionStart`, `UserPromptSubmit` (`async: true`), `PreToolUse` `*` (timeout 30),
  `PermissionRequest` `*` (timeout 130), `PostToolUse(Failure)`, `PostToolBatch`, `Stop`, `StopFailure`,
  `SubagentStart/Stop`, `TeammateIdle`, `Elicitation(Result)`, `PostCompact`, `SessionEnd`.
- For config dirs Orca does not manage, it ships the same hooks as a plugin:
  `~/Library/Application Support/orca/claude-hook-plugin/orca-status-hooks/` (`plugin.json`:
  "Orca agent status hooks for Claude config folders Orca does not manage"). The path is exported as
  `ORCA_CLAUDE_HOOK_PLUGIN_DIR`. Claude is started with `--plugin-dir` (observed on this session's
  process).
- Each settings entry is an inline `sh` guard. If `ORCA_PANE_KEY` (or `ORCA_AGENT_PANE`) is set and
  `~/.orca/agent-hooks/claude-hook.sh` is executable, it runs
  `ORCA_HOOK_AGENT_PID="$PPID" /bin/sh ~/.orca/agent-hooks/claude-hook.sh`. Otherwise it prints `{}`,
  drains stdin and exits 0. **The same config is inert outside an Orca pane.**
- Codex: Orca-managed `CODEX_HOME` (`orca/codex-accounts/<id>/home/hooks.json`) has 10 events
  (`SessionStart`, `UserPromptSubmit`, `PreToolUse`, `PermissionRequest`, `PostToolUse`,
  `SubagentStart/Stop`, `Stop`, `Interrupt`) → `~/.orca/agent-hooks/codex-hook.sh`, the same transport,
  `POST /hook/codex`. Orca **pre-trusts** its Codex hooks itself. It writes
  `[hooks.state."<hooks.json>:<event>:0:0"] trusted_hash = "sha256:…"` into that home's `config.toml`
  and records what it wrote in `.orca-hook-trust-provenance.json`. That answers part of the spike's H6:
  the review prompt can be skipped by writing the trust state. 22nd's decision 3 rules this out
  (no writes into config dirs).

### Transport (`~/.orca/agent-hooks/claude-hook.sh`, 18.8 KB, `/bin/sh`)

1. It reads the whole stdin payload. The `EXIT` trap always prints `{}` (or an approved decision JSON)
   and the script always ends with `exit 0`.
2. It sources `ORCA_AGENT_HOOK_ENDPOINT` = `~/Library/Application Support/orca/agent-hooks/endpoint.env`
   (mode 0600):
   ```
   ORCA_AGENT_HOOK_PORT=49183
   ORCA_AGENT_HOOK_TOKEN=<redacted>
   ORCA_AGENT_HOOK_ENV=production
   ORCA_AGENT_HOOK_VERSION=1
   ORCA_AGENT_HOOK_TRANSPORT=raw-json-v1
   ```
   Re-reading this file lets a hook in a long-lived pane follow an app restart (new port or token).
   `lsof` shows that the `Orca` process listens on `127.0.0.1:49183`.
3. It sends the hook JSON with
   `curl -sS -X POST http://127.0.0.1:$PORT/hook/claude --connect-timeout 0.5 --max-time 1.5 --noproxy 127.0.0.1`.
   `max-time` is 8 s for `PreToolUse` and 126 s for `PermissionRequest`, because Orca can **answer**
   those from its UI. The reply is used only when it matches a fixed `hookSpecificOutput` prefix.
   - The token goes in a curl config file (`agent-hooks/endpoint.curl`, 0600) or on fd 3 (`-K /dev/fd/3`),
     **never in argv** (`ps`-visible).
   - Pane identity goes in a header `X-Orca-Agent-Hook-Meta: base64(paneKey␟tabId␟launchToken␟worktreeId␟env␟version)`,
     cached per pane under `agent-hooks/hook-metadata/` (0700).
   - Agent process identity: `X-Orca-Agent-Process: {"pid":…,"platform":"darwin","startTime":"<ps lstart>"}`,
     computed from `$PPID`. This guards against pid reuse.
4. **App down or not reachable:** `spool_hook_event` appends the event to
   `agent-hooks/spool/pane-<id>.jsonl` (dir 0700, file 0600, cap 5 MB, cleared after 7 days). It skips
   the noisy `PreToolUse`/`PostToolUse*`/`PostToolBatch`. Then the script exits 0. If the env vars are
   missing it exits 0 without network.
5. The script skips foreign hosts sharing the config (`GROK_HOOK_EVENT`, Cursor, Devin, `CLAUDE_JOB_DIR`).

### Env vars Orca sets in a pane (names; secrets redacted)

`ORCA_PANE_KEY=<redacted>` / `ORCA_AGENT_PANE=<tabId>:<paneId>`, `ORCA_TAB_ID`, `ORCA_WORKTREE_ID`,
`ORCA_WORKSPACE_ID`, `ORCA_TERMINAL_HANDLE`, `ORCA_AGENT_LAUNCH_TOKEN=<redacted>` (per launch),
`ORCA_AGENT_HOOK_PORT`, `ORCA_AGENT_HOOK_TOKEN=<redacted>` (one per app run, the same in every pane),
`ORCA_AGENT_HOOK_ENDPOINT`, `ORCA_AGENT_HOOK_TRANSPORT`, `ORCA_AGENT_HOOK_VERSION`,
`ORCA_AGENT_HOOK_ENV`, `CLAUDE_CONFIG_DIR` / `ORCA_CLAUDE_CONFIG_DIR`, `ORCA_CODEX_HOME`,
`ORCA_CLAUDE_HOOK_PLUGIN_DIR`, `ORCA_CLI_BIN_DIR=/Applications/Orca.app/Contents/Resources/bin`
(`orca` is a bash launcher into the Electron/Node CLI, and `orca-terminal-host` / `orca-sidecar` are
binaries that were not inspected).

**Takeaways:** Orca uses the token to authenticate a **TCP** listener that any local user could reach.
It identifies the pane by an **env key** plus a per-launch token. Latency is one `sh` + `curl` fork per
event, tens of ms. The design fails open in every branch. The agent can read all of these env vars, and
Orca accepts that.

## 3. Recommendation for 22nd

**Take B: report to the daemon over its Unix socket with a per-session token.** Both reference
products report out of band to the process that owns the pane, identified by env. Neither writes to
the tty. B also removes A's risks (a report splitting one of Claude's own escape sequences, and a stale
`/dev/ttysNNN` after `--bg` or a pane close).

22nd needs less than Orca:
- **No TCP and no shared app token.** `daemon.sock` already gets mode 0600
  (`crates/daemon/src/server.rs:303`) and peers with another uid are rejected via `getpeereid`
  (`server.rs:95–100`, `:324`).
- **No spool.** Status is ephemeral, and replaying a stale `working` after a restart would be wrong.
  When the daemon is down, the hook drops the event.

### Mechanism

- **Env exported** into a session, only when `Features::agent_hooks` is on (the core puts
  `TWENTY2ND_AGENT_HOOKS` in `feature_env`, and the daemon adds the other two to sessions whose spawn
  env carries it):
  - `TWENTY2ND_AGENT_HOOKS=<root>/agent-hooks/claude-settings.json` (exists in the plan; the shim reads it)
  - `TWENTY2ND_HOOK_SOCKET=<root>/daemon.sock`
  - `TWENTY2ND_HOOK_TOKEN=<random>`: 32 bytes from `arc4random_buf`, base64url (43 chars, inside the
    7577 token rules). The daemon generates it per session at spawn and keeps `token → SessionId`. It
    is forgotten when the session exits or is killed, and **never** carried across a takeover (a new
    daemon issues none for old sessions, which then fall back to the detector).
- **Hook** `22nd-daemon hook <claude|codex>`:
  1. If `TWENTY2ND_HOOK_SOCKET` or `TWENTY2ND_HOOK_TOKEN` is missing, exit 0 at once.
  2. Read stdin (≤ 64 KiB, 1 s), or the last argv for Codex `notify`. Build the OSC 7501 bytes with
     S5's `report_for` (unchanged).
  3. Connect to the socket with a 200 ms timeout. Send one frame `ClientMsg::HookReport { token,
     report }`. Do not wait for a reply. Close.
  4. On any error, or when there is no report, do nothing. Print nothing, always exit 0, and stay
     within the 1 s total from Global Constraints. Expect a few ms per event (one exec of a Rust binary
     plus one Unix-socket write), less than Orca's `sh` + `curl`.
- **Daemon:** `HookReport` is accepted as a **first frame in place of `Hello`**, so a hook needs no
  protocol handshake and an old daemon simply fails to decode it and closes. The daemon caps the frame
  at 4 KiB and looks the token up (constant-time compare). An unknown token is dropped silently. The
  report goes through **the same `program::parse_report` → `Records::apply` path as pty-scanned 7501**,
  so one hostile-input parser is kept. Then the usual `report_gen` bump and the S7 `Report` event follow.
  The token and report bytes are never logged, and `Debug` prints lengths only.

### Security notes

- The token travels only in env and in the socket frame, never in argv. The settings file and the shim
  carry no secret.
- **The agent can read the token** (Claude's Bash tool inherits the env, as hooks do). That is
  acceptable. The token can only set the status of **its own** session, which a process in that pane
  can already fake by writing OSC 7501 to its tty. Any same-uid process can already connect to the
  0600 socket and drive the daemon fully. So the token is for **routing and staleness**, not a
  same-uid security boundary: it binds a report to the session that launched the agent and dies with
  it. This is the same stance as Orca and as Rex's 7577 threat model ("The threat model does not cover
  this case").
- Keep the token out of anything leaving the machine. ssh does not forward env by default. Do not add
  it to any `SendEnv` and do not write it to `settings.json`.
- Socket perms (0600) and the same-uid check already exist. Add a test that a `HookReport` from a peer
  with another uid is rejected; the existing check covers it.

### Plan deltas (`docs/superpowers/plans/2026-12-07-rex-adopt.md`)

- **Global Constraints, "Hooks":** replace "writes only one 7501 report to `/dev/tty` opened …" with
  "sends at most one `ClientMsg::HookReport` frame to `$TWENTY2ND_HOOK_SOCKET` (connect timeout
  200 ms, no reply awaited) and does nothing when either env var is missing". Add a bullet: "token only
  in env and socket frames, never argv, never logged".
- **Shared names → Env vars:** add `TWENTY2ND_HOOK_SOCKET` and `TWENTY2ND_HOOK_TOKEN`. Note that the
  token is per session and generated by the daemon, not by `feature_env`.
- **A0:** `feature_env` keeps only `TWENTY2ND_AGENT_HOOKS` (and the Codex flag). Add test
  `feature_env_has_no_token` (the core never generates the token).
- **A1 (append points):** append `ClientMsg::HookReport { token: String, report: Vec<u8> }` (index 17,
  after `JumpPrompt`) with golden bytes, and a `Debug` that redacts both fields. In `conn.rs`, accept
  `HookReport` as a first frame (stub: drop). Add a `Registry` field `hook_tokens: HashMap<String,
  SessionId>` and a stub `issue_hook_token(spec) -> Option<String>` in the spawn path, called only when
  the spawn env carries `TWENTY2ND_AGENT_HOOKS`. `PROTOCOL_VERSION` 7 already covers it, and
  `HANDOFF_VERSION` stays 3 (tokens do not cross a takeover). Tests: `hook_report_is_appended`,
  `debug_redacts_hook_token`, `hello_less_hook_frame_is_accepted_only_as_first_frame`.
- **S5:** `report_for` is unchanged. The subcommand sends to the socket instead of `/dev/tty`. Fold in
  the spike's event table (`PermissionRequest` first, `PostToolUse`/`PostToolUseFailure` → working,
  `StopFailure` → error, no `idle_prompt` report). Replace the tty test with
  `hook_without_env_exits_zero_silently`, `hook_with_dead_socket_exits_zero_under_1s`, and
  `hook_sends_one_frame_to_fake_socket` (a fake listener receives exactly one `HookReport` carrying
  the env token). Add `hook_argv_never_contains_token`.
- **S6/S7:** S7 implements the daemon side: token issue at spawn, lookup, apply through
  `Records::apply`, and forget on exit or kill. Tests: `hook_report_reaches_client`,
  `unknown_token_is_dropped`, `token_forgotten_on_exit`, `tokens_not_in_handoff`, `other_uid_peer_rejected`.
- **S9:** the shim no longer needs to export a tty path, so drop fallback A's `TWENTY2ND_AGENT_TTY`.
  The settings file's command is `"<hook_exe>" hook claude` (no shell guard needed: the binary no-ops
  without env). The skip list (`--bg`) stays, for cleanliness. Codex `notify` stays opt-in because
  `-c notify=` replaces the owner's notifier. Orca's pre-trust of Codex hooks via `hooks.state` is
  **not** copyable under decision 3.
- **Open for the owner:** Orca also lets the app *answer* `PermissionRequest`/`PreToolUse` (long
  timeouts, decision JSON on stdout). That is out of scope here, but B leaves room for it: the hook could
  wait for a reply frame. A cannot.

## Sources

- Rex docs (via `llms-full.txt`, fetched 2026-12-07): `docs/automate/agent-skill` (Agent Setup,
  Approving the Hook, Supported Agents, How It Works, Debugging), `docs/reference/cli` (`rex skill`,
  Command Targets, `rex api`), `docs/features/session-restore`, `docs/build/program-status`,
  `docs/build/program-resume` (`pid` Key, Token environment variable, wrapper example),
  `docs/automate/lua-api` (`rex.block.call` terminal methods), `docs/reference/mac-settings`
  (Integrations).
- Orca, on this machine (read-only): `~/.orca/agent-hooks/claude-hook.sh`, `codex-hook.sh`;
  `~/Library/Application Support/orca/claude-profiles/<id>/home/settings.json` (hooks block);
  `…/orca/claude-hook-plugin/orca-status-hooks/{.claude-plugin/plugin.json,hooks/hooks.json}`;
  `…/orca/agent-hooks/{endpoint.env,endpoint.curl,spool/,hook-metadata/}` (names and modes; token
  redacted); `…/orca/codex-accounts/<id>/home/{hooks.json,config.toml [hooks.state],.orca-hook-trust-provenance.json}`;
  `/Applications/Orca.app/Contents/Resources/bin/orca` (bash launcher); `env` of this session (names only).
- 22nd: `crates/daemon/src/server.rs` (socket 0600, `getpeereid`), `crates/daemon/src/conn.rs`
  (`Hello` first frame), `crates/proto/src/paths.rs:107` (`daemon.sock`).
