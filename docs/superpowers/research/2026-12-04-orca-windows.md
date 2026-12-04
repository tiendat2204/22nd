# How Orca implements Windows support (research notes)

Source: the installed Orca 1.4.288 bundle (`app.asar` + `app.asar.unpacked`), extracted read-only and grepped; nothing from it was executed.
The code is minified, so function names are mangled. Quoted excerpts are trimmed. Paths are relative to `out/` inside the asar.
The Windows native pieces (`@orca/process-host`, `@orca/windows-notifications`, `@orca/windows-registry`, `@orca/windows-security`) are workspace packages and are NOT in the macOS bundle, so their internals are unknown. Only their call sites are visible.

## 1. Terminal on Windows

- **Backend**: node-pty over ConPTY, with a bundled ConPTY (`conpty.dll` + `OpenConsole.exe`) preferred and the system ConPTY as fallback.
  - `main/chunks/node-daemon-startup-*.js` (spawn helper): `l.spawn(file,args,{name:'xterm-256color',cols,rows,cwd,env, ...process.platform==='win32'?{useConptyDll:t}:{}})`.
  - `Wq/Gq` try `useConptyDll:true` first. If the error starts with `Failed to load conpty.dll`, `Cannot find conpty.dll` or `ConptyCreatePseudoConsole failed`, they retry with `false` (system ConPTY) and keep retrying the bundled one for 10 minutes or 20 spawns.
  - Shipped native files (`shared/remote-runtime/orcad-distribution/orcad-artifacts.js`): `conpty.node`, `conpty_console_list.node`, `conpty/conpty.dll`, `conpty/OpenConsole.exe`, `pty.node`, `winpty.dll`, `winpty-agent.exe`.
  - winpty is only the node-pty fallback below Windows build 18309.
  - `gO()` treats build < 21376 as the legacy path, otherwise `{backend:'conpty', buildNumber}`.
- **Daemon quirks** (`main/daemon-entry.js`):
  - It detects ConPTY starting "without an input reader" (hung child) and respawns once. After that it disables the check.
  - It watches for the error `too many consoles in use, max consoles is 128` (a ConPTY console-count cap, ~128 simultaneous).
  - At startup it prewarms ConPTY: `spawn(COMSPEC||'cmd.exe',['/c','exit'],{useConptyDll})`.
- **Default shell** (`shared/settings/default-global-settings.js`):
  - `terminalWindowsShell: 'powershell.exe'`
  - `terminalWindowsPowerShellImplementation: 'auto'` ("prefer modern PowerShell when installed, falling back to inbox Windows PowerShell").
  - In the shell picker (`Pve`, `tge`) the offered shells are `powershell.exe`, `cmd.exe`, optional Git Bash, and `wsl.exe` if WSL exists.
  - `AJ/jJ` build the attempt order. With `auto`, they try `pwsh.exe` found on PATH / App Paths / roots (skipping Microsoft Store App Execution Alias stubs via `readlinkSync` plus a size>0 file check), then `%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe`, then `%ComSpec%` (cmd).
  - `tJ` retries the next candidate when the primary spawn fails.
  - Git Bash is the literal setting `git-bash`. It resolves to `bash.exe` under `Git\bin`, `Git\usr\bin` or `Programs\Git\...` in ProgramFiles / ProgramW6432 / ProgramFiles(x86) / LOCALAPPDATA, plus PATH hits near `git.exe`. If absent it falls back to `powershell.exe`.
  - A per-tab override beats the global setting.
- **Shell arguments** (`gG` in the node-daemon-startup chunk):
  - PowerShell/pwsh: `['-NoLogo','-NoExit','-EncodedCommand', <base64 UTF-16LE>]`. The encoded script does `cd` plus OSC 133 shell integration. It is a PSReadLine wrapper (`__OrcaOsc133State`) that emits `ESC]133;C BEL`.
  - cmd: `['/K', <cmds joined with ' & '>]`.
  - Git Bash: `['-c', <wrapper>]`.
  - wsl.exe: `wsl --cd <linux path> -d <distro>`-style args.
  - Startup commands are length-capped for Windows (`WJ = 24000` chars including env).
