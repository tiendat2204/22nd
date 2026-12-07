//! The modal dialog over the workspace (add repo, new worktree, delete worktree, close with
//! agents running): its state, the jobs it waits on and what each outcome does. The frontend
//! draws [`Dialog`] and reports a [`DialogOutcome`].

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use twenty2nd_client::{BranchSource, DeletePreview, Repo, WorkspaceError, Worktree};
use twenty2nd_proto::SessionId;

use crate::jobs::JobHandle;
use crate::workspace::core::{WorkspaceCore, STARTING_NOTE};
use crate::workspace::dialogs;
use crate::workspace::panes::PaneId;
use crate::workspace::snapshot::tag_of;
use crate::workspace::spawn::{is_provisional, SpawnJob};

/// Stopping a worktree's terminals before deleting it; returns the sessions stopped.
pub type StopJob = JobHandle<Result<Vec<SessionId>, String>>;

type WsResult<T> = Result<T, WorkspaceError>;

/// The modal dialog on screen, if any. Workspace calls run on the job thread.
pub enum Dialog {
    AddRepo {
        /// Focus the field on the first frame.
        fresh: bool,
        input: String,
        error: Option<String>,
        busy: Option<JobHandle<WsResult<Repo>>>,
    },
    NewWorktree {
        fresh: bool,
        repo: PathBuf,
        repo_name: String,
        existing: bool,
        name: String,
        base: String,
        filter: String,
        branches: Option<WsResult<Vec<String>>>,
        loading: Option<JobHandle<WsResult<Vec<String>>>>,
        error: Option<String>,
        busy: Option<JobHandle<WsResult<Worktree>>>,
    },
    Delete {
        repo: PathBuf,
        worktree: PathBuf,
        terminals: usize,
        preview: Option<WsResult<DeletePreview>>,
        loading: Option<JobHandle<WsResult<DeletePreview>>>,
        /// Fresh preview taken after Delete was pressed, compared with the one shown.
        verifying: Option<JobHandle<WsResult<DeletePreview>>>,
        /// Terminals of the worktree being stopped (off the UI thread) before git runs, under
        /// the epoch their ids belong to.
        stopping: Option<(Option<u64>, StopJob)>,
        /// The worktree changed after the preview: shown above the buttons, Delete stays on.
        note: Option<String>,
        error: Option<String>,
        busy: Option<JobHandle<WsResult<()>>>,
    },
    Close {
        /// What was asked to close, by identity: the panes of the tab (or the one pane) when
        /// the band opened, so a layout that shifts meanwhile cannot redirect the Enter. A
        /// pane keeps its id when its starting shell gets a real session, so panes, not
        /// session ids, are what is remembered.
        panes: Vec<PaneId>,
        /// A whole tab (false: one pane); only the caption and button differ.
        tab: bool,
        /// The daemon epoch those session ids belong to.
        epoch: Option<u64>,
        /// Agents among them when it opened: more at confirm asks again.
        agents: usize,
        /// How long the close can be undone (s) when it opened; 0: it stops them for good
        /// (Undo Close off, and always in egui). Only the band's words differ.
        undo_secs: u32,
    },
    /// G3 (gpui only): ⌘-click on a `file://` or `mailto:` link with `links_open_apps` at
    /// Ask. Confirming hands `url` to the frontend (`take_link_to_open`); egui never opens it.
    OpenLink { url: String },
}

impl Dialog {
    /// A job of this dialog is running: Esc does not cancel it.
    pub fn busy(&self) -> bool {
        match self {
            Dialog::AddRepo { busy, .. } => busy.is_some(),
            Dialog::NewWorktree { busy, .. } => busy.is_some(),
            Dialog::Delete {
                busy,
                verifying,
                stopping,
                ..
            } => busy.is_some() || verifying.is_some() || stopping.is_some(),
            Dialog::Close { .. } | Dialog::OpenLink { .. } => false,
        }
    }
}

/// What a dialog asks the workspace to do after drawing it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DialogOutcome {
    Keep,
    Cancel,
    /// Enter or the action button on Add repo / New worktree (its input is valid): start the
    /// add or create job.
    Submit,
    /// Repo added or worktree created: refresh, then select this path.
    Created(PathBuf),
    DeleteConfirmed,
    /// A fresh preview matches the one the user confirmed: stop its terminals and delete.
    DeleteVerified,
    /// The worktree's terminals are stopped: forget its layout and run git.
    TerminalsStopped(Vec<SessionId>),
    Deleted,
    CloseConfirmed,
    /// G3: the Open link band's action: its link goes to the frontend to open.
    OpenLinkConfirmed,
}

