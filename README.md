# 22nd

A lightweight native workspace for coding agents, written in Rust with egui. No webview, no Chromium: two small native binaries that host terminals and agent sessions on macOS (Apple Silicon), with a Windows preview.

Inspired by Orca (stablyai/orca, MIT).

![Two tab groups with four shells](docs/screens/workspace-groups.png)

## Download

Get the latest build from **[Releases](https://github.com/tiendat2204/22nd/releases/latest)** or **[tiendat.work/22nd](https://tiendat.work/22nd)**:

| Platform | File | Status |
|---|---|---|
| macOS (Apple Silicon) | `22nd-<version>-macos-arm64.zip` | daily driver |
| Windows 10 1809+ / 11 (x64) | `22nd-<version>-windows-x64.zip` | preview (W1): PowerShell terminals in the app, no daemon yet |

**macOS:** unzip, move `22nd.app` to Applications. The build is ad-hoc signed, not notarized: the first time, right-click → Open (or run `xattr -dr com.apple.quarantine /Applications/22nd.app`).

**Windows:** unzip anywhere and run `22nd.exe`. SmartScreen may warn on an unsigned download: More info → Run anyway. The W1 limits (terminals close with the app until W2, accounts and quota in W3, notifications in W4) and the hand-check list are in [`docs/windows/w1-checklist.md`](docs/windows/w1-checklist.md).

## Features

- **Terminals that outlive the app.** A daemon (`22nd-daemon`) owns every shell. Quit the app, reopen it: tabs, splits and scrollback come back. Rebuilding or replacing the app upgrades a running daemon in place without restarting terminals.
- **Repos and worktrees.** Sidebar with branch, dirty count and agent state (RUN / WAIT / IDLE) per worktree (ahead/behind of the focused pane's branch is in the status line); create and safely delete worktrees.
- **Tab groups (⌘\ and ⌘⇧\).** Split the workspace into groups, each with its own tab bar; drag tabs between groups. Closing a group merges its tabs into the neighbour.
- **Launcher (⌘T or ⌘K).** Fuzzy quick-open for tabs, worktrees, commands, and new Terminal / Claude / Codex tabs with a chosen account.
- **Find (⌘F).** Searches the whole scrollback of a pane, with highlights and a match counter.
- **CHANGES (⌘⇧C).** Changed files and a read-only diff of the selected worktree.
- **Accounts (⌘,).** Several Claude and Codex logins side by side, selected per new session through shims on `PATH`; `~/.claude` and `~/.codex` are not edited. Shows quota per account (see the note below).
- **Notifications and keep-awake.** A macOS notification when an agent finishes or waits on you (only while 22nd or that tab is not in front), and the Mac stays awake while an agent runs. Both have switches in the status line.

The macOS build (gpui) also has:

- **Agent status on tabs.** Claude reports Working, Blocked and Done through 22nd's own hooks, which the shim passes to `claude` as `--settings` (`~/.claude` is not edited). Any program can report its state with OSC 7501. A blocked agent's question ("Allow …?") becomes its tab title; an error gets a red mark and progress a small pie. Codex reports Done once you opt in under Accounts. Hook status and Install / Repair are in Accounts.
- **Activity (⌘.).** Swaps the sidebar list for the tabs that need you: blocked, error, done, then working. Enter or a click opens the pane.
- **Notifications that open their pane, Dock badge, sounds.** In the app bundle, a click on a notification opens the pane that raised it. Settings → Notifications sets, per state (Working, Blocked, Error, Done), whether it shows on the tab, notifies, counts in the Dock badge and plays a sound (sounds are off by default). Notifications that programs send (OSC 9 / 777) pass through from all tabs by default, like Rex; they can be limited to agent tabs or turned off.
- **Undo Close (⇧⌘T).** A closed pane or tab keeps running for 30 s (Settings → Interface → Undo close) and comes back in its place with the same session.
- **Layout rebuild.** After the daemon restarts or the Mac reboots, groups, tabs and splits come back with a fresh shell in each pane's last directory. Agents need restarting.
- **Palette, prompt jumps, back / forward.** The launcher also changes settings ("Toggle status on tabs") and lists the tabs that need you first. ⌘↑ / ⌘↓ jump between shell prompts (zsh only). ⌥⌘[ / ⌥⌘] go back and forward through the panes you focused.
- **Quick Terminal.** A global hotkey shows a shell in your home folder at the top of the screen under the mouse (full width, 40 % of the height) over any app, and hides it again; it also hides when you click elsewhere, and the shell keeps running while hidden. Off by default: set `` "quick_terminal_hotkey": "ctrl-`" `` in `settings.json` (with 22nd closed), or use "Show or hide Quick Terminal" in the launcher. The quick shell is in no tab, the sidebar, Activity or the Dock badge.

| | |
|---|---|
| ![Launcher](docs/screens/launcher.png) | ![Find](docs/screens/find-bar.png) |
| ![CHANGES](docs/screens/changes.png) | ![Accounts](docs/screens/accounts.png) |

(Screenshots use fake repos and a throwaway home directory.)

## Keyboard shortcuts

Everything without ⌘ goes to the terminal.

| Shortcut | Action |
|---|---|
| ⌘T, ⌘K | Launcher (quick open) |
| ⌘⌥T / ⌘⌥C | New Claude / Codex tab with the selected account |
| ⌘W | Close pane (asks first if an agent runs) |
| ⌘⇧W | Close tab |
| ⌘D / ⌘⇧D | Split pane right / down |
| ⌘] / ⌘[ | Focus next / previous pane |
| ⌘⇧] / ⌘⇧[ | Next / previous tab |
| ⌘1 … ⌘9 | Select tab by number |
| ⌘\ / ⌘⇧\ | New tab group right / below |
| ⌘⌥→ / ⌘⌥← | Focus next / previous group |
| ⌘⌥↓ / ⌘⌥↑ | Next / previous worktree |
| ⌘O | Add repo |
| ⌘N | New worktree |
| ⌘⇧C | Show or hide CHANGES |
| ⌘, | Accounts |
| ⌘F | Find in the pane (Enter or ⌘G next, ⇧ previous, Esc closes) |

The ⌘⌥ combinations are unit tested but not yet verified on hardware.

## Memory and startup

Measured on an Apple Silicon Mac with the bundled release build, 9 repos registered, 20 s idle (details in `docs/m4-report.md`):

| Setup | `22nd` + `22nd-daemon` RSS |
|---|---|
| 1 shell | 79.6 MB (77.6 + 2.0) |
| 4 shells in 2 tab groups | 84.4 MB (82.1 + 2.3) |

The target is 150 MB or less. Shell processes are not counted (about 1.5 MB each). Idle CPU is under 1 %. Warm start to a visible window: median 0.5 s over 5 runs; the first launch of a freshly built bundle took about 3 s. These are one machine, one display, no agent running; they are not a general benchmark.

## Claude quota and the Keychain

To show Claude quota, 22nd reads the Claude Code login token **from the macOS Keychain** (`security find-generic-password`, item `Claude Code-credentials…`). That is the only place 22nd touches credentials.

- Only `claudeAiOauth.accessToken` is used. It is held in memory only, in a zeroed buffer, and is never written to disk or logged.
- It is sent only to `https://api.anthropic.com/api/oauth/usage`, through `curl` reading it from stdin (not on the command line), with no redirects.
- macOS may ask for permission. Choose **Allow**, not "Always Allow", so every read stays your decision. If you deny it, 22nd pauses instead of asking again and again.
- **Off switches** in Accounts (⌘,): "Usage quota" turns the whole feature off; "Read Claude token from Keychain" turns off only the Keychain read. Turning either off stops a fetch already in flight.
- Codex quota does not use the Keychain: it asks `codex app-server` for rate limits and never reads `auth.json`.
- Only `HTTPS_PROXY`, `ALL_PROXY` and `NO_PROXY` are honoured for this request.

## Install and build

Requires macOS on Apple Silicon and Rust stable ([rustup](https://rustup.rs)).

```sh
cargo build --release
./target/release/22nd
```

Or build an app bundle (ad-hoc signed, not notarised):

```sh
scripts/bundle.sh                    # writes target/bundle/22nd.app
scripts/bundle.sh --install          # also copies it to /Applications (replaces only a 22nd bundle)
```

Bundling needs the libghostty-vt prefix, because the bundled daemon links libghostty-vt (Ghostty, MIT) statically. Run `scripts/ghostty/build-libghostty-vt.sh` once per Mac first. It downloads the pinned Zig and libghostty-vt tarballs, checks them, and builds into `~/.cache/22nd-ghostty/vt-<version>` (about 18 MB; it needs 2 GiB free while it builds). `GHOSTTY_VT_PREFIX` points elsewhere. Without the prefix, `bundle.sh` stops and names that script.

Because the bundle is not notarised, a downloaded copy needs right-click, Open the first time. Options for `bundle.sh`: `--frontend egui|gpui`, `--out DIR`, `--install-dir DIR`, `--no-sign`, `--bin-dir DIR`, `--icon FILE`.

### The gpui frontend (macOS daily build)

`crates/app-gpui` is a second macOS frontend, `22nd-gpui`, drawn with [gpui](https://github.com/zed-industries/zed) over the same core, data root and daemon. It is its own Cargo workspace (egui and gpui cannot share a build), so build it through its wrapper, which puts every gpui build in one shared target directory (`$GPUI_TARGET_DIR`, default `~/.cache/22nd-gpui-target`):

```sh
crates/app-gpui/scripts/cargo.sh build --release   # builds 22nd-gpui
crates/app-gpui/scripts/run.sh                     # builds and runs it with its daemon on a temp data root
crates/app-gpui/scripts/run.sh --real-home         # the real data root (quit the egui 22nd first)
scripts/bundle.sh                                  # target/bundle/22nd.app running 22nd-gpui (the default)
scripts/bundle.sh --frontend egui                  # the egui build instead
```

The gpui bundle has the same bundle id, daemon, icon, licences and signing as the egui one; only `Contents/MacOS/22nd-gpui` (and `CFBundleExecutable`) differ. Since 2026-12-07 the macOS default is `gpui` (owner decision); the egui crates stay for Windows until its gpui port, and `--frontend egui` still builds the egui app. Only one frontend runs at a time on a data root: each refuses to start while the other is open. Known gaps (VoiceOver, Option-as-Meta, Windows and the accepted differences from egui) are in [`crates/app-gpui/KNOWN-GAPS.md`](crates/app-gpui/KNOWN-GAPS.md); the parity record is [`docs/handoff/gpui-parity.md`](docs/handoff/gpui-parity.md).

The build produces two binaries:

- `22nd`: the app (package `twenty2nd`; Cargo package names cannot start with a digit).
- `22nd-daemon`: owns every terminal. The app looks for it next to its own binary and starts it on demand.

Options:

- `22nd --in-process` keeps terminals inside the app (they close with it). Useful for debugging.
- If the daemon cannot be reached, the app never falls back on its own: it shows an error band with Retry and "Run without daemon (terminals close when the app quits)".
- `TWENTY2ND_HOME=/tmp/some-dir` uses another data root instead of `~/Library/Application Support/22nd/`. Keep it short: the socket path must fit in 104 bytes.
- Scrollback: 5000 lines per terminal by default. `TWENTY2ND_SCROLLBACK_LINES=N` (0 to 100000) in the environment the daemon starts with overrides it.
- Terminal engine (macOS): the bundled daemon runs new terminals on libghostty-vt. `TWENTY2ND_ENGINE=alacritty` in the environment the daemon starts with falls back to alacritty. Running terminals keep the engine they started with. For the app opened from Finder or the Dock:
  1. Run `launchctl setenv TWENTY2ND_ENGINE alacritty`.
  2. Quit 22nd.
  3. Stop the running daemon with `pkill -x 22nd-daemon`. Its terminals end, and the layout comes back with fresh shells.
  4. Reopen 22nd.

  `launchctl unsetenv TWENTY2ND_ENGINE`, followed by the same restart, switches back. The setting does not survive a reboot. Windows always uses alacritty.
- `TWENTY2ND_SCHEME=light|dark|auto` picks 22nd Light, 22nd Dark, or the system appearance (`auto`, the default). A temporary override until the Settings window chooses the scheme.

## Status

- M0: terminal spike, owner check pending (`docs/m0-report.md`).
- M1-M2: daemon and workspace (`docs/m1-m2-report.md`).
- M3: accounts, owner check with real accounts pending (`docs/m3-report.md`).
- M4: portfolio UI, icon and `.app` (`docs/m4-report.md`).
- M5: groups, launcher, find, CHANGES, quota, notifications (`docs/m5-report.md`).
- Windows W1: native PowerShell terminals via ConPTY, Windows shortcuts, git, packaging (`docs/superpowers/specs/2026-12-04-windows-design.md`, checklist `docs/windows/w1-checklist.md`). W2 daemon, W3 accounts and quota, W4 notifications and installer come next.

Not yet verified by the owner: Telex typing, real `claude` / `codex` sessions, icon in Finder and Dock, notification permission, Keychain prompt, ⌘⌥ keys on a real keyboard. Known limits are listed in the reports (for example, clicking a notification opens Script Editor).

## Measuring

`scripts/measure-rss.sh` builds release, registers 9 temp git repos under a temp data root, opens a shell and prints idle RSS, idle CPU and time to first shell. `--owner-repos FILE` registers the paths in FILE instead (read only). Its step that opens extra terminals still sends ⌘T, which now opens the launcher, so it measures one terminal.

## Tests

```sh
cargo test --workspace
cargo clippy --workspace --all-targets -- -D warnings
```

Tests use temp directories and never touch the real data root. A few timing-sensitive tests can fail under heavy machine load; `RUST_TEST_THREADS=4` avoids that.

## Credits and license

Inspired by Orca (stablyai/orca, MIT). Fonts: Doto and IBM Plex Mono, SIL OFL 1.1 (licences in the app bundle).

MIT
