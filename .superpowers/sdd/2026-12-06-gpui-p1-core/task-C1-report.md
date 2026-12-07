# Task C1 report: `core` skeleton (geom, Waker, Jobs, test env, standalone check)

Status: DONE. Worktree `/Users/admin/WebstormProjects/22nd-gp-c1`, branch `gp-c1`, base `da8b553`.
Commit: `aa77151 core: crate skeleton with geom, Waker and Jobs; egui adapters`.

## What was built

- `crates/core` (package `twenty2nd-core`, lib `twenty2nd_core`, `[lints] workspace = true`), added to workspace `members`.
  - `geom.rs`: `Pos2`, `Vec2`, `Rect` (derive `Clone, Copy, Debug, Default, PartialEq`), `pos2`, `vec2`, `Vec2::ZERO`, `Pos2 + Vec2`, `Pos2 - Pos2 -> Vec2`, `Vec2 * f32`, and `Rect::{NOTHING, from_min_max, from_min_size, width, height, size, center, left, right, top, bottom, contains, shrink, expand, union, is_finite, x_range, y_range}`. Each one was checked against the emath 0.38.0 source: `contains` includes all four edges, `center` is `(a+b)/2`, and `union` uses per-axis `min`/`max`.
  - `waker.rs`: `Waker(Arc<dyn Fn() + Send + Sync>)` with `new`, `noop`, `wake`, `Clone` and `Debug` (prints `Waker(..)`).
  - `jobs.rs`: moved from `app/src/jobs.rs`. `Jobs::new(waker: Waker)`, and `spawn` calls `waker.wake()` where it used to call `ctx.request_repaint()`. `sibling()` reuses the same waker. `JobHandle`, `JobPoll`, `refresh_due` and `REFRESH_INTERVAL` are unchanged.
  - `test_env.rs` (`cfg(any(test, feature = "test-util"))`): moved with its one test. The code is the same, except `twenty2nd_git::program::null_device()` became a private copy, `null_device()`, because core does not depend on git. The target dir, the `22nd-app-test-home` name and the env vars are unchanged.
- `crates/app`:
  - `src/jobs.rs` is now only `pub use twenty2nd_core::jobs::*;`.
  - `src/test_env.rs` is now only `pub use twenty2nd_core::test_env::*;` (still `#[cfg(test)] mod`).
  - New `src/egui_adapt.rs`: `ToEgui`/`ToCore` for `Pos2`, `Vec2`, `Rect`, plus `pub fn waker(ctx: &egui::Context) -> Waker`, which calls `ctx.request_repaint()`.
  - The six sites (`accounts_panel.rs:251,265`, `workspace_view.rs:583,618,630`, `diff_view.rs:982` test harness) now call `Jobs::new(crate::egui_adapt::waker(ctx))`, or `(&ctx)` in diff_view, where `ctx` is owned.
  - Cargo: the dep is `twenty2nd-core`, and the dev-dep is `twenty2nd-core` with `test-util`.
