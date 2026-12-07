# Spike S4: Claude Code and Codex hook mechanics

Date: 2026-12-07. Task S4 of `docs/superpowers/plans/2026-12-07-rex-adopt.md`. Research only, no
product code changed. Consumers: S5 (event → OSC 7501 table), S9 (shim flags and skip list), G9.

Versions checked: **Claude Code 2.1.332** (`/opt/homebrew/bin/claude`), **codex-cli 0.172.0**
(`~/.local/bin/codex`). Docs read 2026-12-07. Codex source read from `openai/codex` `main` at
`01bc072f45c6283e3af55b9d4ab32f88c9818a91` (newer than the 0.172.0 tag; the files cited had no
behaviour that looked version-sensitive, but treat the line-level details as **from main**).

Markers: **Verified** = run locally in this spike. **Docs** = stated by the official docs or source
cited. **Unverified** = inferred or untested, with the owner hand check that settles it.

## Summary for the controller

1. `claude --settings <file>` **merges** hooks with the owner's own (Verified). Owner decision 3
   holds: nothing outside the data root is needed.
2. **`/dev/tty` fails for Claude Code hooks** (Verified, `ENXIO`, and Docs). The hook runs as its
   own session leader with no controlling terminal. Claude's own escape hatch, `terminalSequence`,
   accepts only OSC 0/1/2/9/99/777 and BEL, so OSC 7501 cannot travel that way (Docs).
   **The plan's S5 write path does not work as written. The controller must ask the owner before
   S5 / S9 start** (dispatch rule in the S4 brief). Two fallbacks, both below in "Fallbacks":
   - **A (recommended, Verified):** the hook opens the session's pty slave **by path**
     (`/dev/ttysNNN`, `O_WRONLY|O_NOCTTY|O_NONBLOCK`). This works without a controlling terminal,
     and the bytes reached the pty master. The shim records the path in an env var it exports.
   - **B (the brief's fallback):** the hook connects to the daemon socket with a per-session
     token. This needs a new proto message (A1 append point) and token plumbing (A0).
3. Codex: `-c 'notify=[…]'` **replaces** an owner `notify` (Docs: source `merge.rs`, arrays are not
   merged). The payload is one JSON argv with `type = "agent-turn-complete"` (Docs: source). Codex
   **has hooks** now (on by default, Claude-like events including `PermissionRequest` and `Stop`),
   but non-managed hooks need a one-time trust review, and the docs don't say whether `-c` can add
   them (Unverified). Owner decision "Codex opt-in, off by default" stays right.
4. A **skip list is not needed for correctness**: `claude --settings f <subcommand>` worked for
   every subcommand tried (Verified). S9 should still skip the non-session subcommands (list below)
   and `--bg`, so the shim's argv only changes for real sessions.
5. A later `--settings` on the user's own command line **replaces** 22nd's file (last one wins,
   Verified). 22nd then shows no status, and the user's file and hooks still work. `--plugin-dir`
   (repeatable) carries hooks that merge with every `--settings` (Verified). It is an alternative
   if the owner wants status to survive a user `--settings`.

## How the checks were run (safety)

All runs used `HOME`, `CLAUDE_CONFIG_DIR` and `CODEX_HOME` under the session scratchpad
(`/private/tmp/claude-501/…/scratchpad/s4/`), inside `sandbox-exec` with a profile that denied
non-loopback network, denied keychain mach services (`com.apple.SecurityServer`,
`com.apple.securityd.xpc`), and denied writes under `~/.claude`, `~/.codex` and `~/.claude.json`.
`claude -p` ran against a loopback fake API (`ANTHROPIC_BASE_URL=http://127.0.0.1:18951`) that
answers every request with an HTTP error. The `ANTHROPIC_API_KEY` was a dummy string, not a credential, and
the server logged nothing. That run fires the start, prompt and end hooks without a login or a
model turn. Hooks logged only key names, enum fields and string lengths, never text. Nothing
authenticated was run, so the turn-level events (`PreToolUse`, `PermissionRequest`, `Stop`,
`Notification`) and all of Codex's runtime behaviour are owner hand checks.

The test hook was a Python logger configured for `SessionStart`, `UserPromptSubmit`, `PreToolUse`,
`PermissionRequest`, `Notification`, `Stop`, `StopFailure` and `SessionEnd`, once in the temp
"user" `settings.json` and once in a `--settings` file. The driver ran `claude -p` with a fresh pty
as stdin/stdout/stderr.

## Claude Code findings

### `--settings` merge, precedence and trust

- **Verified:** with hooks in the (temp) user `settings.json` and in `--settings flag.json`, both
  copies of `SessionStart`, `UserPromptSubmit` and `SessionEnd` ran, in parallel (start times within
  0.1 ms of each other).
- **Docs:** `--settings <file-or-json>` is the "Command line" level, "above your user, project, and
  local files and below managed settings"; "Lists merge instead of overriding"; hooks: "If you
  define the same handler in more than one settings file, it runs once."
  (https://code.claude.com/docs/en/settings, "Settings precedence", "Lists merge instead of
  overriding"; https://code.claude.com/docs/en/hooks). So an owner hook that runs the same command
  as 22nd's would be deduplicated, which can't happen with 22nd's own executable path.
- **Verified:** two `--settings` flags: only the **last** file's hooks ran (`flag2`). `flag` was
  dropped and the user's file still ran. Because the shim puts its flag first, a user's own
  `--settings` wins and 22nd status is silently off for that run.
- **Verified:** `--plugin-dir <dir>` with `hooks/hooks.json` (and `.claude-plugin/plugin.json`) ran
  alongside both the user file and a `--settings` file.
- **Docs, trust:** "Interactive session: Claude Code holds back hooks from every settings file,
  including your own `~/.claude/settings.json`, until you accept the workspace trust dialog";
  `-p`/SDK sessions treat the folder as trusted (hooks page, "Workspace trust"). So 22nd's hooks
  start when the owner's own hooks start. Per-account config dirs keep `.claude.json` private
  (`crates/accounts/src/link.rs`, `CLAUDE_PRIVATE_NAMES`), so trust is per account: the first run of
  a new account in a folder shows the trust dialog, then hooks run. **Unverified for `--settings`
  specifically** (owner hand check H1).
- **Docs:** things that switch 22nd's hooks off: `--bare` and `--safe-mode` skip settings and plugin
  hooks (`claude --help`); `disableAllHooks` (settings) and managed `allowManagedHooksOnly` block
  them. These are the owner's choices. 22nd should show "hooks off" through the absence of reports
  and must not fight them.

### Subcommands with `--settings` (S9 skip list)

**Verified**, all exit 0 with normal output, `--settings flag.json` placed first:
`--version`, `-v`, `mcp list`, `mcp --help`, `update --help`, `doctor --help`, `auth --help`,
`plugin --help`, `install --help`, `agents --help`. No hook fired for any of them. (`update`,
`install` and `auth` themselves were not run: network or keychain.)

Recommended skip list for S9 (first argument, exact match). It is a cleanliness and safety
measure, not a correctness fix:

```
mcp auth doctor update upgrade install plugin plugins setup-token agents attach logs rm stop kill
respawn purge import gateway auto-mode ultrareview -v --version -h --help   (+ any arg --bg|--background)
```

Also skip when any argument is **`--bg` / `--background`** (`claude --help`: "Start the session
in the background"). A background session outlives the terminal that started it.
Its hooks would then write into a pty path that may since belong to another pane.

### Hook events, payloads and stdout (installed 2.1.332 + docs)

Common stdin fields (**Verified** on 2.1.332 for the events that fired): `session_id`,
`transcript_path`, `cwd`, `hook_event_name`, plus `prompt_id` (from the first prompt on),
`permission_mode` (on `UserPromptSubmit`). `SessionStart` adds `source`. `SessionEnd` adds `reason`
(`other` in the `-p` run). Docs add `scratchpad_dir`, `effort`, and `agent_id` / `agent_type` inside
subagents.

| Event | Fields S5 needs | Fires | Status |
|---|---|---|---|
| `UserPromptSubmit` | `prompt` (do not log or echo) | every submitted prompt, also turns Claude starts itself | Verified |
| `PreToolUse` | `tool_name`, `tool_input`, `tool_use_id` | before every tool call, before any permission prompt | Docs |
| `PermissionRequest` | `tool_name`, `tool_input`, `permission_suggestions` | **at once** when Claude is about to ask for permission | Docs |
| `PostToolUse` / `PostToolUseFailure` | `tool_name`, … | after a tool call (also after an approved prompt) | Docs |
| `Notification` | `notification_type`, `message`, optional `title` | `permission_prompt` only after the prompt waited **~6 s**; `idle_prompt` ~60 s after Claude finished with no typing; `elicitation_dialog` / `elicitation_url_dialog` after ~6 s; plus `auth_success`, `agent_needs_input`, `agent_completed`, … | Docs |
| `Elicitation` | MCP server form request | at once | Docs |
| `Stop` | `last_assistant_message`, `stop_hook_active`, `background_tasks`, `session_crons` | main agent finished; **not** on user interrupt; **not** on API error | Docs |
| `StopFailure` | `error` (`rate_limit`, `authentication_failed`, `billing_error`, `invalid_request`, `server_error`, `max_output_tokens`, `unknown`, …), `error_details`, `last_assistant_message` | instead of `Stop` when the turn ends on an API error | Docs; **did not fire** in `-p` on 400/401/404 (Verified), see H2 |
| `SessionEnd` | `reason` (`clear`, `resume`, `logout`, `prompt_input_exit`, `other`) | exit, `/clear`, `/resume`; shared 1.5 s budget | Verified (`other`) |
| `SessionStart` | `source` | start, and again after `/clear` / resume / compact | Verified |

Notification type values and the timings are from https://code.claude.com/docs/en/hooks
("Notification", "StopFailure", "Stop", "SessionEnd", "PermissionRequest").

**Stdout into the conversation (Docs):** plain exit-0 stdout becomes model context on
`UserPromptSubmit`, `UserPromptExpansion`, `SessionStart`, `PostModelSwitch`, and becomes
compaction instructions on `PreCompact`. Stderr of an exit-0 hook is never shown to Claude. JSON
stdout is parsed on every event. **The plan's rule stands: the hook prints nothing and exits 0.**

**Timeouts (Docs):** command hooks default to 600 s; `UserPromptSubmit` 30 s; `SessionEnd` hooks
share 1.5 s. Synchronous hooks block Claude until they exit, so the 1 s self-limit in the plan's
Global Constraints is the right bound. Do not use `async: true`: async hooks are not killed on
timeout, and `-p` cancels them at teardown.

**Latency (Verified, rough):** in the `-p` run `SessionStart` hooks started ~0.2 s after process
launch, `UserPromptSubmit` ~0.08 s later, matching hooks in parallel. The test hook was Python
(~30 ms start-up). A Rust `22nd-daemon hook` should add a few ms per event. `PreToolUse` fires on
every tool call, so the hook must stay that cheap. No precise event → hook-start latency was
measured (needs a real turn, H3).

### `/dev/tty`

- **Verified:** in every hook `os.getsid(0) == getpid()` (own session), stdin/stdout are pipes, and
  `open("/dev/tty", O_WRONLY|O_NOCTTY|O_NONBLOCK)` fails with **errno 6 (`ENXIO`)**.
- **Docs:** "On macOS and Linux, command hooks run in their own session without a controlling
  terminal. The hook process and any child processes can't open `/dev/tty`." The supported way to
  write to the terminal is `terminalSequence` in the hook's JSON output, restricted to OSC
  `0`/`1`/`2`/`9`/`99`/`777` and BEL. "Anything outside the allowlist … is rejected and the field
  is ignored". It also works only in interactive sessions and not from `async` hooks
  (hooks page, "Emit terminal notifications").
- **Verified (the fallback A mechanism):** the same hook, given the pty slave path in an env var,
  opened `/dev/ttysNNN` with `O_WRONLY|O_NOCTTY|O_NONBLOCK` and wrote
  `ESC ] 7501 ; state=working:app=… ESC \`. Every report arrived **intact** on the pty master,
  interleaved with Claude's own output (`… ESC\API Error: 400 …`). Hooks inherit the environment
  (Verified: a `TWENTY2ND_TEST` variable arrived).

## Codex findings

All Codex items are Docs or source. No Codex session was run (needs login), see H4–H6.

- **`notify` payload (source `codex-rs/hooks/src/legacy_notify.rs`):** `notify` is an argv array.
  Codex appends **one JSON argument**, with stdin, stdout and stderr set to null:
  `{"type":"agent-turn-complete","thread-id":…,"turn-id":…,"cwd":…,"client"?:…,"input-messages":[…],"last-assistant-message":…}`.
  It fires only on `agent-turn-complete` ("currently only", docs
  https://learn.chatgpt.com/docs/config-file/config-advanced, which `developers.openai.com/codex/…`
  now redirects to). A notify child is spawned with tokio `Command` and no `setsid` in that file, so
  it probably keeps Codex's controlling terminal and **`/dev/tty` probably works** (Unverified, H4).
- **`-c notify=[…]` replaces the owner's `notify` (source `codex-rs/config/src/merge.rs`,
  `merge_toml_values_at_path`):** tables merge key by key, and any non-table value (arrays
  included) is replaced whole by the higher layer. `-c` is the CLI override layer. The owner's
  notifier therefore stops running while 22nd's is set. If the owner opts in, a chaining option is
  possible: 22nd reads (never writes) the owner's `notify` from `$CODEX_HOME/config.toml` and passes
  it to `22nd-daemon hook codex --previous-notify '<json argv>'`, which runs it after reporting.
  Codex does the same for its own computer-use helper (`previous_notifier` in `legacy_notify.rs`).
  This is not in the plan; it's an owner decision.
- **`tui.notifications` / OSC 9 (source `codex-rs/tui/src/chatwidget/notifications.rs`,
  `tui/src/notifications/mod.rs`):** TUI notifications have types `agent-turn-complete`,
  `approval-requested` (exec, edit and MCP elicitation approvals), `plan-mode-prompt` and
  `async-question`. Bodies are `"Approval requested: <subject>"`, `"Codex wants to edit …"`,
  `"Question: <title>"`, and the turn preview. `notification_method = auto` emits **OSC 9**
  (`ESC]9;<body>BEL`) when the terminal is detected as OSC 9 capable, else BEL. `osc9`, `osc777`
  and `bel` can be forced. `notification_condition` defaults to `unfocused` (docs), so a focused
  22nd window gets nothing unless it is set to `always`. These read from
  `local_settings.tui.notification_settings`; **whether `-c tui.notification_method=…` reaches
  them is Unverified (H5)**. S2's scanner already turns OSC 9 text into a `Notice`. Matching the
  body prefixes to `blocked` would be a heuristic, so it is not recommended for S5.
- **Codex hooks exist (docs https://learn.chatgpt.com/docs/hooks; binary strings of 0.172.0):**
  on by default (`[features] hooks`, alias `codex_hooks`). Sources: `hooks.json` or inline `[hooks]`
  in `config.toml` at system, `$CODEX_HOME` and trusted project layers. Events: `PreToolUse`,
  `PermissionRequest`, `PostToolUse`, `PreCompact`, `PostCompact`, `UserPromptSubmit`,
  `SubagentStart`, `SubagentStop`, `Stop`, `PreModelRequest`, `PostModelRequest`, `Interrupt`,
  `SessionStart`, `SessionEnd`. Common fields: `session_id`, `transcript_path`, `cwd`,
  `hook_event_name`, `model`, `turn_id` on turn events. Plain stdout becomes developer context on
  `SessionStart`, `UserPromptSubmit` and `SubagentStart`. **"Non-managed hooks must be reviewed and
  trusted before they run"**, by hash. Whether `-c hooks.…` adds a CLI-layer hook, and whether
  that triggers the review prompt each time the hook command changes, is **not documented
  (Unverified, H6)**. `--dangerously-bypass-hook-trust` exists but turns off review for all hooks,
  project hooks included, so 22nd must never pass it.

## Event → state table (S5 implements)

All reports have no `id` (root record) and always `app=claude` / `app=codex`. `msg` is built only
from the fields named, then sanitized, cut to 2048 bytes and base64-encoded as the plan says. No
prompt text, tool input or assistant text goes into `msg`, apart from the bounded
`tool_name` / `description` noted.

### Claude Code (`22nd-daemon hook claude`, event from `hook_event_name` on stdin)

| Event (matcher) | Report | Notes |
|---|---|---|
| `UserPromptSubmit` | `state=working` | |
| `PreToolUse`, `tool_name` ≠ `AskUserQuestion` | `state=working` | every tool call; must be cheap |
| `PreToolUse`, `tool_name` = `AskUserQuestion` | `state=blocked:kind=question` | Unverified that the tool still has this name and fires `PreToolUse` (H3) |
| `PostToolUse`, `PostToolUseFailure` | `state=working` | **add to the plan**: the only event after an approved permission prompt, so it clears `blocked` |
| `PermissionRequest` | `state=blocked:kind=permission:msg=b64("Allow <tool_name>?" or tool_input.description)` | **use this, not `Notification permission_prompt`**, which waits ~6 s |
| `Notification` `permission_prompt` | `state=blocked:kind=permission:msg=b64(message)` | backup; also covers sandbox network prompts that skip `PermissionRequest` |
| `Notification` `elicitation_dialog`, `elicitation_url_dialog`; `Elicitation` | `state=blocked:kind=question:msg=b64(message)` | |
| `Notification` `idle_prompt` | **no report** (recommended) | fires ~60 s after `Stop`, so mapping it to `blocked:question` (plan text) would turn every finished session "waiting" after a minute. See open point O1 |
| `Notification`, other types | no report | |
| `Stop` | `state=done` | not sent on user interrupt, see O2 |
| `StopFailure` | `state=error:msg=b64(error)` (the enum value, not `last_assistant_message`) | Docs; not seen in `-p` (H2) |
| `SessionEnd` | `state=clear` | `/clear` ends and restarts a session; the following `SessionStart` reports nothing |
| `SessionStart`, anything else | no report | |

The hook reads `notification_type`, `tool_name`, `error` and `hook_event_name`. With the table
above it never needs `[event]` argv. The plan's optional `[event]` argument can stay for tests.

### Codex

| Source | Report |
|---|---|
| `notify`, last argv JSON with `type` = `agent-turn-complete` | `state=done:app=codex` |
| any other `type` | no report |

If H6 shows that `-c hooks.…` works without a review prompt each run, a later task can use Codex
hooks the same way as Claude's: `UserPromptSubmit` / `PreToolUse` / `PostToolUse` → working,
`PermissionRequest` → blocked permission, `Stop` → done, `Interrupt` → `state=idle`,
`SessionEnd` → clear. That is out of S5's scope.

## Fallbacks (owner decision needed before S5 / S9)

The plan's write path (`/dev/tty`) fails for Claude Code. Options:

**A. Pty path from the shim (recommended).** The shim already runs in the foreground on the
session's terminal. When the hook flag is added it also runs
`t=$(/usr/bin/tty 2>/dev/null) && export TWENTY2ND_AGENT_TTY=$t` (one fork, stdin is the tty).
`22nd-daemon hook` opens that path only if it is a character device under `/dev/` owned by the
current uid, with `O_WRONLY|O_NOCTTY|O_NONBLOCK`, and writes the single report in one `write`.
- Verified to work from a hook with no controlling terminal. No daemon, proto or core change. The
  variable is set by the shim (S9's file), so it is not an A0 `feature_env` addition.
- Risks:
  1. A report can land between two `write`s of Claude's own escape sequence. The terminal parser
     then aborts that sequence, which can corrupt one frame. Claude redraws often, and the
     Verified run showed reports interleaving cleanly, but the risk is real. Claude's docs call
     their own `terminalSequence` path "race-free" for this reason.
  2. The path can go stale if the process outlives the terminal (`--bg`, hence the skip rule).
  3. Any same-uid process can already write to that tty, so the security picture does not change.
     The 7501 parser already treats reports as untrusted.

**B. Daemon socket with a per-session token (the brief's fallback).** The daemon puts a random
token and its socket path into the session env. The hook sends `{token, report}` over the socket,
and the daemon applies it to that session's `Records`. This has no interleaving and nothing
stale (the token dies with the session). The cost is a new proto request (A1 append point), token
generation and env plumbing (A0 `feature_env`), and the daemon has to trust and authenticate a
new local client. It is larger than S5 + S9 as sized.

**C. `terminalSequence` OSC 9;4 / 777 only.** This needs no new plumbing, but OSC 7501 is not on
Claude's allowlist, so it carries only progress and plain notices, with no `blocked` kind. It works
only in interactive mode. Not recommended.

## Open points for S5 / S9 (controller)

- **O1 `idle_prompt`.** The plan maps it to `blocked:question`. The spike recommends no report
  (or `state=idle`, if 22nd wants a stuck `working` cleared after a minute). Owner or controller
  choice.
- **O2 interrupt.** Esc in Claude fires no hook (`Stop` "does not run if the stoppage occurred due
  to a user interrupt"). The record stays `working` until the next prompt. OSC 133 does not help
  inside Claude's TUI. A 60 s `idle_prompt` → `idle` is the only hook-side cure (O1).
- **O3 user `--settings`.** The user's flag replaces 22nd's for that run (Verified). Accept it, or
  switch S9 to `--plugin-dir <root>/agent-hooks/claude-plugin` (Verified to merge). Plugins show up
  in `/plugin` and are also skipped by `--bare`.
- **O4 plan text corrections.** S5's "`Notification` permission → blocked" should name
  `PermissionRequest` first. S5 should add `PostToolUse` / `PostToolUseFailure` → working. The
  "writes … to `/dev/tty`" constraint in Global Constraints changes with A or B.

## Owner hand checks (need a signed-in agent; not run here)

- **H1** Interactive `claude` (via the shim, with `--settings`) in a folder already trusted for that
  account: 22nd's hooks run. In a new folder they run only after the trust dialog.
- **H2** Interactive turn that hits an API error (for example a rate limit): `StopFailure` fires,
  and `error` holds the enum value. In `-p` on 2.1.332 it did not fire for HTTP 400/401/404.
- **H3** A real turn: `PreToolUse` → `PermissionRequest` → (approve) → `PostToolUse` → `Stop`
  order. An `AskUserQuestion` call arrives as `PreToolUse` with that `tool_name`. Each event's
  report shows within ~100 ms. A report written mid-frame causes no visible corruption.
- **H4** Codex with `-c 'notify=["<logger>"]'`: one JSON argv as above. Whether the notify child can
  open `/dev/tty`, and whether the owner's own `notify` stops running.
- **H5** Codex with `-c tui.notification_method="osc9" -c tui.notification_condition="always"`:
  OSC 9 `Approval requested: …` reaches the pane on an approval.
- **H6** Codex with `-c 'hooks.Stop=[…]'` (or the documented inline `[hooks]` shape): does it run,
  and does it ask for hook review every launch or once?

## Sources

- Claude Code hooks: https://code.claude.com/docs/en/hooks (events, common input, Notification,
  PermissionRequest, Stop, StopFailure, SessionEnd, "Emit terminal notifications", "Workspace
  trust", "Run hooks in the background")
- Claude Code settings: https://code.claude.com/docs/en/settings ("Settings precedence", "Lists
  merge instead of overriding", "Change a setting for one session")
- `claude --help` (2.1.332): `--settings <file-or-json>`, `--setting-sources`, `--bare`,
  `--safe-mode`, `--plugin-dir`, `-p` trust note, subcommand list
- Codex config: https://learn.chatgpt.com/docs/config-file/config-advanced (redirect target of
  developers.openai.com/codex/config-advanced): `notify`, `tui.notifications`,
  `tui.notification_method`, `tui.notification_condition`, `CODEX_HOME`
- Codex hooks: https://learn.chatgpt.com/docs/hooks
- Codex source (`openai/codex` main `01bc072`): `codex-rs/hooks/src/legacy_notify.rs`,
  `codex-rs/config/src/merge.rs`, `codex-rs/tui/src/chatwidget/notifications.rs`,
  `codex-rs/tui/src/notifications/mod.rs`
- `codex --help` (0.172.0): `-c/--config` ("value … parsed as TOML"), `--enable/--disable`.
  Binary strings: hook event constants, `--dangerously-bypass-hook-trust`
- 22nd: `crates/accounts/src/shim.rs` (exec lines), `crates/accounts/src/link.rs`
  (`CLAUDE_PRIVATE_NAMES` keeps `.claude.json` per account), `crates/accounts/src/zsh.rs`
