//! Diff stat of a worktree against `HEAD` (tracked changes, staged or not).
//! One `git diff --shortstat` call, cheap enough to poll.

use std::path::Path;

use twenty2nd_client::workspace::{DiffStat, WorkspaceError};

use crate::cmd;

/// Parse ` 3 files changed, 48 insertions(+), 2 deletions(-)`; any part may be
/// missing and empty output is the default.
pub fn parse_shortstat(out: &str) -> DiffStat {
    let mut d = DiffStat::default();
    for part in out.trim().split(',') {
        let mut it = part.split_whitespace();
        let (Some(n), Some(what)) = (it.next(), it.next()) else {
            continue;
        };
        let Ok(n) = n.parse::<u32>() else { continue };
        if what.starts_with("file") {
            d.files = n;
        } else if what.starts_with("insertion") {
            d.insertions = n;
        } else if what.starts_with("deletion") {
            d.deletions = n;
        }
    }
    d
}

pub fn diffstat(wt: &Path) -> Result<DiffStat, WorkspaceError> {
    // A repo without commits has no HEAD to diff against.
    if cmd::run(wt, &["rev-parse", "--verify", "--quiet", "HEAD"]).is_err() {
        return Ok(DiffStat::default());
    }
    Ok(parse_shortstat(&cmd::run(
        wt,
        &["diff", "--shortstat", "HEAD"],
    )?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_full() {
        let d = parse_shortstat(" 3 files changed, 48 insertions(+), 2 deletions(-)\n");
        assert_eq!((d.files, d.insertions, d.deletions), (3, 48, 2));
    }

    #[test]
    fn parse_insertions_only() {
        let d = parse_shortstat(" 1 file changed, 1 insertion(+)\n");
        assert_eq!((d.files, d.insertions, d.deletions), (1, 1, 0));
    }

    #[test]
    fn parse_deletions_only() {
        let d = parse_shortstat(" 2 files changed, 5 deletions(-)");
        assert_eq!((d.files, d.insertions, d.deletions), (2, 0, 5));
    }

    #[test]
    fn parse_empty() {
        assert_eq!(parse_shortstat(""), DiffStat::default());
    }
}
