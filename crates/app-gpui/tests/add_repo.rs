//! Add repo the macOS way: ⌘O, the palette's Add repo and the sidebar's "+ add repo" show the
//! folder picker (a fake here: no test can click an open panel); the folders chosen are added
//! as the band adds a path, a cancel adds nothing, and a folder that cannot be added opens the
//! band with today's error. "Add repo by path…" (palette only) opens the band, whose Tab
//! completes the path. With no repo yet the sidebar shows an Add Repo… button; folders
//! dropped on the sidebar are added.

mod support;

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;

use support::Harness;
use twenty2nd_client::{MemoryWorkspace, Workspace};
use twenty2nd_core::commands::Command;
use twenty2nd_core::workspace::dialogs_flow::Dialog;
use twenty2nd_gpui::folder_picker::FakeFolderPicker;
use twenty2nd_gpui::shell::{ShellServices, DROP_FILES_NOTICE};

/// The app over `ws`, its folder picker answered by `picker`.
fn open(ws: Arc<dyn Workspace>, picker: &Rc<FakeFolderPicker>) -> Harness {
    let mut h = Harness::new();
    let p = Rc::clone(picker);
    h.app(move |cx| {
        cx.set_global(ShellServices {
            folders: p,
            ..ShellServices::offline()
        })
    });
    h.open_workspace(ws);
    h.settle();
    h
}

/// The rig's memory workspace (`/r/app`), with the app open over it.
fn rig() -> (Harness, Arc<MemoryWorkspace>, Rc<FakeFolderPicker>) {
    let ws = Harness::memory_ws();
    let picker = Rc::new(FakeFolderPicker::default());
    let h = open(ws.clone(), &picker);
    (h, ws, picker)
}

fn has_repo(ws: &MemoryWorkspace, root: &Path) -> bool {
    ws.repos().iter().any(|r| r.root == root)
}

fn band_path(h: &mut Harness) -> Option<(String, Option<String>)> {
    h.core(|c| match &c.dialog {
        Some(Dialog::AddRepo { input, error, .. }) => Some((input.clone(), error.clone())),
        _ => None,
    })
}

/// The band's path field: its text and whether it has the keyboard.
fn path_field(h: &mut Harness) -> (String, bool) {
    let shell = h.shell();
    h.with_window(move |w, cx| {
        let f = shell.read(cx).band().path.clone().expect("the path field");
        let f = f.read(cx);
        (f.text().to_owned(), f.focus_handle().is_focused(w))
    })
}

#[test]
fn add_repo_shows_the_picker_from_the_key_the_palette_and_the_sidebar() {
    let (mut h, _, picker) = rig();
    h.keys("cmd-o");
    assert_eq!(picker.shown.get(), 1, "⌘O");
    assert!(h.core(|c| c.dialog.is_none()), "no band");
    h.keys("cmd-shift-p");
    h.type_text("add repo");
    h.keys("enter");
    assert_eq!(picker.shown.get(), 2, "the palette's Add repo");
    h.click_on("side-add-repo");
    assert_eq!(picker.shown.get(), 3, "the sidebar footer's Add repo");
    assert!(h.core(|c| c.dialog.is_none()));
}

#[test]
fn chosen_folders_are_added_and_the_last_is_selected() {
    let (mut h, ws, picker) = rig();
    picker.answer(Some(vec![PathBuf::from("/r/lib"), PathBuf::from("/r/web")]));
    h.command(Command::AddRepo);
    h.wait_core("both are added and the last selected", |c| {
        !c.adding_picked() && c.layout.selected.as_deref() == Some(Path::new("/r/web"))
    });
    assert!(has_repo(&ws, Path::new("/r/lib")) && has_repo(&ws, Path::new("/r/web")));
    assert!(h.core(|c| c.dialog.is_none() && c.message.is_none()));
}

#[test]
fn cancel_adds_nothing_and_the_picker_shows_again() {
    let (mut h, ws, picker) = rig();
    let before = ws.repos().len();
    let selected = h.core(|c| c.layout.selected.clone());
    picker.answer(None);
    h.command(Command::AddRepo);
    h.settle();
    assert_eq!(ws.repos().len(), before);
    assert!(h.core(|c| c.dialog.is_none() && !c.adding_picked()));
    assert_eq!(h.core(|c| c.layout.selected.clone()), selected);
    h.command(Command::AddRepo);
    assert_eq!(
        picker.shown.get(),
        2,
        "a cancelled picker can be shown again"
    );
}

