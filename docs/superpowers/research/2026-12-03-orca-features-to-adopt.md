# Orca features worth adopting in 22nd

Date: 2026-12-03. Status: research, read only. Nothing here is decided until the owner picks.

Sources: the public Orca source at `stablyai/orca` commit `150b7199` (2026-12-02, shallow clone, read only; paths below are relative to its root), `orca --help` and subcommand `--help` on the installed app, file *names* and non-secret JSON *key structure* under `~/Library/Application Support/orca`, and the 22nd spec and M1-M3 reports. No credential, token, Keychain item, `auth.json`, cookie or secret-bearing DB content was opened. Owner repos are called repo A/B.

22nd rules this document checks every proposal against (from the spec):
- no webview/Chromium; idle RSS of `22nd` + `22nd-daemon` ≤ 150 MB (measured 132-138 MB after M1-M3, so ~12-18 MB headroom);
- 22nd never writes Claude Code / Codex configuration (agent status is inferred from output, M2 decision; accounts are selected by a PATH shim, M3);
- no secrets read, logged or sent;
- non-goals: bots, Slack/Gmail/Calendar/Drive, embedded browser, plugins, mobile, automations, Azure/Bitbucket, remote/SSH, Windows/Linux;
- already decided: Orca-style tab groups (next), system-monitor panel (after M4); v2 already lists diff + commit/push, quota tracking, a `22nd` CLI.

---

## 1. Usage quota: how Orca gets the numbers, and how 22nd can do it safely

### 1.1 What Orca shows

Status bar left area (`src/renderer/src/components/status-bar/StatusBarUsageArea.tsx`, `usage/InlineProviderUsage.tsx`). Each provider is rendered from a user-editable template (`usage/usage-format-template.ts`) whose keys are `{5h}` (session window, 300 min), `{7d}` (weekly, 10080 min), `{fable}` (Claude per-model weekly) and `{30d}` (monthly spend plans); each window renders as `used% + reset countdown` (`shared/agent-usage/rate-limits/rate-limit-reset-format`), optionally as "remaining" instead of "used". That is the `36% 3h 48m · 60% 3d 7h · 0% Fable` string. A popover (`usage/UsageRosterPanel.tsx`, `provider-usage-panel.tsx`) lists every account with its gauges, and the account switcher sits next to it (`status-bar/accounts/ClaudeSwitcherForOwner.tsx`, `CodexSwitcherMenu.tsx`).

Right side of the status bar (`status-bar/StatusBarSurface.tsx`): plugin items, Caffeinate (keep awake), git blame, pet, resource usage (CPU/RAM), ports, SSH, floating-terminal button, workspace-cleanup chip, attention pill (agents needing you, `attention/StatusBarAttentionPill.tsx`), visibility menu (which segments show).

### 1.2 Where the numbers come from

All rate-limit code is under `src/main/rate-limits/` (~14.6 k lines, 11 providers).

**Claude, three sources, in this priority:**

