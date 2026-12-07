//! Program resume (F1, Rex `docs/features/session-restore`, `docs/customize/resume-rules`):
//! a pane running Claude Code or Codex when the daemon went away comes back running that
//! conversation again, in a shell, so the pane drops to the shell when the agent exits.
//!
//! The record: the daemon tells each session's conversation (`Backend::resume`, from the
//! agent's hooks, see `twenty2nd_agent::resume`). With `Settings::resume_agents` on, the gpui
//! core keeps it per pane in `LayoutFile::pane_resume` together with the pane's directory
//! (`pane_cwd`, OSC 7) and the account the agent was launched with (`poll_program`).
//!
//! The rebuild (`rebuild.rs`) starts each such pane's shell and types the launcher's command
//! for the agent plus [`resume_args`], once the shell shows its prompt, as the launcher does.
//! Rex's safety rules, all enforced here:
//! - **one attempt**: the record is consumed when the rebuild plans the pane, whatever comes
//!   of it; only a fresh hook report from the resumed agent records it again;
//! - **never as root** (`twenty2nd_agent::resume::running_as_root`);
//! - **the directory**: the pane's shell must start in the recorded directory, which must
//!   exist; a pane whose shell falls back to the worktree root gets no command;
//! - **flags**: none of the agent's own flags are kept (22nd never reads argv); the command
//!   is the launcher's plus the fixed [`resume_args`]: so `--dangerously-skip-permissions`
//!   and every other flag are dropped by construction;
//! - **the id** is a canonical UUID (`ResumeId`), checked on the wire and when
//!   `layout.json` is read: nothing a shell treats specially can reach the typed line.

use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use twenty2nd_accounts::{AccountId, Selection, Tool};
use twenty2nd_agent::resume::running_as_root;
use twenty2nd_proto::{AgentKind, ResumeId, SessionId};

use crate::accounts::session_accounts::Launched;
use crate::workspace::commands::lock_settings;
use crate::workspace::core::WorkspaceCore;
use crate::workspace::spawn::Typed;

/// A pane's agent conversation, as saved in `layout.json`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PaneResume {
    pub agent: AgentKind,
    pub id: ResumeId,
    /// The pane's directory when the record was taken: the resumed shell must start here.
    pub cwd: PathBuf,
    /// The account the agent was launched with; absent when unknown (the picker's selection
    /// is used then, as for a new launch).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<ResumeAccount>,
}

/// The account a resumed agent runs with.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ResumeAccount {
    System,
    Account(AccountId),
}

impl ResumeAccount {
    /// The record of a launch; `None` when the account is unknown.
    pub fn of(launched: Option<&Launched>) -> Option<ResumeAccount> {
        match launched? {
            Launched::System => Some(ResumeAccount::System),
            Launched::Account(id) => Some(ResumeAccount::Account(id.clone())),
            Launched::Unknown => None,
        }
    }

    pub fn selection(&self) -> Selection {
        match self {
            ResumeAccount::System => Selection::System,
            ResumeAccount::Account(id) => Selection::Account(id.clone()),
        }
    }
}

/// The accounts tool an agent runs as.
pub fn tool_of(agent: AgentKind) -> Tool {
    match agent {
        AgentKind::Claude => Tool::Claude,
        AgentKind::Codex => Tool::Codex,
    }
}

/// The only arguments a resumed agent gets after its command (the allowlist: the resume verb
/// and the id, nothing else): `claude --resume <id>`, `codex resume <id>`.
pub fn resume_args(agent: AgentKind, id: &ResumeId) -> [&str; 2] {
    match agent {
        AgentKind::Claude => ["--resume", id.as_str()],
        AgentKind::Codex => ["resume", id.as_str()],
    }
}

/// The line typed into the resumed pane's shell: `command` (the launcher's command for the
/// agent, without its `\r`) and [`resume_args`].
pub fn resume_line(command: &str, agent: AgentKind, id: &ResumeId) -> String {
    let [verb, id] = resume_args(agent, id);
    format!("{command} {verb} {id}\r")
}

/// The record to resume for a pane whose shell the rebuild starts in `cwd`: the saved one,
/// only when its directory is absolute, exists and is that `cwd`.
pub fn resume_for(
    saved: Option<&PaneResume>,
    cwd: &Path,
    is_dir: &dyn Fn(&Path) -> bool,
) -> Option<PaneResume> {
    saved
        .filter(|r| r.cwd.is_absolute() && r.cwd == cwd && is_dir(&r.cwd))
        .cloned()
}

impl WorkspaceCore {
    /// `poll_program`'s resume step (with `Features::program_status`): keep each live pane's
    /// conversation, as the daemon last told it, in `layout.pane_resume`, with the pane's
    /// directory and launch account. A pane is changed only once the daemon has said
    /// (`Backend::resume` is `Some`): connecting or reconnecting never drops a saved record
    /// before the daemon's word arrives. A conversation without a known directory is not
    /// kept (it could not be resumed in the right place). With `Settings::resume_agents` off,
    /// nothing is kept. Entries of panes that are gone are pruned. `true` when the map changed.
    pub(crate) fn record_resume(&mut self, pane_of: &HashMap<SessionId, u64>) -> bool {
        let before = self.layout.pane_resume.clone();
        if !lock_settings(&self.settings).resume_agents {
            self.layout.pane_resume.clear();
            return before != self.layout.pane_resume;
        }
        for &id in self.infos.keys() {
            let Some(&pane) = pane_of.get(&id) else {
                continue;
            };
            let Some(said) = self.scoped.resume(id) else {
                continue;
            };
            let cwd = self
                .layout
                .pane_cwd
                .get(&pane)
                .filter(|c| c.is_absolute())
                .cloned();
            match (said, cwd) {
                (Some(r), Some(cwd)) => {
                    let rec = PaneResume {
                        agent: r.agent,
                        id: r.id,
                        cwd,
                        account: ResumeAccount::of(self.agent_accounts.get(id)),
                    };
                    self.layout.pane_resume.insert(pane, rec);
                }
                _ => {
                    self.layout.pane_resume.remove(&pane);
                }
            }
        }
        let live: BTreeSet<u64> = pane_of.values().copied().collect();
        self.layout
            .pane_resume
            .retain(|pane, _| live.contains(pane));
        before != self.layout.pane_resume
    }

