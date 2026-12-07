# Task S5 report: hook reporter, `22nd-daemon hook`

Worktree `/Users/admin/WebstormProjects/22nd-rx-s5`, branch `rx-s5` (base `6063dcc`).
Commit: `340ffe0 agent: hook reporter and 22nd-daemon hook`. Not pushed.

This follows the plan's "Ruling 2026-12-07: hook transport" (transport B), not the brief's `/dev/tty` path.

## What was done

- **`crates/agent/src/hook.rs`** (new; `pub mod hook` in lib.rs; `serde_json` and `base64` added to agent):
  - `HookTool { Claude, Codex }` plus `HookTool::from_arg`.
  - `MAX_STDIN = 65536` and `MAX_MSG = 2048`.
  - `report_for(tool, event: Option<&str>, payload: &[u8]) -> Option<String>` returns the OSC 7501 **body** (the text after `7501;`, with no ESC or ST). This is the value A1b's `send_report` takes.
  - The payload must be a JSON object of at most 64 KiB. Anything else gives `None`. `event` overrides `hook_event_name` (Claude) or `type` (Codex).
  - Claude mappings (the spike's table):

    | Claude event | Report |
    |---|---|
    | `UserPromptSubmit`, `PostToolUse`, `PostToolUseFailure`, `PreToolUse` | `working` |
    | `PreToolUse` with `AskUserQuestion` | `blocked:kind=question` |
    | `PermissionRequest` | `blocked:kind=permission:msg="Allow <tool_name>?"` (falls back to `tool_input.description`) |
    | `Notification` `permission_prompt` | `blocked:kind=permission:msg=message` |
    | `Notification` `elicitation_dialog` / `elicitation_url_dialog`; `Elicitation` | `blocked:kind=question:msg=message` |
    | `Notification` `idle_prompt` or other types | nothing |
    | `Stop` | `done` |
    | `StopFailure` | `error:msg=<error enum value>` |
    | `SessionEnd` | `clear` |
    | `SessionStart` and anything else | nothing |

    Every report carries `app=claude`.
  - Codex: `agent-turn-complete` → `state=done:app=codex`. Any other `type` reports nothing.
  - `msg` handling:
    1. Controls and U+2028 / U+2029 become spaces (otherwise the parser would drop the whole report).
    2. `term::program::sanitize` removes bidi and invisible characters.
    3. The text is trimmed and cut to 2048 bytes on a char boundary.
    4. It is base64-encoded (standard alphabet, padded).
    5. If it ends up empty, the report has no `msg` pair.
  - Fields that never reach a report: prompt text, tool input other than `description`, and assistant text.
  - `read_bounded(fd, max, deadline)` (unix): reads to EOF with `poll` plus `read`. It never changes the fd's flags, because stdin is shared with the agent. It returns `None` when the input is over `max` or the deadline passes.
- **`crates/daemon/src/main.rs`**: the `hook` subcommand is handled before anything else, so the hook never touches `Paths`, never calls `ensure` and never redirects to `daemon.log`. It lives in `mod hook_cmd`:
  - Usage is `22nd-daemon hook <claude|codex> [event]`. Claude's event comes on stdin. Codex's is the last argv, optionally preceded by an event.
  - The whole run has a 1 s deadline (`client::hook::MAX_TIMEOUT`).
  - Each of these exits 0 at once:
    - unknown tool or wrong arity
    - `TWENTY2ND_HOOK_SOCKET` or `TWENTY2ND_HOOK_TOKEN` missing (checked before stdin is read)
    - a token that is not 32 hex digits
  - It then reads stdin, calls `report_for`, and calls `send_report(socket, token, body, remaining)`. All errors are ignored.
  - A panic hook that does nothing plus `catch_unwind` mean that even a panic prints nothing and exits 0.
  - The token is read from the env only and is never on argv or printed.
  - On Windows, `22nd-daemon hook …` exits 0 silently, so a hook on a host with no daemon never fails.
- **`crates/daemon/Cargo.toml`**: `twenty2nd-client` added as a normal unix dependency, as allowed for this task. There is no cycle.

## Tests

- **agent** (`cargo test -p twenty2nd-agent hook`): 10 passed.
  - `claude_events_map_to_states`: one row per table line (18 rows), each checked through `parse_report`.
  - `report_parses_back`: no ESC or `7501` prefix; every output parses to the intended `Record` / `Clear`; no secret text leaks; includes Codex.
  - `event_argument_overrides_the_payload`.
  - `permission_message_is_base64_and_sanitized`: bidi, ZWSP, newline, U+2028 and ESC are handled; a 3000×"é" message is cut to exactly 2048 bytes; an all-invisible message gives no `msg` pair.
  - `oversized_payload_gives_none`.
  - `malformed_json_gives_none`: empty, garbage, truncated, array, string, non-string event, `{}` and invalid UTF-8.
  - `tool_names_parse`.
  - Three `read_bounded` tests: EOF, over the cap, and a writer that never closes hitting the deadline.
- **daemon** (`cargo test -p twenty2nd-daemon --test daemon hook_subcommand`): 3 passed, against the real binary.
  - `hook_subcommand_is_silent_and_exits_zero`: covers no env with garbage, no env with a real event, no args, an unknown tool, garbage with the daemon down, an event with the daemon down, 200 KB of stdin, Codex with the daemon down, and a bad token.
    - Every case: status 0, empty stdout and stderr, under 1 s.
    - The data root (`TWENTY2ND_HOME`) is never created.
  - `hook_subcommand_sends_one_report_frame`: a fake `UnixListener` receives exactly one `ClientMsg::HookReport` with the right token, then a close. Reports checked:
    - `PermissionRequest` → Blocked / Permission / "Allow Bash?"
    - `claude SessionEnd` (event argv) → `Clear`
    - Codex argv → Done / codex
    - `idle_prompt` never connects
  - `hook_subcommand_reports_to_a_running_daemon`: sends to a real daemon, the run stays silent with exit 0, and the daemon still serves clients.
- **Main Gate**:
  - `cargo fmt --check`: ok.
  - clippy ×3 (`--workspace --all-targets`, `--workspace`, Windows `--all-targets`; all `-D warnings`): clean.
  - `cargo test --workspace --no-fail-fast`: 1906 passed, 2 failed. The failures were `crates/term/tests/session.rs` `cursor_position_reply` and `alt_screen_round_trip`, which time out under load. This code is untouched by S5. After a touch and rerun: 23 / 23 passed (known flake).
  - `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 423 passed.
  - `check-standalone`: ok.
  - Additions: proto 23 + 16 passed; daemon `--test handoff --test client --test daemon` all passed.
  - `git diff 6063dcc -- crates/app crates/ui` is empty. `origin/main` in this worktree is older than the batch base, so the diff against it shows unrelated A0/A1 history.
- app-gpui gate: not run. It was not touched, and the core API is unchanged.

## Deviations

1. **`report_for` returns the body (`String`)**, not the full `ESC ] 7501 ; … ESC \` bytes. This follows the ruling and A1b concern 2. No caller needs the framed form now that `/dev/tty` is gone.
2. **Table follows the spike, not the brief:**
   - `PermissionRequest` is the primary permission event, and `Notification permission_prompt` is the backup.
   - `PostToolUse` / `PostToolUseFailure` → working.
   - `idle_prompt` → nothing (O1), not `blocked:question`.
   - `PreToolUse AskUserQuestion` → `blocked:question`, and elicitation events → `blocked:question`.
   - Other `Notification` types report nothing.
3. No `/dev/tty` write, and no tty open of any kind.
4. **TDD order**: the tests were written alongside the implementation, not run red first. The agent tests passed on the first run. The daemon tests failed once, on a macOS `set_read_timeout` EINVAL after the peer closed, which was fixed in the test.
5. Codex accepts an optional `[event]` before the JSON argv (`hook codex [event] <json>`). That is symmetric with Claude and used by nothing yet.

## Concerns

- **Missing env → exit before reading stdin.** If Claude writes the payload after the hook has exited, it could see EPIPE. The payload is far below the pipe buffer, and the hook is only installed together with the env (S9), so this should not happen in practice. Orca drains stdin instead. Draining would cost up to 1 s whenever stdin is a tty.
- `AskUserQuestion` as `PreToolUse` and the `Elicitation` payload's `message` field are unverified (spike H3). If either is wrong, that event just reports nothing or reports without a `msg`.
- The `Allow <tool_name>?` text for MCP tools reads as `Allow mcp__server__tool?`. A prettier label is possible later, in G1 or G9.
- **S9 needs to know:**
  - The Claude hook command is `22nd-daemon hook claude`, with no event argv needed.
  - Codex `notify` should be `["<daemon>", "hook", "codex"]`; Codex appends the JSON.
  - The env names are `twenty2nd_proto::hook::{HOOK_SOCKET_ENV, HOOK_TOKEN_ENV}`, and the token value is `HookToken::to_hex()`.

## Owner hand checks

- After S7 and S9 merge, run a live Claude session in 22nd and trigger a permission prompt. Expected:
  - the tab shows "Allow Bash?" at once
  - approving the prompt returns it to working
  - `Stop` shows done
  - `/clear` clears it
- No hook output appears in the conversation, and `claude --debug` shows the hooks finishing in a few ms with exit 0.
- Codex `notify` with turn complete → done (spike H4).

## Fix round 1

Commit: `c1df27b agent: hook drains stdin, larger Codex cap, stdin budget`.

1. **EPIPE (Important).** Claude could get EPIPE on a large event, because the hook stopped reading early.
   - `read_bounded` keeps the first `max` bytes, then reads and discards the rest until EOF or the deadline. If the input was over the cap it returns `None`.
   - New `agent::hook::drain(fd, deadline)` reads to EOF and does nothing when `isatty(fd)`.
   - `hook_cmd` now drains stdin on every path that does not read it: unknown tool, wrong arity, missing env, bad token and Codex.
   - The test helper `run_hook` now uses `write_all(..).expect(..)`. The `let _ =` that hid this is gone.
   - New binary test `hook_subcommand_drains_a_large_event`: a 200 KB `PostToolUse` is written in full with env set (nothing is reported, the event is over the cap), with no env, with a bad token, with no args, and to Codex. Every run exits 0 and stays silent.
   - New agent tests `over_the_cap_is_drained_to_eof` and `drain_reads_to_eof`: a 300 KB `write_all` from another thread completes.
2. **Codex cap.** New `MAX_ARGV = 1 MiB`. `report_for` caps Claude at `MAX_STDIN` and Codex at `MAX_ARGV`. Test: a 200 KB Codex payload reports `done`, and one over 1 MiB gives `None`.
3. **Budget.** Stdin gets 700 ms (`STDIN_BUDGET`), and the send gets what is left of the 1 s.
   - New `hook_subcommand_gives_up_on_stdin_that_never_ends`, run with and without env. Stdin is left open with a partial event. The hook exits 0 silently and nothing is reported. It took about 0.70 s run alone. The test allows 1.5 s: the 1 s budget plus process start under parallel test load (one run measured 1.09 s).
   - New `hook_subcommand_with_a_non_socket_path_is_silent`: env points at a regular file or a directory. The hook exits 0 silently, and the file is unchanged.
4. **Note for S7: ordering.** The daemon serves each hook connection on its own connection thread, so two quick reports (for example `PermissionRequest` then `PostToolUse`) can be applied out of order and leave a stale state. S7 should either apply `HookReport` on the accept thread, which is cheap (one parse and one `Records::apply`), or stamp each report with its accept time and drop one older than the last applied.

Gate for this round: fmt and clippy ×3 clean. `cargo test --workspace`: 1912 passed, 1 failed (`header_names_the_alacritty_version_in_cargo_lock`, a known path artefact; after a touch and rerun, term lib 141/141). Light 423/423, standalone ok, daemon handoff/client/daemon 12 + 31 + 23 passed, no diff in app/ui.
