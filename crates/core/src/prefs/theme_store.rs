//! Imported themes on disk: `<data root>/themes/<slug>.theme`, in Ghostty form, registered
//! with the ui crate's theme registry at startup and on import; and the dark/light choice.
//!
//! Theme files come from the internet: the size is checked before reading, parse errors are
//! skipped (only the file name is ever logged, never its content), writes are atomic and stay
//! inside `themes/`, and stored names are slugs (`[a-z0-9-]`), so no path can escape.

use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use twenty2nd_design::theme::{dark, light};
use twenty2nd_design::theme_import::{
    parse, stored_name, to_ghostty, ImportError, ImportedColors, MAX_BYTES,
};
use twenty2nd_design::themes::{
    builtins, derive, find, imported, is_dark_bg, register_imported, ThemeDef, ThemeSeed,
};
use twenty2nd_design::Rgba;

use crate::prefs::settings::Settings;
use crate::settings_nav::{THEMES_DARK, THEMES_LIGHT};

/// Longest theme name kept, in characters.
const NAME_MAX: usize = 40;
/// Longest slug (file stem and id suffix), in bytes (all ASCII).
const SLUG_MAX: usize = 48;
/// The stored files' extension.
const EXT: &str = "theme";

/// A seed from an imported file's colours. A missing foreground is white on a dark background
/// and black on a light one; missing palette slots come from 22nd Dark's or Light's ANSI
/// colours; the accent (ANSI blue) and the list (by background) are left to [`derive`].
pub fn seed_from(name: &'static str, c: &ImportedColors) -> ThemeSeed {
    let bg = c.background.unwrap_or(dark().term_bg);
    let is_dark = is_dark_bg(bg);
    let base = if is_dark { dark() } else { light() };
    let fallback_fg = if is_dark { Rgba::WHITE } else { Rgba::BLACK };
    ThemeSeed {
        name,
        dark: None,
        bg,
        fg: c.foreground.unwrap_or(fallback_fg),
        accent: None,
        selection: c.selection,
        ansi: std::array::from_fn(|i| c.palette[i].unwrap_or(base.ansi[i])),
    }
}

/// Windows device names: a file stem equal to one of these (any case, any extension) opens the
/// device instead of a file.
const RESERVED: [&str; 22] = [
    "con", "prn", "aux", "nul", "com1", "com2", "com3", "com4", "com5", "com6", "com7", "com8",
    "com9", "lpt1", "lpt2", "lpt3", "lpt4", "lpt5", "lpt6", "lpt7", "lpt8", "lpt9",
];

/// A short stable hash of `name` (FNV-1a, 24 bits, six hex digits): the same name gives the
/// same suffix on every run and platform.
fn short_hash(name: &str) -> String {
    let mut h: u32 = 0x811c_9dc5;
    for b in name.bytes() {
        h ^= u32::from(b);
        h = h.wrapping_mul(0x0100_0193);
    }
    format!("{:06x}", h & 0x00ff_ffff)
}

/// The file-name form of a theme name: lowercase ASCII letters and digits, each run of anything
/// else one `-`, no `-` at either end, at most 48 characters; `theme` when nothing is left.
/// It can never name a path outside the folder.
///
/// A name with non-ASCII characters (dropped here) gets a `-` and a short hash of the whole
/// name, so two such names that collapse to the same letters (two Japanese names → `theme`)
/// keep apart. A Windows device name (`con`, `lpt1`, …) gets a `theme-` prefix.
pub fn slug(name: &str) -> String {
    let base = ascii_slug(name);
    let out = if name.is_ascii() {
        base
    } else {
        let hash = short_hash(name);
        let mut base = base;
        base.truncate(SLUG_MAX - hash.len() - 1);
        let base = base.trim_end_matches('-');
        format!("{base}-{hash}")
    };
    if RESERVED.contains(&out.as_str()) {
        format!("theme-{out}")
    } else {
        out
    }
}

