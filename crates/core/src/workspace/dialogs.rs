//! Add-repo, new-worktree, delete-worktree and close-confirm dialogs: copy, validation and
//! the destructive flows behind them.

use std::path::{Path, PathBuf};

use twenty2nd_client::workspace::DeleteExpect;
use twenty2nd_client::{Backend, DeletePreview, TaggedError, Workspace, WorkspaceError};
use twenty2nd_proto::{AgentStatus, SessionId};

use crate::workspace::layout::LayoutFile;

/// `~` and `~/…` expanded against `home`; surrounding whitespace dropped.
pub fn expand_tilde(input: &str, home: &Path) -> PathBuf {
    let input = input.trim();
    if input == "~" {
        return home.to_owned();
    }
    match input.strip_prefix("~/") {
        Some(rest) => home.join(rest),
        None => PathBuf::from(input),
    }
}

/// `path` as the Add repo band shows it: under `home`, as `~/…` (the home itself is `~`).
pub fn collapse_home(path: &Path, home: &Path) -> String {
    match path.strip_prefix(home) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".to_owned(),
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => path.display().to_string(),
    }
}

/// Tab in the Add repo band: `input` completed against the directories on disk (`~`
/// expanded against `home`; files never match). The last path component is the prefix: one
/// matching directory completes to its name and a `/`, several to their longest common
/// prefix. Hidden directories match only a prefix that starts with `.`. `None` when nothing
/// would change (no match, nothing in common beyond the prefix, an empty or relative path).
pub fn complete_dir(input: &str, home: &Path) -> Option<String> {
    let input = input.trim_start();
    if input == "~" {
        return Some("~/".to_owned());
    }
    if !(input.starts_with('/') || input.starts_with("~/")) {
        return None;
    }
    // What the user typed up to the last `/` stays as typed (`~` kept).
    let cut = input.rfind('/')? + 1;
    let (parent, prefix) = input.split_at(cut);
    let dir = expand_tilde(parent, home);
    let mut names: Vec<String> = std::fs::read_dir(&dir)
        .ok()?
        .filter_map(Result::ok)
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let hidden_ok = !name.starts_with('.') || prefix.starts_with('.');
            // `Path::is_dir` follows symlinks: a link to a directory completes too.
            (hidden_ok && name.starts_with(prefix) && e.path().is_dir()).then_some(name)
        })
        .collect();
    names.sort();
    let done = match names.as_slice() {
        [] => return None,
        [one] => format!("{one}/"),
        [first, rest @ ..] => {
            let mut common = first.as_str();
            for n in rest {
                let end = common
                    .char_indices()
                    .zip(n.chars())
                    .find(|((_, a), b)| a != b)
                    .map_or(common.len().min(n.len()), |((i, _), _)| i);
                common = &common[..end];
            }
            common.to_owned()
        }
    };
    (done != prefix).then(|| format!("{parent}{done}"))
}

/// Cheap checks before asking git (which has the final say).
pub fn validate_branch_name(name: &str) -> Result<(), &'static str> {
    if name.trim().is_empty() {
        return Err("Branch name is empty.");
    }
    if name.chars().any(char::is_whitespace) {
        return Err("Branch name cannot contain spaces.");
    }
    if name.contains("..") {
        return Err("Branch name cannot contain \"..\".");
    }
    if name.starts_with('-') {
        return Err("Branch name cannot start with \"-\".");
    }
    Ok(())
}

/// Body lines of the delete dialog.
pub fn delete_message(p: &DeletePreview, open_terminals: usize) -> Vec<String> {
    let mut lines = vec![format!("Removes {}.", p.path.display())];
    lines.push(match &p.branch {
        Some(b) => format!("Branch {b} will be deleted."),
        None => "Detached HEAD: no branch to delete.".to_owned(),
    });
    lines.push(match p.dirty_files {
        0 => "No uncommitted files.".to_owned(),
        1 => "1 uncommitted file will be lost.".to_owned(),
        n => format!("{n} uncommitted files will be lost."),
    });
    match p.unpushed_commits {
        0 => {}
        1 => lines.push("1 commit only on this branch will be lost.".to_owned()),
        m => lines.push(format!("{m} commits only on this branch will be lost.")),
    }
    let files = match p.ignored_files {
        0 => None,
        1 => Some("1 ignored file".to_owned()),
        n => Some(format!("{n} ignored files")),
    };
    let folders = match p.ignored_folders {
        0 => None,
        1 => Some("1 ignored folder (with everything in it)".to_owned()),
        n => Some(format!("{n} ignored folders (with everything in them)")),
    };
    let ignored = match (files, folders) {
        (Some(f), Some(d)) => Some(format!("{f} and {d}")),
        (one, other) => one.or(other),
    };
    if let Some(what) = ignored {
        lines.push(match p.ignored_examples.is_empty() {
            true => format!("{what} will be deleted."),
            false => format!(
                "{what} will be deleted (e.g. {}).",
                p.ignored_examples.join(", ")
            ),
        });
    }
    for n in &p.nested_repos {
        let mut work = Vec::new();
        match n.dirty_files {
            0 => {}
            1 => work.push("1 uncommitted file".to_owned()),
            d => work.push(format!("{d} uncommitted files")),
        }
        match n.unpushed_commits {
            0 => {}
            1 => work.push("1 commit not on any remote".to_owned()),
            c => work.push(format!("{c} commits not on any remote")),
        }
        lines.push(match work.is_empty() {
            true => format!("Nested repo {} will be deleted.", n.path.display()),
            false => format!(
                "Nested repo {} with {} will be deleted.",
                n.path.display(),
                work.join(" and ")
            ),
        });
    }
    if open_terminals > 0 {
        lines.push(format!("{open_terminals} open terminal(s) will be closed."));
    }
    lines
}

