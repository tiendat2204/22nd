# Task G2 report: ⌘V pastes copied files and images as paths (Rex parity, research.md §5 G2, row 2)

Branch `rx-g2` (worktree `D:/bai tap/22nd-rx-g2`), base gpui-port 3fe4dc4. Not rebased.

## Design: what gpui exposes (gpui@ce8287d)

- `ClipboardItem { pub entries: Vec<ClipboardEntry> }`. `ClipboardEntry` has three variants: `String(ClipboardString)`, `Image(Image { format, bytes, id })` and **`ExternalPaths(ExternalPaths)`**, which is a file entry (`crates/gpui/src/platform.rs:3323`). So gpui does expose copied files. `ImageFormat::extension()` gives `png jpg webp gif svg bmp tiff ico pnm`.
- The macOS read is in `crates/gpui_macos/src/pasteboard.rs` `Pasteboard::read`. It returns the first of these that matches:
  1. **`NSFilenamesPboardType`** (a Finder copy). The item is `[ExternalPaths(paths), String(pasteboard string)]`. gpui's own tests show the string; for a Finder copy it holds the file names (inference; for two files gpui's test has `"/file.txt\n/image.png"`). The image types (Finder's icon) are never read here.
  2. **A plain string** (`public.utf8-plain-text`) gives `[String]` only.
  3. **Images.** It tries the image types in `ImageFormat` order, PNG first and then JPEG, WebP, GIF, SVG, BMP, TIFF, …, and gives `[Image]`.
- So, for a **screenshot copied with ⌃⇧⌘4** (no string; `public.png` and/or `public.tiff`), the item is `[Image { format: Png, .. }]`. If an app put only TIFF on the pasteboard, it is `Tiff`. **Inference:** recent macOS versions put PNG on the pasteboard for screenshots; check this on the Mac.
- `ClipboardItem::text()`, which the old `on_paste` used, prefers the string. A Finder copy therefore pasted only the names, and an image-only clipboard pasted nothing. That is the gap.
- **Consequence:** an image is pasted only when the pasteboard has no string, because gpui stops at the string. Some apps copy an image together with a string (a browser's Copy Image may add the URL or alt text). For those, the string is pasted, as before.

## What was built

**Core, new module `crates/core/src/terminal/paste.rs`.** All pure functions over the arguments, with no logging.
- `ClipEntry { Text | Paths | Image { bytes, ext } }` mirrors gpui's entries, because core cannot depend on gpui.
- `paste_plan(Vec<ClipEntry>) -> Option<PastePlan { Text | Paths | Image { bytes, ext } }>`:
  - Paths win over text.
  - Text wins over an image, as gpui's read order does.
  - All text entries are joined, as `text()` does. All path lists are joined.
  - Empty entries fall through. Nothing left gives `None`.
- `write_paste_image(dir, bytes, ext, now)` writes `paste-<ms>.<ext>`:
  - The dir is created 0700. An existing dir is tightened to 0700, which fails unless we own it. A symlink or a file at the dir's path is refused.
  - The file is opened with `create_new` (O_EXCL, never follows a symlink) and mode 0600.
  - A clash in the same millisecond gives `paste-<ms>-1.<ext>`.
  - An `ext` that is not 1–8 ASCII alphanumerics becomes `img`.
  - Images over `PASTE_IMAGE_MAX` (50 MiB) give `TooLarge` and write nothing.
  - A failed write removes the partial file.
- `paste_dir()` is `std::env::temp_dir().join("22nd-paste")`, which is `$TMPDIR` on Unix and never under the 22nd home.
- `sweep_paste_dir(dir, now)` removes `paste-*` regular files (no symlinks, no dirs) whose mtime is at least 24 h before `now`. Errors are skipped.
- `resolve_paste(plan, dir, now) -> PasteOut { text, refused: Option<PasteRefusal> }`:
  - Text passes through unchanged.
  - Paths go through **E4's `dropped_paths_text` unchanged**: the same backslash escaping and the same refusals (control characters, non-UTF-8 names, empty names). No new quoting was written.
  - An image is written, then its path goes through `dropped_paths_text` too. If the temp path itself is refused, the file is removed and `Skipped(1)` is reported.
- `PasteRefusal { Skipped(n) | ImageTooLarge | ImageNotSaved }::notice()` gives the Warning text. `Skipped` reuses E4's notice text through a shared `input::skip_notice(how, n)`, with "pasted" in place of "dropped". `dropped_skip_notice` is unchanged, byte for byte.

**gpui:**
- `crates/app-gpui/src/terminal/view.rs` `on_paste`:
  1. The focus and copy-mode checks run first and are unchanged.
  2. `read_from_clipboard()`, then `into_entries().map(clip_entry)`, then `paste_plan`, then `resolve_paste(plan, &paste_dir(), now)`.
  3. A refusal emits the new `TerminalEvent::PasteRefused(PasteRefusal)`. The event is still `Copy`.
  4. Non-empty text goes out as one `InputEvent::Paste` through `feed`, as before, so bracketed paste and jump-to-live still apply.
- `crates/app-gpui/src/shell/mod.rs` runs `PasteRefused(why) => shell.warn(why.notice())`.
- `crates/app-gpui/src/main.rs` runs `sweep_paste_dir(&paste_dir(), now)` once at launch. It is in the production binary only, so tests never touch the real `$TMPDIR`.
- Copy mode (F3): `on_paste` still returns before reading the clipboard. `copy_mode_keys_never_reach_the_session` now also pastes a Finder copy and asserts that nothing is written.
- **egui is unchanged.** Its paste path is egui's `InputEvent::Paste(text)` → `clipboard_action` → `encode_paste`, and it shares nothing new. `paste.rs` is used only by gpui. `kit/text_field.rs` still uses `text()`, so a Finder copy pasted into a text field gives the names, as before.

## Commits

- `dbc9d7a` gpui: ⌘V types copied files' paths and saves a pasted image to a temp path (Rex parity G2)

## Tests red → green

Core, 21 new tests in `terminal::paste::tests`. The first run used stub bodies: **18 failed, 3 passed.** The 3 that passed were `paste_dir_is_in_the_temp_dir`, `the_sweep_of_a_missing_dir_does_nothing` (the stub returned 0), and `a_temp_path_the_drop_rules_refuse_is_removed_and_reported`, which returns early on Windows (a tab in a name). After the implementation, all 21 pass.
- **Plan:**
  - `a_finder_copy_pastes_its_paths_not_the_file_names`
  - `every_paths_entry_is_joined`
  - `paths_win_over_an_image`
  - `text_alone_pastes_as_text_and_every_text_entry_is_joined`
  - `text_wins_over_an_image`
  - `an_image_alone_is_an_image`
  - `empty_entries_paste_nothing_and_fall_through`
- **Writer:**
  - `an_image_is_written_as_paste_ms_dot_ext_with_its_bytes` (name pattern, no overwrite, `-1` suffix)
  - `an_odd_extension_becomes_img`
  - `an_image_over_the_cap_is_refused_and_nothing_is_written` (cap constant = 50 MiB, test with cap 4)
  - `a_missing_parent_is_an_io_error`
  - `a_file_where_the_dir_should_be_is_refused`
  - `#[cfg(unix)] the_dir_is_0700_and_the_file_0600` (also tightens a 0755 dir)
  - `#[cfg(unix)] a_symlinked_dir_is_refused`
- **Sweep:**
  - `the_sweep_removes_pasted_images_older_than_24_hours_only` (25 h old goes; 23 h old, non-`paste-*` files and dirs stay)
  - `the_sweep_of_a_missing_dir_does_nothing`
  - `paste_dir_is_in_the_temp_dir`
- **Refusal reuse and resolve:**
  - `text_is_pasted_as_is`
  - `pasted_paths_reuse_the_drop_escaping_and_refusals` (output equals `dropped_paths_text`, including the fish C1 payload, the `ESC[201~` name and `\n`, which give `Skipped`)
  - `a_pasted_image_types_the_escaped_path_of_its_temp_file`
  - `an_image_that_cannot_be_written_or_is_too_large_types_nothing`
  - `a_temp_path_the_drop_rules_refuse_is_removed_and_reported`
  - `the_notices_name_the_paste`

All tests use `tempfile` dirs. None touch `$TMPDIR/22nd-paste`, HOME or the network.

gpui tests: written and cross-clippy'd, but **not run** (macOS only):
- `terminal_input.rs`:
  - `a_finder_copy_pastes_its_escaped_paths_not_the_names` (bracketed, with the fish payload)
  - `a_pasted_refused_name_types_the_rest_and_tells_the_owner` (`PasteRefused(Skipped(1))`; refused-only types nothing)
- `copy_mode.rs`: `copy_mode_keys_never_reach_the_session` (extended)
- Harness: `Harness::set_clipboard_files(&[..])` builds the item the way gpui's macOS reader does (paths, then the names).
- No gpui image test. It would write to the real `$TMPDIR`, and setting `TMPDIR` in a threaded test is racy. Core covers the image path.

## Gate (Windows host, Git Bash, `CARGO_BUILD_JOBS=4`)

- `cargo fmt --all -- --check` passes at the root and in `crates/app-gpui`.
- `cargo clippy --workspace --all-targets -- -D warnings` passes (target `22nd-targets/g2`).
- `cargo test -p twenty2nd-core --no-fail-fast`: 998 passed, 8 failed. The 8 are exactly the known G30 failures: `shell_spec_adds_shim_env`, `daemon_exe_is_sibling`, `lock_refuses_second_holder`, `a_tool_on_the_login_path_counts_as_installed_without_its_config_dir`, `settings_fixture_round_trips_bytes`, `layout_pane_cwd_is_optional`, `layout_fixture_round_trips_bytes`, `plan_covers_every_leaf_in_order`. Doc-tests: ok.
- gpui cross-clippy (`crates/app-gpui`, `--all-targets --target aarch64-apple-darwin -D warnings`, `gpui-mac-check`) passes.
- Extra: `cargo clippy -p twenty2nd-core --all-targets --target aarch64-apple-darwin -- -D warnings` passes. This type-checks the `cfg(unix)` code and tests, which the host never compiles.

## Run on the Mac

- `cargo test -p twenty2nd-core terminal::paste`, so that the two `cfg(unix)` permission and symlink tests run for real.
- In `crates/app-gpui`:
  - `cargo test --test terminal_input a_finder_copy_pastes a_pasted_refused_name paste_uses_bracketed mac_bracketed_paste`
  - `cargo test --test copy_mode copy_mode_keys_never_reach_the_session`
- The GPUI gate from the handoff (full `cargo test` in app-gpui, clippy).

## Mac hand check

1. Finder: select a file, ⌘C. In a 22nd pane:
   - In zsh, ⌘V types `/Users/…/name.ext ` (escaped, one trailing space). With two files, both are typed, space-separated.
   - In the Claude Code prompt, ⌘V on an image file: Claude shows it as an attached image.
2. Screenshot: ⌃⇧⌘4, drag a region, then ⌘V in the Claude prompt.
   - A path like `/var/folders/…/T/22nd-paste/paste-<ms>.png ` is typed, and Claude reads it as an image.
   - `ls -l "$TMPDIR/22nd-paste"` shows `drwx------` on the dir and `-rw-------` on the file.
   - Check also that Claude's own ⌃V image paste still works.
3. A file named `it's a "test" $x.png`: zsh gets `it\'s\ a\ \"test\"\ \$x.png` and `ls <pasted>` finds it. Repeat in **fish 4**, and paste a file named `x\';open -a Calculator;#`. It must be one inert word, and nothing opens.
4. In copy mode (⇧⌘X), ⌘V with a file or image on the clipboard: nothing is typed and no file appears in `22nd-paste`.
5. Plain text copy, then ⌘V: unchanged. A browser "Copy Image" that also carries a string pastes the string (see Design).
6. Cleanup: `touch -t <2 days ago> $TMPDIR/22nd-paste/paste-1.png`, then relaunch: the file is gone.

## Later

- **TIFF-only images.** Claude reads PNG, JPEG, GIF and WebP. A pasteboard with only TIFF is saved as `.tiff`, which Claude may not read. Converting it to PNG would need the `image` crate in app-gpui.
- **Image plus string.** gpui reads the string and stops, so such an image is never seen. Fixing this needs a gpui change or our own NSPasteboard read.
- **The write blocks the UI thread** (up to 50 MB) on ⌘V. Moving it to a background task is an option if it is ever noticeable.
- **Sweep timing.** The sweep runs only at launch, so a long-running app keeps the day's images until the next launch, as designed.
- **E4 review N1/N2** (fish noncharacters, bidi characters) are still open. They apply to pastes too, because both share `dropped_paths_text`.
- No README or `gpui-parity.md` row was updated. The controller can add one.

## Fix round 1 (review `task-G2-review.md`, verdict Ready to merge): commit `f752185`

- **M1, temp dir hardening** (`paste.rs` `check_parent`, `check_dir`, `prepare_dir`, `sweep_paste_dir`):
  - Both the writer and the launch sweep now require, on Unix:
    - `symlink_metadata(dir)` is a real directory (not a symlink);
    - `MetadataExt::uid()` equals `geteuid()` (an `extern "C"` declaration, the same style as `models/clock.rs`; no new dependency);
    - `mode & 0o777 == 0o700`;
    - the parent is not world-writable, unless it is sticky like `/tmp`. Nobody else can then rename the dir away and swap in their own, so the path-based open after the check cannot be raced. Opening the file with `openat` relative to the checked dir is therefore not needed.
  - An existing dir is no longer tightened. A dir with the wrong owner or mode is refused, and the image paste warns with `ImageNotSaved`.
  - A newly created dir is still set to 0700 whatever the umask.
  - The sweep cleans nothing unless every check passes. On Windows the check is only "real directory".
- **M3:** `on_paste` skips an image plan unless the pane can take input: it has a screen, has been laid out, and its session has not exited (`TerminalView::takes_input`). Nothing is saved or typed otherwise. Text and path pastes are unchanged.
- **M4, tests:**
  - Removed the tautological `paste_dir_is_in_the_temp_dir`.
  - New `#[cfg(unix)]` tests:
    - `the_sweep_never_follows_a_symlink` (a `paste-*` link to an old file outside: both survive; a symlinked dir: not swept);
    - `the_sweep_skips_a_dir_that_is_too_open` (0755: nothing removed; 0700: removed);
    - `a_world_writable_parent_needs_the_sticky_bit` (0777 refused, 01777 allowed).
  - `the_dir_is_0700_and_the_file_0600` now asserts that a 0755 dir is refused and left unchanged, instead of being tightened.
  - The owner check is not unit-tested, because that needs a second uid or root. On a Mac it can be checked by hand with `sudo mkdir -m 700 $TMPDIR/22nd-paste && sudo chown root …`.
  - gpui: `TerminalView` has a `paste_dir` field (production `paste_dir()`, tests use `set_paste_dir` behind `test-support`). New test `a_pasted_image_types_its_temp_path_unless_the_session_ended`: a PNG on the clipboard becomes one `paste-*.png` with its bytes, and its escaped path is typed; after the session exits, ⌘V types nothing and saves nothing. Harness helper `set_clipboard_png`.
- **M6:** a temp path refused by the drop rules now gives `ImageNotSaved`. The image notices read "Could not paste the image: its temp file could not be written." and "Could not paste the image: it is larger than 50 MB."
- **Red → green:**
  - On the host, `the_notices_name_the_paste` failed before the change and passes after it.
  - The Unix tests cannot run here. Read against the old code, each would fail: the 0755 dir was tightened, no parent check existed, the sweep followed a symlinked dir and cleaned a 0755 dir. They type-check through the Mac-target clippy below.
- **Gate:**
  - `cargo fmt --check` passes at the root and in app-gpui.
  - Workspace clippy `-D warnings` passes.
  - `cargo test -p twenty2nd-core --no-fail-fast`: 997 passed, 8 failed. The 8 are the same known G30 failures; one test was removed.
  - gpui cross-clippy (`aarch64-apple-darwin`, `--all-targets`) passes; `twenty2nd-gpui` was re-checked.
  - `cargo clippy -p twenty2nd-core --all-targets --target aarch64-apple-darwin -- -D warnings` passes.
- **Run on the Mac, added:**
  - `cargo test -p twenty2nd-core terminal::paste` (all `cfg(unix)` tests);
  - `cargo test --test terminal_input a_pasted_image_types_its_temp_path_unless_the_session_ended`.
- **Hand check, added:**
  - `chmod 755 $TMPDIR/22nd-paste`, then paste a screenshot: the warning appears and nothing is written. `chmod 700` and paste again: it works.
  - Paste a screenshot into an exited pane: no new file appears.
- **Not done (still later):** M2 (moving the write off the UI thread) and M5 (E4's N1/N2), as the review left them.