/// [`slug`] before the hash and device-name rules.
fn ascii_slug(name: &str) -> String {
    let mut out = String::new();
    let mut gap = false;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            if gap && !out.is_empty() {
                out.push('-');
            }
            gap = false;
            out.push(ch.to_ascii_lowercase());
        } else {
            gap = true;
        }
    }
    out.truncate(SLUG_MAX);
    let out = out.trim_end_matches('-');
    if out.is_empty() {
        "theme".to_owned()
    } else {
        out.to_owned()
    }
}

/// A display name from untrusted text: control characters dropped, trimmed, at most 40
/// characters; `Imported` when nothing is left.
fn clean_name(raw: &str) -> String {
    let name: String = raw.chars().filter(|c| !c.is_control()).collect();
    let name: String = name.trim().chars().take(NAME_MAX).collect();
    let name = name.trim();
    if name.is_empty() {
        "Imported".to_owned()
    } else {
        name.to_owned()
    }
}

/// The registry id of an imported theme with this slug.
fn id_for(slug: &str) -> String {
    format!("imported-{slug}")
}

/// Derive and register `colors` under `id`. The name is leaked, once per registration (startup
/// and owner imports only), because the registry holds `&'static` themes.
fn register(
    id: &str,
    name: &str,
    colors: &ImportedColors,
) -> &'static twenty2nd_design::theme::Theme {
    let name: &'static str = Box::leak(name.to_owned().into_boxed_str());
    register_imported(id, derive(&seed_from(name, colors)))
}

/// Up to `MAX_BYTES + 1` bytes of the regular file at `path` (one more than allowed, so
/// [`parse`] still sees a file that grew after its size was checked).
fn read_capped(path: &Path) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(MAX_BYTES as u64 + 1)
        .read_to_end(&mut bytes)?;
    Ok(bytes)
}

static TMP_COUNTER: AtomicUsize = AtomicUsize::new(0);

/// The imported-theme folder, `<data root>/themes`: one `<slug>.theme` per theme, in Ghostty
/// form with a `# name = …` first line.
pub struct ThemeStore {
    /// `None`: no data folder is known; nothing is read or written (never a relative
    /// `themes/` in the working folder).
    dir: Option<PathBuf>,
}

/// What [`ThemeStore::import`] added.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Imported {
    /// `imported-<slug>`, what `settings.json` stores.
    pub id: String,
    pub name: String,
    /// Which list it joined.
    pub dark: bool,
    /// The copy in `themes/` was written. When false the theme works until 22nd quits, and a
    /// stored choice of it falls back next launch.
    pub stored: bool,
}

impl ThemeStore {
    pub fn new(data_root: &Path) -> Self {
        Self {
            dir: Some(data_root.join("themes")),
        }
    }

    /// A store with no folder (the data root is unknown): imports work for this run only.
    pub fn none() -> Self {
        Self { dir: None }
    }

