# M3 report: accounts

Status: **code complete; owner check with real accounts pending.** All automated checks pass. Nothing here was tried with a real Claude or Codex login: every login is the owner's to type, and this report never records emails or tokens.

## What works

- **Accounts per tool.** Each Claude or Codex account is its own config directory under the 22nd data root (`accounts/<tool>/<id>`). `system` means the owner's own `~/.claude` / `~/.codex` login, untouched.
- **Selection by shim, not by editing configs.** 22nd puts `<root>/bin/claude` and `<root>/bin/codex` first on `PATH` in the shells it opens (plus a zsh `ZDOTDIR` wrapper that still runs the owner's rc files). The shim reads the selected account at each start and sets `CLAUDE_CONFIG_DIR` / `CODEX_HOME`. So:
  - switching accounts applies to every later `claude`/`codex`, including in tabs opened before the switch;
  - a running agent keeps the account it started with;
  - nothing outside 22nd's own shells changes: Terminal.app still runs the real binaries.
- **Shared settings.** Non-private files of `~/.claude` (settings, commands, agents, MCP servers…) are linked into each account; credentials and history are never shared. If an agent replaces a shared link with its own file, the picker shows a `re-share` row for it.
- **Picker in the sidebar.** Bottom of the sidebar: one row per tool (`claude <selected> ▾`, `codex <selected> ▾`). Add (label, then log in), log in (opens a tab and types `TWENTY2ND_CLAUDE_ACCOUNT=<id> claude auth login` or the Codex equivalent once the prompt shows), remove (signs out first, with a confirm band), re-share, refresh. Each account shows `signed in · <email>`, signed out, or unknown.
- **Never blocks a frame.** Install, sync, select, add, remove and status checks run on job threads; status checks have their own thread, so a slow check never delays a switch.
- **Every shell gets the shims.** A shell opened while the shims are still installing waits for the install (its pane shows `starting…`); if install fails or panics, shells open plain and the status line says `accounts unavailable: …`.
- **No secrets in logs.** Account status is never logged; errors in the status line never include command output.

Checks at the end of M3 (on `m1-m2` with M3 merged): `cargo test --workspace` 450 tests; `cargo test -p twenty2nd-accounts` 92 tests, 3 runs green; clippy `-D warnings` clean.

## Owner checklist

Record pass/fail only; never paste output that shows an email or a token.

1. Add two Claude accounts and log each in from its tab. The picker shows `signed in · <email>` for each (do not copy the email anywhere).
2. In a tab opened before switching, `claude auth status --text` reports the newly selected account. With `system`, it reports your `~/.claude` login.
3. Start `claude` with account A, then switch to B mid-answer. The running session keeps A (check `/status` inside it); a new `claude` gets B.
4. Repeat for two Codex accounts (`codex login status` per account). Confirm `cli_auth_credentials_store` is file-based, or, if it is the keyring, that both accounts stay signed in at once. If they do not, that is a blocker.
5. In account A run `/config` and change a setting, or accept a permission with "always allow". Check whether `<root>/accounts/claude/<a>/settings.json` is still a symlink (`ls -l`). If it became a file, the picker must show the `re-share` row after the next app start or select.
6. `~/.claude` and `~/.codex` are unchanged by 22nd: `ls -la` before and after add + remove matches, apart from files the agents themselves wrote.
7. Remove account B:
   - a tab running `claude` with B keeps running until it exits;
   - afterwards `security find-generic-password -s "Claude Code-credentials-<hash>"` (attributes only, no `-w`/`-g`) finds no item for B's directory;
   - if the picker said "Sign-out did not finish", record it.
8. `which claude` in a 22nd tab gives `<root>/bin/claude`; in Terminal.app it gives the real binary.
9. Launch 22nd from Finder (minimal `PATH`): statuses still resolve (login `PATH` probe) and `which claude` in a tab is still the shim.
10. (Added in M1-M2 I3) Right after launching 22nd, click a worktree with no tabs at once: `which claude` in the shell that opens is still the shim.

## Known limits and deferred items

- Statuses refresh on load, on `refresh` and on focus gain (at most every 30 s); after logging in from the tab, press `refresh`.
- If the login `PATH` probe fails, statuses show unknown and remove signs out with an empty `PATH` (and warns).
- The full guarantee is for zsh (the owner's shell); other shells get the `PATH` but not the `ZDOTDIR` wrapper.
- One 22nd process per data root: there is no lock between two app instances (revisit with the v2 CLI).
- Deferred to the M3 final review:
  - relink should require a byte-exact match with a real directory entry (Unicode-equivalent private names);
  - a corrupt registry's quarantine can race a concurrent add, and an older `.bad` backup can be overwritten;
  - an rc file that reads stdin can swallow the typed login command (launching the login directly in the PTY would avoid it);
  - add, select and sync wait up to 15 s while a remove signs out.
