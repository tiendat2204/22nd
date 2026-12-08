//! G2: what ⌘V types in a terminal when the clipboard holds files or an image (Rex types the
//! paths of files "dropped on or pasted into a terminal"; turning a pasted image into a temp
//! file is an inference, as Claude Code reads an image from a typed path).
//!
//! - Files (a Finder copy) type their escaped paths, through E4's [`dropped_paths_text`], with
//!   its refusals (a control character, a non-UTF-8 or an empty name).
//! - An image (a screenshot copied with ⌃⇧⌘4) is written to `$TMPDIR/22nd-paste/paste-<ms>.<ext>`
//!   (dir 0700, file 0600 on Unix) and its escaped path is typed. Files older than
//!   [`PASTE_KEEP`] go at launch ([`sweep_paste_dir`]).
//! - Anything else pastes its text as before.
//!
//! The image bytes are never logged; nothing here logs at all.

use super::input::{dropped_paths_text, skip_notice};
use std::fs;
use std::io::{self, Write as _};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// One entry of the clipboard, as the frontend reads it (gpui's `ClipboardEntry`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ClipEntry {
    Text(String),
    Paths(Vec<PathBuf>),
    /// Encoded image bytes and their file extension without the dot (`png`, `jpg`, …).
    Image {
        bytes: Vec<u8>,
        ext: &'static str,
    },
}

/// What a paste does ([`paste_plan`]).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PastePlan {
    Text(String),
    Paths(Vec<PathBuf>),
    Image { bytes: Vec<u8>, ext: &'static str },
}

/// What a paste of `entries` does, or `None` when there is nothing to paste.
///
/// Paths win over the pasteboard string: for a Finder copy the string is only the file names
/// (gpui reads both). Text wins over an image, as gpui's own read order does (macOS gives an
/// image only when the pasteboard has no string). Every text entry is joined, as gpui's
/// `ClipboardItem::text`; so are every paths entry's paths.
pub fn paste_plan(entries: Vec<ClipEntry>) -> Option<PastePlan> {
    let mut paths = Vec::new();
    let mut text = String::new();
    let mut image = None;
    for entry in entries {
        match entry {
            ClipEntry::Paths(p) => paths.extend(p),
            ClipEntry::Text(t) => text.push_str(&t),
            ClipEntry::Image { bytes, ext } if image.is_none() && !bytes.is_empty() => {
                image = Some(PastePlan::Image { bytes, ext });
            }
            ClipEntry::Image { .. } => {}
        }
    }
    if !paths.is_empty() {
        Some(PastePlan::Paths(paths))
    } else if !text.is_empty() {
        Some(PastePlan::Text(text))
    } else {
        image
    }
}

/// Images larger than this are refused ([`PasteRefusal::ImageTooLarge`]).
pub const PASTE_IMAGE_MAX: usize = 50 * 1024 * 1024;

/// Pasted images older than this are removed at launch.
pub const PASTE_KEEP: Duration = Duration::from_secs(24 * 60 * 60);

/// Where pasted images go: `22nd-paste` in the temp dir (`$TMPDIR` on Unix), never under the
/// 22nd home.
pub fn paste_dir() -> PathBuf {
    std::env::temp_dir().join("22nd-paste")
}

/// Why a pasted image was not written.
#[derive(Debug)]
pub enum ImageWriteError {
    /// Larger than the cap.
    TooLarge,
    Io(io::Error),
}

/// Write the pasted image `bytes` to `dir` (created 0700 if missing) as
/// `paste-<ms since the epoch at now>.<ext>`, 0600, never over an existing file (a second
/// paste in the same millisecond gets `paste-<ms>-1.<ext>`). An `ext` that is not 1–8 ASCII
/// letters or digits becomes `img`. On Unix the dir must pass [`check_dir`]: it is never
/// tightened or reused when someone else could have made it.
pub fn write_paste_image(
    dir: &Path,
    bytes: &[u8],
    ext: &str,
    now: SystemTime,
) -> Result<PathBuf, ImageWriteError> {
    write_image_capped(dir, bytes, ext, now, PASTE_IMAGE_MAX)
}

