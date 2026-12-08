//! Add repo through the folder picker (`Features::folder_picker`, gpui): the command and the
//! sidebar's "+ add repo" ask the frontend for folders ([`Effects::pick_folders`]); the
//! chosen folders (or folders dropped on the sidebar) are added here, each by the same
//! `Workspace::add_repo` the band's Enter runs, on the job thread.
//!
//! What comes back matches the band: an added folder is selected once the next snapshot is
//! in (the last one, when several were chosen). A folder that cannot be added opens the Add
//! repo band with its path and the error the band itself would show, so it can be fixed and
//! tried again; any further failure (or one while another dialog is open) is a Warning notice
//! with the same error.
//!
//! [`Effects::pick_folders`]: crate::workspace::Effects::pick_folders

use std::path::PathBuf;
use std::sync::Arc;

use crate::workspace::core::WorkspaceCore;
use crate::workspace::dialogs::collapse_home;
use crate::workspace::dialogs_flow::Dialog;

impl WorkspaceCore {
    /// Add repo was asked for (its command or the sidebar's button): `true` when the frontend
    /// should show its folder picker; without `Features::folder_picker`, the band opens.
    pub fn add_repo_asked(&mut self) -> bool {
        if self.features.folder_picker {
            return true;
        }
        self.open_add_repo();
        false
    }

    /// Add each of `paths` (chosen in the folder picker or dropped on the sidebar), as the
    /// band's Enter would. Results arrive through [`Self::tick`].
    pub fn add_picked_repos(&mut self, paths: Vec<PathBuf>) {
        for path in paths {
            let ws = Arc::clone(&self.ws);
            let job_path = path.clone();
            let job = self.jobs.spawn(move || ws.add_repo(&job_path));
            self.picked_adds.push((path, job));
        }
    }

    /// Folders from [`Self::add_picked_repos`] still being added.
    pub fn adding_picked(&self) -> bool {
        !self.picked_adds.is_empty()
    }

    /// Take the finished adds: select the last one added (after a refresh), and report what
    /// could not be added (see the module docs).
    pub(crate) fn poll_picked_repos(&mut self) {
        if self.picked_adds.is_empty() {
            return;
        }
        let mut added = None;
        let mut failed = Vec::new();
        self.picked_adds
            .retain_mut(|(path, job)| match job.try_take() {
                None => true,
                Some(Ok(repo)) => {
                    added = Some(repo.root);
                    false
                }
                Some(Err(e)) => {
                    failed.push((path.clone(), e.to_string()));
                    false
                }
            });
        if let Some(root) = added {
            self.pending_select = Some(root);
            self.start_refresh();
        }
        let home = self.home.clone().unwrap_or_else(|| PathBuf::from("/"));
        for (path, error) in failed {
            let shown = collapse_home(&path, &home);
            if self.dialog.is_none() {
                self.dialog = Some(Dialog::AddRepo {
                    fresh: true,
                    input: shown,
                    error: Some(error),
                    busy: None,
                });
            } else {
                self.info_message = None;
                self.message = Some(format!("Could not add {shown}: {error}"));
            }
        }
    }
}