/// Closing a tab or pane needs a confirmation only when an agent runs in it.
pub fn close_needs_confirm(statuses: &[AgentStatus]) -> bool {
    statuses.iter().any(|s| s.agent.is_some())
}

/// Confirmation line for closing panes with agents in them.
pub fn close_message(agents: usize) -> String {
    format!("{agents} agent(s) running here will be stopped.")
}

/// The Close band's words (gpui): what the line says, the key hint and the button.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CloseCopy {
    pub message: String,
    pub hint: &'static str,
    pub label: String,
}

/// The Close band for a tab (or a pane) with `agents` running. With Undo Close on
/// (`undo_secs` > 0) closing parks them, so it does not say they stop; otherwise today's copy.
pub fn close_copy(tab: bool, agents: usize, undo_secs: u32) -> CloseCopy {
    let what = if tab { "tab" } else { "pane" };
    if undo_secs == 0 {
        return CloseCopy {
            message: close_message(agents),
            hint: "esc cancels · enter stops and closes",
            label: format!("stop & close {what}"),
        };
    }
    CloseCopy {
        message: format!(
            "{agents} agent(s) running here. Closes the {what}. ⇧⌘T within {undo_secs}s to reopen."
        ),
        hint: "esc cancels · enter closes",
        label: format!("close {what}"),
    }
}

/// Sessions shown in `wt`'s panes.
pub fn layout_sessions(layout: &LayoutFile, wt: &Path) -> Vec<SessionId> {
    layout
        .worktrees
        .get(wt)
        .map(|w| {
            w.tabs()
                .flat_map(|t| t.leaves().into_iter().map(|(_, s)| s))
                .collect()
        })
        .unwrap_or_default()
}

/// `ids` plus every live session tagged with `wt` (asks the backend: may block). A list that
/// cannot be read is an error: a terminal we were not told about may still run in `wt`.
fn with_tagged_sessions(
    backend: &dyn Backend,
    mut ids: Vec<SessionId>,
    wt: &Path,
) -> Result<Vec<SessionId>, String> {
    let tag = wt.to_string_lossy();
    let live = backend
        .sessions()
        .map_err(|e| format!("Could not list the terminals; nothing was deleted. {e:#}"))?;
    for info in live {
        if info.tag == tag && !ids.contains(&info.id) {
            ids.push(info.id);
        }
    }
    Ok(ids)
}

/// The UI-thread half of deleting a worktree: kill its sessions, then forget its layout.
/// Returns the sessions killed. If any kill fails (a session that is already gone does not
/// count), nothing is forgotten and the error is returned: the delete must not go ahead while
/// a terminal may still run inside the directory.
pub fn prepare_delete(
    backend: &dyn Backend,
    layout: &mut LayoutFile,
    wt: &Path,
) -> Result<Vec<SessionId>, String> {
    let ids = stop_worktree_sessions(backend, layout_sessions(layout, wt), wt)?;
    forget_worktree(layout, wt);
    Ok(ids)
}

/// Kill `layout_ids`, every live session tagged with `wt`, then every other session the
/// backend has with that tag (`tagged_sessions`: live, parked for Undo Close, also by an app
/// run that has quit since, and being killed, in one answer), then ask once more: any session
/// still tagged `wt` (one started or unparked by another client meanwhile) stops the delete.
/// So `Ok` means the backend confirmed that none is left. Blocking (asks the backend): the UI
/// runs it on a job thread, with the backend scoped to the epoch the ids belong to, so
/// listing and kills are refused once another daemon lineage answers. If a list cannot be
/// read or any kill fails (a session that is already gone does not count), the error is
/// returned and the delete must not go ahead. Returns every session stopped.
///
/// The tagged list is asked for only after the live ones are stopped: a daemon built before
/// `ListTagged` drops the connection on it, which must not fail those kills. Only a real
/// answer lets the delete go on. Any failure (`UNKNOWN_REQUEST`, a drop, even twice, no answer
/// in time, an older daemon) stops it with [`CANNOT_CHECK`]: it never falls back to the live
/// `List`, which leaves out sessions parked for Undo Close. The app takes over an older daemon
/// at launch, so this happens only when that upgrade failed.
pub fn stop_worktree_sessions(
    backend: &dyn Backend,
    layout_ids: Vec<SessionId>,
    wt: &Path,
) -> Result<Vec<SessionId>, String> {
    let tag = wt.to_string_lossy();
    let mut ids = with_tagged_sessions(backend, layout_ids, wt)?;
    all_stopped(kill_each(backend, &ids))?;
    let tagged = backend.tagged_sessions(&tag).map_err(cannot_check)?;
    let more: Vec<SessionId> = tagged.into_iter().filter(|id| !ids.contains(id)).collect();
    all_stopped(kill_each(backend, &more))?;
    ids.extend(more);
    // One started or unparked by another client after that answer: stop rather than delete.
    match backend.tagged_sessions(&tag) {
        Ok(left) if left.is_empty() => Ok(ids),
        Ok(left) => Err(format!(
            "A terminal was opened in this worktree while it was being deleted; nothing was \
             deleted. Try again. (sessions {left:?})"
        )),
        Err(e) => Err(cannot_check(e)),
    }
}

