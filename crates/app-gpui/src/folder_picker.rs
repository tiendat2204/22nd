//! Add repo's folder picker: macOS's open panel for folders (`NSOpenPanel` through gpui's
//! `prompt_for_paths`: folders only, several at once, the button titled "Add Repo"), behind
//! [`FolderPicker`] so tests answer it with [`FakeFolderPicker`] (no panel can be clicked in a
//! test). The shell asks it on `Effects::pick_folders` and hands what was chosen to
//! `core.add_picked_repos`; a cancel adds nothing.

use std::cell::{Cell, RefCell};
use std::collections::VecDeque;
use std::path::PathBuf;

use futures::channel::oneshot;
use gpui::{App, PathPromptOptions};

/// What the picker answers: the chosen folders, or `None` when it was cancelled.
pub type Picked = oneshot::Receiver<anyhow::Result<Option<Vec<PathBuf>>>>;

/// The open panel's button title.
pub const PROMPT: &str = "Add Repo";

/// Asks the user for folders.
pub trait FolderPicker {
    fn pick(&self, cx: &mut App) -> Picked;
}

/// The platform's open panel.
pub struct SystemFolderPicker;

/// The options Add repo asks the platform with.
pub fn options() -> PathPromptOptions {
    PathPromptOptions {
        files: false,
        directories: true,
        multiple: true,
        prompt: Some(PROMPT.into()),
    }
}

impl FolderPicker for SystemFolderPicker {
    fn pick(&self, cx: &mut App) -> Picked {
        cx.prompt_for_paths(options())
    }
}

/// Tests: each pick takes the next queued answer (none queued: cancelled) and is counted.
#[derive(Default)]
pub struct FakeFolderPicker {
    /// The answers, in order (`None`: the user cancelled).
    pub answers: RefCell<VecDeque<Option<Vec<PathBuf>>>>,
    /// How many times the picker was shown.
    pub shown: Cell<usize>,
}

impl FakeFolderPicker {
    /// Queue the answer to the next pick.
    pub fn answer(&self, paths: Option<Vec<PathBuf>>) {
        self.answers.borrow_mut().push_back(paths);
    }
}

impl FolderPicker for FakeFolderPicker {
    fn pick(&self, _: &mut App) -> Picked {
        self.shown.set(self.shown.get() + 1);
        let (tx, rx) = oneshot::channel();
        let answer = self.answers.borrow_mut().pop_front().flatten();
        let _ = tx.send(Ok(answer));
        rx
    }
}
