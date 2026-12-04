# win-conpty spike (W1 S0.1)

Throwaway. One egui window running PowerShell over ConPTY, to check three things on a real
Windows machine before the port lands: ConPTY rendering, the OSC 7 / 133 / 9;9 prompt marks, and
Vietnamese typing (Unikey, EVKey, Windows Telex). The code is deleted after V1.

## Build and run (Windows 10 1809+ / 11 x64)

1. Install rustup (https://rustup.rs) with the default host `x86_64-pc-windows-msvc`.
2. Install Visual Studio Build Tools with the "Desktop development with C++" workload.
3. Install Git for Windows. PowerShell 7 is optional; try once with and once without it
   (without it the spike falls back to Windows PowerShell 5.1).
4. ```
   git clone <repo url> 22nd
   cd 22nd
   git checkout w1-s
   cargo run -p twenty2nd-win-spike --release
   ```
   The first build takes a few minutes. Run it from a normal terminal; the spike itself opens
   no console window.

The window shows the terminal on the left and a debug strip on the right: shell path, ConPTY
size, the last 10 key and IME events (with modifiers), and every OSC 7 / 133 / 9;9 sequence seen,
raw, newest first. IME preedit text is drawn at the cursor in yellow and never sent to the shell;
only the commit is sent.

## What to try

1. The window opens with a PowerShell prompt within 2 s; no extra console window appears.
2. The debug strip shows `133;A`, `133;B` and `7;file://...` on every prompt, and `133;D;0` /
   `133;D;1` after `dir` / `dir nope`.
3. `mkdir 'Tài liệu'; cd 'Tài liệu'`: the OSC 7 entry carries the right path
   (percent-encoded UTF-8).
4. Your own `$PROFILE` (oh-my-posh, starship) still renders, and the marks still appear.
5. Colours: `Write-Host -ForegroundColor Red x`, `Get-ChildItem`, and a truecolor line.
6. Vietnamese: with Unikey Telex, EVKey Telex and Windows Vietnamese Telex, type
   `Tiếng Việt có dấu` at the prompt and inside `claude`. Look for doubled letters, lost tone
   marks, and whether Backspace removes exactly one character. Note which IME events show up in
   the strip (Text vs IME commit vs preedit).
7. Resize the window: the prompt reflows, and `$Host.UI.RawUI.WindowSize` matches the "ConPTY
   size" line.
8. Ctrl+C / Ctrl+V: run `ping -t localhost`, press Ctrl+C: it stops (strip shows `Copy (Ctrl+C)`).
   Copy a Vietnamese line from elsewhere (e.g. `Tiếng Việt có dấu`), press Ctrl+V: it pastes
   intact (strip shows `Paste`).
9. Run `winver` and note the Windows build. Note any rendering glitch; this decides whether W1
   bundles `conpty.dll`.

## Report

Paste your findings (pass/fail per item, Windows build, IME names, screenshots of the debug
strip for any failure) into `docs/windows/spike-notes.md`.
