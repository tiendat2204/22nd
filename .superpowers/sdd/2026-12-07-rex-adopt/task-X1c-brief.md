### Task X1c: undo notices are neutral, not warnings (G14, S)

**Files:** `crates/core/src/models/status.rs`, `crates/core/src/workspace/models.rs`, `crates/core/src/workspace/undo_close.rs`,
plus compile-only fixes in other crates if the new variant needs them.

- Gap (G5, progress.md:92): the undo notices ("Closed … — ⇧⌘T to undo", "Nothing to undo", "… is gone") show in the
  warning colour with the triangle icon. Every core `message` becomes `Notice::Warning` (workspace/models.rs:415-423;
  models/status.rs:27, 245-248). Undo messages are set at undo_close.rs:672 and 788-791.
- Owner OK (2026-12-07): add a `Notice::Info` variant, appended last. It draws in the dim text colour with no icon.
- Carry the kind with the message so only undo messages become Info and every other message stays Warning. For example,
  a small kind field next to `message`, or a separate `info` slot. Choose the smallest change and explain it.
- egui: undo is gated on `features.undo_close` (undo_close.rs:775), so egui never sees Info. Any egui match on `Notice`
  gets a compile-only arm. `crates/app` only builds Notice in tests (app/src/status_line.rs:416, 439).
- app-gpui: grep `crates/app-gpui` for `Notice`, `message` and the status-line notice. It must still compile; it cannot
  be built here. Write "needs macOS gate" in the report with the exact places checked.
- Tests in core: an undo close message is Info; a non-undo message (e.g. "attach failed") is still Warning; Info has the
  dim colour and no icon in the status model.
- Gate: fmt; clippy and test for `-p twenty2nd-core -p twenty2nd -p twenty2nd-ui` (check the package names in Cargo.toml).
  Do not touch `crates/core/src/workspace/tests/program.rs` (X1d).
- Commit: `core: undo notices are Info, not Warning (X1c)`.
