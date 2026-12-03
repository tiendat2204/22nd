### Task 5: M0 go/no-go run and report

**Files:**
- Create: `docs/m0-report.md`
- Modify: `crates/app/src/main.rs` (window starts `CommandSpec::login_shell()` in `$HOME`, shows "process exited (code N)" in `DIM` when `exited()` is `Some`), `README.md` (status line)

- [ ] **Step 1: Build release:** `cargo build --release -p twenty2nd`. Expected: `target/release/22nd` exists.
- [ ] **Step 2: Manual checklist** (owner runs, or implementer runs and owner confirms), record pass/fail per line in `docs/m0-report.md`:
  1. zsh prompt renders with correct colours.
  2. `claude` starts, its UI is intact, arrow keys move in its menus, Ctrl+C works.
  3. Typing Vietnamese with macOS Telex: `Tiếng Việt có dấu` appears exactly once, correct.
  4. `vim`: open, edit, `:q` restores previous screen.
  5. Resize window: shell reflows, `tput cols` matches.
  6. `yes | head -200000`: window stays responsive.
  7. Scroll back with the wheel after a long output.
  8. Paste multi-line text into `cat`.
  9. `exit`: "process exited" shown, no crash.
- [ ] **Step 3: Measure RAM:** with the app idle at a zsh prompt, `ps -o rss= -p $(pgrep -x 22nd)` → record MB. Target guide from spec: ≤ 150 MB total later with daemon and 3 terminals.
- [ ] **Step 4: Write verdict** in `docs/m0-report.md`: GO if items 1-3 and 6 pass; otherwise NO-GO with what failed.
- [ ] **Step 5: Commit and push** `docs: M0 terminal spike report` then `git push`. Expected: CI green.
