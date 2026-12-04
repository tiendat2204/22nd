//! Worktree list, create and delete. Owned by Track C.

use std::path::{Path, PathBuf};

use twenty2nd_client::workspace::{
    BranchSource, DeleteExpect, DeletePreview, NestedRepo, WorkspaceError, Worktree,
};

use crate::cmd;
use crate::pathnorm::{self, norm_as, same_as, Style};
use crate::status::{losses, status};

/// How many ignored paths the delete dialog names.
const IGNORED_EXAMPLES: usize = 3;

pub fn list(repo: &Path) -> Result<Vec<Worktree>, WorkspaceError> {
    let out = cmd::run(repo, &["worktree", "list", "--porcelain", "-z"])?;
    Ok(parse_list(&out))
}

/// Parse `git worktree list --porcelain -z`. Entries are blocks of NUL
/// terminated fields; a block ends with an empty field. First entry is main.
/// Paths are in [`pathnorm::norm_path`] form (`C:\x`, not git's `C:/x`, on Windows).
pub fn parse_list(out: &str) -> Vec<Worktree> {
    parse_list_as(Style::HOST, out)
}

fn parse_list_as(style: Style, out: &str) -> Vec<Worktree> {
    let mut list: Vec<Worktree> = Vec::new();
    let mut cur: Option<Worktree> = None;
    for field in out.split('\0') {
        if field.is_empty() {
            if let Some(w) = cur.take() {
                list.push(w);
            }
            continue;
        }
        if let Some(p) = field.strip_prefix("worktree ") {
            if let Some(w) = cur.take() {
                list.push(w);
            }
            cur = Some(Worktree {
                path: norm_as(style, Path::new(p)),
                branch: None,
                head: String::new(),
                is_main: false,
                locked: false,
                prunable: false,
            });
        } else if let Some(w) = cur.as_mut() {
            if let Some(h) = field.strip_prefix("HEAD ") {
                w.head = h.to_owned();
            } else if let Some(b) = field.strip_prefix("branch ") {
                w.branch = Some(b.strip_prefix("refs/heads/").unwrap_or(b).to_owned());
            } else if field == "locked" || field.starts_with("locked ") {
                w.locked = true;
            } else if field == "prunable" || field.starts_with("prunable ") {
                w.prunable = true;
            }
        }
    }
    if let Some(w) = cur.take() {
        list.push(w);
    }
    if let Some(first) = list.first_mut() {
        first.is_main = true;
    }
    list
}

fn sanitize(branch: &str) -> String {
    branch
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-') {
                c
            } else {
                '-'
            }
        })
        .collect()
}

/// `<repo parent>/<repo name>-<sanitized branch>`, with `-2`, `-3`, ... when taken.
pub fn child_path(repo_root: &Path, branch: &str) -> PathBuf {
    let parent = repo_root.parent().unwrap_or(repo_root);
    let name = repo_root
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| "repo".to_owned());
    let base = format!("{name}-{}", sanitize(branch));
    let mut path = parent.join(&base);
    let mut n = 2;
    while path.symlink_metadata().is_ok() {
        path = parent.join(format!("{base}-{n}"));
        n += 1;
    }
    path
}

fn refs(repo: &Path, namespace: &str) -> Result<Vec<String>, WorkspaceError> {
    let out = cmd::run(repo, &["for-each-ref", "--format=%(refname)", namespace])?;
    Ok(out.lines().map(str::to_owned).collect())
}

/// Local branches plus remote-only ones (reported by short name), sorted, unique.
pub fn branches(repo: &Path) -> Result<Vec<String>, WorkspaceError> {
    let mut names: Vec<String> = refs(repo, "refs/heads")?
        .iter()
        .filter_map(|r| r.strip_prefix("refs/heads/").map(str::to_owned))
        .collect();
    for r in refs(repo, "refs/remotes")? {
        let Some(rest) = r.strip_prefix("refs/remotes/") else {
            continue;
        };
        let Some((_, name)) = rest.split_once('/') else {
            continue;
        };
        if name == "HEAD" {
            continue;
        }
        names.push(name.to_owned());
    }
    names.sort();
    names.dedup();
    Ok(names)
}

fn local_exists(repo: &Path, name: &str) -> bool {
    cmd::run(
        repo,
        &[
            "show-ref",
            "--verify",
            "--quiet",
            &format!("refs/heads/{name}"),
        ],
    )
    .is_ok()
}

fn remote_ref(repo: &Path, name: &str) -> Result<Option<String>, WorkspaceError> {
    let remotes = cmd::run(repo, &["remote"])?;
    let all = refs(repo, "refs/remotes")?;
    for remote in remotes.lines() {
        let full = format!("refs/remotes/{remote}/{name}");
        if all.contains(&full) {
            return Ok(Some(format!("{remote}/{name}")));
        }
    }
    Ok(None)
}