- **Env set** (`main/daemon-entry.js` `Oe()` and `L_e`): inherits the process env and adds `TERM=xterm-256color`, `COLORTERM=truecolor`, `TERM_PROGRAM=Orca`, `TERM_PROGRAM_VERSION`, `FORCE_HYPERLINK=1`.
  - On win32 it also sets `PYTHONUTF8=1` (if unset), and `CHERE_INVOKING=1` for Git Bash.
  - Orca-specific vars: `ORCA_PANE_KEY`, `ORCA_TAB_ID`, `ORCA_WORKTREE_ID`, `ORCA_AGENT_HOOK_PORT`/`_TOKEN`/`_ENDPOINT`, and others.
  - PATH has the shim dirs prepended using the case-insensitive key lookup (`xu(env,platform)` finds `Path` vs `PATH`) and `;` as the separator.
- **Agent-launch quirks encoded in config** (`shared/agent-launch/catalog/tui-agent-config.js`):
  - ConPTY decodes CSI-u Ctrl+Enter for claude/opencode (`ctrlEnterEncoding:'csi-u'`).
  - OpenCode paste-ready timeout is raised to 20 s because ConPTY hosts were slow.

## 2. Persistent terminals / daemon on Windows

- **Yes, a detached daemon keeps PTYs alive across app restarts, with the same architecture as macOS/Linux.** The protocol is versioned (current 67, with `previousProtocolVersions` accepted for upgrades).
- **IPC: a named pipe** (`node-daemon-startup-*.js` `ED()`):
  ```js
  process.platform==='win32'
    ? `\\\\?\\pipe\\orca-terminal-host-v${n}-${sha256(runtimeDir).hex.slice(0,12)}`
    : join(dir,`daemon-v${n}.sock`)
  ```
  Auth is a token file `daemon-v67.token`, written with `{mode:0o600, flag:'wx'}`. There is also a `daemon-v67.pid` JSON record `{pid, startedAtMs, ...}` and a launch nonce. The client's audit context labels the endpoint kind `windows-named-pipe`.
- **State dir**: `userData/daemon` where `userData` = `%APPDATA%\Orca` (`ffe()`: `join(process.env.APPDATA ?? home,'Orca')`). Logs go in `%APPDATA%\Orca\logs\daemon.log`.
- **Spawn**: `child_process` spawn with `{detached:true, stdio:['ignore','ignore','pipe','ipc']}`, env `ELECTRON_RUN_AS_NODE=1`, `ORCA_USER_DATA_PATH`. It runs `main/daemon-entry.js` with Electron's own exe acting as Node.
- **Windows-only "relocated daemon host"** (`main-startup-*.js`, funcs `oa/PSe/YSe/sa`):
  - Applies when packaged on win32 and running from `app.asar`.
  - The daemon exe and entry files are copied to `%LOCALAPPDATA%\<app>\daemon-host-profiles\<sha256(userData).slice(0,16)>\<appVersion>\build-<hex>\` and the daemon runs from that copy.
  - Why (inferred): a running daemon holds locks on files in the install dir, which would break an NSIS in-place update. The copy also checks the path is short enough for `conpty.dll` ("too deep for conpty.dll").
  - It includes `node_modules/@vscode/windows-process-tree`, is fingerprinted by SHA-256 of files with a `.verified` marker, and old version dirs are pruned once no live daemon uses them.
- **Upgrade**:
  - Per-version `daemon-v<N>.{pid,token,sock/pipe}` files let old and new protocol daemons coexist.
  - A new app version starts a new-protocol daemon. Old daemons stay until their sessions end, or are SIGTERM'd, then killed after a grace period, but only if the pid identity check passes (PID-recycling guard using process creation time).
  - On Windows, creation time comes from `windows-process-tree` or `Get-CimInstance Win32_Process ... CreationDate`.
  - The `orcad.terminalCensus` RPC reports live sessions per protocol version so the updater can wait on them.
- **Scrollback/history** is persisted separately (a history manager with its own path) so reattached sessions can replay.

## 3. Killing process trees on Windows

- Two mechanisms, both visible:
  1. **`taskkill /pid <pid> /T /F`** via `execFile(windowsSystem32Binary('taskkill.exe'), ...,{windowsHide:true,timeout:5000})`. Used for login helpers (Claude/Codex account login teardown), git command trees, and general tree kills.
     - All go through a gate `setProcessTreeKillGate` / `s$` with `scope:'win-taskkill-tree'`. The gate refuses to kill the app's own Chromium/Electron pids and `process.pid`. This guards against PID reuse and self-kill.
  2. **Win32 Job Objects** (native `@orca/process-host`, `main/chunks/node-daemon-B66AcCEa.js`): API surface is `createKillOnCloseJob`, `assignProcessToJob`, `isProcessInJob`, `terminateJob`, `releaseJob`, and `spawnSuspendedInJob` + `resumeSpawned` + `terminateSpawned`.
     - Helper children are spawned suspended inside a kill-on-close job and resumed after setup, so no orphaned descendants survive.
     - Their stdio is carried over per-child named pipes `\\.\pipe\orca-agent-<pid>-<uuid>-0/1/2`. `-0` is stdin, `-1` is stdout, `-2` is stderr.
- For PTY sessions the daemon calls `pty.kill()` (ConPTY teardown closes the console), plus `watchProcessExit(pid)` from node-pty's native module.

## 4. Agent detection on Windows

- **Primary: agent hooks, not process sniffing.**
  - Orca installs hook scripts under `%USERPROFILE%\.orca\agent-hooks\` (`claude-hook.cmd`, `codex-hook.cmd`, etc.; `.sh` on POSIX) and registers them in each agent's config (Claude settings, Codex `config.toml` block `# BEGIN ORCA AGENT STATUS HOOKS`).
  - The hook command is a shell-agnostic one-liner. In Git Bash/msys it shells to `%SystemRoot%\System32\WindowsPowerShell\v1.0\powershell.exe -NoProfile -EncodedCommand ...`, which runs the `.cmd`.
  - The `.cmd` posts events (SessionStart, UserPromptSubmit, PreToolUse, Stop, ...) to an app-local HTTP endpoint identified by `ORCA_AGENT_HOOK_PORT` / `ORCA_AGENT_HOOK_TOKEN` / `ORCA_AGENT_HOOK_ENDPOINT` / `ORCA_AGENT_HOOK_TRANSPORT`, injected into the pane env with `ORCA_PANE_KEY`.
  - If the endpoint is unreachable, the hook spools the event (`spool_hook_event`).