impl WorkspaceCore {
    pub fn dialog(&self) -> Option<&Dialog> {
        self.dialog.as_ref()
    }

    pub fn dialog_mut(&mut self) -> Option<&mut Dialog> {
        self.dialog.as_mut()
    }

    /// G3: ask before opening `url` (a `file://` or `mailto:` link; the view decided with
    /// `links::open_decision`). Another open dialog stays: its scrim takes the clicks anyway.
    pub fn ask_open_link(&mut self, url: String) {
        if self.dialog.is_none() {
            self.dialog = Some(Dialog::OpenLink { url });
        }
    }

    /// G3: the link the Open link band confirmed, once; the frontend opens it.
    pub fn take_link_to_open(&mut self) -> Option<String> {
        self.link_to_open.take()
    }

    pub fn open_add_repo(&mut self) {
        self.dialog = Some(Dialog::AddRepo {
            fresh: true,
            input: String::new(),
            error: None,
            busy: None,
        });
    }

    pub fn open_new_worktree(&mut self, root: &Path) {
        let Some(r) = self.snapshot.repos.iter().find(|r| r.repo.root == root) else {
            return;
        };
        let ws = Arc::clone(&self.ws);
        let repo = root.to_owned();
        let loading = self.jobs.spawn(move || ws.branches(&repo));
        self.dialog = Some(Dialog::NewWorktree {
            fresh: true,
            repo: root.to_owned(),
            repo_name: r.repo.name.clone(),
            existing: false,
            name: String::new(),
            base: String::new(),
            filter: String::new(),
            branches: None,
            loading: Some(loading),
            error: None,
            busy: None,
        });
    }

    pub fn open_delete(&mut self, repo: &Path, worktree: &Path) {
        let ws = Arc::clone(&self.ws);
        let (root, wt) = (repo.to_owned(), worktree.to_owned());
        let loading = self
            .jobs
            .spawn(move || dialogs::delete_preview(&*ws, &root, &wt));
        let terminals = self.terminals_in(worktree);
        self.dialog = Some(Dialog::Delete {
            repo: repo.to_owned(),
            worktree: worktree.to_owned(),
            terminals,
            preview: None,
            loading: Some(loading),
            verifying: None,
            stopping: None,
            note: None,
            error: None,
            busy: None,
        });
    }

    /// Terminals open in `wt`, from what the view already knows (no backend call): its panes
    /// plus live sessions tagged with it.
    pub fn terminals_in(&self, wt: &Path) -> usize {
        let mut ids: BTreeSet<SessionId> = dialogs::layout_sessions(&self.layout, wt)
            .into_iter()
            .collect();
        let tag = tag_of(wt);
        ids.extend(self.infos.values().filter(|i| i.tag == tag).map(|i| i.id));
        ids.len()
    }

    /// Delete was pressed: take a fresh preview first. Only when it still shows what the user
    /// saw (same branch, same commit) do terminals stop and git delete (`delete_verified`).
    pub fn confirm_delete(&mut self) {
        if let Some(Dialog::Delete {
            repo,
            worktree,
            verifying,
            note,
            ..
        }) = &mut self.dialog
        {
            *note = None;
            let ws = Arc::clone(&self.ws);
            let (root, wt) = (repo.clone(), worktree.clone());
            *verifying = Some(
                self.jobs
                    .spawn(move || dialogs::delete_preview(&*ws, &root, &wt)),
            );
        }
    }