fn invalid(command: &str, what: &str, v: &str) -> WorkspaceError {
    WorkspaceError::Git {
        command: command.to_owned(),
        stderr: format!("invalid {what} {v:?}: must not be empty or start with '-'"),
    }
}

pub fn create(repo: &Path, source: &BranchSource) -> Result<Worktree, WorkspaceError> {
    let (name, base) = match source {
        BranchSource::New { name, base } => (name, base.as_deref()),
        BranchSource::Existing { name } => (name, None),
    };
    if name.is_empty() || name.starts_with('-') {
        return Err(invalid("git worktree add", "branch name", name));
    }
    if let Some(b) = base {
        if b.is_empty() || b.starts_with('-') {
            return Err(invalid("git worktree add", "base", b));
        }
    }
    let path = child_path(repo, name);
    let p = path.to_string_lossy().into_owned();
    match source {
        BranchSource::New { .. } => {
            cmd::run(
                repo,
                &["worktree", "add", "-b", name, &p, base.unwrap_or("HEAD")],
            )?;
        }
        BranchSource::Existing { .. } => {
            if local_exists(repo, name) {
                cmd::run(repo, &["worktree", "add", &p, name])?;
            } else if let Some(remote) = remote_ref(repo, name)? {
                cmd::run(
                    repo,
                    &["worktree", "add", "--track", "-b", name, &p, &remote],
                )?;
            } else {
                // Let git produce its own error message.
                cmd::run(repo, &["worktree", "add", &p, name])?;
            }
        }
    }
    let canon = pathnorm::canonicalize(&path).unwrap_or(path);
    find_entry(Style::HOST, &list(repo)?, &canon, &canon)
        .cloned()
        .ok_or(WorkspaceError::NotFound(canon))
}

/// The entry of `all` at `canon` (or, failing that, at `wt` as given).
fn find_entry<'a>(
    style: Style,
    all: &'a [Worktree],
    canon: &Path,
    wt: &Path,
) -> Option<&'a Worktree> {
    // Exact match first; a case-insensitive match only when it is the only one, so two
    // worktrees that differ only in case (case-sensitive NTFS dirs) are never confused.
    if let Some(w) = all.iter().find(|w| w.path == canon || w.path == wt) {
        return Some(w);
    }
    let mut hits = all
        .iter()
        .filter(|w| same_as(style, &w.path, canon) || same_as(style, &w.path, wt));
    let first = hits.next()?;
    hits.next().is_none().then_some(first)
}

fn count(wt: &Path, rest: &[&str]) -> Result<u32, WorkspaceError> {
    let mut args = vec!["rev-list", "--count"];
    args.extend_from_slice(rest);
    Ok(cmd::run(wt, &args)?.trim().parse().unwrap_or(0))
}

/// What deleting `wt` would lose: uncommitted files and commits only on its branch.
///
/// `Err(BranchCheckedOutElsewhere)` when another worktree has its branch checked out too:
/// such a worktree cannot be deleted (its branch would be deleted under the other one), and
/// the preview says so before the app stops any of its terminals.
pub fn delete_preview(wt: &Path) -> Result<DeletePreview, WorkspaceError> {
    let found = losses(wt)?;
    let st = found.status;
    if let Some(b) = &st.branch {
        let me = pathnorm::canonicalize(wt).unwrap_or_else(|_| wt.to_owned());
        checked_out_elsewhere(&list(wt)?, b, &me)?;
    }
    let unpushed_commits = match &st.branch {
        // Detached: commits reachable only from HEAD are lost on delete.
        None => count(wt, &["HEAD", "--not", "--branches", "--remotes"])?,
        Some(b) => {
            let full = format!("refs/heads/{b}");
            // With --branches the pattern is relative to refs/heads/.
            let exclude = format!("--exclude={b}");
            count(wt, &[&full, "--not", &exclude, "--branches", "--remotes"])?
        }
    };
    let head = cmd::run(wt, &["rev-parse", "HEAD"])?.trim().to_owned();
    let nested_repos = found
        .nested
        .iter()
        .map(|dir| nested_repo(wt, dir))
        .collect::<Result<_, _>>()?;
    Ok(DeletePreview {
        path: wt.to_owned(),
        branch: st.branch,
        dirty_files: st.dirty_files,
        unpushed_commits,
        head,
        ignored_files: count_u32(found.ignored.iter().filter(|p| !p.ends_with('/'))),
        ignored_folders: count_u32(found.ignored.iter().filter(|p| p.ends_with('/'))),
        ignored_examples: found.ignored.into_iter().take(IGNORED_EXAMPLES).collect(),
        nested_repos,
    })
}

