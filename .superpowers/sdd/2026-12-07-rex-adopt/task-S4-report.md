# Task S4 report: Claude Code and Codex hook mechanics spike

Status: DONE (research note only), with a **blocking finding for S5 / S9: `/dev/tty` fails for
Claude hooks.** Per the brief, the controller must ask the owner before S5 / S9 start.

Commit: `be664a3 docs: agent hook spike` on `rx-s4` (worktree `/Users/admin/WebstormProjects/22nd-rx-s4`).
File: `docs/research/2026-12-07-agent-hooks-spike.md`.

## What I did
- Read the official Claude Code hooks and settings docs, the Codex config and hooks docs
  (developers.openai.com now redirects to learn.chatgpt.com), the Codex source (`openai/codex`
  main `01bc072`: legacy_notify.rs, config merge.rs, TUI notifications), `claude --help` 2.1.332,
  `codex --help` 0.172.0, and 22nd's shim.rs, zsh.rs, link.rs and runner.rs.
- Local experiments: temp HOME / CLAUDE_CONFIG_DIR / CODEX_HOME in the scratchpad, `sandbox-exec`
  denying non-loopback network, keychain mach services and writes to ~/.claude, ~/.codex and
  ~/.claude.json. `claude -p` ran under a fresh pty against a loopback fake API (HTTP error
  responses, dummy key, nothing logged). Hooks logged only key names, enum values and lengths.

## Key results
- Verified: `--settings` hooks merge with user hooks (both run, in parallel).
- Verified: two `--settings` flags, the last one wins. A user's own `--settings` therefore drops
  22nd's file. `--plugin-dir` hooks merge with everything (alternative).
- Verified: `--settings` placed before every subcommand tried works. A skip list is optional but
  recommended (given in the note), plus skip on `--bg` / `--background`.
- Verified + Docs: hooks are session leaders with no controlling terminal. `/dev/tty` gives `ENXIO`.
  `terminalSequence` allows only OSC 0/1/2/9/99/777 and BEL, not 7501.
- Verified: opening the pty slave **by path** (`O_WRONLY|O_NOCTTY|O_NONBLOCK`) from the hook works,
  and 7501 bytes reached the master intact. This is the recommended fallback A: the shim exports
  `TWENTY2ND_AGENT_TTY=$(tty)`, with no daemon, proto or core change. Fallback B is the daemon socket
  with a per-session token.
- `PermissionRequest` fires at once. `Notification permission_prompt` waits ~6 s and `idle_prompt`
  ~60 s after done. `Stop` doesn't fire on interrupt or API error. `StopFailure` did not fire in
  `-p` for 400/401/404 on 2.1.332.
- Codex: notify payload = one JSON argv (`agent-turn-complete`). `-c notify=` replaces the owner's
  notify (arrays are not merged in merge.rs). TUI emits OSC 9 for approval-requested when the
  terminal is detected as capable (default condition `unfocused`). Codex has hooks (on by default)
  but they are trust-reviewed by hash, and whether `-c` can add them is undocumented.

## Deviations from the plan's assumptions (for the controller)
- S5's `/dev/tty` write path does not work. Choose A or B (or C, which is lossy).
- S5's table: use `PermissionRequest` (not only `Notification`). Add `PostToolUse` /
  `PostToolUseFailure` → working (clears blocked after an approval). `idle_prompt` → no report
  recommended, not `blocked:question`.
- New open points O1–O4 are in the note.

## Tests
None (research note only; no code). No gate run because no code changed.

## Concerns
- Fallback A can interleave a report between two writes of Claude's own escape sequence (a rare
  one-frame glitch). B avoids that but needs A0 + A1 append points.
- Codex hook and notify behaviour is all docs or source, not run.

## Owner hand checks (need a signed-in agent)
H1 interactive trust gating with `--settings`. H2 `StopFailure` in interactive mode. H3 real-turn
event order, `AskUserQuestion` as `PreToolUse`, latency and frame corruption. H4 Codex notify argv
and `/dev/tty`. H5 Codex OSC 9 via `-c tui.*`. H6 Codex `-c hooks.*` and review prompts.
Details are in the note.