    /// The line a rebuilt pane types to resume `rec` (the launcher's command for its agent and
    /// account, then [`resume_args`]); `None` when resuming is off (`Settings::resume_agents`),
    /// the app runs as root, or the command cannot be built safely.
    pub(crate) fn resume_typed(&mut self, rec: &PaneResume) -> Option<Typed> {
        if !lock_settings(&self.settings).resume_agents || running_as_root() {
            return None;
        }
        let tool = tool_of(rec.agent);
        let chosen = match &rec.account {
            Some(a) => Some(a.selection()),
            None => self.accounts.selection_of(tool),
        };
        let (command, launched) = self.agent_command(tool, chosen)?;
        let line = resume_line(&command, rec.agent, &rec.id);
        Some((line.into_bytes(), tool, launched))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ID: &str = "3f2a9c1e-7b4d-4e8a-9c0f-1a2b3c4d5e6f";

    fn id() -> ResumeId {
        ResumeId::parse(ID).unwrap()
    }

    fn rec(cwd: &str) -> PaneResume {
        PaneResume {
            agent: AgentKind::Claude,
            id: id(),
            cwd: cwd.into(),
            account: None,
        }
    }

    #[test]
    fn command_is_the_launcher_command_and_the_allowlisted_args_only() {
        assert_eq!(
            resume_line("claude", AgentKind::Claude, &id()),
            format!("claude --resume {ID}\r")
        );
        assert_eq!(
            resume_line("codex", AgentKind::Codex, &id()),
            format!("codex resume {ID}\r")
        );
        let shim = "/usr/bin/env TWENTY2ND_CLAUDE_ACCOUNT='work' '/h/shims/claude'";
        let line = resume_line(shim, AgentKind::Claude, &id());
        assert_eq!(line, format!("{shim} --resume {ID}\r"));
        // Nothing but the two allowlisted tokens follows the command: no skip-permissions or
        // any other flag can be carried over.
        let tail: Vec<&str> = line[shim.len()..].split_whitespace().collect();
        assert_eq!(tail, ["--resume", ID]);
        assert!(!line.contains("dangerously"));
        // The id holds only hex digits and dashes: no shell metacharacter.
        assert!(resume_args(AgentKind::Codex, &id())[1]
            .bytes()
            .all(|b| b.is_ascii_hexdigit() || b == b'-'));
    }

    #[test]
    fn only_the_recorded_existing_directory_resumes() {
        let all = |_: &Path| true;
        let (w, sub) = if cfg!(windows) {
            ("C:/w", "C:/w/sub")
        } else {
            ("/w", "/w/sub")
        };
        let r = rec(sub);
        assert_eq!(resume_for(Some(&r), Path::new(sub), &all), Some(r.clone()));
        assert_eq!(resume_for(None, Path::new(sub), &all), None);
        // The shell starts elsewhere (the saved cwd fell back to the worktree).
        assert_eq!(resume_for(Some(&r), Path::new(w), &all), None);
        // The directory is gone.
        assert_eq!(resume_for(Some(&r), Path::new(sub), &|_| false), None);
        // A relative record never resumes.
        let rel = rec("w/sub");
        assert_eq!(resume_for(Some(&rel), Path::new("w/sub"), &all), None);
    }

    #[test]
    fn records_check_the_id_and_account_when_read() {
        let r = PaneResume {
            account: Some(ResumeAccount::Account(AccountId::parse("work").unwrap())),
            ..rec("/w")
        };
        let json = serde_json::to_string(&r).unwrap();
        assert_eq!(
            json,
            format!(
                r#"{{"agent":"Claude","id":"{ID}","cwd":"/w","account":{{"account":"work"}}}}"#
            )
        );
        assert_eq!(serde_json::from_str::<PaneResume>(&json).unwrap(), r);
        let system = serde_json::to_string(&PaneResume {
            account: Some(ResumeAccount::System),
            ..rec("/w")
        })
        .unwrap();
        assert!(system.ends_with(r#""account":"system"}"#), "{system}");
        let plain = serde_json::to_string(&rec("/w")).unwrap();
        assert!(!plain.contains("account"), "{plain}");
        for bad in [
            json.replace(ID, "x; rm -rf ~"),
            json.replace(ID, &format!("{ID} --dangerously-skip-permissions")),
            json.replace("\"work\"", "\"Wo'rk\""),
            json.replace("Claude", "Vim"),
        ] {
            assert!(serde_json::from_str::<PaneResume>(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn account_of_a_launch() {
        let work = AccountId::parse("work").unwrap();
        assert_eq!(
            ResumeAccount::of(Some(&Launched::Account(work.clone()))),
            Some(ResumeAccount::Account(work.clone()))
        );
        assert_eq!(
            ResumeAccount::of(Some(&Launched::System)),
            Some(ResumeAccount::System)
        );
        assert_eq!(ResumeAccount::of(Some(&Launched::Unknown)), None);
        assert_eq!(ResumeAccount::of(None), None);
        assert_eq!(
            ResumeAccount::Account(work.clone()).selection(),
            Selection::Account(work)
        );
        assert_eq!(tool_of(AgentKind::Codex), Tool::Codex);
    }
}