fn count_u32<T>(it: impl Iterator<Item = T>) -> u32 {
    u32::try_from(it.count()).unwrap_or(u32::MAX)
}

/// The work of its own a repo nested at `wt/dir` would lose: uncommitted files, and commits
/// of its `HEAD` or any local branch that no remote-tracking branch has (all of them when it has no remote). A repo
/// without commits yet has none.
fn nested_repo(wt: &Path, dir: &str) -> Result<NestedRepo, WorkspaceError> {
    let path = wt.join(dir);
    let dirty_files = status(&path)?.dirty_files;
    let has_head = cmd::run(&path, &["rev-parse", "--verify", "-q", "HEAD"]).is_ok();
    // Every local branch counts, even when the checkout itself is on an unborn branch.
    let mut revs = vec!["--branches"];
    if has_head {
        revs.push("HEAD");
    }
    revs.extend(["--not", "--remotes"]);
    let unpushed_commits = count(&path, &revs)?;
    Ok(NestedRepo {
        path: PathBuf::from(dir),
        dirty_files,
        unpushed_commits,
    })
}

/// Remove the worktree (even dirty or locked) and then its branch, but only while its branch
/// and HEAD still match what the user confirmed (`expect`): an agent may have switched the
/// worktree to another branch since the preview, and that branch must not be deleted.
pub fn delete(repo: &Path, wt: &Path, expect: &DeleteExpect) -> Result<(), WorkspaceError> {
    let canon = pathnorm::canonicalize(wt).unwrap_or_else(|_| wt.to_owned());
    let all = list(repo)?;
    let entry = find_entry(Style::HOST, &all, &canon, wt)
        .cloned()
        .ok_or_else(|| WorkspaceError::NotFound(wt.to_owned()))?;
    if entry.is_main {
        return Err(WorkspaceError::MainWorktree(wt.to_owned()));
    }
    if entry.branch != expect.branch || entry.head != expect.head {
        return Err(WorkspaceError::ChangedSinceConfirmed(wt.to_owned()));
    }
    // `update-ref -d` below bypasses git's own refusal to delete a branch that another
    // worktree has checked out, so refuse here, before anything is removed.
    if let Some(b) = &entry.branch {
        checked_out_elsewhere(&all, b, &entry.path)?;
    }
    let p = entry.path.to_string_lossy().into_owned();
    match cmd::run(repo, &["worktree", "remove", "--force", "--force", &p]) {
        // Normal path: git removed its own admin dir; no repo-wide prune.
        Ok(_) if !entry.path.exists() => {}
        // Fallback: leftovers or a directory that was already gone.
        res => {
            if res.is_err() && entry.path.exists() {
                return res.map(|_| ());
            }
            if entry.path.exists() {
                std::fs::remove_dir_all(&entry.path)?;
            }
            cmd::run(repo, &["worktree", "prune"])?;
        }
    }
    if let Some(b) = &entry.branch {
        delete_branch_at(repo, b, &expect.head)?;
    }
    Ok(())
}

/// `Err(BranchCheckedOutElsewhere)` when a worktree other than `except` has `branch` checked out.
fn checked_out_elsewhere(
    all: &[Worktree],
    branch: &str,
    except: &Path,
) -> Result<(), WorkspaceError> {
    checked_out_elsewhere_as(Style::HOST, all, branch, except)
}

fn checked_out_elsewhere_as(
    style: Style,
    all: &[Worktree],
    branch: &str,
    except: &Path,
) -> Result<(), WorkspaceError> {
    match all
        .iter()
        .find(|w| !same_as(style, &w.path, except) && w.branch.as_deref() == Some(branch))
    {
        Some(w) => Err(WorkspaceError::BranchCheckedOutElsewhere {
            branch: branch.to_owned(),
            worktree: w.path.clone(),
        }),
        None => Ok(()),
    }
}

