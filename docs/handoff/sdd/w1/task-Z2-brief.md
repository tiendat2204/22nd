### Task Z2: GitHub Actions on `windows-latest`

**Files:** `.github/workflows/windows.yml`

Contents: `on: [workflow_dispatch, push (main, w1), pull_request]`; `runs-on: windows-latest`; `actions/checkout@v4`; `dtolnay/rust-toolchain@stable` with clippy, rustfmt; `cargo clippy --workspace --all-targets -- -D warnings`; `cargo test --workspace` (env `RUST_BACKTRACE=1`); `pwsh scripts/tests/zip-test.ps1`; `pwsh scripts/windows/package-zip.ps1`; `actions/upload-artifact@v4` with the zip. Comment at the top: "dormant until the account's Actions billing is unlocked (spec)".

- [ ] **Step 1:** `actionlint` if installed, else `yq`-free review: YAML parses (`ruby -ryaml -e 'YAML.load_file(ARGV[0])'` on the Mac).
- [ ] **Step 2: Commit** `ci: windows-latest build, test and zip (W1 Z2)`.

---

# Track V: owner hand check on Windows

