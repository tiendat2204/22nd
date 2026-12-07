# Task G2 review: ⌘V pastes copied files and images as escaped paths

I reviewed `git diff 3fe4dc4...rx-g2` (commit `dbc9d7a`) by reading it. I did not run app-gpui.
- **What I checked against:** gpui was checked against the pinned zed `ce8287d`, in `crates/gpui_macos/src/pasteboard.rs:59-160` (`Pasteboard::read`, `read_string_from_pasteboard`), `crates/gpui/src/platform.rs:3367-3392` (`ClipboardItem::text`) and `:3457-3479` (`ImageFormat` order), plus the test platform's clipboard (`platform/test/platform.rs:796-802`).
- **Cargo:** I ran `cargo test -p twenty2nd-core --lib terminal::paste` on the Windows host. All 21 pass. The two `cfg(unix)` tests did not compile here, so they did not run.

## Critical

None.

## Important

None.

## Minor

### M1. The paste dir trusts whoever can write its parent. There is no owner check, the lstat → chmod → open sequence is path-based, and the sweep follows a symlinked dir
- **Where:**
  - `crates/core/src/terminal/paste.rs:158-181` (`prepare_dir`: lstat at `:166`, `set_permissions` at `:178`, then `dir.join(name)` opened at `:129`);
  - `:185-186` (`sweep_paste_dir` calls `fs::read_dir(dir)`, which follows a symlink).
- **What holds today:**
  - A symlink at the dir path is refused.
  - A dir that another user created is refused, but only implicitly: `chmod` fails with EPERM for a non-owner. No uid is compared.
  - On macOS, `$TMPDIR` is the per-user `/var/folders/…/T/`, which the user owns with mode 0700, so no other user can reach the parent.
  - When `TMPDIR` is unset, Rust std on Darwin falls back to `confstr(_CS_DARWIN_USER_TEMP_DIR)`, which is the same per-user dir, not `/tmp`. This is from memory of the std docs; I could not fetch the page.
  - app-gpui is macOS-only (`Cargo.toml:7`).
  - **So this cannot be reached with the default setup.**
- **Scenario when the parent is shared:** this happens when `TMPDIR=/tmp` is exported and the binary is started from that shell, or on a future Linux gpui build. Another local user can then do three things:
  - **Deny service.** They pre-create `/tmp/22nd-paste` (for example in an `@reboot` job). Every image paste then gives "could not be saved".
  - **Race the write.** They keep swapping their own dir for a symlink to a victim-owned dir. If lstat sees their dir and `chmod`/`open` then see the symlink, the chmod and the image land in the victim's dir. They then point the symlink at their own dir, which holds `paste-<ms>.png` files for every millisecond in a window. Claude then reads the attacker's image from the typed path, which is a prompt-injection route.
  - **Trick the sweep.** At launch, the sweep deletes `paste-*` files older than a day from wherever the symlink points.
- **Fix (one line):** in `prepare_dir` and in `sweep_paste_dir`, refuse unless `symlink_metadata(dir)` is a real dir whose `MetadataExt::uid()` matches the uid of the file just created (or `geteuid`) and whose `mode() & 0o077 == 0`. Better still, refuse a parent that is world-writable (`temp_dir()` with `mode() & 0o002 != 0`), which makes the race impossible.

### M2. A 50 MB image is written on the UI thread
- **Where:** `crates/app-gpui/src/terminal/view.rs:926` (`resolve_paste` runs inside `on_paste`).
- **Scenario:** a large Retina screenshot, or a huge PNG copied from Preview, then ⌘V. The write blocks a frame or more on a slow disk. Typical screenshots are a few MB, so this is usually invisible. gpui has already read every byte into memory before the cap check, so the cap only bounds the disk write. The report lists this under "Later".
- **Fix:** move `write_paste_image` into `cx.background_spawn` and feed the path when it finishes, if it is ever noticeable.