    /// Register every readable `*.theme` in the folder; how many were. A file that is not a
    /// regular file, is too large or is not a theme is skipped, and only its name is logged.
    pub fn load_all(&self) -> usize {
        let Some(Ok(entries)) = self.dir.as_ref().map(std::fs::read_dir) else {
            return 0;
        };
        let mut count = 0;
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) != Some(EXT) {
                continue;
            }
            let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
                continue;
            };
            let file = entry.file_name().to_string_lossy().into_owned();
            // `symlink_metadata`: a link, a pipe or a device is never opened.
            let fits = std::fs::symlink_metadata(&path)
                .is_ok_and(|m| m.is_file() && m.len() <= MAX_BYTES as u64);
            let loaded = fits
                .then(|| read_capped(&path).ok())
                .flatten()
                .and_then(|bytes| {
                    let colors = parse(&bytes).ok()?;
                    let text = String::from_utf8_lossy(&bytes);
                    Some((stored_name(&text), colors))
                });
            match loaded {
                Some((name, colors)) => {
                    let name = clean_name(name.as_deref().unwrap_or(stem));
                    register(&id_for(&slug(stem)), &name, &colors);
                    count += 1;
                }
                // `{:?}`: the name is untrusted; escapes cannot reach the terminal.
                None => eprintln!("22nd: skipping theme file {file:?}: not a readable theme"),
            }
        }
        count
    }

    /// Import the Ghostty or iTerm theme at `src`: its name is the file name without the
    /// extension, it is stored as `<slug>.theme` (replacing an earlier one with the same slug)
    /// and registered as `imported-<slug>`. Odd but valid files are corrected, not refused.
    ///
    /// A file that cannot be read is [`ImportError::Unreadable`]. When the copy cannot be
    /// written the theme is still registered for this run (and the failure logged): the owner
    /// sees it now, and a stored choice of it falls back next launch.
    pub fn import(&self, src: &Path) -> Result<Imported, ImportError> {
        let meta = std::fs::metadata(src).map_err(|_| ImportError::Unreadable)?;
        if !meta.is_file() {
            return Err(ImportError::NotATheme);
        }
        if meta.len() > MAX_BYTES as u64 {
            return Err(ImportError::TooLarge);
        }
        let bytes = read_capped(src).map_err(|_| ImportError::Unreadable)?;
        let colors = parse(&bytes)?;
        let stem = src
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        let name = clean_name(&stem);
        let slug = slug(&name);
        let id = id_for(&slug);
        let stored = match self.write(&slug, &to_ghostty(&name, &colors)) {
            Ok(()) => true,
            Err(e) => {
                eprintln!("22nd: storing imported theme {slug:?}.{EXT} failed: {e}");
                false
            }
        };
        let theme = register(&id, &name, &colors);
        Ok(Imported {
            id,
            name,
            dark: theme.dark,
            stored,
        })
    }

    /// Write `<dir>/<slug>.theme` through a temp file in the same folder (never a `.theme`
    /// name, so [`Self::load_all`] cannot pick up a half-written one).
    fn write(&self, slug: &str, text: &str) -> std::io::Result<()> {
        let Some(dir) = &self.dir else {
            return Err(std::io::Error::other("no data folder"));
        };
        std::fs::create_dir_all(dir)?;
        let n = TMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let tmp = dir.join(format!(".{slug}.tmp-{}-{n}", std::process::id()));
        let written = (|| {
            let mut file = std::fs::File::create(&tmp)?;
            file.write_all(text.as_bytes())?;
            file.sync_all()?;
            drop(file);
            std::fs::rename(&tmp, dir.join(format!("{slug}.{EXT}")))
        })();
        if written.is_err() {
            let _ = std::fs::remove_file(&tmp);
        }
        written
    }
}

/// Make `id` the chosen theme of the list it belongs to (dark or light). An unknown id changes
/// nothing.
pub fn choose(settings: &mut Settings, id: &str) {
    let Some(theme) = find(id) else {
        return;
    };
    if theme.dark {
        settings.dark_theme = id.to_owned();
    } else {
        settings.light_theme = id.to_owned();
    }
}

/// How an import through the Themes page went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImportStatus {
    Done,
    /// Imported, but the copy could not be written.
    Unsaved,
    Failed,
}

/// The Themes page's name of a list: "Dark mode" or "Light mode".
pub fn list_name(dark: bool) -> &'static str {
    if dark {
        THEMES_DARK
    } else {
        THEMES_LIGHT
    }
}

/// Import `path` into `store` and say how it went, as the Themes page shows it under its
/// import row.
pub fn import_status(store: &ThemeStore, path: &Path) -> (String, ImportStatus) {
    match store.import(path) {
        Ok(got) if got.stored => (
            format!("Imported “{}” into {}.", got.name, list_name(got.dark)),
            ImportStatus::Done,
        ),
        Ok(got) => (
            format!(
                "Imported “{}” into {} for this session only: it couldn't be saved.",
                got.name,
                list_name(got.dark)
            ),
            ImportStatus::Unsaved,
        ),
        Err(e) => (e.to_string(), ImportStatus::Failed),
    }
}