fn write_image_capped(
    dir: &Path,
    bytes: &[u8],
    ext: &str,
    now: SystemTime,
    max: usize,
) -> Result<PathBuf, ImageWriteError> {
    if bytes.len() > max {
        return Err(ImageWriteError::TooLarge);
    }
    prepare_dir(dir).map_err(ImageWriteError::Io)?;
    let ext = safe_ext(ext);
    let ms = now
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis();
    for n in 0..1000u32 {
        let name = match n {
            0 => format!("paste-{ms}.{ext}"),
            n => format!("paste-{ms}-{n}.{ext}"),
        };
        let path = dir.join(name);
        let mut options = fs::OpenOptions::new();
        // `create_new` is O_EXCL: never an existing file, never through a symlink.
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let mut file = match options.open(&path) {
            Ok(f) => f,
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(ImageWriteError::Io(e)),
        };
        if let Err(e) = file.write_all(bytes).and_then(|()| file.flush()) {
            drop(file);
            let _ = fs::remove_file(&path);
            return Err(ImageWriteError::Io(e));
        }
        return Ok(path);
    }
    Err(ImageWriteError::Io(io::Error::from(
        io::ErrorKind::AlreadyExists,
    )))
}

/// `ext` if it is 1–8 ASCII letters or digits, else `img`: it ends up in a file name.
fn safe_ext(ext: &str) -> &str {
    let ok = (1..=8).contains(&ext.len()) && ext.bytes().all(|b| b.is_ascii_alphanumeric());
    if ok {
        ext
    } else {
        "img"
    }
}

/// Make `dir` (its parent must exist) a real directory, 0700 on Unix, then [`check_dir`] it.
/// A dir we just made is set to 0700 whatever the umask; an existing one is used as it is.
fn prepare_dir(dir: &Path) -> io::Result<()> {
    check_parent(dir)?;
    #[cfg_attr(not(unix), allow(unused_mut, reason = "the mode is Unix-only"))]
    let mut builder = fs::DirBuilder::new();
    #[cfg(unix)]
    std::os::unix::fs::DirBuilderExt::mode(&mut builder, 0o700);
    match builder.create(dir) {
        Ok(()) => {
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt as _;
                fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
            }
        }
        Err(e) if e.kind() == io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e),
    }
    check_dir(dir)
}

fn refused(why: &str) -> io::Error {
    io::Error::new(io::ErrorKind::PermissionDenied, format!("paste dir: {why}"))
}

/// Unix: nobody else can rename `dir` away and put their own in its place, as its parent is
/// neither group- nor world-writable, or is sticky (`/tmp`). macOS's `$TMPDIR` is the user's
/// own 0700 dir.
fn check_parent(dir: &Path) -> io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        let parent = dir
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let mode = fs::metadata(parent)?.mode();
        // Group-writable counts too: a group member could swap the dir as well.
        if mode & 0o022 != 0 && mode & 0o1000 == 0 {
            return Err(refused(
                "its parent is group- or world-writable and not sticky",
            ));
        }
    }
    #[cfg(not(unix))]
    let _ = dir;
    Ok(())
}

/// `dir` is a real directory (not a symlink); on Unix also ours (the effective uid) and 0700.
/// The writer and the sweep both refuse anything else, so a dir someone else made or opened
/// up is never written to or cleaned.
fn check_dir(dir: &Path) -> io::Result<()> {
    let meta = fs::symlink_metadata(dir)?;
    if !meta.is_dir() {
        return Err(refused("not a directory"));
    }
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt as _;
        extern "C" {
            fn geteuid() -> u32;
        }
        // SAFETY: geteuid takes nothing, cannot fail, and `uid_t` is u32 on macOS and Linux.
        let me = unsafe { geteuid() };
        if meta.uid() != me {
            return Err(refused("owned by another user"));
        }
        if meta.mode() & 0o777 != 0o700 {
            return Err(refused("not mode 0700"));
        }
    }
    Ok(())
}

