# W1 final whole-branch review (m4..w1)

Reviewer: final review, read-only. Scope: `git diff m4..w1` (132 files, +9.8k/-1.2k, no png/ico), 49 commits,
spec `2026-12-04-windows-design.md` plus the rules of `2026-12-02-22nd-design.md`, plan
`2026-12-04-windows-w1.md`, and the ledger `progress.md` with its rulings and CODEX-REJECTs. Nothing was
executed on Windows. Every Windows claim below comes from reading the code and from known egui-winit, winit
and ConPTY behaviour. Claims that need a Windows run to confirm are marked **(verify)**.

## Verdict: **WITH FIXES**

The macOS side is clean: I found no regression that changes behaviour in normal use (details in section 1).
The Windows terminal path holds together end to end: shell spec, ConPTY port, OSC scanner, `ShellState`,
backend and header. Job-kill hygiene is sound. The credential rule and the config/profile write rules hold.

Four items should land before the owner's hand-check:
- The first one breaks worktree create and delete on Windows.
- Two are keyboard bugs the owner will hit within minutes.
- One breaks the "tests never touch real dirs" rule when the owner runs `cargo test` on Windows.

All four are small, local fixes.

---

## MUST (fix before V1)

### M1. Windows paths: `canonicalize` gives verbatim `\\?\C:\…`, but git reports `C:/…`, so worktree create and delete break
- **Where:**
  - `crates/git/src/registry.rs:125-127` (`add`), `:163`, `:174` (`resolve`).
  - `crates/git/src/worktree.rs:37` (`parse_list` keeps git's `C:/x/y`), `:191` (`create`), `:213` (`delete_preview`), `:274` (`delete`), `:321` (`checked_out_elsewhere` compares with `!=`).
  - Not touched by any W1 task. The plan never mentions path normalization.
- **Trigger (Windows):**
  - `fs::canonicalize` returns `\\?\C:\Users\…\repo`. `git worktree list --porcelain` returns `C:/Users/…/repo`. `PathBuf ==` never matches the two.
  - `create`: `git worktree add` succeeds, then `list().find(|w| w.path == canon)` fails, so the user gets `NotFound` while a new worktree exists on disk.
  - `delete_preview`: `me` (verbatim) never equals the list entry for the same worktree. Its own branch is then seen as "checked out elsewhere", so **every delete is refused** with `BranchCheckedOutElsewhere`.
  - Repo root: stored verbatim in `repos.json`. It is used as git's `current_dir` and as the parent for `child_path`. For Folder repos it is also the shell's cwd. That gives two problems:
    - cmd.exe refuses `\\?\` cwds and falls back to `C:\Windows`.
    - Node tools (Claude Code) see `\\?\C:\…` as the cwd, so Claude's per-project state gets a different key than in Windows Terminal.
  - Git for Windows with a verbatim cwd or verbatim `worktree add` target: **(verify)**.
- **Fix:** add one helper in the git crate, e.g. `fn norm(p: PathBuf) -> PathBuf`.
  - Unix: identity.
  - Windows: `winpath::strip_verbatim` (already in `twenty2nd_os`, a dunce-style strip), then `/` → `\`.
  - Apply it to every `canonicalize` result in `registry.rs` and `worktree.rs`, and to `parse_list` paths.
  - Compare worktree paths with the normalized form (or `winpath::eq_ignore_case`).
  - Add a pure unit test on `parse_list` plus the normalizer with Windows-shaped strings, so it runs on the Mac.
  - macOS is unchanged (identity).

### M2. Alt chords on Windows also type their character: app chords leak text, and Alt+letter loses its meta prefix
- **Where:** `crates/app/src/workspace_view.rs:3650` (`take_commands`) and `crates/app/src/terminal_view.rs:509` (`Event::Text`) with `map_key` at `:602`.
- **Trigger (verify, high confidence):**
  - winit on Windows reports text for left-Alt chords (WM_SYSCHAR). egui-winit drops `Text` only while Ctrl or Cmd is held, so Alt+X produces `Key` and then `Text("x")`.
  - (a) `take_commands` removes only the `Key` for **Alt+Shift+= / Alt+Shift+-** (SplitRight/SplitDown). The `Text("+")` / `Text("_")` stays and is typed into the focused shell. That fails checklist row 14 ("nothing is typed").
  - (b) In a terminal, **Alt+letter** sends the bare letter: `map_key` returns `None` without Ctrl, and only the `Text` goes out. PSReadLine's Alt+B/F/D and Alt+. stop working. Claude Code's Windows chords (Alt+V paste image, Alt+P / Alt+T, Alt+M on some terminals) type letters into the prompt. Codex is affected the same way.
  - macOS is unaffected: Option is composition there, and Cmd chords never produce `Text`.
- **Fix (Windows only):**
  - In `take_commands`, when a command consumes a `Key` with `alt && !ctrl`, also drop the `Text` that follows it in the same frame.
  - In `translate` for `Platform::Windows`, a pressed `Key` with `alt && !ctrl` (not an app chord) marks the next `Text` to go out as `ESC` + text (xterm meta, what Windows Terminal sends).
  - AltGr is Ctrl+Alt, so it stays untouched.
  - Add tests with synthetic `[Key{alt}, Text]` frames.

### M3. Ctrl+Shift+C with no selection sends ^C, and copying clears the selection, so a double Ctrl+Shift+C interrupts the agent
- **Where:** `crates/app/src/terminal_view.rs:446-447` (`clipboard_action`) and `:380-382` (selection dropped after a copy on Windows). The `ViewKey::CopySelection` arm for Ctrl+Shift+C in `shortcuts.rs` `view_key_on` is dead code.
- **Trigger:**
  - egui-winit's `is_copy_command` is `command && KeyC`, whatever the Shift state, and it emits no `Key` event. So Ctrl+Shift+C arrives as `Event::Copy`, exactly like Ctrl+C.
  - First press: copies and clears the selection (Windows Terminal style).
  - Second press (a common habit): no selection, so `Send([0x03])`.
  - Pressing it twice with nothing selected sends ^C^C, which **exits Claude Code**.
  - Ctrl+Shift+C is the "safe copy" chord in Windows Terminal and checklist row 13. It must never send ^C.
- **Fix:**
  - Pass the frame's `InputState.modifiers` into `translate` / `clipboard_action`.
  - On Windows, `Event::Copy` with `shift` held means copy-or-nothing, never ^C.
  - Ctrl+Insert stays as the ledger ruled (indistinguishable from Ctrl+C). Shift *is* distinguishable, so that CODEX-REJECT does not cover this case.
  - Remove or fix the dead `view_key_on` arm and its doc comment ("Ctrl+Shift+C copies").

### M4. The Windows session tests run the owner's real PowerShell profile and append to the owner's real PSReadLine history
- **Where:** `crates/term/tests/windows_session.rs:61-70` (`shell_in` uses `CommandSpec::default_shell()`), and the lines typed at `:73-76` (`exit 7`, `Write-Output 'Tiếng Việt'`, `Start-Process ping …`).
- **Trigger:** plan V1 step 1 is `cargo test --workspace` on the owner's machine.
  - PowerShell starts interactively under ConPTY, so it loads `$PROFILE` (oh-my-posh and so on). That makes the tests slow and flaky.
  - PSReadLine saves every test line to `%APPDATA%\Microsoft\Windows\PowerShell\PSReadLine\ConsoleHost_history.txt`.
  - That breaks the spec rule "test không đụng thư mục thật" (tests never touch real directories). The harm is small; the rule breach is what matters.
- **Fix:**
  - In the tests, build the spec from `windows_shell_spec`, inserting `-NoProfile`.
  - Encode a test script that is `Set-PSReadLineOption -HistorySaveStyle SaveNothing -ErrorAction Ignore` followed by `pwsh_integration_script()`. Or set the encoded command to `Remove-Module PSReadLine -ErrorAction Ignore; …`.
  - The integration script itself stays unchanged in production.

---

## SHOULD

1. **Release build has no console and no panic log** (`crates/app/src/main.rs:1-2`, `windows_subsystem = "windows"`). A startup panic, a wgpu adapter failure (`eframe::Result` from `run_native`) or a `Paths` error leaves only "window never appears". Fix: on Windows, install a `panic::set_hook` and log the `run_native` error, both through the existing `fail_open_log` to `%APPDATA%\22nd\22nd.log`.
2. **MSVC CRT is linked dynamically.** `22nd.exe` needs `VCRUNTIME140.dll`. The owner's build machine has it from the Build Tools; a clean PC running the zip may not. Either add `.cargo/config.toml` `[target.x86_64-pc-windows-msvc] rustflags = ["-C","target-feature=+crt-static"]`, or state "VC++ 2015-2022 x64 Redistributable" in `README-windows.txt`.
3. **`README-windows.txt` points to the hand-check list in `.superpowers/sdd/…`**, which is gitignored (`.gitignore:2`), so it is not in the repo or the zip. The plan's `docs/windows/w1-checklist.md` (plan line 159) does not exist yet. Create it from the plan plus the additions below, and point the README at it.
4. **Graceful close before TerminateJobObject.**
   - Today a Windows kill is an immediate hard kill: `kill/mod.rs:29-32` ignores `KILL_GRACE`, and `port.rs:399` `reap` terminates before `close`.
   - macOS sends SIGHUP and waits 1 s. Hard-killing Claude or Codex mid-write risks truncated session JSONL or lock files.
   - Suggested order: `ClosePseudoConsole` first (attached processes get CTRL_CLOSE_EVENT), wait up to the grace for the job to empty, then `TerminateJobObject` with confirmation.
   - Same spec semantics, kinder to agents. Can be W2 if preferred, but decide it consciously.
5. **Launcher line under the cmd fallback.**
   - `wiring.rs:303` `deferred_launch_line` always types `& '<path>'\r`, which is a syntax error in cmd.exe (the shell when no PowerShell exists).
   - Low likelihood. Fix: pick the line by shell kind (cmd: `"<path>"\r`), or check the spec's program basename.
6. **macOS byte change in bracketed paste.**
   - `crates/term/src/input.rs:109` now folds CRLF to CR inside bracketed paste on every platform.
   - The ledger says "macOS bytes identical", which holds only for LF-only text. A Mac clipboard holding CRLF (text copied from Windows files) now sends different bytes.
   - Arguably better, but it is a macOS behaviour change against spec goal 2. Either gate it or note it in the ledger.
7. `TERM=xterm-256color` is set for Windows children (`session/mod.rs`, `command_builder`). Windows Terminal sets no `TERM`. Probably fine; covered by a checklist row.
8. Minor macOS deltas, acceptable but noted:
   - `perms::create_private_dir_all` creates *new* parent dirs with 0700, where m4 used the umask default. This only matters for a fresh `TWENTY2ND_HOME` with missing parents.
   - `rust-toolchain.toml` now makes every Mac checkout download the Windows std.
   - A relative `TWENTY2ND_HOME` is rejected on the Mac (an existing ruling).

---

## 1. macOS regressions across the whole diff

These were checked and found fine:
- **term:**
  - `session.rs` moved to `session/unix.rs`, and `kill.rs` to `kill/unix.rs`.
  - The shared parts in `session/mod.rs` are byte-equivalent: same env order (`TERM`, `TERM_PROGRAM`, `COLORTERM`, `LANG`, then the spec env) and the same `parse_loop` (sync deadline kept).
  - Unix `shell_state()` returns the default.
  - `Frozen` is re-exported only under `cfg(unix)`, which is right because handoff is Unix-only.
- **Gates:**
  - `cfg(unix)` versus `target_os = "macos"` is used consistently.
  - Gated to macOS: notifier `OsascriptNotifier`, `IoKitBackend` power, `process_info` / `parse_procargs2`, the eframe default-menu builder, `Platform::CURRENT`. Linux is unsupported and maps to Mac rules.
  - Gated to Unix: daemon, client daemon, `daemon_gate`, accounts runner/shim/status, usage Keychain/curl/`proc`/`secret`, `codex::live`.
  - `notify_glue` now uses `default_notifier()` / `default_power()`, which give osascript and IoKit on macOS, as before.
- **app:**
  - The Mac shortcut table and hints are identical to m4. `mac_command` is unchanged logic.
  - `take_commands` keeps the Option-to-physical-key rule on Mac.
  - `consume_view_key(Mac)` uses the same `consume_key` calls as m4.
  - `translate(Mac)` behaves like m4: Copy gives CopySelection, Cut is ignored, Cmd chords are dropped, Cmd+Q quits.
  - `frame_layout(Mac)` is pixel-identical (tested). `title_cell` is drawn only on Mac.
  - The quit-guard count now adds `fresh_spawns`. That is an improvement and also correct for Mac `--in-process`.
- **proto:** the Mac data root is byte-identical to `Path::join`. `ensure` still forces 0700 on the root.
- **git:**
  - `git_env(Mac)` is unchanged.
  - `git_program()` on Unix is still a bare `"git"`, i.e. a PATH lookup, as on m4.
  - The Unix `capture` is unchanged.
  - The extra `cfg(unix)` test gating is test-only.
- **usage:** the Unix fetchers moved verbatim into `mod live`. Nothing on the live path was dropped.
- **accounts:** `SyncReport` moved to `model` and is re-exported from `link`. The Unix bodies are unchanged inside `#[cfg(unix)]` blocks.
- **Mac-only functionality silently dropped:** none found.
- **Behaviour changes found:** SHOULD 6 (CRLF) and SHOULD 8 only.

## 2. Cross-task interactions on Windows

**a. Shell spec (T2), ConPTY (T5), header (K4) and OSC scanner (T1): the cwd flows end to end.**
- `SourceInner::spec` → `shell_spec` → `CommandSpec::default_shell()`. That picks pwsh, else System32 powershell.exe, else `%ComSpec%`, with `-NoLogo -NoExit -EncodedCommand`, plus `cwd` = the worktree path.
- `ConPtyPort::spawn` assigns the shell to its job.
- The prompt wrapper emits `OSC 7 file://<COMPUTERNAME>/C:/…`. The scanner's `is_local_osc7` accepts `COMPUTERNAME`. UNC paths go through `OSC 9;9`.
- In the parser thread (`port.rs` `start`), the `OscScanner` updates `ShellState`, and `InProcessBackend::shell_state` exposes it.
- `WorkspaceView::shell_cwd` → `ps_prompt_segs`, which strips the verbatim prefix and keeps the drive or UNC prefix.
- Before the first prompt, and in cmd, the header falls back to the worktree path. Consistent.
- Caveat: the cwd fed in comes from git's worktree list (forward slashes; fine for CreateProcess) or, for Folder repos, the verbatim registry root, which is broken (M1).

**b. Keys (K1/K2), find bar and launcher.**
- The table is collision-free and tested.
- The find bar uses `consume_view_key(Windows)`, an exact match: Ctrl+Shift+F, F3, Shift+F3. Plain Ctrl+F reaches the shell as ^F (tested).
- Launcher hints come from `hint(Windows)`.
- Breaks: Alt chords (M2) and Ctrl+Shift+C (M3).
- AltGr versus Ctrl+Alt+T/C/digit is an accepted hand-check item.

**c. In-process backend (C1), quit guard (hygiene) and job kill (O3/T5/G2).**
- Windows always starts in-process, with the banner and `QuitGuard(in_process = true)`.
- The close button and Alt+F4 raise `close_requested`, and the guard asks first.
- `kill` → `terminate_session` → `TerminateJobObject` with a 2 s confirm. Drop → reaper thread → terminate + close. Process exit → the OS closes the job handles → KILL_ON_JOB_CLOSE ends the trees.
- Every kill path stays inside 22nd's own jobs. The fallback `Child::kill` on an assign failure uses the child's own handle.
- Consistent. See SHOULD 4 for gracefulness.

**d. Accounts stand-ins (A1), app (K3) and the launcher's `& '<path>'` line.**
- `install()` returns `Unsupported`, so the panel goes `Deferred`: no banner, `settled()` becomes true, and spawns are released.
- `find_tools` uses the inherited `PATH` with PATHEXT to find, e.g., `claude.cmd` or `claude.exe`.
- `launch_agent` sees `deferred()`, types `& '<exact path>'\r` (with `'` doubled), and records `Selection::System`.
- `tool_present` and `on_path` use the same PATH, so "installed" and "launchable" agree.
- Gaps:
  - Under cmd the line breaks (SHOULD 5).
  - With npm's `claude.cmd`, Ctrl+C inside Claude can raise cmd's "Terminate batch job (Y/N)?". That is how `.cmd` shims behave everywhere, but add a checklist note.

## 3. Spec rules on Windows

- **Credentials never read in W1:** holds.
  - `LiveFetcher::fetch` on non-Unix returns `windows_fetch`, i.e. `WINDOWS_PENDING`: no network, no subprocess, no file read.
  - No `.credentials.json` access anywhere.
  - Accounts `check_status` / `sign_out` are Unix-only. `status()` on Windows returns `Unknown` without spawning anything.
- **No writes to Claude/Codex config or the PowerShell profile:** holds.
  - `install`, `relink`, `select`, `log_out` and `remove` refuse before touching anything, including the registry.
  - `tool_present` reads only PATH.
  - The integration script writes no files (a test bans `Out-File`, `>`, `$PROFILE` and so on).
- **Never kill outside a 22nd job:** holds in production.
  - Tests only *list* pids (`tasklist`).
  - `git` ends through its job or its own handle.
- **Tests never touch real dirs:** **violated by M4** (PSReadLine history, owner profile). Other Windows tests use `tempdir` / `test_env`, and git tests use HOME = target plus `GIT_CONFIG_GLOBAL=NUL`.

## 4. Predicted first-run failures on Windows (and prevention)

| # | Likely symptom | Cause | Prevention |
|---|---|---|---|
| 1 | Create worktree errors although the folder appears; delete always says "checked out elsewhere"; cmd in a Folder repo starts in `C:\Windows` | M1 | Fix M1 |
| 2 | Alt+Shift+= splits **and** types `+`; Alt+B in PSReadLine types `b`; Alt+V in Claude types `v` | M2 | Fix M2 |
| 3 | Pressing Ctrl+Shift+C twice exits Claude | M3 | Fix M3 |
| 4 | `cargo test` adds `exit 7` etc. to the PowerShell history; slow or flaky with oh-my-posh | M4 | Fix M4 |
| 5 | Double-click → nothing (no window, no message) | panic or renderer error with no console | SHOULD 1; for the first run use `cargo run -p twenty2nd` (debug build has a console) |
| 6 | "VCRUNTIME140.dll was not found" on a second PC | dynamic CRT | SHOULD 2 |
| 7 | "Windows protected your PC" / blocked zip contents | Mark-of-the-Web on a downloaded unsigned zip | Checklist: Properties → Unblock before extracting |
| 8 | Defender/ASR alert, or a blank pane | `powershell -EncodedCommand` is a common malware heuristic | Checklist row; fallback idea for W2: pass the script via a temp `.ps1` + `-File` with `-ExecutionPolicy Bypass` (needs an owner ruling: it writes a file) |
| 9 | pwsh installed from the Microsoft Store is ignored (PS 5.1 starts) | zero-byte WindowsApps alias skipped by design | Expected; checklist note |
| 10 | Win10 rendering glitches in Claude/Codex (flicker, missing styles) | inbox conhost ConPTY (Windows Terminal ships its own OpenConsole) | Checklist row 8 already covers it; DLL hardening still loads a `conpty.dll` + `OpenConsole.exe` placed beside `22nd.exe` |
| 11 | `code .` from a pane: VS Code closes when the pane or app closes | kill-on-close job holds GUI children (spec-intended; row 19 shows notepad) | Confirm the owner accepts this for editors |
| 12 | Claude via `claude.cmd`: Ctrl+C asks "Terminate batch job (Y/N)?" | cmd batch shim | Note; prefer the native `claude.exe` install |

## 5. RAM and threads on Windows

- **Per live session:** 4 long-lived threads: `22nd-pty-writer`, `-reader`, `-parser` and `-waiter`.
- **Transient:**
  - `22nd-pty-reaper` on drop, at most about 3 s (2 s confirm + 1 s settle).
  - `22nd-pty-drain` only on assign failure.
  - 2 drain threads per git call (stdout, stderr), joined or detached-and-counted.
- **Global:** one in-process ticker, which exits when idle.
- **Memory per session:**
  - 64 KiB read buffer plus at most 4 × 64 KiB queued: about 320 KiB worst case.
  - The 5000-line scrollback, as on Mac.
  - Stacks reserve 2 MiB of virtual memory but commit only what they use.
  - Each pane also has a **conhost.exe** child of 22nd.exe (outside the job, ended by `ClosePseudoConsole`), roughly 5–10 MB private each. W4 RAM measurements must count it.
- **Other:** Segoe UI Symbol is read into RAM (about 2.5 MB) as a fallback font. The biggest fixed cost will be wgpu/DX12, so measure idle RAM with 0, 3 and 10 panes in V1.
- **Verdict:** no leak paths seen. Threads end when their pipe or channel does, the session holds the only strong `Arc` to the port, and the waiter holds a `Weak`.

## 6. Deferred items and CODEX-REJECTs, re-assessed

| Item | Status |
|---|---|
| Spawn→assign race (shell, git): CODEX-REJECT, W2 JOB_LIST | Still OK. Shell: nothing starts in microseconds. Git: documented. Failure mode is "not killed", never "wrong process killed". |
| Lossy PATH conversion | OK (fails closed) |
| Relative `TWENTY2ND_HOME` rejected on macOS | OK (deliberate; no script uses it) |
| LF inside bracketed paste | OK. The related CRLF→CR fold is a small macOS byte change (SHOULD 6). |
| Ctrl+Insert ≡ Ctrl+C | OK, but it does **not** extend to Ctrl+Shift+C: Shift is visible in `InputState.modifiers` (M3) |
| Two Ctrl+C in one frame | OK |
| Zip non-atomic `Move-Item`; `-NoBuild` heuristic | OK (dev script) |
| `app` imported unix `login_shell_path` (A1 reject) | Resolved in K3 (gated) |
| U1 minors (`ClaudeFetcher::default` unused on Windows, double `cfg` on `EXIT_NOT_FOUND`) | OK, cosmetic |
| T5 close settle 100 ms / 1 s untested on Windows | Keep; V1 row 21 (`exit` shows the last lines) covers it |
| ConPTY not bundled (S0.1 note) | Decide after V1 row 8 |

---

## Checklist additions for V1 (`docs/windows/w1-checklist.md`)

**Before starting**
- A. First launch: run `cargo run -p twenty2nd` from a PowerShell window (debug build, console visible). Then the release zip. If the release exe shows no window, check `%APPDATA%\22nd\22nd.log` and report.
- B. If the zip was downloaded: right-click → Properties → Unblock before extracting. Note any SmartScreen or Defender prompt (`-EncodedCommand`).
- C. `cargo test --workspace` only **after M4**. Until then, afterwards check `ConsoleHost_history.txt` for `exit 7` / `Tiếng Việt` lines.

**Terminal and keys**
- D. Alt+Shift+= and Alt+Shift+- split, and **no `+`/`_` appears** at the prompt (M2).
- E. PSReadLine Alt+B / Alt+F move by word; Alt+. inserts the last argument. In Claude: Alt+V pastes an image from the clipboard, and Alt+P / Alt+T (or whatever `/help` lists) work (M2).
- F. Select text → Ctrl+Shift+C → Ctrl+Shift+C again while Claude is running: Claude is **not** interrupted (M3). Ctrl+C with a selection copies; Ctrl+C without one interrupts.
- G. Shift+Tab cycles Claude's mode; Shift+Enter / Ctrl+Enter insert a newline (row 12 explicit).
- H. Header: `cd` into `C:\Users\…\Tài liệu`, into another drive (`D:\`), and into a UNC share if available: the header follows each time.
- I. Display scaling 125% / 150%, and moving the window between monitors with different DPI: text stays crisp, and the grid matches `$Host.UI.RawUI.WindowSize`.
- J. Machine with only Windows PowerShell 5.1 (or pwsh renamed): integration marks, header and the owner's profile prompt all work. With a Store-only pwsh, 5.1 is used (expected).

**Launcher (update row 17)**
- K. The launcher types `& 'C:\…\claude.exe'` (or `.cmd`), not a bare `claude`. It runs. With `claude.cmd`, note whether Ctrl+C triggers "Terminate batch job (Y/N)?".

**Git / worktrees (after M1)**
- L. Add a repo by a path typed in lower case or with forward slashes. Add a repo whose path has a space and Vietnamese characters. Add a Folder (non-git) repo and open a shell in it: the shell starts in that folder, not `C:\Windows`, and `Get-Location` shows no `\\?\`.
- M. Create a worktree from a new branch: the sidebar shows it with no error. Delete it: the preview shows real losses, never "checked out elsewhere".
- N. Close the app while CHANGES is diffing a large repo: no `git.exe` is left in Task Manager.

**Close / kill / RAM**
- O. Close a pane running `claude` mid-answer: the pane closes within about 3 s. Reopen `claude` in that folder: no "session locked" or corrupted-history message (SHOULD 4 data point).
- P. `code .` from a pane when VS Code is not already running, then close the pane: VS Code also closes (job). Owner decides whether that is acceptable.
- Q. Task Manager after closing every pane: no orphan `conhost.exe` / `OpenConsole.exe` / `pwsh.exe` under 22nd.exe.
- R. RAM (Details tab, Private working set): 22nd.exe idle with 0, 3 and 10 panes, plus their `conhost.exe` children. Record against the 150 MB target.

**Misc**
- S. `winver` build number and GPU (or RDP / VM) for the record.
