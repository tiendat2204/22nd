### Task 1: Toolchain, workspace, public repo

**Files:**
- Create: `Cargo.toml` (workspace), `crates/term/Cargo.toml`, `crates/term/src/lib.rs`, `crates/app/Cargo.toml`, `crates/app/src/main.rs`, `LICENSE`, `README.md`, `.gitignore`, `rust-toolchain.toml`, `.github/workflows/ci.yml`

**Interfaces:**
- Produces: package `twenty2nd-term` (lib name `twenty2nd_term`), package `twenty2nd` with binary `22nd`.

- [ ] **Step 1: Install rustup stable** (owner already approved "làm đi")
  Run: `curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal -c clippy,rustfmt` then `source ~/.cargo/env && cargo --version`
  Expected: prints `cargo 1.x`.
- [ ] **Step 2: Verify the naming constraint**
  Run in a temp dir: `cargo new 22nd` → expect an error about a leading digit. Then confirm a package `twenty2nd` with `[[bin]] name = "22nd"` builds and produces `target/debug/22nd`. If `cargo new 22nd` succeeds, keep the plan's names anyway (consistency) and note it in the README.
- [ ] **Step 3: Create the workspace** with `resolver = "2"`, `rust-toolchain.toml` pinning `stable`, the two crates above, deps pinned to the versions in Tech Stack. `main.rs` opens an empty eframe window titled `22nd` with background `#09090b`.
- [ ] **Step 4: Build and run**
  Run: `cargo build && cargo test`
  Expected: build succeeds, 0 tests, window opens with `cargo run -p twenty2nd` (close it by hand).
- [ ] **Step 5: README, LICENSE (MIT, holder "Tien Dat", year 2026), .gitignore (`/target`), CI** running `cargo fmt --check`, `cargo clippy -- -D warnings`, `cargo test` on `macos-14`. README: one-paragraph description, "Inspired by Orca (stablyai/orca, MIT)", status "M0: terminal spike", build steps.
- [ ] **Step 6: Commit and publish**
  ```bash
  git init -b main && git add -A && git commit -m "chore: bootstrap 22nd workspace"
  gh repo create tiendat2204/22nd --public --source . --push --description "Lightweight native workspace for coding agents. Rust + egui. Inspired by Orca."
  ```
  Expected: repo URL printed; CI run starts and passes.

