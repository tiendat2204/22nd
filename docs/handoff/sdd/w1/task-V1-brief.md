### Task V1: W1 acceptance on the owner's Windows machine

**Files:** `docs/windows/w1-checklist.md` (the checklist below, with a result column), `docs/windows/spike-notes.md` (from S0.1)

- [ ] **Step 1:** Owner builds on Windows: `cargo test --workspace` (expect green; failures are W1 bugs), then `pwsh scripts/windows/package-zip.ps1`, unzips to a folder outside the repo, runs `22nd.exe`.
- [ ] **Step 2:** Owner fills the checklist. Any red row in "Terminal", "Vietnamese typing" or "Close / kill" blocks W2.
- [ ] **Step 3: Commit** `docs(windows): W1 hand-check results (W1 V1)`.

## W1 spike / hand-check checklist (owner, Windows 10 1809+ / 11 x64)

Setup: rustup (MSVC host), Visual Studio Build Tools "Desktop development with C++", Git for Windows, PowerShell 7 (optional: also test once with only Windows PowerShell 5.1), Unikey and/or EVKey, Windows Vietnamese keyboard (Telex) enabled.

**Spike (S0.1, as soon as it merges)**
1. `cargo run -p twenty2nd-win-spike --release` opens a window with a PowerShell prompt within 2 s; no extra console window appears.
2. The debug strip shows `133;A`, `133;B`, `7;file://…` on every prompt, and `133;D;0` / `133;D;1` after `dir` / `dir nope`.
3. `cd` into a folder with Vietnamese characters (`mkdir 'Tài liệu'; cd 'Tài liệu'`): OSC 7 decodes to the right path.
4. Your own `$PROFILE` (oh-my-posh/starship if you use it) still renders; marks still appear.
5. Colours: `Write-Host -ForegroundColor Red x`, `Get-ChildItem` colours, a truecolor test line.
6. Vietnamese: Unikey Telex, EVKey Telex, Windows Vietnamese Telex: type `Tiếng Việt có dấu` at the prompt and inside `claude`; no doubled letters, no lost tone marks, backspace removes one character.
7. Resize the window: prompt reflows, `$Host.UI.RawUI.WindowSize` matches the grid.
8. Note: system ConPTY version (`winver`), any rendering glitch → decides whether W1 bundles `conpty.dll`.

**Terminal (V1, from the zip)**
9. Launch `22nd.exe` from the unzipped folder: yellow "running without the daemon" banner; no console window.
10. Default shell is `pwsh` when installed (rename it temporarily → falls back to Windows PowerShell; with `-NoLogo`).
11. Pane header reads `PS C:\…\repo [branch]>` and follows `cd`.
12. `claude` and `codex` run full-screen: colours, spinners, scrolling, Ctrl+C interrupts, Esc works, Ctrl+Enter/Shift+Enter newline behave as in Windows Terminal.
13. Copy/paste: select text + Ctrl+C copies (no `^C` sent); Ctrl+C without selection interrupts; Ctrl+Shift+C copies; Ctrl+V / Shift+Insert paste (bracketed in claude).
14. Every row of the approved shortcut table does its command and nothing is typed into the shell; Ctrl+Shift chords do not toggle Unikey/EVKey/Windows input language.
15. AltGr characters (if you use a layout with AltGr) type normally.
16. Find (Ctrl+Shift+F, F3, Shift+F3) over scrollback.
17. Launcher: Claude/Codex rows open tabs that type `claude` / `codex` (accounts arrive in W3).

**Close / kill**
18. Close a pane running `ping -t 127.0.0.1` inside `pwsh`: the pane closes within 2 s; Task Manager shows no leftover `ping.exe`/`pwsh.exe`/`OpenConsole.exe`/`conhost.exe` from it.
19. Start `Start-Process notepad` in a pane, close the pane: notepad closes too (it is in the job). A notepad you started from the Start menu is never touched.
20. Quit with terminals running: the app asks first; after Quit, no 22nd child process remains.
21. `exit` in the shell: the pane shows the exit like on macOS.