/// Delete local branch `branch` only while it still points at `head` (compare-and-swap via
/// `update-ref -d`), so a commit that lands after the user confirmed is never lost. A moved
/// branch is kept and `ChangedSinceConfirmed` returned; a branch any worktree has checked out
/// is kept and `BranchCheckedOutElsewhere` returned.
pub fn delete_branch_at(repo: &Path, branch: &str, head: &str) -> Result<(), WorkspaceError> {
    let full = format!("refs/heads/{branch}");
    let current = cmd::run(repo, &["rev-parse", "--verify", "-q", &full])
        .map(|s| s.trim().to_owned())
        .unwrap_or_default();
    if current != head {
        return Err(WorkspaceError::ChangedSinceConfirmed(PathBuf::from(full)));
    }
    // Re-checked right before the delete: a worktree may have checked the branch out since.
    checked_out_elsewhere(&list(repo)?, branch, Path::new(""))?;
    match cmd::run(repo, &["update-ref", "-d", &full, head]) {
        Ok(_) => {
            // What `branch -D` also does: drop the branch's config (upstream). Best effort;
            // fails harmlessly when there is none.
            let section = format!("branch.{branch}");
            let _ = cmd::run(repo, &["config", "--remove-section", &section]);
            Ok(())
        }
        // Lost the race to a commit between the read and the update: the ref is kept.
        Err(_) if cmd::run(repo, &["rev-parse", "--verify", "-q", &full]).is_ok() => {
            Err(WorkspaceError::ChangedSinceConfirmed(PathBuf::from(full)))
        }
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_list_main_child_detached_locked() {
        let s = "worktree /w/app\0HEAD aaa\0branch refs/heads/main\0\0\
                 worktree /w/app-x y\0HEAD bbb\0branch refs/heads/feat/x\0\0\
                 worktree /w/app-det\0HEAD ccc\0detached\0locked because\0\0";
        let l = parse_list(s);
        assert_eq!(l.len(), 3);
        assert!(l[0].is_main);
        assert_eq!(l[0].branch.as_deref(), Some("main"));
        assert_eq!(l[0].head, "aaa");
        assert!(!l[1].is_main);
        assert_eq!(l[1].path, PathBuf::from("/w/app-x y"));
        assert_eq!(l[1].branch.as_deref(), Some("feat/x"));
        assert_eq!(l[2].branch, None);
        assert!(l[2].locked);
        assert!(!l[1].locked && !l[1].prunable);
    }

    /// What git for Windows prints, against what `fs::canonicalize` gives for the same dirs.
    const WIN_LIST: &str = "worktree C:/Users/A/repo\0HEAD aaa\0branch refs/heads/main\0\0\
                            worktree C:/Users/A/repo-feat\0HEAD bbb\0branch refs/heads/feat\0\0";

    #[test]
    fn windows_list_paths_are_plain_backslash() {
        let l = parse_list_as(Style::Windows, WIN_LIST);
        assert_eq!(l[0].path, PathBuf::from("C:\\Users\\A\\repo"));
        assert_eq!(l[1].path, PathBuf::from("C:\\Users\\A\\repo-feat"));
    }

    #[test]
    fn windows_case_only_twins_are_never_confused() {
        let twins = "worktree C:/w/App\0HEAD aaa\0detached\0\0\
                     worktree C:/w/app\0HEAD aaa\0detached\0\0";
        let l = parse_list_as(Style::Windows, twins);
        // Exact spelling wins.
        let exact = Path::new("C:\\w\\app");
        assert_eq!(
            find_entry(Style::Windows, &l, exact, exact).unwrap().path,
            l[1].path
        );
        // A case-insensitive-only match that is ambiguous resolves to nothing.
        let fuzzy = Path::new("C:\\w\\APP");
        assert!(find_entry(Style::Windows, &l, fuzzy, fuzzy).is_none());
    }

    #[test]
    fn windows_verbatim_canonical_path_finds_its_entry() {
        let l = parse_list_as(Style::Windows, WIN_LIST);
        let canon = Path::new("\\\\?\\C:\\Users\\a\\REPO-feat");
        let e = find_entry(Style::Windows, &l, canon, canon).unwrap();
        assert_eq!(e.branch.as_deref(), Some("feat"));
        assert!(find_entry(
            Style::Windows,
            &l,
            Path::new("C:\\Users\\A\\repo-x"),
            Path::new("x")
        )
        .is_none());
    }

    #[test]
    fn windows_own_branch_is_not_checked_out_elsewhere() {
        let l = parse_list_as(Style::Windows, WIN_LIST);
        let me = Path::new("\\\\?\\c:\\users\\a\\repo-feat");
        assert!(checked_out_elsewhere_as(Style::Windows, &l, "feat", me).is_ok());
        assert!(matches!(
            checked_out_elsewhere_as(Style::Windows, &l, "main", me),
            Err(WorkspaceError::BranchCheckedOutElsewhere { .. })
        ));
    }

    #[test]
    fn unix_list_and_compare_unchanged() {
        let l = parse_list_as(
            Style::Unix,
            "worktree /w/App\0HEAD a\0branch refs/heads/m\0\0",
        );
        assert_eq!(l[0].path, PathBuf::from("/w/App"));
        assert!(find_entry(Style::Unix, &l, Path::new("/w/app"), Path::new("/w/app")).is_none());
        assert!(checked_out_elsewhere_as(Style::Unix, &l, "m", Path::new("/w/app")).is_err());
    }
}