/// The start of the error when the daemon cannot confirm a worktree's full list of terminals
/// (see [`stop_worktree_sessions`]). The live ones were stopped before it was asked.
pub const CANNOT_CHECK: &str = "This daemon cannot list the worktree's terminals; nothing was \
     deleted, but its open terminals may already have been stopped. Quit and reopen 22nd to \
     update the daemon, then try again.";

fn cannot_check(e: TaggedError) -> String {
    format!("{CANNOT_CHECK} ({e})")
}

/// `Err` naming every kill that failed.
fn all_stopped(failed: Vec<String>) -> Result<(), String> {
    if failed.is_empty() {
        return Ok(());
    }
    Err(format!(
        "Could not stop every terminal; nothing was deleted. {}",
        failed.join("; ")
    ))
}

/// Kill each of `ids`; the failures (a session already gone is not one), described.
fn kill_each(backend: &dyn Backend, ids: &[SessionId]) -> Vec<String> {
    ids.iter()
        .filter_map(|&id| match backend.kill(id) {
            Err(e) if !already_gone(&e, id) => Some(format!("session {id}: {e:#}")),
            _ => None,
        })
        .collect()
}

/// A kill error that means session `id` is gone (nothing of it runs): the daemon's own typed
/// answer, or the in-process backend's bare "no such session". Anything else (refused,
/// unanswered, not connected, another epoch) means it may still be running.
pub fn already_gone(e: &anyhow::Error, id: SessionId) -> bool {
    #[cfg(unix)]
    if let Some(gone) = e.downcast_ref::<twenty2nd_client::daemon::NoSuchSession>() {
        return gone.0 == id;
    }
    e.chain().count() == 1 && e.to_string() == twenty2nd_proto::no_such_session(id)
}

/// Drop `wt` from the layout once its sessions are stopped.
pub fn forget_worktree(layout: &mut LayoutFile, wt: &Path) {
    layout.worktrees.remove(wt);
    if layout.selected.as_deref() == Some(wt) {
        layout.selected = None;
    }
}

/// Delete worktree `wt` of `repo`: sessions are killed first, then the layout entry is
/// removed, then git removes the directory and branch. The UI runs the same two halves
/// (`prepare_delete` on the UI thread, `delete_worktree` on the job thread).
#[allow(
    dead_code,
    reason = "blocking form of the flow the UI runs in two halves"
)]
pub fn delete_worktree_flow(
    backend: &dyn Backend,
    ws: &dyn Workspace,
    layout: &mut LayoutFile,
    repo: &Path,
    wt: &Path,
    expect: &DeleteExpect,
) -> Result<(), WorkspaceError> {
    prepare_delete(backend, layout, wt).map_err(WorkspaceError::Io)?;
    ws.delete_worktree(repo, wt, expect)
}

/// The daemon lineage changed while a delete stopped the worktree's terminals.
pub const DAEMON_CHANGED: &str =
    "The daemon changed while stopping terminals; nothing was deleted. Try again.";

/// Note shown when the worktree changed between the preview the user saw and the delete.
pub const CHANGED_NOTE: &str =
    "This worktree changed since you looked (branch, commit or work that would be lost). Nothing was deleted; review the new preview.";

/// Right before deleting: does a fresh preview still show what the user confirmed (same
/// branch and commit, and no more uncommitted files, branch-only commits, ignored files or
/// ignored folders than the dialog said (entries only: what grows inside an ignored folder is
/// not compared, as its contents are never walked), and no nested repo it did not name or with more work than it said)?
/// Fewer losses still pass, so a shrinking count never makes the dialog ask again.
/// `Err` carries the fresh preview to show instead.
#[allow(
    clippy::result_large_err,
    reason = "called once per delete; the fresh preview is handed straight back"
)]
pub fn still_confirmed(
    shown: &DeletePreview,
    fresh: Result<DeletePreview, WorkspaceError>,
) -> Result<(), Result<DeletePreview, WorkspaceError>> {
    let nested_within = |p: &DeletePreview| {
        p.nested_repos.iter().all(|n| {
            shown.nested_repos.iter().any(|s| {
                s.path == n.path
                    && n.dirty_files <= s.dirty_files
                    && n.unpushed_commits <= s.unpushed_commits
            })
        })
    };
    match fresh {
        Ok(p)
            if p.expect() == shown.expect()
                && p.dirty_files <= shown.dirty_files
                && p.unpushed_commits <= shown.unpushed_commits
                && p.ignored_files <= shown.ignored_files
                && p.ignored_folders <= shown.ignored_folders
                && nested_within(&p) =>
        {
            Ok(())
        }
        other => Err(other),
    }
}

/// The delete preview of `wt`, refused (`BranchCheckedOutElsewhere`) when another worktree
/// of `repo` has the same branch checked out: deleting the branch would take it from under
/// that worktree, so the dialog says so with Delete disabled before any terminal stops.
pub fn delete_preview(
    ws: &dyn Workspace,
    repo: &Path,
    wt: &Path,
) -> Result<DeletePreview, WorkspaceError> {
    let preview = ws.delete_preview(wt)?;
    if let Some(branch) = &preview.branch {
        let other = ws
            .worktrees(repo)?
            .into_iter()
            .find(|w| w.path != wt && w.branch.as_ref() == Some(branch));
        if let Some(other) = other {
            return Err(WorkspaceError::BranchCheckedOutElsewhere {
                branch: branch.clone(),
                worktree: other.path,
            });
        }
    }
    Ok(preview)
}