| Source | How | Secret? | Writes agent config? | Reliability |
|---|---|---|---|---|
| A. OAuth usage endpoint (primary) | Reads the account's OAuth access token from the macOS Keychain (`Claude Code-credentials[-<hash>]`) or `<config>/.credentials.json` (`providers/claude/claude-oauth-credentials.ts`), then `GET https://api.anthropic.com/api/oauth/usage` with `Authorization: Bearer`, `anthropic-beta: oauth-2025-04-20`, a spoofed `User-Agent: claude-code/2.1.0` (`claude-oauth-usage-request.ts`). Response has `five_hour`, `seven_day`, `limits[]` (the per-model `weekly_scoped` entry with `scope.model.display_name == "Fable"` gives the Fable %), `spend`, `extra_usage`. Works for inactive accounts too (`claude-managed-account-usage.ts`). | **Yes: reads the token.** | No | Exact and complete (only source with the per-model Fable window), but it is an undocumented endpoint; Orca's own comments say it 429s under polling, and it holds a lapsed token for 1 h to avoid hour-long 429s (`claude-active-usage-fetch.ts`, `REJECTED_TOKEN_RETRY_MS`). |
| B. Managed statusline feed | Claude Code ≥ 2.1.80 pipes a JSON payload to the `statusLine` command on every refresh (~3 Hz) and that payload contains `rate_limits.five_hour` / `rate_limits.seven_day` with `used_percentage` and `resets_at` (epoch s) (`shared/agent-usage/rate-limits/claude-statusline-rate-limits.ts`). Orca installs its own statusline script into `~/.claude/settings.json` when the slot is empty (`main/claude/hooks/statusline-install.ts`), which `curl`s the payload to Orca's local HTTP route `/statusline/claude`, at most every 15 s. Per-session reports are merged per `CLAUDE_CONFIG_DIR` (`claude-live-usage-session-reports.ts`). | No | **Yes: writes `statusLine` into settings.json.** | Exact for the account of a *running* session; no data for idle accounts; no per-model (Fable) window. |
| C. Transcript scan | Not quota. `src/main/claude-usage/` parses `~/.claude/projects/**/*.jsonl` for token counts → daily charts, cost estimates, per-worktree attribution (`orca-claude-usage.json`, `orca-usage-worktree-history.json` on disk). | No | No | Good for history, says nothing about % of limit. |

On the owner's machine `~/.claude/settings.json` has a **user-owned** `statusLine` (a script that already reads `rate_limits.five_hour.used_percentage` / `seven_day`), so Orca leaves that slot alone and its Claude numbers almost certainly come from source A (inference from the slot rule above; not traced at runtime). Orca does write other agent config on this machine: the `hooks` block in `~/.claude/settings.json` contains Orca entries (16 event types), and there is `orca/codex-real-home-hooks/hooks.json.pre-orca` (a backup of `~/.codex/hooks.json` before Orca edited it). `orca agent hooks off` removes them.

**Codex, two sources:**

| Source | How | Secret? | Writes agent config? | Reliability |
|---|---|---|---|---|
| A. Codex app-server RPC (primary) | Spawns `codex -c approval_policy=never -c features.plugins=false app-server` with `CODEX_HOME` set to the account, sends JSON-RPC `initialize`, `initialized`, then `account/rateLimits/read`, kills the child (`providers/codex/codex-rpc-rate-limit-probe.ts`, `codex-cli/codex-read-only-app-server-args.ts`, timeouts 10 s RPC / 30 s init). Codex reads its own `auth.json` and calls its backend; Orca never sees the token. | **No** (Codex handles auth in its own process) | No (`-c` overrides are per-process flags) | Exact, per account, works for idle accounts. Costs one short-lived `codex` process per read. |
| B. Backend fallback | Reads `auth.json` and calls `https://chatgpt.com/backend-api/wham/usage` (`codex-backend-usage-client.ts`, `codex-backend-auth.ts`). | **Yes** | No | Used to supplement windows the RPC lacks. |