    /// Stop the worktree's terminals, then delete it on the job thread, passing the confirmed
    /// branch and commit so git refuses if they changed meanwhile.
    pub fn delete_verified(&mut self) {
        let Some(Dialog::Delete {
            worktree,
            preview: Some(Ok(_)),
            stopping,
            note,
            ..
        }) = &mut self.dialog
        else {
            return;
        };
        if self.epoch_pending {
            // A note, not an error: Delete works again once the daemon answers.
            *note = Some("waiting for the daemon; press Delete again".to_owned());
            return;
        }
        // A shell already on its way to the daemon would start in a worktree being deleted,
        // after its sessions were looked up: wait until it exists (it is then stopped with the
        // others). One still queued here never starts once cancelled below.
        let tag = tag_of(worktree);
        if self
            .pending_spawns
            .iter()
            .any(|p| p.tag == tag && matches!(p.job, SpawnJob::Running(_)))
        {
            *note = Some(STARTING_NOTE.to_owned());
            return;
        }
        // Sessions die first (they may hold files open in the worktree); if one cannot be
        // stopped the delete does not start. The kills (and the session lookup) run off the
        // UI thread; `terminals_stopped` continues.
        let wt = worktree.clone();
        let ids = dialogs::layout_sessions(&self.layout, &wt);
        let (starting, live): (Vec<SessionId>, Vec<SessionId>) =
            ids.into_iter().partition(|id| is_provisional(*id));
        for p in &mut self.pending_spawns {
            if starting.contains(&p.placeholder) || p.tag == tag {
                p.cancelled = true;
            }
        }
        // Its closed panes parked for Undo Close are stopped with the others.
        let mut live = live;
        if self.features.undo_close {
            live.extend(self.undo.forget_worktree(&wt));
            live.sort_unstable();
            live.dedup();
        }
        let backend = Arc::clone(&self.scoped);
        // On `kill_jobs`, after every pane close this view already started: a closed pane's
        // agent may still be exiting in the worktree, and the delete must wait for it.
        *stopping = Some((
            self.epoch,
            self.kill_jobs
                .spawn(move || dialogs::stop_worktree_sessions(&*backend, live, &wt)),
        ));
        self.sessions_gen += 1;
    }

    /// The worktree's terminals are stopped: let git delete it with the confirmed branch and
    /// commit, so git refuses if they changed meanwhile. Its layout entry is forgotten only
    /// once git has deleted it (`DialogOutcome::Deleted`).
    pub fn terminals_stopped(&mut self, ids: Vec<SessionId>) {
        let Some(Dialog::Delete {
            repo,
            worktree,
            preview: Some(Ok(shown)),
            busy,
            ..
        }) = &mut self.dialog
        else {
            return;
        };
        let shown = shown.clone();
        for id in ids {
            self.attached.remove(&id);
            self.terminals.remove(&id);
            self.infos.remove(&id);
        }
        self.sessions_gen += 1;
        self.infos_at = None;
        let ws = Arc::clone(&self.ws);
        let (repo, wt) = (repo.clone(), worktree.clone());
        *busy = Some(
            self.jobs
                .spawn(move || dialogs::delete_if_still_confirmed(&*ws, &repo, &wt, &shown)),
        );
    }

    /// Take what the open dialog's jobs have finished, before it is drawn this frame. `Some`
    /// is the dialog's outcome for this frame (it is then not drawn); `None`: draw it.
    pub fn poll_dialog(&mut self) -> Option<DialogOutcome> {
        let mut dialog = self.dialog.take()?;
        let out = match &mut dialog {
            Dialog::AddRepo { error, busy, .. } => {
                let mut out = None;
                if let Some(r) = busy.as_mut().and_then(|h| h.try_take()) {
                    *busy = None;
                    match r {
                        Ok(repo) => out = Some(DialogOutcome::Created(repo.root)),
                        Err(e) => *error = Some(e.to_string()),
                    }
                }
                out
            }
            Dialog::NewWorktree {
                branches,
                loading,
                error,
                busy,
                ..
            } => {
                if let Some(r) = loading.as_mut().and_then(|h| h.try_take()) {
                    *branches = Some(r);
                    *loading = None;
                }
                let mut out = None;
                if let Some(r) = busy.as_mut().and_then(|h| h.try_take()) {
                    *busy = None;
                    match r {
                        Ok(wt) => out = Some(DialogOutcome::Created(wt.path)),
                        Err(e) => *error = Some(e.to_string()),
                    }
                }
                out
            }
            Dialog::Delete {
                repo,
                worktree,
                terminals,
                preview,
                loading,
                verifying,
                stopping,
                note,
                error,
                busy,
            } => {
                if let Some(r) = loading.as_mut().and_then(|h| h.try_take()) {
                    *preview = Some(r);
                    *loading = None;
                }
                let mut verified = false;
                if let Some(fresh) = verifying.as_mut().and_then(|h| h.try_take()) {
                    *verifying = None;
                    match preview.as_ref().and_then(|p| p.as_ref().ok()) {
                        Some(shown) => match dialogs::still_confirmed(shown, fresh) {
                            Ok(()) => verified = true,
                            Err(fresh) => {
                                *preview = Some(fresh);
                                *note = Some(dialogs::CHANGED_NOTE.to_owned());
                                *terminals = self.terminals_in(worktree);
                            }
                        },
                        None => *preview = Some(fresh),
                    }
                }
                let mut deleted = false;
                if let Some(r) = busy.as_mut().and_then(|h| h.try_take()) {
                    *busy = None;
                    match r {
                        Ok(()) => deleted = true,
                        // git refused: the worktree changed between the check and
                        // the delete. Show what it is now.
                        Err(WorkspaceError::ChangedSinceConfirmed(_)) => {
                            *preview = None;
                            *note = Some(dialogs::CHANGED_NOTE.to_owned());
                            *terminals = self.terminals_in(worktree);
                            let ws = Arc::clone(&self.ws);
                            let (root, wt) = (repo.clone(), worktree.clone());
                            *loading = Some(
                                self.jobs
                                    .spawn(move || dialogs::delete_preview(&*ws, &root, &wt)),
                            );
                        }
                        Err(e) => *error = Some(e.to_string()),
                    }
                }
                let mut stopped = None;
                if let Some((epoch, r)) = stopping
                    .as_mut()
                    .and_then(|(e, h)| h.try_take().map(|r| (*e, r)))
                {
                    *stopping = None;
                    match r {
                        // The ids were another lineage's by now: what was stopped is
                        // not known, so git must not run.
                        Ok(_) if epoch != self.epoch || self.epoch_pending => {
                            *error = Some(dialogs::DAEMON_CHANGED.to_owned());
                        }
                        Ok(ids) => stopped = Some(ids),
                        Err(e) => *error = Some(e),
                    }
                }
                if deleted {
                    Some(DialogOutcome::Deleted)
                } else if let Some(ids) = stopped {
                    Some(DialogOutcome::TerminalsStopped(ids))
                } else if verified {
                    Some(DialogOutcome::DeleteVerified)
                } else {
                    None
                }
            }
            Dialog::Close { .. } | Dialog::OpenLink { .. } => None,
        };
        self.dialog = Some(dialog);
        out
    }