/// The git half of a delete, run on the job thread once the worktree's terminals are
/// stopped: check once more that nothing beyond what the user confirmed would be lost (the
/// stopped terminals may have written files or committed), then delete with the confirmed
/// branch and commit, which git checks again itself. A grown loss is `ChangedSinceConfirmed`
/// and nothing is deleted.
pub fn delete_if_still_confirmed(
    ws: &dyn Workspace,
    repo: &Path,
    wt: &Path,
    shown: &DeletePreview,
) -> Result<(), WorkspaceError> {
    match still_confirmed(shown, ws.delete_preview(wt)) {
        Ok(()) => ws.delete_worktree(repo, wt, &shown.expect()),
        Err(Err(e)) => Err(e),
        Err(Ok(_)) => Err(WorkspaceError::ChangedSinceConfirmed(wt.to_owned())),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use super::*;
    use crate::fake_backend::{lock, Call, CallLog, FakeBackend};
    use crate::geom;
    use crate::workspace::layout::WorktreeTabs;
    use crate::workspace::panes::{Dir, Tab};
    use twenty2nd_client::workspace::NestedRepo;
    use twenty2nd_client::{
        BranchSource, MemoryWorkspace, Repo, RepoKind, Worktree, WorktreeStatus,
    };
    use twenty2nd_proto::{AgentKind, AgentState, SessionInfo, SpawnSpec};
    use twenty2nd_term::Size;

    fn preview(branch: Option<&str>, dirty: u32, unpushed: u32) -> DeletePreview {
        DeletePreview {
            path: "/c/app-feat-x".into(),
            branch: branch.map(Into::into),
            dirty_files: dirty,
            unpushed_commits: unpushed,
            head: "0".into(),
            ..DeletePreview::default()
        }
    }

    #[test]
    fn delete_copy_plural() {
        let lines = delete_message(&preview(Some("feat/x"), 3, 2), 1);
        assert_eq!(
            lines,
            vec![
                "Removes /c/app-feat-x.",
                "Branch feat/x will be deleted.",
                "3 uncommitted files will be lost.",
                "2 commits only on this branch will be lost.",
                "1 open terminal(s) will be closed.",
            ]
        );
    }

    #[test]
    fn delete_copy_zero_and_one() {
        let lines = delete_message(&preview(Some("b"), 0, 0), 0);
        assert_eq!(
            lines,
            vec![
                "Removes /c/app-feat-x.",
                "Branch b will be deleted.",
                "No uncommitted files.",
            ]
        );
        let lines = delete_message(&preview(Some("b"), 1, 1), 2);
        assert!(lines.contains(&"1 uncommitted file will be lost.".to_owned()));
        assert!(lines.contains(&"1 commit only on this branch will be lost.".to_owned()));
        assert!(lines.contains(&"2 open terminal(s) will be closed.".to_owned()));
    }

    #[test]
    fn delete_refused_only_when_losses_grew() {
        let shown = preview(Some("b"), 2, 1);
        assert!(still_confirmed(&shown, Ok(preview(Some("b"), 2, 1))).is_ok());
        // Fewer losses than confirmed: going ahead loses less than the dialog said.
        assert!(still_confirmed(&shown, Ok(preview(Some("b"), 1, 0))).is_ok());
        let more_files = still_confirmed(&shown, Ok(preview(Some("b"), 3, 1)));
        assert_eq!(more_files.unwrap_err().unwrap().dirty_files, 3);
        let more_commits = still_confirmed(&shown, Ok(preview(Some("b"), 2, 2)));
        assert_eq!(more_commits.unwrap_err().unwrap().unpushed_commits, 2);
        assert!(still_confirmed(&shown, Ok(preview(Some("c"), 2, 1))).is_err());
    }

    #[test]
    fn delete_copy_names_ignored_files_and_nested_repos() {
        let mut p = preview(Some("b"), 0, 0);
        p.ignored_files = 3;
        p.ignored_folders = 2;
        p.ignored_examples = vec![".env".into(), "target/".into()];
        p.nested_repos = vec![
            NestedRepo {
                path: "scratch".into(),
                dirty_files: 2,
                unpushed_commits: 1,
            },
            NestedRepo {
                path: "vendor/clean".into(),
                dirty_files: 0,
                unpushed_commits: 0,
            },
        ];
        let lines = delete_message(&p, 0);
        let mut one = preview(Some("b"), 0, 0);
        one.ignored_folders = 1;
        assert!(delete_message(&one, 0)
            .contains(&"1 ignored folder (with everything in it) will be deleted.".to_owned()));
        assert!(
            lines.contains(
                &"3 ignored files and 2 ignored folders (with everything in them) will be deleted (e.g. .env, target/).".to_owned()
            ),
            "{lines:?}"
        );
        assert!(lines.contains(
            &"Nested repo scratch with 2 uncommitted files and 1 commit not on any remote will be deleted."
                .to_owned()
        ));
        assert!(lines.contains(&"Nested repo vendor/clean will be deleted.".to_owned()));
    }

    #[test]
    fn delete_refused_when_ignored_files_or_nested_work_grew() {
        let mut shown = preview(Some("b"), 0, 0);
        shown.ignored_files = 1;
        let mut fresh = shown.clone();
        assert!(still_confirmed(&shown, Ok(fresh.clone())).is_ok());
        fresh.ignored_files = 2;
        assert!(still_confirmed(&shown, Ok(fresh.clone())).is_err());
        fresh.ignored_files = 0;
        assert!(still_confirmed(&shown, Ok(fresh.clone())).is_ok());
        // A new ignored folder; growth inside an existing one is not compared (no walk).
        fresh.ignored_folders = 1;
        assert!(still_confirmed(&shown, Ok(fresh.clone())).is_err());
        fresh.ignored_folders = 0;
        let nested = |dirty, unpushed| NestedRepo {
            path: "n".into(),
            dirty_files: dirty,
            unpushed_commits: unpushed,
        };
        // A nested repo the dialog did not mention.
        fresh.nested_repos = vec![nested(0, 0)];
        assert!(still_confirmed(&shown, Ok(fresh.clone())).is_err());
        shown.nested_repos = vec![nested(1, 1)];
        assert!(still_confirmed(&shown, Ok(fresh.clone())).is_ok());
        fresh.nested_repos = vec![nested(2, 1)];
        assert!(still_confirmed(&shown, Ok(fresh.clone())).is_err());
        fresh.nested_repos = vec![nested(1, 2)];
        assert!(still_confirmed(&shown, Ok(fresh)).is_err());
    }

    #[cfg(unix)]
    #[test]
    fn only_a_bare_no_such_session_answer_means_gone() {
        use twenty2nd_client::daemon::NoSuchSession;
        assert!(already_gone(&NoSuchSession(5).into(), 5));
        // In-process backend: its own map is the authority.
        assert!(already_gone(&anyhow::anyhow!("no such session: 5"), 5));
        // Anything wrapped or about another id: the session may still run.
        let timed_out =
            anyhow::anyhow!("daemon did not answer: no such session: 5").context("kill session 5");
        assert!(!already_gone(&timed_out, 5));
        assert!(!already_gone(&NoSuchSession(6).into(), 5));
        assert!(!already_gone(
            &anyhow::anyhow!("not connected to the daemon"),
            5
        ));
    }

    #[test]
    fn delete_copy_detached() {
        let lines = delete_message(&preview(None, 0, 0), 0);
        assert_eq!(lines[1], "Detached HEAD: no branch to delete.");
    }

    /// `Workspace` that logs `delete_worktree` into the backend's call log.
    struct RecordingWorkspace {
        inner: MemoryWorkspace,
        log: CallLog,
    }

    impl Workspace for RecordingWorkspace {
        fn repos(&self) -> Vec<Repo> {
            self.inner.repos()
        }
        fn add_repo(&self, path: &Path) -> Result<Repo, WorkspaceError> {
            self.inner.add_repo(path)
        }
        fn remove_repo(&self, root: &Path) -> Result<(), WorkspaceError> {
            self.inner.remove_repo(root)
        }
        fn worktrees(&self, repo: &Path) -> Result<Vec<Worktree>, WorkspaceError> {
            self.inner.worktrees(repo)
        }
        fn status(&self, wt: &Path) -> Result<WorktreeStatus, WorkspaceError> {
            self.inner.status(wt)
        }
        fn branches(&self, repo: &Path) -> Result<Vec<String>, WorkspaceError> {
            self.inner.branches(repo)
        }
        fn create_worktree(
            &self,
            repo: &Path,
            source: &BranchSource,
        ) -> Result<Worktree, WorkspaceError> {
            self.inner.create_worktree(repo, source)
        }
        fn delete_preview(&self, wt: &Path) -> Result<DeletePreview, WorkspaceError> {
            self.inner.delete_preview(wt)
        }
        fn delete_worktree(
            &self,
            repo: &Path,
            wt: &Path,
            expect: &DeleteExpect,
        ) -> Result<(), WorkspaceError> {
            lock(&self.log).push(Call::Other(format!("delete_worktree {}", wt.display())));
            self.inner.delete_worktree(repo, wt, expect)
        }
    }

    fn spec(tag: &str) -> SpawnSpec {
        SpawnSpec {
            command: crate::daemon::wiring::shell_spec(Path::new(tag), None, None),
            tag: tag.into(),
        }
    }

    #[test]
    fn delete_aborts_when_kill_fails() {
        let log = CallLog::default();
        let backend = FakeBackend::with_log(Arc::clone(&log));
        let ws = RecordingWorkspace {
            inner: MemoryWorkspace::new(vec![(
                Repo {
                    name: "app".into(),
                    root: "/r/app".into(),
                    kind: RepoKind::Git,
                },
                vec![Worktree {
                    path: "/r/app-x".into(),
                    branch: Some("x".into()),
                    head: "0".into(),
                    is_main: false,
                    locked: false,
                    prunable: false,
                }],
            )]),
            log: Arc::clone(&log),
        };
        let id = backend
            .spawn(spec("/r/app-x"), Size { cols: 80, rows: 24 })
            .unwrap();
        let mut layout = LayoutFile::default();
        let tab = Tab::new(layout.alloc_pane(), id);
        layout
            .worktrees
            .insert("/r/app-x".into(), WorktreeTabs::single(vec![tab], 0));
        *lock(&backend.fail_kill) = true;
        let err = delete_worktree_flow(
            &backend,
            &ws,
            &mut layout,
            Path::new("/r/app"),
            Path::new("/r/app-x"),
            &DeleteExpect {
                branch: Some("x".into()),
                head: "0".into(),
            },
        )
        .unwrap_err();
        assert!(err.to_string().contains("not permitted"), "{err}");
        let calls = lock(&log).clone();
        assert!(calls.contains(&Call::Kill(id)));
        assert!(!calls.iter().any(|c| matches!(c, Call::Other(_))));
        assert!(layout.worktrees.contains_key(Path::new("/r/app-x")));
        assert_eq!(ws.worktrees(Path::new("/r/app")).unwrap().len(), 1);
    }

    #[test]
    fn delete_kills_sessions_before_removal() {
        let log = CallLog::default();
        let backend = FakeBackend::with_log(Arc::clone(&log));
        let ws = RecordingWorkspace {
            inner: MemoryWorkspace::new(vec![(
                Repo {
                    name: "app".into(),
                    root: "/r/app".into(),
                    kind: RepoKind::Git,
                },
                vec![
                    Worktree {
                        path: "/r/app".into(),
                        branch: Some("main".into()),
                        head: "0".into(),
                        is_main: true,
                        locked: false,
                        prunable: false,
                    },
                    Worktree {
                        path: "/r/app-x".into(),
                        branch: Some("x".into()),
                        head: "0".into(),
                        is_main: false,
                        locked: false,
                        prunable: false,
                    },
                ],
            )]),
            log: Arc::clone(&log),
        };
        let size = Size { cols: 80, rows: 24 };
        let a = backend.spawn(spec("/r/app-x"), size).unwrap();
        let b = backend.spawn(spec("/r/app-x"), size).unwrap();
        // Tagged for the worktree but not in the layout (e.g. adopted later).
        let c = backend.spawn(spec("/r/app-x"), size).unwrap();
        let other = backend.spawn(spec("/r/app"), size).unwrap();
        let mut layout = LayoutFile::default();
        let mut tab = Tab::new(layout.alloc_pane(), a);
        let area = geom::Rect::from_min_size(geom::Pos2::ZERO, geom::vec2(800.0, 600.0));
        tab.split(
            Dir::Right,
            layout.alloc_pane(),
            b,
            area,
            geom::vec2(10.0, 10.0),
        );
        layout
            .worktrees
            .insert("/r/app-x".into(), WorktreeTabs::single(vec![tab], 0));
        let other_tab = Tab::new(layout.alloc_pane(), other);
        layout
            .worktrees
            .insert("/r/app".into(), WorktreeTabs::single(vec![other_tab], 0));
        layout.selected = Some("/r/app-x".into());

        delete_worktree_flow(
            &backend,
            &ws,
            &mut layout,
            Path::new("/r/app"),
            Path::new("/r/app-x"),
            &DeleteExpect {
                branch: Some("x".into()),
                head: "0".into(),
            },
        )
        .unwrap();

        let calls = lock(&log).clone();
        let delete_at = calls
            .iter()
            .position(|c| matches!(c, Call::Other(s) if s == "delete_worktree /r/app-x"))
            .expect("delete_worktree called");
        for id in [a, b, c] {
            let kill_at = calls
                .iter()
                .position(|x| *x == Call::Kill(id))
                .unwrap_or_else(|| panic!("session {id} not killed"));
            assert!(kill_at < delete_at, "kill {id} after delete");
        }
        assert!(!calls.contains(&Call::Kill(other)));
        assert!(!layout.worktrees.contains_key(Path::new("/r/app-x")));
        assert!(layout.worktrees.contains_key(Path::new("/r/app")));
        assert_eq!(layout.selected, None);
        assert_eq!(ws.worktrees(Path::new("/r/app")).unwrap().len(), 1);
    }

    /// `/r/app` (main) and `/r/app-x`, deletes recorded into `log`.
    fn two_worktrees(log: &CallLog) -> RecordingWorkspace {
        let wt = |path: &str, branch: &str, is_main| Worktree {
            path: path.into(),
            branch: Some(branch.into()),
            head: "0".into(),
            is_main,
            locked: false,
            prunable: false,
        };
        RecordingWorkspace {
            inner: MemoryWorkspace::new(vec![(
                Repo {
                    name: "app".into(),
                    root: "/r/app".into(),
                    kind: RepoKind::Git,
                },
                vec![wt("/r/app", "main", true), wt("/r/app-x", "x", false)],
            )]),
            log: Arc::clone(log),
        }
    }

    fn expect_x() -> DeleteExpect {
        DeleteExpect {
            branch: Some("x".into()),
            head: "0".into(),
        }
    }

    /// Sessions parked for Undo Close (by an app run that has quit since: in no layout, not
    /// listed) are asked of the backend by tag and stopped, all before git deletes; another
    /// worktree's parked session is left alone.
    #[test]
    fn delete_stops_parked_sessions_before_removal() {
        let log = CallLog::default();
        let backend = FakeBackend::with_log(Arc::clone(&log));
        let ws = two_worktrees(&log);
        let size = Size { cols: 80, rows: 24 };
        let live = backend.spawn(spec("/r/app-x"), size).unwrap();
        let parked = backend.spawn(spec("/r/app-x"), size).unwrap();
        let elsewhere = backend.spawn(spec("/r/app"), size).unwrap();
        backend
            .park(parked, std::time::Duration::from_secs(600))
            .unwrap();
        backend
            .park(elsewhere, std::time::Duration::from_secs(600))
            .unwrap();
        let mut layout = LayoutFile::default();
        let tab = Tab::new(layout.alloc_pane(), live);
        layout
            .worktrees
            .insert("/r/app-x".into(), WorktreeTabs::single(vec![tab], 0));

        delete_worktree_flow(
            &backend,
            &ws,
            &mut layout,
            Path::new("/r/app"),
            Path::new("/r/app-x"),
            &expect_x(),
        )
        .unwrap();

        let calls = lock(&log).clone();
        let at = |c: &Call| calls.iter().position(|x| x == c);
        let delete_at = at(&Call::Other("delete_worktree /r/app-x".into())).expect("deleted");
        for id in [live, parked] {
            let kill_at = at(&Call::Kill(id)).unwrap_or_else(|| panic!("{id} not killed"));
            assert!(kill_at < delete_at, "kill {id} after delete");
        }
        assert!(at(&Call::Kill(elsewhere)).is_none());
        // Asked once for the sessions, once more to confirm none is left.
        assert_eq!(*lock(&backend.tagged_asked), vec!["/r/app-x".to_owned(); 2]);
    }

    /// A session of the worktree appears after the tagged answer (another client starts or
    /// unparks it while the others are being killed): the confirming ask finds it, and the
    /// delete stops before git runs.
    #[test]
    fn delete_aborts_when_a_session_appears_after_the_kills() {
        let log = CallLog::default();
        let backend = FakeBackend::with_log(Arc::clone(&log));
        let ws = two_worktrees(&log);
        let size = Size { cols: 80, rows: 24 };
        let live = backend.spawn(spec("/r/app-x"), size).unwrap();
        lock(&backend.appear_after_tagged).push(SessionInfo {
            id: 99,
            tag: "/r/app-x".into(),
            title: None,
            size,
            exit: None,
            status: Default::default(),
        });
        let mut layout = LayoutFile::default();
        let err = delete_worktree_flow(
            &backend,
            &ws,
            &mut layout,
            Path::new("/r/app"),
            Path::new("/r/app-x"),
            &expect_x(),
        )
        .unwrap_err();
        assert!(err.to_string().contains("nothing was deleted"), "{err}");
        let calls = lock(&log).clone();
        assert!(calls.contains(&Call::Kill(live)));
        assert!(
            !calls.iter().any(|c| matches!(c, Call::Other(_))),
            "git ran"
        );
        assert_eq!(ws.worktrees(Path::new("/r/app")).unwrap().len(), 2);
    }

    /// The daemon does not answer the tagged list in time (or the connection drops, even
    /// twice): a parked terminal may still run there, so nothing is deleted and git never
    /// runs. The message says the live terminals may already be stopped.
    #[test]
    fn delete_aborts_when_the_tagged_list_times_out() {
        let log = CallLog::default();
        let backend = FakeBackend::with_log(Arc::clone(&log));
        let ws = two_worktrees(&log);
        let parked = backend
            .spawn(spec("/r/app-x"), Size { cols: 80, rows: 24 })
            .unwrap();
        backend
            .park(parked, std::time::Duration::from_secs(600))
            .unwrap();
        *lock(&backend.tagged_timeout) = true;
        let mut layout = LayoutFile::default();
        let err = delete_worktree_flow(
            &backend,
            &ws,
            &mut layout,
            Path::new("/r/app"),
            Path::new("/r/app-x"),
            &expect_x(),
        )
        .unwrap_err();
        let err = err.to_string();
        assert!(err.starts_with(CANNOT_CHECK), "{err}");
        assert!(err.contains("nothing was deleted"), "{err}");
        assert!(err.contains("may already have been stopped"), "{err}");
        assert!(
            !lock(&log).iter().any(|c| matches!(c, Call::Other(_))),
            "git ran"
        );
        assert_eq!(ws.worktrees(Path::new("/r/app")).unwrap().len(), 2);
    }

    /// A parked session that cannot be stopped keeps the worktree: git never runs.
    #[test]
    fn delete_aborts_when_a_parked_kill_fails() {
        let log = CallLog::default();
        let backend = FakeBackend::with_log(Arc::clone(&log));
        let ws = two_worktrees(&log);
        let parked = backend
            .spawn(spec("/r/app-x"), Size { cols: 80, rows: 24 })
            .unwrap();
        backend
            .park(parked, std::time::Duration::from_secs(600))
            .unwrap();
        *lock(&backend.fail_kill) = true;
        let mut layout = LayoutFile::default();
        let err = delete_worktree_flow(
            &backend,
            &ws,
            &mut layout,
            Path::new("/r/app"),
            Path::new("/r/app-x"),
            &expect_x(),
        )
        .unwrap_err();
        assert!(err.to_string().contains("nothing was deleted"), "{err}");
        let calls = lock(&log).clone();
        assert!(calls.contains(&Call::Kill(parked)));
        assert!(!calls.iter().any(|c| matches!(c, Call::Other(_))));
        assert_eq!(ws.worktrees(Path::new("/r/app")).unwrap().len(), 2);
    }

    /// A daemon that cannot answer `ListTagged` (`Unsupported`: it answered
    /// `UNKNOWN_REQUEST`, it is older) never lets the delete fall back to `List`: the live
    /// sessions are stopped first, as always, then the delete aborts and git never runs, so
    /// a parked terminal cannot outlive its directory.
    #[test]
    fn delete_aborts_when_the_tagged_list_is_unsupported() {
        let log = CallLog::default();
        let backend = FakeBackend::with_log(Arc::clone(&log));
        let ws = two_worktrees(&log);
        let size = Size { cols: 80, rows: 24 };
        let live = backend.spawn(spec("/r/app-x"), size).unwrap();
        let parked = backend.spawn(spec("/r/app-x"), size).unwrap();
        backend
            .park(parked, std::time::Duration::from_secs(600))
            .unwrap();
        *lock(&backend.tagged_unsupported) = true;
        let mut layout = LayoutFile::default();
        let err = delete_worktree_flow(
            &backend,
            &ws,
            &mut layout,
            Path::new("/r/app"),
            Path::new("/r/app-x"),
            &expect_x(),
        )
        .unwrap_err()
        .to_string();
        assert!(err.starts_with(CANNOT_CHECK), "{err}");
        let calls = lock(&log).clone();
        assert!(calls.contains(&Call::Kill(live)), "the live one first");
        assert!(!calls.contains(&Call::Kill(parked)));
        assert!(
            !calls.iter().any(|c| matches!(c, Call::Other(_))),
            "git ran"
        );
        assert_eq!(ws.worktrees(Path::new("/r/app")).unwrap().len(), 2);
        assert_eq!(*lock(&backend.tagged_asked), vec!["/r/app-x".to_owned()]);
    }

    #[test]
    fn expand_tilde_cases() {
        let home = Path::new("/Users/me");
        assert_eq!(expand_tilde("~", home), PathBuf::from("/Users/me"));
        assert_eq!(
            expand_tilde("~/code/x", home),
            PathBuf::from("/Users/me/code/x")
        );
        assert_eq!(
            expand_tilde("  ~/a b  ", home),
            PathBuf::from("/Users/me/a b")
        );
        assert_eq!(expand_tilde("/abs/path", home), PathBuf::from("/abs/path"));
        assert_eq!(expand_tilde("~other/x", home), PathBuf::from("~other/x"));
    }

    #[test]
    fn collapse_home_cases() {
        let home = Path::new("/Users/me");
        assert_eq!(collapse_home(Path::new("/Users/me"), home), "~");
        assert_eq!(
            collapse_home(Path::new("/Users/me/code/x"), home),
            "~/code/x"
        );
        assert_eq!(collapse_home(Path::new("/Users/meow"), home), "/Users/meow");
        assert_eq!(collapse_home(Path::new("/tmp/a"), home), "/tmp/a");
    }

    #[test]
    fn complete_dir_completes_directories_only() {
        let tmp = crate::test_env::tempdir();
        let home = tmp.path();
        for d in [
            "code/alpha",
            "code/alps",
            "code/beta",
            "code/.hidden",
            "solo/only",
        ] {
            std::fs::create_dir_all(home.join(d)).unwrap();
        }
        std::fs::write(home.join("code/alpine.txt"), "").unwrap();
        std::fs::write(home.join("code/bet.txt"), "").unwrap();
        let c = |s: &str| complete_dir(s, home);
        // `~` stays as typed; one match ends with `/`.
        assert_eq!(c("~"), Some("~/".to_owned()));
        assert_eq!(c("~/co"), Some("~/code/".to_owned()));
        assert_eq!(c("~/solo/"), Some("~/solo/only/".to_owned()));
        // Several: their longest common prefix; a file never counts.
        assert_eq!(c("~/code/a"), Some("~/code/alp".to_owned()));
        assert_eq!(c("~/code/alp"), None, "nothing more in common");
        assert_eq!(c("~/code/b"), Some("~/code/beta/".to_owned()));
        // Hidden only on a `.` prefix.
        assert_eq!(c("~/code/."), Some("~/code/.hidden/".to_owned()));
        assert_eq!(c("~/code/x"), None);
        // An absolute path completes the same way.
        let abs = format!("{}/so", home.display());
        assert_eq!(c(&abs), Some(format!("{}/solo/", home.display())));
        // Nothing to go on.
        assert_eq!(c(""), None);
        assert_eq!(c("code/a"), None);
        assert_eq!(c("~/missing/a"), None);
    }

    #[test]
    fn validate_branch_name_cases() {
        assert!(validate_branch_name("feat/x").is_ok());
        assert!(validate_branch_name("fix-1.2").is_ok());
        assert!(validate_branch_name("").is_err());
        assert!(validate_branch_name("   ").is_err());
        assert!(validate_branch_name("a b").is_err());
        assert!(validate_branch_name("a\tb").is_err());
        assert!(validate_branch_name("a..b").is_err());
        assert!(validate_branch_name("-x").is_err());
    }

    #[test]
    fn close_needs_confirm_only_with_agent() {
        assert!(!close_needs_confirm(&[]));
        assert!(!close_needs_confirm(&[AgentStatus::default()]));
        let claude = AgentStatus {
            agent: Some(AgentKind::Claude),
            state: AgentState::Waiting,
            attention: false,
        };
        assert!(close_needs_confirm(&[AgentStatus::default(), claude]));
        assert_eq!(close_message(2), "2 agent(s) running here will be stopped.");
        assert_eq!(close_copy(true, 2, 0).message, close_message(2));
        assert_eq!(close_copy(true, 2, 0).label, "stop & close tab");
        assert_eq!(
            close_copy(true, 2, 10).message,
            "2 agent(s) running here. Closes the tab. ⇧⌘T within 10s to reopen."
        );
        let on = close_copy(false, 1, 30);
        assert_eq!(
            on.message,
            "1 agent(s) running here. Closes the pane. ⇧⌘T within 30s to reopen."
        );
        assert_eq!(
            (on.hint, on.label.as_str()),
            ("esc cancels · enter closes", "close pane")
        );
    }
}
