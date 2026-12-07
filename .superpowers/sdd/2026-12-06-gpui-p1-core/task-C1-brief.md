### Task C1: `core` skeleton: geometry, `Waker`, `Jobs`, test env, standalone check (M)

**Files:**
- Create: `crates/core/Cargo.toml`, `crates/core/src/{lib.rs, geom.rs, waker.rs, jobs.rs, test_env.rs}`, `crates/app/src/egui_adapt.rs`, `scripts/check-standalone.sh`
- Modify: `Cargo.toml` (members += `"crates/core"`), `crates/app/Cargo.toml` (dep `twenty2nd-core`, dev-dep with `test-util`), `crates/app/src/main.rs` (`mod egui_adapt;`), `crates/app/src/jobs.rs` (becomes `pub use twenty2nd_core::jobs::*;`), `crates/app/src/test_env.rs` (re-export), the `Jobs::new(ctx.clone())` sites: `accounts_panel.rs:251,265`, `diff_view.rs:982`, `workspace_view.rs:583,618,630`
- Test: `crates/core/src/{geom,waker,jobs}.rs`, `crates/app/src/egui_adapt.rs`

**Interfaces:**
- Produces `twenty2nd_core::geom`, with egui 0.38 semantics for every method:
  - `#[derive(Clone, Copy, Debug, Default, PartialEq)] pub struct Pos2 { pub x: f32, pub y: f32 }`
  - `pub struct Vec2 { pub x: f32, pub y: f32 }` (same derives), `pub struct Rect { pub min: Pos2, pub max: Pos2 }` (same derives)
  - `pub const fn pos2(x: f32, y: f32) -> Pos2`, `pub const fn vec2(x: f32, y: f32) -> Vec2`
  - `Vec2::ZERO`; `Pos2 + Vec2`, `Pos2 - Pos2 -> Vec2`, `Vec2 * f32`
  - `Rect::NOTHING` (min `+∞`, max `−∞`), `Rect::from_min_max`, `Rect::from_min_size(Pos2, Vec2)`, `width`, `height`, `size`, `center`, `left`, `right`, `top`, `bottom`, `contains(Pos2)` (inclusive on all four edges), `shrink(f32)`, `expand(f32)`, `union`, `is_finite`, `x_range() -> (f32, f32)`, `y_range() -> (f32, f32)`
  - Later tasks add a method only when a moved function needs it, always with egui's semantics.
- Produces `twenty2nd_core::waker::Waker`: `#[derive(Clone)] pub struct Waker(Arc<dyn Fn() + Send + Sync>)`; `Waker::new(f: impl Fn() + Send + Sync + 'static) -> Waker`; `Waker::noop() -> Waker`; `fn wake(&self)`; `impl Debug`.
- Produces `twenty2nd_core::jobs`: `Jobs`, `JobHandle<T>`, `JobPoll<T>`, `refresh_due`, `REFRESH_INTERVAL` moved from `app/src/jobs.rs`. `Jobs::new(waker: Waker) -> Jobs`. `spawn` calls `waker.wake()` where it called `ctx.request_repaint()`. `sibling()` is unchanged.
- Produces `twenty2nd_core::test_env` (`cfg(any(test, feature = "test-util"))`): `isolate_git`, `tmp_root`, `tempdir`, moved from `app/src/test_env.rs` with its one test. `app::test_env` re-exports it.
- Produces `crates/app/src/egui_adapt.rs`: `ToEgui`/`ToCore` for the geometry types; `pub fn waker(ctx: &egui::Context) -> Waker` (calls `ctx.request_repaint()`).
- Produces `scripts/check-standalone.sh`:
  - Creates a temp dir under `${TMPDIR:-/tmp}` holding a `[workspace]` Cargo project with one bin crate. The bin depends by absolute path on `crates/core`, and on `crates/design` when that directory exists.
  - Runs `cargo check` with a fresh lock file, then `cargo tree -e normal --target all | grep -E 'egui|eframe|winit|epaint|gpui|unicode-properties'`, which must print nothing.
  - Runs `grep -nE '"=' crates/core/Cargo.toml crates/design/Cargo.toml`, which must print nothing.
  - Removes the temp dir and exits non-zero on any failure.
- `crates/core/Cargo.toml` dependencies in C1: none beyond std. Later tasks add only workspace path crates and the crates already listed in Tech Stack, with caret versions.

- [ ] **Step 1: Write the failing tests:**
  - `geom.rs`: `rect_contains_is_inclusive` (corners and edges of `from_min_max(pos2(0,0), pos2(10,5))` → true; `pos2(10.01, 5)` → false); `nothing_is_empty_and_unions_to_other` (`Rect::NOTHING.union(r) == r`; `!Rect::NOTHING.is_finite()`); `shrink_and_size` (`from_min_size(pos2(1,2), vec2(10,6)).shrink(1.0)` → min `(2,3)`, size `(8,4)`).
  - `waker.rs`: `wake_calls_the_closure` (counter → 2 after two wakes); `noop_does_nothing`.
  - `jobs.rs`: the three existing tests moved, `egui::Context::default()` → `Waker::noop()`; new `jobs_wake_once_per_result` (counting waker; two jobs → count reaches 2 within 1 s; Review Focus 5).
  - `egui_adapt.rs`: `geom_round_trips_through_egui` (Rect, Pos2, Vec2 → egui → back: equal); `geom_semantics_match_egui` (`contains`, `shrink`, `union`, `center` on the same five sample rects / points give equal results in both types); `egui_waker_requests_repaint` (`waker(&ctx).wake()` makes `ctx.has_requested_repaint()` true; Review Focus 5).
- [ ] **Step 2: Run** `cargo test -p twenty2nd-core` and `cargo test -p twenty2nd egui_adapt`. Expected: FAIL (crate and module missing).
- [ ] **Step 3: Implement** the crate, the adapter and the six `Jobs::new(egui_adapt::waker(ctx))` call sites. `app/src/jobs.rs` keeps only the re-export, and its tests now live in core.
- [ ] **Step 4: Run** the tests. Expected: PASS. Then run the Gate.
- [ ] **Step 5: Commit** `core: crate skeleton with geom, Waker and Jobs; egui adapters`.