    /// Start the open Add repo / New worktree job (its input was checked by the caller).
    fn submit_dialog(&mut self) {
        let home = self.home.clone().unwrap_or_else(|| PathBuf::from("/"));
        match &mut self.dialog {
            Some(Dialog::AddRepo {
                input, error, busy, ..
            }) => {
                let path = dialogs::expand_tilde(input, &home);
                let ws = Arc::clone(&self.ws);
                *error = None;
                *busy = Some(self.jobs.spawn(move || ws.add_repo(&path)));
            }
            Some(Dialog::NewWorktree {
                repo,
                existing,
                name,
                base,
                error,
                busy,
                ..
            }) => {
                let source = if *existing {
                    BranchSource::Existing { name: name.clone() }
                } else {
                    let base = base.trim();
                    BranchSource::New {
                        name: name.clone(),
                        base: (!base.is_empty()).then(|| base.to_owned()),
                    }
                };
                let ws = Arc::clone(&self.ws);
                let repo = repo.clone();
                *error = None;
                *busy = Some(self.jobs.spawn(move || ws.create_worktree(&repo, &source)));
            }
            _ => {}
        }
    }

    /// Do what the dialog asked for after it was drawn (it is still in [`Self::dialog`]).
    pub fn apply_dialog_outcome(&mut self, outcome: DialogOutcome) {
        match outcome {
            DialogOutcome::Keep => {}
            DialogOutcome::Cancel => self.dialog = None,
            DialogOutcome::Submit => self.submit_dialog(),
            DialogOutcome::Created(path) => {
                self.dialog = None;
                self.pending_select = Some(path);
                self.start_refresh();
            }
            DialogOutcome::DeleteConfirmed => self.confirm_delete(),
            DialogOutcome::DeleteVerified => self.delete_verified(),
            DialogOutcome::TerminalsStopped(ids) => self.terminals_stopped(ids),
            DialogOutcome::Deleted => {
                if let Some(Dialog::Delete { worktree, .. }) = self.dialog.take() {
                    dialogs::forget_worktree(&mut self.layout, &worktree);
                    self.mark_changed();
                }
                self.start_refresh();
            }
            DialogOutcome::OpenLinkConfirmed => {
                if let Some(Dialog::OpenLink { .. }) = &self.dialog {
                    if let Some(Dialog::OpenLink { url }) = self.dialog.take() {
                        self.link_to_open = Some(url);
                    }
                }
            }
            DialogOutcome::CloseConfirmed => {
                if let Some(Dialog::Close {
                    panes,
                    tab,
                    epoch,
                    agents,
                    ..
                }) = self.dialog.take()
                {
                    self.close_confirmed(panes, tab, epoch, agents);
                }
            }
        }
    }
}