/// The themes of one list: built-ins first, then imported themes by name.
pub fn list(dark: bool) -> Vec<ThemeDef> {
    builtins()
        .iter()
        .copied()
        .chain(imported())
        .filter(|d| d.theme.dark == dark)
        .collect()
}

/// The chosen id of one list, as the theme pair reads it: an unknown id or one from the other
/// list stands for that list's default.
pub fn chosen(stored: &str, dark: bool) -> &str {
    match find(stored) {
        Some(theme) if theme.dark == dark => stored,
        _ if dark => "22nd-dark",
        _ => "22nd-light",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::test_env::tempdir;
    use twenty2nd_design::theme::{contrast, dark, light};
    use twenty2nd_design::theme_import::MAX_BYTES;
    use twenty2nd_design::themes::{find, pair, unregister_imported};
    use twenty2nd_design::Rgba;

    #[test]
    fn chosen_falls_back_like_pair() {
        assert_eq!(chosen("moss", true), "moss");
        assert_eq!(chosen("moss", false), "22nd-light");
        assert_eq!(chosen("imported-gone", true), "22nd-dark");
        assert_eq!(chosen("paper", false), "paper");
    }

    #[test]
    fn page_helpers_name_and_order_the_lists() {
        assert_eq!(
            (list_name(true), list_name(false)),
            ("Dark mode", "Light mode")
        );
        let dark: Vec<_> = list(true).iter().map(|d| d.id).collect();
        assert_eq!(dark[0], "22nd-dark");
        assert!(list(true).iter().all(|d| d.theme.dark));
        assert!(list(false).iter().all(|d| !d.theme.dark));
        let dir = tempdir();
        let bad = dir.path().join("Store Not A Theme.theme");
        std::fs::write(&bad, "font-size = 13\n").unwrap();
        let store = ThemeStore::new(&dir.path().join("root"));
        assert_eq!(
            import_status(&store, &bad),
            (ImportError::NotATheme.to_string(), ImportStatus::Failed)
        );
        let good = dir.path().join("Store Helper Dark");
        std::fs::write(&good, "background = #101418\n").unwrap();
        assert_eq!(
            import_status(&store, &good),
            (
                "Imported “Store Helper Dark” into Dark mode.".to_owned(),
                ImportStatus::Done
            )
        );
        // Imports register process-wide: don't leave this one behind for other tests.
        assert!(find("imported-store-helper-dark").is_some());
        unregister_imported("imported-store-helper-dark");
        assert!(find("imported-store-helper-dark").is_none());
    }

    fn hex(v: u32) -> Rgba {
        Rgba::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
    }

    /// Write `text` to `<dir>/<name>` (the import source) and return its path.
    fn source(dir: &Path, name: &str, text: &str) -> PathBuf {
        let path = dir.join(name);
        std::fs::write(&path, text).unwrap();
        path
    }

    fn files(dir: &Path) -> Vec<String> {
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        names.sort();
        names
    }

    const DRACULA: &str = "# Dracula+\nbackground = 282a36\nforeground = #F8F8F2\n\
        cursor-color = #f8f8f2\nselection-background = 44475a\npalette = 0=#21222c\n\
        palette=4=#bd93f9\npalette = 15=#ffffff\nfont-size = 13\n";

    fn plist_color(name: &str, c: Rgba) -> String {
        let f = |v: u8| f64::from(v) / 255.0;
        format!(
            "<key>{name}</key><dict><key>Blue Component</key><real>{}</real>\
             <key>Green Component</key><real>{}</real><key>Red Component</key><real>{}</real></dict>",
            f(c.b()),
            f(c.g()),
            f(c.r())
        )
    }

    #[test]
    fn import_ghostty_file_lands_in_dark_list_and_on_disk() {
        let (root, src) = (tempdir(), tempdir());
        let store = ThemeStore::new(root.path());
        let got = store
            .import(&source(src.path(), "Dracula+", DRACULA))
            .unwrap();
        assert_eq!(got.id, "imported-dracula");
        assert_eq!(got.name, "Dracula+");
        assert!(got.dark);
        let stored = root.path().join("themes").join("dracula.theme");
        assert!(stored.is_file());
        assert_eq!(
            twenty2nd_design::theme_import::stored_name(&std::fs::read_to_string(stored).unwrap()),
            Some("Dracula+".to_owned())
        );
        let theme = find("imported-dracula").expect("registered");
        assert_eq!(theme.name, "Dracula+");
        assert_eq!(theme.bg, hex(0x282a36));
    }

    #[test]
    fn import_itermcolors_light_theme_goes_to_light_list() {
        let (root, src) = (tempdir(), tempdir());
        let body = plist_color("Background Color", hex(0xfdf6e3))
            + &plist_color("Foreground Color", hex(0x657b83));
        let text =
            format!("<?xml version=\"1.0\"?>\n<plist version=\"1.0\"><dict>{body}</dict></plist>");
        let got = ThemeStore::new(root.path())
            .import(&source(
                src.path(),
                "Store Solarized Light.itermcolors",
                &text,
            ))
            .unwrap();
        assert_eq!(got.id, "imported-store-solarized-light");
        assert!(!got.dark);
        let theme = find(&got.id).unwrap();
        assert!(!theme.dark);
        assert_eq!(theme.bg, hex(0xfdf6e3));
        assert!(root
            .path()
            .join("themes/store-solarized-light.theme")
            .is_file());
    }

    /// Review C5: a file that cannot be read (gone, no permission) says so, not "no
    /// background colour found"; a folder is still not a theme.
    #[test]
    fn unreadable_file_says_it_could_not_be_read() {
        let (root, src) = (tempdir(), tempdir());
        let store = ThemeStore::new(root.path());
        let gone = store.import(&src.path().join("Gone.theme")).unwrap_err();
        assert_eq!(gone, ImportError::Unreadable);
        assert_eq!(gone.to_string(), "Couldn't read the file.");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let locked = source(src.path(), "Locked.theme", DRACULA);
            std::fs::set_permissions(&locked, std::fs::Permissions::from_mode(0o000)).unwrap();
            // Root can read anything: only check where the permission holds.
            if std::fs::read(&locked).is_err() {
                assert_eq!(store.import(&locked), Err(ImportError::Unreadable));
            }
        }
        assert_eq!(store.import(src.path()), Err(ImportError::NotATheme));
    }

    /// Review C4: with no data folder known the store reads and writes nothing (never a
    /// relative `themes/` in the working folder); an import works for this run only.
    #[test]
    fn store_without_a_root_touches_no_folder() {
        let src = tempdir();
        let store = ThemeStore::none();
        assert_eq!(store.load_all(), 0);
        let got = store
            .import(&source(src.path(), "Rootless", DRACULA))
            .unwrap();
        assert!(!got.stored, "nowhere to store it");
        assert!(find(&got.id).is_some(), "it works for this run");
        assert!(!Path::new("themes").exists(), "no relative themes/ folder");
    }

    /// Review Focus 1: UI text is corrected, terminal colours are kept.
    #[test]
    fn low_contrast_import_is_corrected_not_rejected() {
        let (root, src) = (tempdir(), tempdir());
        let got = ThemeStore::new(root.path())
            .import(&source(
                src.path(),
                "Store Low Contrast",
                "background = #1e1e1e\nforeground = #555555\n",
            ))
            .unwrap();
        let t = find(&got.id).unwrap();
        for bg in [t.bg, t.pane, t.card] {
            assert!(contrast(t.fg, bg) >= 7.0, "fg on {bg:?}");
        }
        for bg in [t.bg, t.pane, t.card, t.surface, t.selection] {
            assert!(contrast(t.faint, bg) >= 4.5, "faint on {bg:?}");
        }
        assert_eq!(t.term_fg, hex(0x555555));
        assert_eq!(t.term_bg, hex(0x1e1e1e));
    }

    #[test]
    fn missing_palette_slots_come_from_the_base_theme() {
        let mut c = ImportedColors {
            background: Some(hex(0x101010)),
            ..Default::default()
        };
        c.palette[1] = Some(hex(0xff0000));
        let seed = seed_from("Partial", &c);
        assert_eq!(seed.name, "Partial");
        assert_eq!(seed.fg, Rgba::WHITE, "missing fg on dark bg");
        assert_eq!(seed.dark, None);
        assert_eq!(seed.accent, None);
        assert_eq!(seed.ansi[1], hex(0xff0000));
        for i in (0..16).filter(|&i| i != 1) {
            assert_eq!(seed.ansi[i], dark().ansi[i], "slot {i}");
        }
        let light_seed = seed_from(
            "Partial Light",
            &ImportedColors {
                background: Some(hex(0xffffff)),
                selection: Some(hex(0xcccccc)),
                ..Default::default()
            },
        );
        assert_eq!(light_seed.fg, Rgba::BLACK, "missing fg on light bg");
        assert_eq!(light_seed.ansi, light().ansi);
        assert_eq!(light_seed.selection, Some(hex(0xcccccc)));
    }

    /// Review Focus 4: the newer import replaces the older, on disk and in the registry.
    #[test]
    fn reimport_same_name_replaces() {
        let (root, src) = (tempdir(), tempdir());
        let store = ThemeStore::new(root.path());
        let first = store
            .import(&source(src.path(), "Store Twice", "background = #101010\n"))
            .unwrap();
        let before = pair(&first.id, "22nd-light", true).dark;
        assert_eq!(before.bg, hex(0x101010));
        // Another file whose name slugs the same.
        let second = store
            .import(&source(
                src.path(),
                "store  twice!",
                "background = #202020\n",
            ))
            .unwrap();
        assert_eq!(second.id, first.id);
        assert_eq!(find(&first.id).unwrap().bg, hex(0x202020));
        assert_eq!(
            files(&root.path().join("themes")),
            vec!["store-twice.theme"]
        );
        let after = pair(&first.id, "22nd-light", true).dark;
        assert_eq!(after.bg, hex(0x202020));
        assert!(!std::ptr::eq(before, after), "a new theme, so it restyles");
    }

    /// Review Focus 2: an id that no longer exists falls back, and is kept on save.
    #[test]
    fn unknown_theme_id_falls_back() {
        let root = tempdir();
        let s = Settings {
            dark_theme: "imported-gone".into(),
            light_theme: "moss".into(), // a dark theme in the light slot
            ..Default::default()
        };
        let p = s.prefs(None).themes;
        assert!(std::ptr::eq(p.dark, dark()));
        assert!(std::ptr::eq(p.light, light()));
        s.save(root.path()).unwrap();
        let text = std::fs::read_to_string(Settings::path(root.path())).unwrap();
        assert!(text.contains("\"imported-gone\""), "{text}");
        let again = Settings::load(root.path());
        assert_eq!(again.dark_theme, "imported-gone");
        assert_eq!(again.light_theme, "moss");
    }

    #[test]
    fn load_all_registers_stored_themes_and_skips_bad_files() {
        let root = tempdir();
        let dir = root.path().join("themes");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("store-loaded.theme"),
            "# name = Store Loaded\nbackground = #0a0b0c\n",
        )
        .unwrap();
        std::fs::write(dir.join("store-garbage.theme"), [0xffu8, 0x00, 0x13, 0x37]).unwrap();
        let big = std::fs::File::create(dir.join("store-big.theme")).unwrap();
        big.set_len(2 * 1024 * 1024).unwrap();
        drop(big);
        std::fs::write(dir.join("notes.txt"), "background = #000000\n").unwrap();
        assert_eq!(ThemeStore::new(root.path()).load_all(), 1);
        let t = find("imported-store-loaded").unwrap();
        assert_eq!(t.name, "Store Loaded");
        assert_eq!(t.bg, hex(0x0a0b0c));
        assert!(find("imported-store-garbage").is_none());
        assert!(find("imported-store-big").is_none());
        // No folder yet: nothing to load, nothing created.
        let empty = tempdir();
        assert_eq!(ThemeStore::new(empty.path()).load_all(), 0);
        assert!(!empty.path().join("themes").exists());
    }

    #[test]
    fn oversized_file_rejected_before_read() {
        let (root, src) = (tempdir(), tempdir());
        let path = src.path().join("Store Huge");
        let f = std::fs::File::create(&path).unwrap();
        f.set_len(MAX_BYTES as u64 + 1).unwrap();
        drop(f);
        // Unreadable: only the size check (metadata) can tell it is too large.
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o000)).unwrap();
        }
        let store = ThemeStore::new(root.path());
        assert_eq!(store.import(&path), Err(ImportError::TooLarge));
        assert!(!root.path().join("themes").exists());
        assert!(find("imported-store-huge").is_none());
    }

    #[test]
    fn choose_sets_the_matching_list() {
        let mut s = Settings::default();
        choose(&mut s, "moss");
        assert_eq!(
            (s.dark_theme.as_str(), s.light_theme.as_str()),
            ("moss", "22nd-light")
        );
        choose(&mut s, "paper");
        assert_eq!(
            (s.dark_theme.as_str(), s.light_theme.as_str()),
            ("moss", "paper")
        );
        let before = s.clone();
        choose(&mut s, "no-such-theme");
        assert_eq!(s, before);
    }

    #[test]
    fn slug_rules() {
        assert_eq!(slug("Dracula+"), "dracula");
        assert_eq!(slug("Solarized Dark (patched)"), "solarized-dark-patched");
        assert_eq!(slug("+++"), "theme");
        assert_eq!(slug(""), "theme");
        assert_eq!(slug("../../etc/passwd"), "etc-passwd");
        let long = slug(&"ab ".repeat(40));
        assert!(long.len() <= 48, "{long}");
        assert!(!long.ends_with('-'), "{long}");
    }

    /// Carry-over: a Windows device name never becomes a file stem.
    #[test]
    fn slug_avoids_windows_device_names() {
        for name in [
            "con", "PRN", "Aux", "nul", "COM1", "com9", "lpt1", "LPT9", "con!",
        ] {
            let s = slug(name);
            assert_eq!(
                s,
                format!("theme-{}", name.trim_end_matches('!').to_lowercase())
            );
        }
        assert_eq!(slug("console"), "console");
        assert_eq!(slug("com10"), "com10");
        let (root, src) = (tempdir(), tempdir());
        let got = ThemeStore::new(root.path())
            .import(&source(src.path(), "CON", "background = #101010\n"))
            .unwrap();
        assert_eq!(got.id, "imported-theme-con");
        assert!(got.stored);
        assert_eq!(files(&root.path().join("themes")), vec!["theme-con.theme"]);
    }

    /// Carry-over: non-ASCII names that collapse to the same letters keep apart, and the same
    /// name always gives the same slug (re-import still replaces).
    #[test]
    fn non_ascii_names_get_a_stable_hash() {
        let a = slug("夜の海");
        let b = slug("朝の森");
        assert_ne!(a, b);
        assert!(
            a.starts_with("theme-") && b.starts_with("theme-"),
            "{a} {b}"
        );
        assert_eq!(a, slug("夜の海"), "stable");
        assert!(a
            .bytes()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'-'));
        let c = slug("Café Ñoño");
        assert!(c.starts_with("caf-o-o-"), "{c}");
        assert_eq!(c.len(), "caf-o-o-".len() + 6);
        assert_ne!(c, slug("Cafè Ñoño"));
        let long = slug(&("é".repeat(10) + &"ab ".repeat(40)));
        assert!(long.len() <= 48, "{long}");
        assert!(!long.contains("--"), "{long}");
        let (root, src) = (tempdir(), tempdir());
        let store = ThemeStore::new(root.path());
        let x = store
            .import(&source(src.path(), "夜の海", "background = #101010\n"))
            .unwrap();
        let y = store
            .import(&source(src.path(), "朝の森", "background = #202020\n"))
            .unwrap();
        assert_ne!(x.id, y.id);
        assert_eq!(files(&root.path().join("themes")).len(), 2);
        assert_eq!(find(&x.id).unwrap().bg, hex(0x101010));
        assert_eq!(find(&y.id).unwrap().bg, hex(0x202020));
    }

    /// Carry-over: a copy that cannot be written still imports, and says so.
    #[test]
    fn import_reports_whether_it_was_stored() {
        let (root, src) = (tempdir(), tempdir());
        // `themes` is a file, so the folder cannot be made.
        std::fs::write(root.path().join("themes"), "").unwrap();
        let got = ThemeStore::new(root.path())
            .import(&source(
                src.path(),
                "Store Unsaved",
                "background = #101010\n",
            ))
            .unwrap();
        assert!(!got.stored);
        assert_eq!(find(&got.id).unwrap().bg, hex(0x101010));
        let root2 = tempdir();
        let ok = ThemeStore::new(root2.path())
            .import(&source(src.path(), "Store Saved", "background = #101010\n"))
            .unwrap();
        assert!(ok.stored);
    }

    #[test]
    fn theme_fields_round_trip_in_settings_json() {
        let root = tempdir();
        let d = Settings::default();
        assert_eq!(
            (
                d.dark_theme.as_str(),
                d.light_theme.as_str(),
                d.tint_with_theme
            ),
            ("22nd-dark", "22nd-light", true)
        );
        let s = Settings {
            dark_theme: "moss".into(),
            light_theme: "mint".into(),
            tint_with_theme: false,
            ..Default::default()
        };
        s.save(root.path()).unwrap();
        assert_eq!(Settings::load(root.path()), s);
        std::fs::write(
            Settings::path(root.path()),
            r#"{"tint_with_theme":"yes","dark_theme":"amber","light_theme":7,"pane_style":"compact"}"#,
        )
        .unwrap();
        let s = Settings::load(root.path());
        assert!(s.tint_with_theme);
        assert_eq!(s.dark_theme, "amber");
        assert_eq!(s.light_theme, "22nd-light");
        assert_eq!(s.pane_style, crate::prefs::settings::PaneStyle::Compact);
    }

    #[test]
    fn prefs_carry_the_chosen_pair() {
        let mut s = Settings {
            dark_theme: "moss".into(),
            light_theme: "mint".into(),
            ..Default::default()
        };
        let p = s.prefs(None);
        assert_eq!(p.themes.dark.name, "Moss");
        assert_eq!(p.themes.light.name, "Mint");
        assert_eq!(p.themes.dark.bg, find("moss").unwrap().bg);
        // Tint off: Moss's terminal colours on 22nd Dark's chrome.
        s.tint_with_theme = false;
        let p = s.prefs(None);
        assert_eq!(p.themes.dark.term_bg, find("moss").unwrap().term_bg);
        assert_eq!(p.themes.dark.bg, dark().bg);
    }

    #[test]
    fn default_dimming_follows_the_theme() {
        let moss = find("moss").unwrap();
        let mut s = Settings::default();
        assert_eq!(s.prefs(None).dim_level(moss), moss.inactive_dim);
        assert_eq!(s.prefs(None).dim_level(dark()), 0.55);
        assert_eq!(s.prefs(None).dim_level(light()), 0.62);
        s.inactive_dimming = Some(40);
        assert_eq!(s.prefs(None).dim_level(moss), 0.4);
    }
}