/// Git's own checks (a temp registry, so no repo yet: ⌘O must still act with no pane to hold
/// the keys): a plain folder is added as a folder repo; a path that does not exist opens the
/// band with its path and the band's own error.
#[test]
fn git_checks_each_folder_and_a_bad_one_shows_the_bands_error() {
    let dir = tempfile::tempdir().unwrap();
    let plain = dir.path().join("plain");
    std::fs::create_dir(&plain).unwrap();
    let plain = std::fs::canonicalize(&plain).unwrap();
    let gone = dir.path().join("gone");
    let ws = Arc::new(twenty2nd_git::git_workspace::GitWorkspace::open(
        dir.path().join("repos.json"),
    ));
    let picker = Rc::new(FakeFolderPicker::default());
    let mut h = open(ws.clone(), &picker);
    picker.answer(Some(vec![plain.clone()]));
    h.command(Command::AddRepo);
    h.wait_core("the plain folder is added", |c| {
        c.layout.selected.as_deref() == Some(plain.as_path())
    });
    assert!(ws.repos().iter().any(|r| r.root == plain));
    picker.answer(Some(vec![gone.clone()]));
    h.command(Command::AddRepo);
    h.wait_core("the band opens", |c| c.dialog.is_some());
    let (input, error) = band_path(&mut h).expect("the Add repo band");
    assert_eq!(input, gone.display().to_string());
    assert_eq!(error, Some(format!("not found: {}", gone.display())));
    // The field shows the path, ready to fix.
    assert_eq!(path_field(&mut h), (gone.display().to_string(), true));
    assert_eq!(ws.repos().len(), 1);
}

#[test]
fn add_repo_by_path_opens_the_band_with_the_home_as_placeholder() {
    let (mut h, _, picker) = rig();
    h.keys("cmd-shift-p");
    h.type_text("add repo by path");
    h.keys("enter");
    assert_eq!(picker.shown.get(), 0, "no picker");
    assert_eq!(band_path(&mut h), Some((String::new(), None)));
    let home = h.core(|c| c.home.clone()).expect("a home directory");
    let shell = h.shell();
    let placeholder = h.with_window(move |_, cx| {
        let f = shell.read(cx).band().path.clone().unwrap();
        f.read(cx).placeholder().to_owned()
    });
    assert_eq!(placeholder, format!("{}/code/project", home.display()));
    assert!(!placeholder.starts_with('~'));
}

#[test]
fn tab_completes_the_path_to_folders_only() {
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    std::fs::create_dir_all(root.join("alpha/inner")).unwrap();
    std::fs::write(root.join("alpine.txt"), "").unwrap();
    let (mut h, ws, _) = rig();
    h.command(Command::AddRepoByPath);
    h.type_text(&format!("{}/al", root.display()));
    h.keys("tab");
    let want = format!("{}/alpha/", root.display());
    assert_eq!(band_path(&mut h).unwrap().0, want, "the file is no match");
    assert_eq!(
        path_field(&mut h),
        (want.clone(), true),
        "the field keeps the keys"
    );
    h.keys("tab");
    let want = format!("{want}inner/");
    assert_eq!(path_field(&mut h).0, want);
    // Nothing left to complete: Tab moves on as before.
    h.keys("tab");
    assert!(!path_field(&mut h).1);
    // Enter adds the completed path.
    h.keys("shift-tab enter");
    h.wait_core("added", |c| c.dialog.is_none());
    assert!(has_repo(&ws, &root.join("alpha/inner/")));
}

#[test]
fn the_empty_sidebar_offers_add_repo_which_shows_the_picker() {
    let ws = Arc::new(MemoryWorkspace::new(Vec::new()));
    let picker = Rc::new(FakeFolderPicker::default());
    let mut h = open(ws.clone(), &picker);
    assert!(h.has_element("side-empty"));
    assert!(
        h.has_element("side-add-repo"),
        "the footer keeps its Add repo"
    );
    picker.answer(Some(vec![PathBuf::from("/r/first")]));
    h.click_on("side-empty-add");
    assert_eq!(picker.shown.get(), 1);
    h.wait_core("added and selected", |c| {
        c.layout.selected.as_deref() == Some(Path::new("/r/first"))
    });
    h.settle();
    assert!(!h.has_element("side-empty"), "the list takes its place");
    assert!(h.has_element("side-head:first") || h.has_element("side-list"));
}

#[test]
fn folders_dropped_on_the_sidebar_are_added_and_files_left_out() {
    let dir = tempfile::tempdir().unwrap();
    let a = dir.path().join("a");
    std::fs::create_dir(&a).unwrap();
    let file = dir.path().join("notes.txt");
    std::fs::write(&file, "").unwrap();
    let (mut h, ws, picker) = rig();
    let side = h.bounds_of("sidebar");
    let (x, y) = (
        f32::from(side.center().x),
        f32::from(side.origin.y) + f32::from(side.size.height) * 0.6,
    );
    h.drop_files(x, y, vec![a.clone(), file.clone()]);
    h.wait_core("the folder is added", |c| {
        c.layout.selected.as_deref() == Some(a.as_path())
    });
    assert!(has_repo(&ws, &a) && !has_repo(&ws, &file));
    assert_eq!(
        h.core(|c| c.message.clone()).as_deref(),
        Some(DROP_FILES_NOTICE)
    );
    assert_eq!(picker.shown.get(), 0);
}
