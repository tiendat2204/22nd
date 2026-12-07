## Global Constraints

- **No behaviour change.** The egui app looks and behaves byte-for-byte as before. No new egui features (decision 2). Bug fixes found along the way go to the controller and are not folded in.
- **Every existing test keeps passing**, egui frame tests included. A test whose logic moves goes with it: same name, same assertions. The only edits allowed are mechanical type swaps: `egui::Context::default()` used only for `Jobs` → `Waker::noop()`, `egui::{pos2, vec2, Rect, Pos2, Vec2}` → `twenty2nd_core::geom::` equivalents, `Color32` → `twenty2nd_design::Rgba`, `egui::Key/Modifiers/Event` → `twenty2nd_core::input::` equivalents. The workspace test count never goes down: `cargo test --workspace -- --list 2>/dev/null | grep -c ': test$'` after the task ≥ before (record both numbers in the task report).
- **Persisted formats stay byte-compatible** (decision 7): `layout.json`, `settings.json`, the imported theme files under the data root, and `notify.json` keep their serde attributes, field names and field order. Types keep their `#[serde(...)]` attributes when they move.
- **`core` and `design` never depend on egui, eframe, winit, epaint or gpui**, directly or through another crate, on any target. They have no `=` version pins (`resvg = "=0.50.0"` in `crates/ui/Cargo.toml` becomes `resvg = { version = "0.50", default-features = false }` when it moves to `design`) and pull nothing from egui's text stack (`unicode-properties`, `epaint`, `ab_glyph`, `fontdue`, `cosmic-text`).
- Windows stays green (decision 8). The egui `app` and `ui` crates stay in the workspace.
- Never write to `~/.claude`, `~/.codex` or `~/.claude.json`. Never log credentials. Tests never touch the real data root (`core::test_env`, as `app::test_env` does today).
- **The Gate.** Every task ends by running all of these from the worktree root, each clean:
  1. `cargo clippy --workspace --all-targets -- -D warnings`
  2. `cargo clippy --workspace -- -D warnings`
  3. `cargo clippy --workspace --target x86_64-pc-windows-msvc --all-targets -- -D warnings`
  4. `cargo fmt --all -- --check`
  5. `cargo test --workspace --no-fail-fast`
  6. `TWENTY2ND_SCHEME=light cargo test -p twenty2nd`
  7. `cargo tree -p twenty2nd-core -e normal --target all | grep -E 'egui|eframe|winit|epaint|gpui|unicode-properties'` prints nothing. The same for `-p twenty2nd-design` once it exists.
  8. `scripts/check-standalone.sh` exits 0 (created in C1, see below): `core` (and `design` once it exists) build in a throwaway Cargo workspace with a fresh lock file.
  9. The test count rule above.

## Review Focus