Also present on disk: Codex rollout files `$CODEX_HOME/sessions/YYYY/MM/DD/rollout-*.jsonl` carry, on every `event_msg` / `token_count` line, a `rate_limits` object: `primary {used_percent, window_minutes, resets_at}`, `secondary` (same shape or null), `credits`, `plan_type`, `rate_limit_reached_type` (key structure checked on the owner's latest rollout; values not read). Orca parses these for token history (`src/main/codex-usage/`), not as its quota source.

**Cadence in Orca:** poll every 15 min by default (`service/service-types.ts`: `DEFAULT_POLL_MS = 15 min`, user-settable, floor 30 s, failure refetch 30 s → 15 min backoff); statusline posts at most every 15 s; `Retry-After` honoured (`providers/usage-retry-after.ts`); per-account fetch queue (`service/service-fetch-queue.ts`).

### 1.3 Proposal for 22nd (no secrets read, no agent config written)

Show, in the M4 status line's right part, one segment per tool for the **selected** account:

```
claude·a  36% 3h48m · 60% 3d7h      codex·b  4% 4h46m · 35% 5d21h
```

Percent turns yellow at ≥ 80 %, red at ≥ 95 % (functional colours already in the M4 button system); the whole segment goes dim with an age suffix (`· 42m ago`) when the reading is older than 30 min. Clicking it opens a band (M4 dialog style) listing every account's last reading, so the owner can pick the one with the most headroom before switching.

**Codex: use Orca's source A, unchanged in spirit.** The 22nd app (off the UI thread, job thread) spawns the real `codex` binary with `CODEX_HOME=<account dir>` (or the owner's `~/.codex` for `system`) and the same `-c approval_policy=never -c features.plugins=false app-server` flags, does the three JSON-RPC calls over stdio, maps `primary`/`secondary` by `window_minutes` (300 → 5 h, 10080 → weekly), kills the child. 22nd never opens `auth.json`; `-c` flags do not touch `config.toml`. When: at start, on account switch, on the existing accounts `refresh`, on focus gain at most every 15 min, never for a signed-out account; back off on error like Orca (30 s → 15 min). RAM: zero at idle (the child lives a few seconds). Passive fallback with no process at all: tail the newest rollout file and read the last `rate_limits`. Caveat found in 22nd itself: `crates/accounts/src/link.rs` does **not** list `sessions` among Codex private names, so every Codex account shares `~/.codex/sessions` and a rollout cannot be attributed to an account by directory. Either make `sessions` private per account (an M3 decision change: history would split per account) or record `{account, cwd, start time}` in 22nd's own data when the shim launches Codex and join on the rollout's `session_meta`. The RPC route avoids the question entirely, so it is the recommendation.

**Claude: no route matches Orca without a secret or a config write.** Orca's complete source (A) needs the OAuth token; its statusline source (B) needs a write to `settings.json`. Closest safe alternatives, best first:

1. **Opt-in sink line in the owner's own statusline script (recommended).** The shim already sets `CLAUDE_CONFIG_DIR` per account; it also exports `TWENTY2ND_USAGE_FILE=<root>/usage/claude/<account-id>.json`. The owner adds one line, by hand, to the statusline script he already has (it already parses `rate_limits`), e.g. `[ -n "$TWENTY2ND_USAGE_FILE" ] && printf '%s' "$input" | jq -c '{rate_limits, session_id, t: now}' > "$TWENTY2ND_USAGE_FILE.tmp" && mv "$TWENTY2ND_USAGE_FILE.tmp" "$TWENTY2ND_USAGE_FILE"`. 22nd writes nothing outside its data root; the env var is inert anywhere else; attribution is exact because the statusline process inherits the shim's environment. 22nd stats the files every 5 s (or on focus) and recomputes countdowns once a minute (`request_repaint_after(60 s)` only while visible). Limits: updates only while a Claude session of that account is running; idle accounts show their last reading plus age; when `now > resets_at` the window shows `0% · reset`. No Fable/per-model window (the statusline payload only has `five_hour` and `seven_day`; if a later Claude Code adds a scoped limit there, pick it up). A README snippet in 22nd documents the line; 22nd's accounts band can show "usage feed: off" with a copy-the-line button when no file has ever appeared.
2. **Shim-injected statusline (only if the owner explicitly allows it).** The shim could launch `claude --settings '{"statusLine":{…22nd wrapper…}}'`; command-line settings outrank user settings, so nothing is written to disk, but it replaces the owner's statusline for that run unless the wrapper chains to it, and it is configuration injection in substance. Flagged as a spec-rule conflict; not recommended.
3. **Screen scrape.** The daemon already owns every PTY; it could parse Claude's own limit banners (`… limit reached · resets 3pm`) to mark an account exhausted. Works with zero setup but only at 100 % and is fragile to wording changes; acceptable as a "hit the wall" signal next to option 1.
4. **Not allowed by the rules:** the OAuth endpoint (needs the Keychain token) and writing `statusLine`/hooks into `~/.claude`.