### M3. An image is saved even when nothing will receive the paste
- **Where:** `view.rs:926-936`. The write happens before `feed`, and the session may have exited, or `feed` may drop the batch.
- **Scenario:** ⌘V with a screenshot on the clipboard in an exited pane. A `paste-<ms>.png` is left in the dir until the next launch's sweep, 24 h or more later.
- **Fix:** skip the image plan when the session cannot take input. Otherwise accept it: the file is 0600 and in a private dir.

### M4. Test gaps
- `paste.rs:534` `paste_dir_is_in_the_temp_dir` repeats the implementation, so it can never fail. Drop it, or assert that the path does not lie under the 22nd home (`Paths`).
- The sweep's "regular files only, symlinks never followed" claim (`:198`) has no test. **Fix:** add a `#[cfg(unix)]` test with a `paste-x` symlink to an old file outside the dir. Assert that the link and its target both survive. Add a second one with a symlinked dir (this goes with M1).
- Nothing pins down the umask behaviour. A test that sets umask 0 needs a process-wide call, so it is fine to leave out. The 0700/0600 test (`:466`) already covers the normal case.
- There is no gpui test for the image route. The report's reason is sound: the test would touch the real `$TMPDIR`, and setting `TMPDIR` in a threaded test is racy. **Fix (optional):** give `TerminalView` a `paste_dir` field (production `paste_dir()`, tests a tempdir). One gpui test could then cover image → `PasteRefused(ImageTooLarge)` and image → typed path.

### M5. Carried over from E4: N1 and N2 (fish noncharacters U+FDD0–FDEF and U+FFFE–FFFF, and bidi overrides) are still open
- **Where:** `crates/core/src/terminal/input.rs:368-389`.
- **What changes:** pasting now reaches the same escaper, so the clipboard joins file drops as a source of names. Finder names are still the only realistic way in.
- **Fix:** refuse those code points in `dropped_paths_text` as control characters are refused. This covers both drop and paste.

### M6. The notice is odd when an image's temp path is refused
- **Where:** `paste.rs:269-274`.
- **Scenario:** a `$TMPDIR` containing a control character. The user is told "Skipped 1 pasted file: its name has a control character…" about a screenshot. This is very unlikely.
- **Fix:** map it to `ImageNotSaved` instead of `Skipped(1)`.

## Checked and fine

- **Injection: paths go through E4 unchanged.**
  - `resolve_capped` calls `dropped_paths_text` for both copied paths and the image's temp path (`paste.rs:253-260`). No new quoting is used. The refusals and the `skipped` count are E4's.
  - **Non-UTF-8:** gpui on macOS builds paths from NSString `UTF8String` with `to_string_lossy` (`pasteboard.rs:74-79`), so it cannot produce a non-UTF-8 path. The `to_str` refusal stays as a defence.
  - **A newline or ESC in a name** is refused and counted. Both the core test and the gpui test check this, the latter with the fish C1 payload and `ESC[201~`.
  - **A leading `-`:**
    - Finder writes absolute paths, so a `-` can only follow a `/`.
    - Another app could write a relative `-rf` into `NSFilenamesPboardType`, and it would be typed bare. That app already controls the clipboard and could put the same text in the plain string, so this adds no risk.
    - Optionally, filter out `!path.is_absolute()`.
  - **A copied symlink** types the link's own path, the same as a drop, with no resolution. That is correct.
- **Bracketed paste:**
  - Paths and the image path go out as one `InputEvent::Paste`, so mode 2004 applies exactly as for E4 drops and plain text.
  - `encode_paste` strips ESC (E4 M2 pinned this).
  - Bracketed paste does not make the words any safer once Enter is pressed. The escaping does that.
