### Task Z1: `.ico` and the portable `.zip`

**Files:** `scripts/icon/make-icon.swift` (+ ICO writer: 16, 32, 48, 256 px PNG entries, the 16/32 simplified variant as today), `scripts/icon/make-icon.sh` (copies `22nd.ico`), `crates/app/assets/icon/22nd.ico` (generated, committed), `scripts/tests/icon-test.sh` (+ ICO header check), `scripts/windows/package-zip.ps1`, `scripts/windows/README-windows.txt`, `scripts/tests/zip-test.ps1`

**Interfaces (produces):**
```powershell
# package-zip.ps1  (PowerShell 5.1+; no external tools)
param([string]$Profile = 'release', [string]$OutDir = 'dist', [switch]$NoBuild)
# cargo build --release -p twenty2nd (unless -NoBuild); version from `cargo pkgid -p twenty2nd`;
# stages 22nd.exe, 22nd.ico, LICENSE, licenses\OFL-IBMPlexMono.txt, licenses\OFL-Doto.txt,
# licenses\LICENSE-Lucide.txt, README-windows.txt into a temp dir; Compress-Archive to
# $OutDir\22nd-<version>-windows-x64.zip (replaced atomically: write .tmp then Move-Item -Force);
# exits non-zero with a one-line reason on any missing input.
```

- [ ] **Step 1: Failing tests:** `icon-test.sh` checks `22nd.ico` starts with `00 00 01 00`, has 4 entries with sizes 16/32/48/256; `zip-test.ps1` (Windows): runs the script with `-NoBuild` against a fake `target\release\22nd.exe`, asserts the exact file list, the name pattern, and that a missing licence fails with exit ≠ 0.
- [ ] **Step 2: Run** `scripts/tests/icon-test.sh` → FAIL. **Step 3: Implement**; regenerate icons on the Mac.
- [ ] **Step 4: Run** icon test, GM (the `.ps1` is run in Z2/V1).
- [ ] **Step 5: Commit** `build(windows): .ico and portable zip script (W1 Z1)`.