Effort: Codex RPC reader + status segment + band: M (~2-3 days with tests). Claude sink reader: S. Owner action: one line in his script. Idle RAM: < 1 MB (a few small structs); idle CPU: one `stat` per account every 5 s.

---

## 2. Every other Orca feature that fits 22nd

Value is for the owner's actual use: 9 registered repos, main checkouts only, 3 Claude + 3 Codex accounts switched on quota, Claude Code / Codex in terminals all day, no bots/browser/plugins. Effort for 22nd: S ≤ 2 days, M ≤ 1 week, L > 1 week. Sorted by value/effort, best first. "Spec conflict" lists any rule the feature would bend.

| # | Feature | What Orca does (evidence) | Value for the owner | Effort | RAM/CPU | Spec conflict |
|---|---|---|---|---|---|---|
| 1 | Usage quota segment + all-accounts band | Status-bar quota per provider, popover roster, switcher (see §1; `status-bar/usage/`, `src/main/rate-limits/`) | **High**: the owner switches accounts *because* of quota; today he must guess or open Orca | M | ~0 idle; short `codex` child per read | Claude part needs the owner's own one-line edit (§1.3); otherwise none |
| 2 | Notify when an agent waits or finishes + unread mark | macOS notification on `needs-input`, `agent-task-complete`, `terminal-bell` (`src/main/notifications/`, kinds in `shared/notifications`); unread dot per worktree (`orca worktree set --unread/--read`, `main/dock/unread-badge.ts` dock badge) | **High**: 9 repos in parallel; the WAIT state already exists in the daemon but is only visible if you look at the sidebar | S | ~0 | None (uses 22nd's output-based detection, no hooks). Needs the M4 `.app` bundle id for `UNUserNotificationCenter`; verify ad-hoc signing is enough |
| 3 | Jump palette (Cmd+K "Search everything") | Fuzzy jump to any worktree, tab, task, action across repos (`worktree.palette` = Mod+K in `shared/keybindings/definitions-core-1.ts`; `components/worktree-jump/`, `components/cmd-j/`) | **High**: 9 repos × tabs; Cmd+1…9 only covers tabs of one worktree | M | a few KB; matcher runs only while open | None |
| 4 | Terminal find (Cmd+F) | Search active pane scrollback (`terminal.search` = Mod+F) | **High**: finding an error or a path in 5 000 lines of agent output is daily | S-M (`alacritty_terminal` has `RegexSearch`; the work is the overlay and match highlight) | ~0 | None |
| 5 | Changed files + read-only diff view | Source-control panel, `orca file diff`, `orca file open-changed`, Monaco diff (`components/right-sidebar/`, `editor/`) | **High**: reviewing what an agent changed is the main reason to leave the terminal; already v2 in the spec | L (diff layout, syntax colour optional; commit/push later) | a few MB only while open; drop buffers on close | None (native egui; v2 goal) |
| 6 | Drop files/images into a terminal | Drag files from Finder/explorer into an agent prompt (README "Drag Files to Agents") | Med-High: Claude Code takes image paths; screenshots of bugs are common in UI work | S (egui `dropped_files` → shell-quoted paths typed into the focused PTY) | 0 | None |
| 7 | Keep awake while agents run | Caffeinate segment holds a sleep assertion while agents work (`status-bar/CaffeinateStatusSegment.tsx`, `src/main/power/`) | Med-High: long agent runs die when the Mac idles to sleep | S (`IOPMAssertionCreateWithName` while any session is RUN; toggle in status line) | 0 | None |
| 8 | Ports per worktree | Lists listening ports tied to a worktree by process cwd or command line, plus the URL the dev server printed (`orca ports`, `src/main/ports/darwin-netstat-listeners.ts`, `local-workspace-port-attribution.ts`, `advertised-url-parsing.ts`) | Med-High: several repos are web front/back ends; "which repo holds :3000" and one-click open in the system browser | S-M (`libproc` listeners + `proc_pidinfo` cwd, or `lsof -iTCP -sTCP:LISTEN` on demand; URL regex on PTY output in the daemon) | scan on open/focus only, < 50 ms | None (opens URLs in the system browser, no embedded browser) |
| 9 | Worktree note + linked PR/issue | Free-text comment and links per worktree (`orca worktree set --comment/--pr/--issue/--linear-issue`, `orca reference add|list|find`) | Med: "what was I doing in repo B" after a weekend; PR link next to the branch | S (stored in 22nd state; PR state via `gh` only if installed, on demand) | 0 | None |
| 10 | Reopen closed tab, recent-tab switch, worktree back/forward | `tab.reopenClosed` Mod+Shift+T, `tab.previousRecent` Ctrl+Tab, `worktree.history.back` Mod+Alt+← | Med: muscle memory from browsers/IDEs | S (reopen = new shell in the same cwd and split slot; the process cannot come back) | 0 | Mod+Alt+arrows is taken by 22nd pane focus: pick other keys |
| 11 | Zoom pane / equalize splits | `terminal.expandPane` Mod+Shift+Enter, `terminal.equalizePaneSizes` | Med: split layouts with a TUI agent need temporary full size | S | 0 | None |
| 12 | Display name / alias per repo and worktree | `orca worktree set --display-name` | Med: lets portfolio screenshots and videos hide client repo names (a spec requirement) without renaming folders | S | 0 | None |
| 13 | Quick commands | Saved per-scope snippets sent to the terminal (`components/terminal-quick-commands/`, `tab.openQuickCommandsMenu`) | Med: `pnpm dev`, `claude --resume`, test commands per repo | S (list in 22nd config, surfaced in the Cmd+K palette) | 0 | None |
| 14 | Agent resume after reboot / daemon crash | Offers to restart agents with their session id (`components/agent-session-continuation/`, `native-chat-recovery/`) | Med: M1 survives app quit and upgrade but not reboot or crash | M (record the session id per pane from Claude transcript / Codex rollout files matched by cwd and start time, read only; on cold start offer `claude --resume <id>` / `codex resume <id>`) | 0 | None (reads agent history files, writes nothing to agent dirs) |
| 15 | Worktree setup script | `orca.yaml` `scripts.setup` / `scripts.archive` run on create/remove (`src/main/workspace-hooks/`, repo root `orca.yaml`) | Med-Low today (no child worktrees yet); High once child worktrees are used (`pnpm install`, copy `.env`) | S-M | 0 | None (repo file, not agent config; could read the same `orca.yaml` keys for compatibility, with a trust prompt like Orca's `created-worktree-setup-trust.ts`) |
| 16 | Agent overview | One list of every open agent across worktrees with last prompt / last output (`orca worktree ps`, `components/dashboard/`) | Med-Low: the sidebar already shows RUN/WAIT per worktree | M | small | None |
| 17 | Usage history | Daily token charts, cost estimate, per-worktree attribution from transcripts (`components/stats/ClaudeUsagePane.tsx`, `CodexUsagePane.tsx`, `src/main/claude-usage/`, `src/main/codex-usage/`) | Low-Med: nice portfolio visual, not needed day to day | M (incremental JSONL tail scan; Orca keeps 3-12 MB source caches on disk) | CPU burst on first scan of large `projects/` trees; do it off-thread and on demand | None |
| 18 | Session full-text search | FTS5 index over agent conversations (`orca search`, `src/main/ai-vault-search/`) | Low-Med: occasionally "where did the agent explain X" | L (SQLite FTS5, incremental indexer, results UI) | index on disk; indexer RAM spikes, keep it in a separate short-lived process | None |
| 19 | Agent CLI update notice | Detects newer `claude`/`codex` releases (`src/main/agent-cli-update/`) | Low: both CLIs self-update | S | network check daily | None |
| 20 | Floating terminal | Global overlay terminal (`floatingTerminal.toggle` Mod+Alt+A, `components/floating-terminal/`) | Low: a new tab does the same | M | one extra shell | None |
| 21 | Workspace board / statuses | Kanban columns todo / in-progress / in-review / completed (`orca worktree set --workspace-status`, `components/sidebar/workspace-board/`) | Low: 9 long-lived main checkouts | M | 0 | None |
| 22 | Sleeping workspaces | Stops PTYs of idle worktrees and revives them on open (`sidebar.sleepingWorkspaces.toggle`, `isSleepingAgentStatus`) | Low: a shell costs ~3 MB in 22nd | M | saves little | None |
| 23 | Workspace cleanup | Rules that remove stale child worktrees (`orca workspace cleanup preview|run|report`) | Low until child worktrees are common | M | 0 | None |
| 24 | Keybinding file | User-editable keymap with conflict diagnostics (`src/main/keybindings/keybinding-file.ts`) | Low-Med: defaults are fine for one user | S-M | 0 | None |
| 25 | Memory diagnostics | `orca diagnostics memory` snapshot of app + terminals | Low for use, useful for the portfolio RAM story (22nd has `scripts/measure-rss.sh`) | S | 0 | None |
| — | System monitor (CPU/RAM/processes) | `status-bar/resources/ResourceUsageStatusSegment.tsx` | already decided: after M4 | — | — | — |
| — | Tab groups | `components/tab-group/` | already decided: next | — | — | — |
| — | `22nd` CLI for agents | `orca worktree/terminal/agent …` | already v2 | — | — | — |

Considered and left out (spec non-goals or no fit; none worth arguing for):
- **Bots, Slack/Gmail/Calendar/Drive/Docs/Sheets, automations, mobile app and relay, plugins, embedded browser and design mode, computer use, mobile emulator, Linear/Jira write tools, artifacts, orchestration runs/gates, remote environments/SSH/WSL, `vm recipe` cloud sandboxes, dictation, pet, git blame, native chat UI, rich previews/editor.** Each either is an explicit non-goal, needs a webview, or adds a subsystem the owner does not use (spec: "Không dùng automations, bots, Slack/Gmail, plugin, mobile, browser nhúng").
- **Orca's hook-based agent status** (`claude-hook-plugin/`, `agent-hooks/`, `codex-real-home-hooks/`): more precise than output inference, but it writes `~/.claude/settings.json` hooks and `~/.codex/hooks.json`. The M2 decision already rejected it; this survey found no reason to reopen it.
- **Linear/GitHub task lists that create a worktree per issue**: the owner has no child worktrees yet; #9 covers the link part.

---

## 3. Top 5 right after M4, in order

1. **Usage quota segment** (#1). The owner's own example and the reason accounts exist. Codex via the app-server RPC (exact, per account, no secret); Claude via the opt-in statusline sink line (exact while running, last-known with age otherwise). Ships the click-through band so the owner switches to the account with headroom.
2. **Agent-waiting notifications + unread mark** (#2), with **keep-awake while RUN** (#7) folded in as a status-line toggle. Both reuse the daemon's existing RUN/WAIT tracker; together they are what makes 9 parallel repos workable without watching the sidebar.
3. **Cmd+K jump palette** (#3). Worktrees, tabs and app commands in one fuzzy list; later hosts quick commands (#13) and reopen-closed-tab (#10) at no extra UI cost.
4. **Terminal find, Cmd+F** (#4). Small, daily, and a common gap that makes a terminal app feel unfinished in a portfolio demo.
5. **Changed files + read-only diff view** (#5). Already a v2 goal; the largest item, so it goes last in this batch. Start read-only (file list with Δ counts from the existing P2 diff stat, side-by-side or unified hunks); commit/push after.

Cheap fillers to slot between them when a track waits on review: drop-to-terminal paths (#6), ports per worktree (#8), worktree note/PR link (#9), display-name aliases for screenshots (#12).