/// Remove the pasted images (`paste-*` regular files) in `dir` last modified at least
/// [`PASTE_KEEP`] before `now`. Returns how many went; errors are skipped. A `dir` that fails
/// the writer's checks (a symlink, not ours, not 0700, a parent anyone can rename it in) is
/// left alone.
pub fn sweep_paste_dir(dir: &Path, now: SystemTime) -> usize {
    if check_parent(dir).and_then(|()| check_dir(dir)).is_err() {
        return 0;
    }
    let Ok(entries) = fs::read_dir(dir) else {
        return 0;
    };
    let mut removed = 0;
    for entry in entries.flatten() {
        let is_paste = entry
            .file_name()
            .to_str()
            .is_some_and(|n| n.starts_with("paste-"));
        if !is_paste {
            continue;
        }
        // `DirEntry::metadata` does not follow symlinks: only regular files go.
        let Ok(meta) = entry.metadata() else {
            continue;
        };
        let old = meta
            .modified()
            .ok()
            .and_then(|m| now.duration_since(m).ok())
            .is_some_and(|age| age >= PASTE_KEEP);
        if meta.is_file() && old && fs::remove_file(entry.path()).is_ok() {
            removed += 1;
        }
    }
    removed
}

/// Why a paste typed less than the clipboard held; its Warning is [`PasteRefusal::notice`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PasteRefusal {
    /// Paths refused by [`dropped_paths_text`].
    Skipped(usize),
    ImageTooLarge,
    /// The temp file could not be written, or its path could not be typed.
    ImageNotSaved,
}

impl PasteRefusal {
    /// The status-line warning.
    pub fn notice(self) -> String {
        match self {
            PasteRefusal::Skipped(n) => skip_notice("pasted", n).unwrap_or_default(),
            PasteRefusal::ImageTooLarge => format!(
                "Could not paste the image: it is larger than {} MB.",
                PASTE_IMAGE_MAX / (1024 * 1024)
            ),
            PasteRefusal::ImageNotSaved => {
                "Could not paste the image: its temp file could not be written.".to_owned()
            }
        }
    }
}

/// What a paste types, and the refusal to show, if any.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PasteOut {
    /// The text to paste (bracketed paste applies); empty when nothing is typed.
    pub text: String,
    pub refused: Option<PasteRefusal>,
}

/// Carry out `plan`: text as is, paths escaped, an image written to `dir` and its path escaped.
pub fn resolve_paste(plan: PastePlan, dir: &Path, now: SystemTime) -> PasteOut {
    resolve_capped(plan, dir, now, PASTE_IMAGE_MAX)
}