- **Secondary: process-table matching for agent identity** (`main/chunks/node-worker-daemon-*.js` "windows-process-table"):
  - Native: `@vscode/windows-process-tree` `getProcessList` with flags `None | CreationTime | CommandLine` (pid, ppid, name, creation time, command line).
  - A patched addon was staged because the stock one imports `ReadProcessMemory` (they refuse that variant). Command lines come from `NtQueryInformationProcess(ProcessCommandLineInformation)`.
  - Fallback if no native binding:
    ```
    powershell.exe -NoProfile -NonInteractive -Command "[Console]::OutputEncoding=UTF8; Get-CimInstance -ClassName Win32_Process -Property CommandLine,Name,ParentProcessId,ProcessId | Select-Object ... | ConvertTo-Json -Compress"
    ```
    with a 3 s timeout and 8 MB output cap, serialized and cached about 3 s.
  - Identity matching (`X(command)`, `iN(agent).titleIdentityGroup`, `dN`) strips `.exe/.cmd/.bat/.ps1`, ignores shell names (`cmd`, `powershell`, `pwsh`, `bash`, ...), and walks ppid to attribute a pane to the agent process. It falls back to image names if command lines are unavailable.
  - The `orca` CLI has no wmic or tasklist use for this.

## 5. Multiple accounts (Claude / Codex) on Windows

