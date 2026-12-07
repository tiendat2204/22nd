### Task GE11: Flip the macOS default; bundle and notices (S)

**Files:** Modify `crates/term/src/lib.rs` (platform default: `Ghostty` when `EngineKind::Ghostty.available()`, else `Alacritty`), `crates/daemon/Cargo.toml` (`[features] ghostty = ["twenty2nd-term/ghostty"]`), `scripts/bundle.sh` (build `22nd-daemon` with `--features ghostty`; require the prefix and point to the script; copy `$P/share/licenses/*` and `crates/ghostty-vt-sys/licenses/*` to `Resources/licenses/` as `LICENSE-libghostty-vt.txt` plus one file per bundled dependency), `scripts/tests/bundle-test.sh` (licence files present; `otool -L 22nd-daemon` shows no `libghostty`, because it is static), `.github/workflows/ci.yml` (the `check` job's `bundle-test.sh` needs the prefix: restore the same cache there, or move the bundle test into the `ghostty` job; choose the cheaper and say which), and `docs/research/2026-12-07-ghostty-vt-spike.md` (a one-paragraph "Shipped as" note naming D1–D5).

**Interfaces:** Consumes everything above. Produces the release behaviour: new macOS sessions run Ghostty, `TWENTY2ND_ENGINE=alacritty` gets the fallback, and Windows is unchanged.
- [ ] **Step 1: Failing tests:** `default_engine_is_ghostty_when_built_with_it` (cfg ghostty) and `default_engine_is_alacritty_without_feature` (default features). The bundle-test additions.
- [ ] **Step 2–4:** red, implement, green: Main Gate, Ghostty Gate (all three lines), `scripts/tests/bundle-test.sh` with the prefix present, and `cargo clippy --workspace --target x86_64-pc-windows-msvc --all-targets -- -D warnings` (Windows never sees the sys crate).
- [ ] **Step 5:** Commit `macOS: new sessions default to libghostty-vt; alacritty stays the fallback; notices bundled`.
- Owner hand checks (in the report): run the bundle and open vim, htop, `claude`, a CJK and emoji file and `ls --color`; take over the daemon from the previous release; check RSS per terminal against `scripts/measure-rss.sh`.

---

## Batches (for the controller)

| Batch | Tasks (one worktree each, off gpui-port) | Needs merged | Merge order |
|---|---|---|---|
| 1 | GE1, GE2 | — (does not touch Rex batch 3 files) | GE1 → GE2 |
| 2 | GE3, GE4 | GE3: GE1, GE2. GE4: GE2 **and Rex-adopt P3** | GE3 → GE4 |
| 3 | GE5, GE6, GE7 | GE3. GE6 and GE7 also GE4 | GE5 → GE6 → GE7 |
| 4 | GE8, GE9, GE10 | GE8: GE7. GE9: GE4–GE7. GE10: GE4, GE5 (GE9 for its last test) | GE9 → GE10 → GE8 |
| 5 | GE11 (after the owner's A/B with `TWENTY2ND_ENGINE=ghostty`) | all | — |

- **Max parallelism:** 2, 2, 3, 3, 1. Only GE1 runs the Zig build. Later worktrees reuse the one prefix at `~/.cache/22nd-ghostty/vt-1.0.2` (read only) and the shared main target.
- **Rex-adopt overlap:** GE2 edits only `EventProxy` in `session/mod.rs`. Every other session, search or port edit waits for GE4, which waits for P3. If P3 slips, GE3 still proceeds (it touches only `engine/ghostty/` and `Cargo.toml`). GE8 touches `msg.rs` (`HANDOFF_VERSION` only, which is not a Rex A1 append point) and `handoff.rs`, which no Rex task edits. GE9's single log line in `registry.rs` keeps the union on merge with S7, R4 and P4.
- **Within-batch dependencies are on signatures:** GE5, GE6 and GE7 fill GE3's stubs and own disjoint files. GE10 codes against GE9's `engine_for_new_sessions` signature and runs its last test after GE9 merges.

## Self-review

- **Spec coverage.**
  - Spike tasks: #1 → GE1; #2 → GE1, GE3, GE9; #3 → GE2, GE4; #4 → GE3; #5 → GE5; #6 → GE6; #7 → GE6; #8 → GE7; #9 → GE8; #11 → GE9; #12 → replaced by D2 + GE10; #14 (flip) → GE11.
  - #10 and #13 are out per the owner decisions, and alacritty's removal is dropped.
  - Requirements: HANDOFF 4 + v3 → D5 + GE8; Zig pin and checksums → D1 + GE1; offline tests and disk → D1 + Global Constraints; our own bindings → GE1; OSC → D2 + GE10; `scrolled` → D3 + GE2/GE6; MIT notice → GE1 + GE11; CI → GE1/GE3/GE9; gate lines → Global Constraints.
- **Type consistency.** `TermEngine`, `EngineKind::tag`, `Raw`, `new_engine`, `state::import`/`legacy_v1`/`engine_of`, `engine_for_new_sessions` and `Session::engine` are defined once in Shared names and used with those names in GE2–GE11. `Scan::apply(&mut self, event, &dyn TermEngine)` replaces the `(&Term, &AtomicU64)` form everywhere in GE4.
- **Proportion.** 11 tasks, with signatures and test names only. Bodies are left to the implementers, except where the spike pins a value (options, tags, paths, versions).