- **G2 also closes an old hole:** before G2, gpui's `text()` (`platform.rs:3379-3386`) fell back to concatenating `ExternalPaths` unescaped and with no separator whenever the pasteboard had paths but no string. G2's plan never takes that route.
- **Plain text is unchanged.** It is joined the same way as `text()` and pasted byte for byte.
- **Temp image writer:**
  - The dir is made by `DirBuilder` with mode 0700 at mkdir, and the file is opened with `OpenOptions` mode 0600 at open, so neither is chmod'ed into place. Umask can only remove bits, so there is no window in which the file is readable.
  - `create_new` (O_CREAT|O_EXCL) refuses an existing file and a dangling or planted symlink at the final name. On EEXIST it moves on to the `-n` suffix, up to 1000 tries. That handles a clash in the same millisecond, and the instance lock rules out a second writer anyway.
  - The cap is checked before `prepare_dir`, so a refused image creates nothing (tested).
  - The `ext` comes from gpui's fixed table and is also reduced to 1–8 ASCII alphanumerics, so no traversal is possible.
  - A partial write removes the file.
  - The macOS temp path (`/var/folders/xx/…/T/22nd-paste/paste-<ms>.png`) contains only safe-set characters.
- **Sweep:**
  - `DirEntry::metadata` does not follow symlinks on Unix, and `is_file()` skips links and dirs.
  - `remove_file` (unlink) never follows a link, so there is no TOCTOU between the check and the remove inside our own dir.
  - Files whose mtime is in the future are kept.
  - The sweep runs only from `main.rs` in the production binary. No test reaches the real `$TMPDIR/22nd-paste`. Every core test uses `tempfile`. The gpui tests put only strings and paths on the test platform's in-memory clipboard, so they never take the image route.
- **gpui mapping:**
  - `Pasteboard::read` returns `[ExternalPaths, String?]` when `NSFilenamesPboardType` is present. Otherwise it returns `[String]` if `public.utf8-plain-text` is present. Otherwise it returns the first `[Image]` in `ImageFormat` order (Png, Jpeg, Webp, Gif, Svg, Bmp, Tiff, Ico, Pnm).
  - `paste_plan`'s order, paths > text > image, matches this. The plan does not depend on entry order, which is tested.
  - `Harness::set_clipboard_files` builds the same `[ExternalPaths, String(names)]` shape.
- **`PasteRefused`:**
  - It is emitted before the partial text is fed, and only when something was refused.
  - The shell routes it to `shell.warn(why.notice())`.
  - `TerminalEvent` stays `Copy`, because `PasteRefusal` is `Copy`.
  - `Skipped(0)` is never emitted.
- **Copy mode:**
  - The menu's Paste dispatches the same `Paste` action (`menu.rs:128`) into `on_paste`.
  - The `in_copy_mode()` return comes before `read_from_clipboard`, so nothing is typed and no image is written.
  - The extended `copy_mode_keys_never_reach_the_session` covers a Finder copy.
- **Rules:**
  - egui is untouched. `dropped_skip_notice` keeps its exact text through `skip_notice("dropped", n)`.
  - There is no SharedCore access in the new code (`on_paste` uses `feed` as before).
  - No proto files changed, so protocol 7 stands.
  - No new crates were added, so there is no GPL.
  - Nothing is logged in `paste.rs`, `on_paste` or the `main.rs` sweep.
  - The paste dir is never under the 22nd home.
- **Merge seams:**
  - `git merge-tree --write-tree gpui-port rx-g2` is clean (`4baeda9`). gpui-port is still at 3fe4dc4, with G7 already in.
  - Against the in-flight `rx-g5` (`da1e7f2`) and `rx-g6` (`96268b9`) it is also clean. Neither touches `on_paste`, `TerminalEvent`, the shell's event match, `set_clipboard` or `skip_notice`, so I see no semantic overlap.
  - G3 will touch `view.rs` near the mouse handlers, not `on_paste`.

## Mac checks to add to the report's hand check
- Run `TMPDIR=/tmp ./22nd-gpui` once with `/tmp/22nd-paste` pre-created by another user. The image paste must say "could not be saved", and nothing may be written there. This is the M1 behaviour today.
- `cargo test -p twenty2nd-core terminal::paste` on the Mac runs the two `cfg(unix)` tests.

## Verdict: Ready to merge

Nothing blocks. M1 is a cheap hardening (an owner and mode check on the dir, plus an lstat in the sweep). It matters only once `$TMPDIR` can be shared, but it should be done before any non-macOS gpui build. M4's symlink sweep test belongs with it. M2, M3, M5 and M6 can be logged as follow-ups.