- **Claude**: pure `CLAUDE_CONFIG_DIR` env. No `.cmd` shims for accounts (the PATH wrappers below are only for git/gh attribution and the agent-teams tmux shim).
  - Per-account home: `<dataRoot>/claude-profiles/<accountId>/home` (the `claude-profiles/` dir under Orca's userData; `describe(e)` and `LM`).
  - Launch env: `{ CLAUDE_CONFIG_DIR: <home>, ORCA_CLAUDE_... marker vars, ORCA_..._POINTER=<dataRoot>/claude-profiles/selected-host }`. The `selected-host` pointer file (mode 0600) records the active home so already-running shells and wrappers can follow a switch.
  - Worker `claude-profile-setup-worker-entry.js` seeds the per-account home from `~/.claude` by symlink/copy, using **directory junctions on Windows** (`symlinkSync(target, link, win32 ? 'junction' : 'dir')`) so no admin is needed. Items copied/linked include `settings`, `projects`, `history.jsonl`, `.credentials.json`, etc. from an allowlist `R`.
  - If the account's home equals the system default login, it routes to `~/.claude` without setting the env ("coveredBySystemDefault").
  - WSL accounts use `~/.local/share/orca/claude-profiles/...` inside the distro, separately.
- **Codex**: `CODEX_HOME`.
  - Per-account homes: `%APPDATA%\Orca\codex-accounts\<id>\home` (`auth.json`, `history.jsonl` live there).
  - There is also a shared "runtime home" at `%APPDATA%\Orca\codex-runtime-home\home` (the `getRuntimeHomePath` result when a managed account is active) that Orca points `CODEX_HOME` at, plus a legacy `active/host/home` link.
  - The legacy active-home link is a symlink on POSIX and a **junction on Windows** (`symlinkSync(target, tmp, win32 && isDirectory ? 'junction' : undefined)` then `renameSync` to replace atomically; `rmdirSync` to remove a junction).
- Login flows spawn `codex login` / `claude` auth via `cmd.exe /d /v:off /s /c "<quoted>"` (`lN`) with `windowsVerbatimArguments:true`, or a hidden PowerShell `-EncodedCommand` wrapper (`Uj`) for interactive login. Quoting rejects `"` and newlines and doubles `%` as `"^%"`.
- Orca does not rely on `.cmd`/`.ps1` shims for account switching. PATH order matters only for the git/gh attribution wrappers and the agent-teams `tmux`/`tmux.cmd` shim (see section 9).

## 6. Claude usage quota on Windows

- Reads the OAuth access token (`main/chunks/main-startup-*.js`, `y_o`):
  - macOS only: keychain service `Claude Code-credentials` (suffixed with `-<sha256(configDir)[:8]>` for non-default dirs).
  - Otherwise (and on Windows): **`<configDir or %USERPROFILE%\.claude>\.credentials.json`**, shape `{ "claudeAiOauth": { accessToken, expiresAt, refreshToken, refreshTokenExpiresAt, subscriptionType, rateLimitTier } }`. `configDir` is the account's `CLAUDE_CONFIG_DIR` home when a managed account is active.
  - No Windows Credential Manager use for Claude. (Cursor on Windows is different: its token is stored DPAPI-encrypted in `auth.dpapi`, decrypted via a native helper.)
- Endpoint (`main/chunks/main-lazy-vault-usage-*.js`): `GET https://api.anthropic.com/api/oauth/usage` with the bearer token (10 s timeout).
  - It reads `five_hour`, `seven_day` (windows 300 and 10080 min), a model-scoped weekly limit, and `extra_usage`.
  - 401 means stale token and triggers a CLI/refresh fallback. 403 with `user:profile` means a missing scope.
  - It runs through the app network session (proxy aware).

## 7. Notifications and keep-awake on Windows

- **Notifications**: Electron `new Notification({title, body})` (`main-runtime.js`: `Notification.isSupported()`).
  - `app.setAppUserModelId(isPackaged ? identity.appUserModelId : process.execPath)` on win32. A stable AUMID is required for toasts to show and group.
  - Optional native `@orca/windows-notifications` is used for `getFocusAssistState()` (1 or 2 means Focus Assist is on, so suppress or adapt).
  - Custom sounds are served from `resources/notification-sounds`.
- **Keep-awake**: Electron `powerSaveBlocker.start(...)` / `.stop(id)` (class `CD` in `main-runtime.js`). There is no `SetThreadExecutionState` or native code. macOS and Linux get extra assertions.

## 8. Installer, update, signing

- Updates: `electron-updater` (bundled; the code has `quitAndInstall`, `autoInstallOnAppQuit`, `isAdminRightsRequired` / `doInstall`, i.e. the NSIS path).
  - Feed config in `Contents/Resources/app-update.yml`: `provider: github`, `owner: stablyai`, `repo: orca`, `updaterCacheDirName: orca-updater`.
  - It uses a dedicated Electron session partition `electron-updater` for proxy settings.
  - IPC: `updater:check|download|quitAndInstall|...`.
- The Windows installer format (NSIS via electron-builder) is inferred, not directly visible in this macOS bundle. The `Squirrel.framework` in the app is the standard Electron mac framework, not Squirrel.Windows. Signing config (Authenticode / Azure Trusted Signing) is not in the runtime bundle.
- Install-dir lock avoidance: the relocated daemon-host copy (section 2).
- ASAR integrity-style checks: native addons resolved via `trustedPackagePathAsync`, refusing paths outside the app root (`windows-security-addon.js`).

## 9. Git and filesystem specifics on Windows

- **git.exe discovery**: plain `git` via PATH. `where`-style resolution is done by the wrappers below. Git Bash located as in section 1. Prompts are disabled: `GIT_TERMINAL_PROMPT=0`, empty `GIT_ASKPASS`/`SSH_ASKPASS`, `GCM_INTERACTIVE=never` (`x1()`, applied on win32 too and extended to `GIT_CONFIG_*` handling).
- **Attribution wrappers** (commit trailer, PR footer): per-agent PATH-prepended shim dir with `git.cmd` and `git.ps1` (also `gh`). The `.cmd` wrapper does pure-batch PATH cleaning: it refuses relative PATH entries, skips its own dir, and prefers `.exe`, `.cmd`, `.bat`. The `.ps1` wrapper rebuilds PATH from rooted entries only. Purpose is to avoid CWD-hijack (a repo-local `git.exe`) and recursion. Original paths are in `ORCA_REAL_GIT` / `ORCA_REAL_GH`.
- **PATHEXT**: default `.EXE;.CMD;.BAT;.COM`, with case-insensitive env-key lookup (`$P` in the cli chunk). It is resolved manually for `gh`/`glab` and cached per (PATH, PATHEXT, HOME, USERPROFILE, homedir).
- **Paths**: Windows paths are lowercased for comparison, `\\?\` and `\\?\UNC\` prefixes are stripped before compare, and long paths use namespaced `\\?\` for MAX_PATH-limited Win32 APIs (`windows-security-addon`). Junctions are used instead of symlinks. WSL paths are mapped (`/mnt/c` and `\\wsl.localhost`).
- **CRLF / `core.longpaths` / `core.autocrlf`**: no explicit handling found. Orca leaves the user's git config alone.
- **Secure files**: private data files get a restricted DACL via `@orca/windows-security` (SYSTEM and Administrators SIDs allowed, owner only otherwise). This replaces POSIX 0600. The token file mode 0o600 is a no-op on Windows, hence the DACL hardening.
- **Env allowlist for remote/ephemeral runs** includes the Windows essentials: `SYSTEMROOT, SYSTEMDRIVE, WINDIR, COMSPEC, PATHEXT, USERPROFILE, USERNAME, HOMEDRIVE, HOMEPATH, APPDATA, LOCALAPPDATA, PROGRAMDATA, PROGRAMFILES(X86), ...`.
- **Windows-only extras seen**: WSL as a first-class runtime (separate account homes, distro validation), `windowsHide:true` on all helper spawns, `windowsSystem32Binary()` to absolute-path system tools (`taskkill.exe`, `wsl.exe`, `reg.exe`, `powershell.exe`) so PATH hijack cannot substitute them.

## Takeaways for a native Rust port (22nd)

1. PTY: use the ConPTY API (`portable-pty` / `conpty` crate). Bundle `conpty.dll` + `OpenConsole.exe` for modern VT behavior and fall back to the system ConPTY. Handle the 128-console cap and the "no input reader" hang. Default `pwsh.exe`, then `powershell.exe`, then `%ComSpec%`. Launch with `-NoLogo -NoExit -EncodedCommand` for cwd and OSC 133 integration. Set `TERM_PROGRAM`, `COLORTERM`, `PYTHONUTF8=1`.
2. Persistence: a detached daemon with a named pipe `\\?\pipe\<name>-v<proto>-<hash>`, a token file, and a pid record with creation time. A per-protocol-version file set allows side-by-side daemons during upgrades. Copy the daemon exe out of the install dir (for example to `%LOCALAPPDATA%`) so updates do not hit locked files.
3. Kill trees with a Job Object (`JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`) and spawn suspended then assign then resume. Use `taskkill /T /F` as the fallback, guarded against self/PID reuse.
4. Agent detection: hooks (`.cmd` plus local HTTP or a pipe) as the source of truth, with a process-table walk (`NtQuerySystemInformation` / ToolHelp snapshot, with creation time to defeat PID reuse) as a fallback.
5. Accounts: `CLAUDE_CONFIG_DIR` / `CODEX_HOME` env per pane, per-account dirs under `%APPDATA%`, and junctions instead of symlinks.
6. Quota: `%USERPROFILE%\.claude\.credentials.json` (`claudeAiOauth.accessToken`), `GET https://api.anthropic.com/api/oauth/usage`.
7. Notifications need a registered AUMID and shortcut for toasts. Keep-awake is `SetThreadExecutionState` (Orca just uses Electron's powerSaveBlocker).
8. Use absolute `System32` paths for system tools, ignore relative PATH entries, and set `GIT_TERMINAL_PROMPT=0` and `GCM_INTERACTIVE=never`. Restrict token files with a DACL.