**Git / CHANGES**
22. Add a repo; branch and Δ show in the sidebar; CHANGES (Ctrl+Shift+G) lists files and diffs; no console window flashes on refresh.
23. A repo with a credential-requiring remote: no GCM dialog pops up from 22nd's own git calls.
24. Rename `git.exe` off PATH: the app says "git.exe not found on PATH", nothing crashes.

**Data**
25. `%APPDATA%\22nd\` holds `repos`/`layout.json`; `TWENTY2ND_HOME=C:\tmp\22nd-test` relocates everything.

## Spec gaps found while planning

1. `docs/superpowers/research/2026-12-04-orca-windows.md` is referenced by the spec but is untracked in the main checkout (`../22nd`) and absent on `m4`. Commit it with the plan.
2. The spec does not say what Ctrl+C / Ctrl+V / Ctrl+X do on Windows. egui turns them into clipboard events before the terminal sees them; the plan proposes Windows Terminal semantics (owner confirms with the table).
3. "Tab mới cùng thư mục" (new tab in the same folder via OSC 7): macOS opens new tabs at the worktree root today. W1 exposes the cwd (`Backend::shell_state`) and uses it for the header only; following the cwd for new tabs on both platforms is a separate owner decision.
4. "Script nạp `$PROFILE`": PowerShell loads the profile itself before `-EncodedCommand`; the script must not load it again (plan does not).
5. OSC 133;C needs a PSReadLine Enter rebind, which would override a user's own binding; the spec says only "wrap `prompt`". The plan emits A/B/D + OSC 7 and leaves "running" to inference (W2 detection).
6. W1 on Windows has no daemon, and the original spec forbids silently running terminals in the app. The plan starts in-process with the existing banner and quit confirmation (no gate with a useless Retry). Owner confirms.
7. ⌘⇧C (CHANGES) collides with the Windows copy convention; proposed Ctrl+Shift+G.
8. Accounts are W3, so the W1 launcher's Claude/Codex rows run the system login. Stated so the owner is not surprised.

## W2–W4 outline

**W2: daemon over a named pipe, terminals survive closing the app, agent detection, side-by-side upgrade.**
- `proto::Paths::pipe_name()` = `\\.\pipe\22nd-v<PROTOCOL_VERSION>-<sha256(user SID)[..12]>`; pipe created with a DACL for the current user only (`twenty2nd-os::perms` grows `create_owner_only_pipe`); first-instance flag so a second daemon cannot squat.
- Transport trait in `client`/`daemon` (`Listener`/`Stream` over Unix socket or named pipe; postcard frames unchanged). `fdpass`/`handoff` stay Unix-only; on Windows an old-protocol daemon keeps running, the app lists `\\.\pipe\22nd-v*` and shows placeholder tabs ("running on the old build — reopen").
- Daemon launched detached (`DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW`) from a copy in `%LOCALAPPDATA%\22nd\daemon\<build>\`; old copies pruned when no daemon uses them. Jobs are owned by the daemon (kill-on-close: daemon death kills its sessions, like SIGHUP on macOS).
- Agent detection: ToolHelp32 snapshot of the session job's processes (`QueryInformationJobObject(JobObjectBasicProcessIdList)` first, ToolHelp for names/ppid), `claude.exe`/`codex.exe` by name, `node.exe` via PEB command line (`NtQueryInformationProcess`), unreadable → skipped; `classify` gains `\` path fragments; OSC 133 marks feed the detector (new `TermEvent::Shell`).
- `DaemonGate` returns on Windows; `22nd-daemon.exe` joins the zip. Checklist: close app → reopen → same terminals; two builds side by side.

**W3: accounts by env var + junctions, quota.**
- Per-pane `CLAUDE_CONFIG_DIR` / `CODEX_HOME` set at spawn from the selected account (no shims on Windows); account recorded per session from the spawn env.
- `%APPDATA%\22nd\accounts\…`; shared config via directory junctions (`FSCTL_SET_REPARSE_POINT`, no admin) and hard links / copy-on-sync for files; `link.rs` gets a Windows twin with the same "never write into the shared dir" rule.
- Claude quota: `claudeAiOauth.accessToken` from `<config dir>\.credentials.json` (structured single-field extraction, zeroized buffer, kill switch, "—" on error), sent via System32 `curl.exe` with headers on stdin (or in-process HTTP if `curl.exe` is absent); Codex via `codex app-server` with `CODEX_HOME`. `usage::proc::ChildGuard` Windows twin on Job Objects.
- Launcher Ctrl+Alt+T/C open panes with the right account env; Accounts screen enabled on Windows.

**W4: notifications, keep-awake, installer, RAM, README.**
- Toasts via WinRT (`windows` crate, `ToastNotificationManager`) with the 22nd AppUserModelID; Focus Assist respected; `notify` policy shared.
- Keep-awake `SetThreadExecutionState(ES_CONTINUOUS | ES_SYSTEM_REQUIRED)` while an agent is RUN (`PowerBackend` Windows impl).
- Installer: NSIS (per-user, no admin, Start Menu shortcut carrying the AUMID, uninstaller, upgrade that waits for no locked files) or cargo-wix MSI — choose NSIS for parity with Orca's dev channel; unsigned. Exe resource icon via `embed-resource`.
- RAM: `scripts/windows/measure-ram.ps1` (sum of Private Working Set of `22nd.exe` + `22nd-daemon.exe` with 9 repos / 3 terminals) against the 150 MB budget; Vietnamese font fallback check (Plex Mono covers Vietnamese; Segoe UI fallback for anything else).
- README: Windows section (zip, installer, PowerShell integration, shortcut table, known limits).

## Self-review against the spec

- Spec W1 scope: compile for Windows (T0–K3, gate GW), PowerShell over ConPTY in-app with warning (T2, T5, C1, K3), Job Object (O3, T5, G2), git (G1, G2), Windows shortcuts proposed for approval (table, K1, K2), `.zip` (Z1). All covered. Workflow on `windows-latest` (Z2), early spike (S0.1), end-of-wave checklist (V1) as the spec's "Lựa chọn của trợ lý" asks.
- Shell order pwsh → System32 powershell.exe (absolute) → `%ComSpec%`, `-NoLogo`, `TERM_PROGRAM=22nd`, `COLORTERM=truecolor`: T2. `-NoLogo -NoExit -EncodedCommand`, profile loaded normally, prompt wrapped for OSC 7 + 133, no profile writes: T2 (tests enforce no writes). cmd.exe gets no integration: header shows the folder it opened in (K4 falls back to the worktree path).
- `%APPDATA%\22nd` with `TWENTY2ND_HOME` override: P1. File permission stand-ins: O2 (DACLs deferred to W2 where the pipe/token/lock appear, as the spec places them).
- `GCM_INTERACTIVE=never` next to `GIT_TERMINAL_PROMPT=0`, `git.exe` resolved to an absolute path at startup, kill via Job Object: G1, G2.
- "Never `taskkill` a PID outside 22nd's job": no `taskkill` anywhere; every kill is `TerminateJobObject` on a job we created (Review Focus 2).
- Quota exception: W1 reads no credentials on Windows (U1 returns "—").
- Not done in W1 by design (spec waves): daemon/pipe/upgrade (W2), agent detection (W2), accounts/quota (W3), toast/keep-awake/installer/RAM/README (W4).
- Placeholders: none; every task names files, signatures and tests. Type consistency: `ShellState` (T1) → `PortSession::shell_state` (T4) → `Backend::shell_state` (C1) → K4; `Platform` (T0.1) → P1, G1, K1–K3; `JobControl`/`Job` (O3) → T5, G2; `FileProbe` (O1) → T2, G1, A1.