- `scripts/check-standalone.sh`:
  - Builds a temp `[workspace]` with one bin crate under `${TMPDIR:-/tmp}`. The bin depends on `crates/core` by absolute path, and on `crates/design` when that directory exists.
  - The bin's `main.rs` has `use twenty2nd_core as _;` (and the design one), which silences cargo's `unused_dependencies` warning.
  - Runs `cargo generate-lockfile` then `cargo check` with its own `CARGO_TARGET_DIR` inside the temp dir.
  - Runs the `cargo tree -e normal --target all | grep` ban list, then the `"=` pin grep over the core manifest (and design's when present).
  - A `trap` removes the temp dir. The script exits non-zero on any failure.

## TDD

- RED, core: with the test-only `geom.rs`/`waker.rs` and the moved `jobs.rs`, `cargo test -p twenty2nd-core` failed with `E0432 unresolved import crate::waker::Waker`.
- RED, app: `cargo test -p twenty2nd egui_adapt` failed with 13 errors (`to_egui` and `waker` not found).
- GREEN, core: 10/10 pass. That is 3 geom, 2 waker, 3 moved jobs tests plus the new `jobs_wake_once_per_result`, and the moved test_env test.
- GREEN, egui_adapt: 3/3 pass (`geom_round_trips_through_egui`, `geom_semantics_match_egui`, `egui_waker_requests_repaint`). Two tests needed adjusting on the first run:
  - `geom_semantics_match_egui`: the fifth sample rect cannot be `Rect::NOTHING`. Its `center()` is NaN, and egui's `Pos2 == Pos2` debug-asserts on NaN.
    - The fifth sample is now an inside-out rect (negative size).
    - `NOTHING` is covered separately: the test checks `NOTHING.union(r)` against egui's for every sample, and the round-trip test round-trips `NOTHING`.
    - The test also compares `expand` and `size`.
  - `egui_waker_requests_repaint`: the test first settles egui's start-up frames until `has_requested_repaint()` is false. It asserts false before the wake, then true after it. Without that, the result would not show anything.
- Failure paths of the standalone check, checked by hand and then reverted:
  - An injected `"=3.27.0"` pin gives exit 1 with the pin listed.
  - An injected `unicode-properties` dependency gives exit 1 with the tree line.
  - The temp dirs were removed both times.

## Gate (all clean)

1. `cargo clippy --workspace --all-targets -- -D warnings`: ok
2. `cargo clippy --workspace -- -D warnings`: ok
3. `cargo clippy --workspace --target x86_64-pc-windows-msvc --all-targets -- -D warnings`: ok
4. `cargo fmt --all -- --check`: ok
5. `cargo test --workspace --no-fail-fast`: 1590 passed, 1 failed. The failure was `diff_view::tests::list_shows_statuses_paths_and_counts`, the known load flake ("Loading diff…" still showing). It passed 3 of 3 reruns.
6. `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`: 800 passed, 3 ignored.
7. `cargo tree -p twenty2nd-core -e normal --target all | grep -E 'egui|…'`: nothing.
8. `scripts/check-standalone.sh`: `check-standalone: ok`, exit 0.
9. Test count (`cargo test --workspace -- --list | grep -c ': test$'`): **before 1590, after 1599**. That is −4 app tests moved, +4 of them in core, +6 new core tests and +3 egui_adapt tests.

## Interfaces later tasks use

- `twenty2nd_core::geom::{Pos2, Vec2, Rect, pos2, vec2}` with egui 0.38 semantics. `Pos2 - Vec2` also exists (egui has it, and `shrink`/`expand` use it). `Pos2::{min, max, is_finite}` are private helpers.
- `twenty2nd_core::waker::Waker`.
- `twenty2nd_core::jobs::{Jobs, JobHandle, JobPoll, refresh_due, REFRESH_INTERVAL}`, with `Jobs::new(Waker)`. In app, `crate::jobs::*` still resolves to these.
- `twenty2nd_core::test_env::{isolate_git, tmp_root, tempdir}` behind `test-util` (or `cfg(test)`). In app tests, `crate::test_env::*` still resolves to these.
- `crate::egui_adapt::{ToEgui, ToCore, waker}` in app. C5 and C9a extend this file.
- `scripts/check-standalone.sh` already picks up `crates/design` once that directory exists. C2 needs no script change.

## Concerns

- **`tempfile` dependency.** The brief says core has no dependencies beyond std in C1. But the moved `test_env::tempdir` returns `tempfile::TempDir`, and `test-util` must expose it to app's dev-deps. So `tempfile = { version = "3.27", optional = true }` is in `[dependencies]` and enabled only by `test-util = ["dep:tempfile"]`. It is also a dev-dep.
  - `tempfile` is listed in Tech Stack, and the version is a caret.
  - The default and normal tree is std-only. The standalone check builds without features.
- **`null_device` duplicated.** `null_device()` is now a 6-line copy of `twenty2nd_git::program::null_device` in `core/src/test_env.rs`, so core does not depend on the git crate. The alternative was an optional path dependency on `twenty2nd-git` under `test-util`. The controller can choose.
- **`#[allow(dead_code)]` on the traits.** `ToEgui`/`ToCore` have `#[allow(dead_code, reason = "geometry callers arrive as layout code moves into core")]`, because nothing in the non-test bin uses them yet. Later tasks that add callers should remove it.
- The standalone check uses the machine's default toolchain, since the temp dir is outside `rust-toolchain.toml`. Today that is stable, the same channel as the repo.