fn resolve_capped(plan: PastePlan, dir: &Path, now: SystemTime, max: usize) -> PasteOut {
    let typed = |paths: &[PathBuf]| {
        let dropped = dropped_paths_text(paths);
        let refused = (dropped.skipped > 0).then_some(PasteRefusal::Skipped(dropped.skipped));
        PasteOut {
            text: dropped.text,
            refused,
        }
    };
    match plan {
        PastePlan::Text(text) => PasteOut {
            text,
            refused: None,
        },
        PastePlan::Paths(paths) => typed(&paths),
        PastePlan::Image { bytes, ext } => match write_image_capped(dir, &bytes, ext, now, max) {
            Ok(path) => {
                let text = dropped_paths_text(std::slice::from_ref(&path)).text;
                if text.is_empty() {
                    // The temp path itself is refused (a control character in `$TMPDIR`):
                    // leave nothing behind, and speak of the image, not of a file.
                    let _ = fs::remove_file(&path);
                    return PasteOut {
                        text,
                        refused: Some(PasteRefusal::ImageNotSaved),
                    };
                }
                PasteOut {
                    text,
                    refused: None,
                }
            }
            Err(e) => PasteOut {
                text: String::new(),
                refused: Some(match e {
                    ImageWriteError::TooLarge => PasteRefusal::ImageTooLarge,
                    ImageWriteError::Io(_) => PasteRefusal::ImageNotSaved,
                }),
            },
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn text(s: &str) -> ClipEntry {
        ClipEntry::Text(s.to_owned())
    }

    fn paths(p: &[&str]) -> ClipEntry {
        ClipEntry::Paths(p.iter().map(PathBuf::from).collect())
    }

    fn png(bytes: &[u8]) -> ClipEntry {
        ClipEntry::Image {
            bytes: bytes.to_vec(),
            ext: "png",
        }
    }

    fn ms(now: SystemTime) -> u128 {
        now.duration_since(UNIX_EPOCH).unwrap().as_millis()
    }

    fn name(p: &Path) -> String {
        p.file_name().unwrap().to_str().unwrap().to_owned()
    }

    // ---- paste_plan

    #[test]
    fn a_finder_copy_pastes_its_paths_not_the_file_names() {
        // gpui on macOS: ExternalPaths first, then the pasteboard string (the names).
        let plan = paste_plan(vec![paths(&["/Users/me/a b.txt"]), text("a b.txt")]);
        assert_eq!(
            plan,
            Some(PastePlan::Paths(vec![PathBuf::from("/Users/me/a b.txt")]))
        );
        // The order of the entries does not matter.
        let plan = paste_plan(vec![text("a b.txt"), paths(&["/x"])]);
        assert_eq!(plan, Some(PastePlan::Paths(vec![PathBuf::from("/x")])));
    }

    #[test]
    fn every_paths_entry_is_joined() {
        let plan = paste_plan(vec![paths(&["/a", "/b"]), paths(&["/c"])]);
        assert_eq!(
            plan,
            Some(PastePlan::Paths(
                ["/a", "/b", "/c"].iter().map(PathBuf::from).collect()
            ))
        );
    }

    #[test]
    fn paths_win_over_an_image() {
        let plan = paste_plan(vec![png(b"icon"), paths(&["/a.png"])]);
        assert_eq!(plan, Some(PastePlan::Paths(vec![PathBuf::from("/a.png")])));
    }

    #[test]
    fn text_alone_pastes_as_text_and_every_text_entry_is_joined() {
        assert_eq!(
            paste_plan(vec![text("echo hi")]),
            Some(PastePlan::Text("echo hi".into()))
        );
        assert_eq!(
            paste_plan(vec![text("a"), text("b")]),
            Some(PastePlan::Text("ab".into()))
        );
    }

    #[test]
    fn text_wins_over_an_image() {
        assert_eq!(
            paste_plan(vec![png(b"x"), text("t")]),
            Some(PastePlan::Text("t".into()))
        );
    }

    #[test]
    fn an_image_alone_is_an_image() {
        assert_eq!(
            paste_plan(vec![png(b"\x89PNG")]),
            Some(PastePlan::Image {
                bytes: b"\x89PNG".to_vec(),
                ext: "png"
            })
        );
    }

    #[test]
    fn empty_entries_paste_nothing_and_fall_through() {
        assert_eq!(paste_plan(vec![]), None);
        assert_eq!(paste_plan(vec![text(""), paths(&[]), png(b"")]), None);
        // No paths: the text goes.
        assert_eq!(
            paste_plan(vec![paths(&[]), text("t")]),
            Some(PastePlan::Text("t".into()))
        );
        // No text: the image goes.
        assert_eq!(
            paste_plan(vec![text(""), png(b"i")]),
            Some(PastePlan::Image {
                bytes: b"i".to_vec(),
                ext: "png"
            })
        );
    }

    // ---- write_paste_image

    #[test]
    fn an_image_is_written_as_paste_ms_dot_ext_with_its_bytes() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("22nd-paste");
        let now = SystemTime::now();
        let path = write_paste_image(&dir, b"\x89PNG..", "png", now).unwrap();
        assert_eq!(path.parent(), Some(dir.as_path()));
        assert_eq!(name(&path), format!("paste-{}.png", ms(now)));
        assert_eq!(fs::read(&path).unwrap(), b"\x89PNG..");

        // The same millisecond never overwrites.
        let second = write_paste_image(&dir, b"two", "jpg", now).unwrap();
        assert_eq!(name(&second), format!("paste-{}.jpg", ms(now)));
        let third = write_paste_image(&dir, b"three", "png", now).unwrap();
        assert_eq!(name(&third), format!("paste-{}-1.png", ms(now)));
        assert_eq!(fs::read(&path).unwrap(), b"\x89PNG..");
        assert_eq!(fs::read(&third).unwrap(), b"three");
    }

    #[test]
    fn an_odd_extension_becomes_img() {
        let tmp = tempfile::tempdir().unwrap();
        // The writer makes its own 0700 dir: `tempdir()` itself is 0755 on Unix (umask 022),
        // which the writer rightly refuses.
        let dir = tmp.path().join("22nd-paste");
        let now = SystemTime::now();
        for ext in ["", "../x", "p ng", "toolongext", "png/"] {
            let path = write_paste_image(&dir, b"x", ext, now).unwrap();
            assert!(name(&path).ends_with(".img"), "{ext:?} -> {path:?}");
            assert_eq!(path.parent(), Some(dir.as_path()));
        }
        for ext in ["png", "jpg", "webp", "tiff", "gif"] {
            let path = write_paste_image(&dir, b"x", ext, now).unwrap();
            assert!(name(&path).ends_with(&format!(".{ext}")));
        }
    }

    #[test]
    fn an_image_over_the_cap_is_refused_and_nothing_is_written() {
        assert_eq!(PASTE_IMAGE_MAX, 50 * 1024 * 1024);
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("22nd-paste");
        let now = SystemTime::now();
        let err = write_image_capped(&dir, b"12345", "png", now, 4).unwrap_err();
        assert!(matches!(err, ImageWriteError::TooLarge), "{err:?}");
        assert!(!dir.exists(), "nothing created for a refused image");
        // At the cap is fine.
        let path = write_image_capped(&dir, b"1234", "png", now, 4).unwrap();
        assert_eq!(fs::read(path).unwrap(), b"1234");
    }

    #[test]
    fn a_missing_parent_is_an_io_error() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("gone").join("22nd-paste");
        let err = write_paste_image(&dir, b"x", "png", SystemTime::now()).unwrap_err();
        assert!(matches!(err, ImageWriteError::Io(_)), "{err:?}");
    }

    #[test]
    fn a_file_where_the_dir_should_be_is_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("22nd-paste");
        fs::write(&dir, b"not a dir").unwrap();
        let err = write_paste_image(&dir, b"x", "png", SystemTime::now()).unwrap_err();
        assert!(matches!(err, ImageWriteError::Io(_)), "{err:?}");
        assert_eq!(fs::read(&dir).unwrap(), b"not a dir");
    }

    #[cfg(unix)]
    #[test]
    fn the_dir_is_0700_and_the_file_0600() {
        use std::os::unix::fs::PermissionsExt as _;
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("22nd-paste");
        let path = write_paste_image(&dir, b"x", "png", SystemTime::now()).unwrap();
        let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode(&dir), 0o700);
        assert_eq!(mode(&path), 0o600);

        // A dir left wider open (by hand, or by someone else) is refused, never tightened.
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
        let err = write_paste_image(&dir, b"y", "jpg", SystemTime::now()).unwrap_err();
        assert!(matches!(err, ImageWriteError::Io(_)), "{err:?}");
        assert_eq!(mode(&dir), 0o755);
        assert_eq!(
            fs::read_dir(&dir).unwrap().count(),
            1,
            "nothing new written"
        );
    }

    #[cfg(unix)]
    #[test]
    fn a_world_writable_parent_needs_the_sticky_bit() {
        use std::os::unix::fs::PermissionsExt as _;
        let tmp = tempfile::tempdir().unwrap();
        let parent = tmp.path().join("shared");
        fs::create_dir(&parent).unwrap();
        let dir = parent.join("22nd-paste");
        // Anyone could swap the dir out of a world-writable parent: refused.
        fs::set_permissions(&parent, fs::Permissions::from_mode(0o777)).unwrap();
        let err = write_paste_image(&dir, b"x", "png", SystemTime::now()).unwrap_err();
        assert!(matches!(err, ImageWriteError::Io(_)), "{err:?}");
        assert!(!dir.exists());
        // Sticky, as /tmp: only the owner can rename or remove the dir.
        fs::set_permissions(&parent, fs::Permissions::from_mode(0o1777)).unwrap();
        write_paste_image(&dir, b"x", "png", SystemTime::now()).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_group_writable_parent_needs_the_sticky_bit() {
        use std::os::unix::fs::PermissionsExt as _;
        let tmp = tempfile::tempdir().unwrap();
        let parent = tmp.path().join("shared");
        fs::create_dir(&parent).unwrap();
        let dir = parent.join("22nd-paste");
        // A group member could swap the dir out of a 0770 parent: refused, by the writer...
        fs::set_permissions(&parent, fs::Permissions::from_mode(0o770)).unwrap();
        let err = write_paste_image(&dir, b"x", "png", SystemTime::now()).unwrap_err();
        assert!(matches!(err, ImageWriteError::Io(_)), "{err:?}");
        assert!(!dir.exists());
        // ...and by the sweep, even for a 0700 dir of ours with an old paste in it.
        fs::create_dir(&dir).unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
        let old = dir.join("paste-1.png");
        fs::write(&old, b"x").unwrap();
        age(&old, PASTE_KEEP * 2);
        assert_eq!(sweep_paste_dir(&dir, SystemTime::now()), 0);
        assert!(old.exists());
        // Sticky: only the owner can rename or remove the dir.
        fs::set_permissions(&parent, fs::Permissions::from_mode(0o1770)).unwrap();
        assert_eq!(sweep_paste_dir(&dir, SystemTime::now()), 1);
        write_paste_image(&dir, b"x", "png", SystemTime::now()).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_symlinked_dir_is_refused() {
        let tmp = tempfile::tempdir().unwrap();
        let elsewhere = tmp.path().join("elsewhere");
        fs::create_dir(&elsewhere).unwrap();
        let dir = tmp.path().join("22nd-paste");
        std::os::unix::fs::symlink(&elsewhere, &dir).unwrap();
        let err = write_paste_image(&dir, b"x", "png", SystemTime::now()).unwrap_err();
        assert!(matches!(err, ImageWriteError::Io(_)), "{err:?}");
        assert_eq!(fs::read_dir(&elsewhere).unwrap().count(), 0);
    }

    // ---- sweep_paste_dir

    fn age(path: &Path, by: Duration) {
        let f = fs::File::options().write(true).open(path).unwrap();
        f.set_modified(SystemTime::now() - by).unwrap();
    }

    #[test]
    fn the_sweep_removes_pasted_images_older_than_24_hours_only() {
        let tmp = tempfile::tempdir().unwrap();
        // A dir the writer would accept: `tempdir()` itself is 0755 on Unix (umask 022), and
        // the sweep rightly leaves a dir that open alone.
        let dir = &tmp.path().join("22nd-paste");
        fs::create_dir(dir).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            fs::set_permissions(dir, fs::Permissions::from_mode(0o700)).unwrap();
        }
        let old = dir.join("paste-1.png");
        let fresh = dir.join("paste-2.png");
        let other = dir.join("notes.txt");
        let sub = dir.join("paste-dir");
        for p in [&old, &fresh, &other] {
            fs::write(p, b"x").unwrap();
        }
        fs::create_dir(&sub).unwrap();
        age(&old, PASTE_KEEP + Duration::from_secs(60));
        age(&fresh, PASTE_KEEP - Duration::from_secs(60));
        age(&other, PASTE_KEEP * 3);

        assert_eq!(sweep_paste_dir(dir, SystemTime::now()), 1);
        assert!(!old.exists());
        assert!(fresh.exists());
        assert!(other.exists(), "only paste-* files go");
        assert!(sub.exists(), "never a directory");
    }

    #[test]
    fn the_sweep_of_a_missing_dir_does_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        assert_eq!(
            sweep_paste_dir(&tmp.path().join("22nd-paste"), SystemTime::now()),
            0
        );
    }

    #[cfg(unix)]
    #[test]
    fn the_sweep_never_follows_a_symlink() {
        use std::os::unix::fs::PermissionsExt as _;
        let tmp = tempfile::tempdir().unwrap();
        let outside = tmp.path().join("outside");
        fs::create_dir(&outside).unwrap();
        let victim = outside.join("paste-victim.png");
        fs::write(&victim, b"x").unwrap();
        age(&victim, PASTE_KEEP * 2);

        // A `paste-*` symlink in the dir to an old file elsewhere: both stay.
        let dir = tmp.path().join("22nd-paste");
        fs::create_dir(&dir).unwrap();
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
        let link = dir.join("paste-link.png");
        std::os::unix::fs::symlink(&victim, &link).unwrap();
        assert_eq!(sweep_paste_dir(&dir, SystemTime::now()), 0);
        assert!(fs::symlink_metadata(&link).is_ok());
        assert!(victim.exists());

        // The dir itself a symlink: not swept.
        fs::set_permissions(&outside, fs::Permissions::from_mode(0o700)).unwrap();
        let linked = tmp.path().join("linked");
        std::os::unix::fs::symlink(&outside, &linked).unwrap();
        assert_eq!(sweep_paste_dir(&linked, SystemTime::now()), 0);
        assert!(victim.exists());
    }

    #[cfg(unix)]
    #[test]
    fn the_sweep_skips_a_dir_that_is_too_open() {
        use std::os::unix::fs::PermissionsExt as _;
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("22nd-paste");
        fs::create_dir(&dir).unwrap();
        let old = dir.join("paste-1.png");
        fs::write(&old, b"x").unwrap();
        age(&old, PASTE_KEEP * 2);
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o755)).unwrap();
        assert_eq!(sweep_paste_dir(&dir, SystemTime::now()), 0);
        assert!(old.exists());
        fs::set_permissions(&dir, fs::Permissions::from_mode(0o700)).unwrap();
        assert_eq!(sweep_paste_dir(&dir, SystemTime::now()), 1);
    }

    // ---- resolve_paste

    #[test]
    fn text_is_pasted_as_is() {
        let tmp = tempfile::tempdir().unwrap();
        let out = resolve_paste(
            PastePlan::Text("a b\n".into()),
            tmp.path(),
            SystemTime::now(),
        );
        assert_eq!(
            out,
            PasteOut {
                text: "a b\n".into(),
                refused: None
            }
        );
    }

    #[test]
    fn pasted_paths_reuse_the_drop_escaping_and_refusals() {
        let tmp = tempfile::tempdir().unwrap();
        let list = vec![
            PathBuf::from("/Users/me/it's a b.png"),
            PathBuf::from("/tmp/x\\';open -a Calculator;#"),
            PathBuf::from("/tmp/two\nlines"),
        ];
        let out = resolve_paste(
            PastePlan::Paths(list.clone()),
            tmp.path(),
            SystemTime::now(),
        );
        let dropped = dropped_paths_text(&list);
        assert_eq!(out.text, dropped.text);
        assert_eq!(
            out.text,
            r"/Users/me/it\'s\ a\ b.png /tmp/x\\\'\;open\ -a\ Calculator\;\# "
        );
        assert_eq!(out.refused, Some(PasteRefusal::Skipped(1)));
        assert_eq!(
            fs::read_dir(tmp.path()).unwrap().count(),
            0,
            "paths write nothing"
        );

        let all_bad = resolve_paste(
            PastePlan::Paths(vec!["/tmp/\x1b[201~".into()]),
            tmp.path(),
            SystemTime::now(),
        );
        assert_eq!(all_bad.text, "");
        assert_eq!(all_bad.refused, Some(PasteRefusal::Skipped(1)));

        let fine = resolve_paste(
            PastePlan::Paths(vec!["/tmp/ok.png".into()]),
            tmp.path(),
            SystemTime::now(),
        );
        assert_eq!(fine.text, "/tmp/ok.png ");
        assert_eq!(fine.refused, None);
    }

    #[test]
    fn a_pasted_image_types_the_escaped_path_of_its_temp_file() {
        let tmp = tempfile::tempdir().unwrap();
        // A temp dir with a space in it is escaped like any path.
        let dir = tmp.path().join("my tmp").join("22nd-paste");
        fs::create_dir(dir.parent().unwrap()).unwrap();
        let now = SystemTime::now();
        let out = resolve_paste(
            PastePlan::Image {
                bytes: b"\x89PNG".to_vec(),
                ext: "png",
            },
            &dir,
            now,
        );
        let file = dir.join(format!("paste-{}.png", ms(now)));
        assert_eq!(fs::read(&file).unwrap(), b"\x89PNG");
        assert_eq!(out.refused, None);
        assert_eq!(out.text, dropped_paths_text(&[file]).text);
        assert!(out.text.contains(r"my\ tmp/22nd-paste/paste-") || cfg!(windows));
        assert!(out.text.ends_with(".png "));
    }

    #[test]
    fn an_image_that_cannot_be_written_or_is_too_large_types_nothing() {
        let tmp = tempfile::tempdir().unwrap();
        let image = || PastePlan::Image {
            bytes: b"12345".to_vec(),
            ext: "png",
        };
        let dir = tmp.path().join("22nd-paste");
        let out = resolve_capped(image(), &dir, SystemTime::now(), 4);
        assert_eq!(
            out,
            PasteOut {
                text: String::new(),
                refused: Some(PasteRefusal::ImageTooLarge)
            }
        );
        assert!(!dir.exists());

        let gone = tmp.path().join("gone").join("22nd-paste");
        let out = resolve_paste(image(), &gone, SystemTime::now());
        assert_eq!(
            out,
            PasteOut {
                text: String::new(),
                refused: Some(PasteRefusal::ImageNotSaved)
            }
        );
    }

    #[test]
    fn a_temp_path_the_drop_rules_refuse_is_removed_and_reported_as_the_image() {
        let tmp = tempfile::tempdir().unwrap();
        let dir = tmp.path().join("bad\tdir");
        if fs::create_dir(&dir).is_err() {
            return; // Windows refuses a tab in a name.
        }
        let out = resolve_paste(
            PastePlan::Image {
                bytes: b"x".to_vec(),
                ext: "png",
            },
            &dir,
            SystemTime::now(),
        );
        assert_eq!(out.text, "");
        // About a screenshot, not "Skipped 1 pasted file" (review M6).
        assert_eq!(out.refused, Some(PasteRefusal::ImageNotSaved));
        assert_eq!(
            fs::read_dir(&dir).unwrap().count(),
            0,
            "the file is removed"
        );
    }

    #[test]
    fn the_notices_name_the_paste() {
        assert_eq!(
            PasteRefusal::Skipped(1).notice(),
            "Skipped 1 pasted file: its name has a control character or is not UTF-8."
        );
        assert_eq!(
            PasteRefusal::Skipped(2).notice(),
            "Skipped 2 pasted files: their names have control characters or are not UTF-8."
        );
        assert_eq!(
            PasteRefusal::ImageTooLarge.notice(),
            "Could not paste the image: it is larger than 50 MB."
        );
        assert_eq!(
            PasteRefusal::ImageNotSaved.notice(),
            "Could not paste the image: its temp file could not be written."
        );
    }
}
