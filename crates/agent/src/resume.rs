//! Program resume (F1): the agent conversation a session runs, as its agent hooks report it.
//!
//! The hook (`hook::report_for`) adds `sid=<uuid>` to the OSC 7501 body it sends: Claude's
//! `session_id`, Codex's `thread-id`, and only when it is a canonical UUID
//! ([`ResumeId::parse`]). The daemon reads it with [`update_of`], **only** from bodies that
//! came over the hook socket with a valid session token, never from OSC 7501 scanned from a
//! terminal's output, and keeps one [`ResumeSlot`] per session.
//!
//! A record lives while its agent does: `state=clear` (Claude's `SessionEnd`: exit, `/clear`,
//! `/resume`) clears it, and so does the session's exit and the terminal's foreground process
//! group changing after the record was set (the agent quit, crashed or was suspended; Codex
//! sends no end event).

use twenty2nd_proto::{AgentKind, ResumeId, ResumeRef};
use twenty2nd_term::program::Report;

/// The OSC 7501 key a hook report carries the conversation id in.
pub const SID_KEY: &str = "sid";

/// What one hook report says about the session's conversation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ResumeUpdate {
    /// The agent runs this conversation now.
    Set(ResumeRef),
    /// The agent's session ended.
    Clear,
    /// Nothing about it (the record stays as it is).
    Keep,
}

/// The agent an `app` value names (`claude` / `codex`, as the hooks write it).
fn agent_of(app: Option<&str>) -> Option<AgentKind> {
    match app? {
        "claude" => Some(AgentKind::Claude),
        "codex" => Some(AgentKind::Codex),
        _ => None,
    }
}

/// The resume update of a hook report: `body` is the raw OSC 7501 body, `report` what
/// `program::parse_report` made of it. A root `Set` naming `app=claude` / `app=codex` with a
/// valid `sid` sets the record; a root clear clears it; anything else keeps it. A `sid` that
/// is not a canonical UUID is ignored.
pub fn update_of(report: &Report, body: &str) -> ResumeUpdate {
    match report {
        Report::Clear { id: None } => ResumeUpdate::Clear,
        Report::Set(rec) if rec.id.is_none() => {
            let Some(agent) = agent_of(rec.app.as_deref()) else {
                return ResumeUpdate::Keep;
            };
            // Last repeat wins, as `parse_report` reads pairs.
            let sid = body
                .rsplit(':')
                .filter_map(|pair| pair.split_once('='))
                .find(|(k, _)| k.trim() == SID_KEY)
                .map(|(_, v)| v.trim());
            match sid.and_then(ResumeId::parse) {
                Some(id) => ResumeUpdate::Set(ResumeRef { agent, id }),
                None => ResumeUpdate::Keep,
            }
        }
        _ => ResumeUpdate::Keep,
    }
}

/// One session's resume record and the foreground process group it was seen with.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ResumeSlot {
    current: Option<ResumeRef>,
    /// The terminal's foreground process group first seen with `current` (the agent's).
    fg: Option<i32>,
}

impl ResumeSlot {
    /// The conversation the session runs now.
    pub fn current(&self) -> Option<&ResumeRef> {
        self.current.as_ref()
    }

    /// Apply a hook report's update. `true` when the record changed.
    pub fn apply(&mut self, update: ResumeUpdate) -> bool {
        match update {
            ResumeUpdate::Keep => false,
            ResumeUpdate::Clear => self.clear(),
            ResumeUpdate::Set(r) if self.current.as_ref() == Some(&r) => false,
            ResumeUpdate::Set(r) => {
                // Another conversation (or agent): its foreground group is read afresh.
                self.current = Some(r);
                self.fg = None;
                true
            }
        }
    }

    /// The ticker's look at the terminal's foreground process group (`fg`): the first one seen
    /// with a record is the agent's; once it changes the agent is gone and the record goes.
    /// `true` when the record changed.
    pub fn on_tick(&mut self, fg: Option<i32>) -> bool {
        if self.current.is_none() {
            self.fg = None;
            return false;
        }
        match self.fg {
            None => {
                self.fg = fg;
                false
            }
            Some(seen) if fg != Some(seen) => self.clear(),
            Some(_) => false,
        }
    }

    /// Forget the record (the session exited). `true` when there was one.
    pub fn clear(&mut self) -> bool {
        self.fg = None;
        self.current.take().is_some()
    }
}

/// The app runs as root (effective uid 0): no agent is resumed then (Rex's rule).
pub fn running_as_root() -> bool {
    #[cfg(unix)]
    {
        // SAFETY: geteuid has no preconditions and cannot fail.
        unsafe { libc::geteuid() == 0 }
    }
    #[cfg(not(unix))]
    {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use twenty2nd_term::program::parse_report;

    const A: &str = "3f2a9c1e-7b4d-4e8a-9c0f-1a2b3c4d5e6f";
    const B: &str = "0190a8b2-1c3d-7e4f-8a9b-0c1d2e3f4a5b";

    fn update(body: &str) -> ResumeUpdate {
        update_of(&parse_report(body).expect("parses"), body)
    }

    fn set(agent: AgentKind, id: &str) -> ResumeUpdate {
        ResumeUpdate::Set(ResumeRef {
            agent,
            id: ResumeId::parse(id).unwrap(),
        })
    }

    #[test]
    fn hook_bodies_set_clear_or_keep() {
        assert_eq!(
            update(&format!("state=working:app=claude:sid={A}")),
            set(AgentKind::Claude, A)
        );
        assert_eq!(
            update(&format!("state=done:app=codex:sid={B}")),
            set(AgentKind::Codex, B)
        );
        assert_eq!(update("state=clear"), ResumeUpdate::Clear);
        // No sid, another app, no app, a child record, a child clear: nothing.
        assert_eq!(update("state=working:app=claude"), ResumeUpdate::Keep);
        assert_eq!(
            update(&format!("state=working:app=vim:sid={A}")),
            ResumeUpdate::Keep
        );
        assert_eq!(
            update(&format!("state=working:sid={A}")),
            ResumeUpdate::Keep
        );
        assert_eq!(
            update(&format!("state=working:id=x:app=claude:sid={A}")),
            ResumeUpdate::Keep
        );
        assert_eq!(update("state=clear:id=x"), ResumeUpdate::Keep);
        // A sid that is not a canonical uuid is ignored, whatever it holds.
        for bad in ["x", "1234", &A[..35], &format!("{A}0"), "a+b-c", "--resume"] {
            assert_eq!(
                update(&format!("state=working:app=claude:sid={bad}")),
                ResumeUpdate::Keep,
                "{bad}"
            );
        }
        // Last repeat wins.
        assert_eq!(
            update(&format!("state=working:app=claude:sid={A}:sid={B}")),
            set(AgentKind::Claude, B)
        );
    }

    #[test]
    fn slot_follows_the_agent_in_the_foreground() {
        let mut s = ResumeSlot::default();
        assert!(!s.on_tick(Some(5)), "nothing to drop");
        assert!(s.apply(set(AgentKind::Claude, A)));
        assert!(!s.apply(set(AgentKind::Claude, A)), "same record");
        assert!(!s.apply(ResumeUpdate::Keep));
        assert!(!s.on_tick(Some(7)), "the agent's group is remembered");
        assert!(!s.on_tick(Some(7)));
        assert_eq!(s.current().map(|r| r.id.as_str()), Some(A));
        // The agent left the foreground: gone.
        assert!(s.on_tick(Some(5)));
        assert_eq!(s.current(), None);
        // A new conversation reads the group afresh.
        assert!(s.apply(set(AgentKind::Claude, A)));
        assert!(!s.on_tick(Some(9)));
        assert!(s.apply(set(AgentKind::Claude, B)));
        assert!(!s.on_tick(Some(11)), "new record, new group");
        assert!(s.on_tick(None), "no foreground group any more");
        // SessionEnd and exit clear it.
        assert!(s.apply(set(AgentKind::Codex, B)));
        assert!(s.apply(ResumeUpdate::Clear));
        assert!(!s.apply(ResumeUpdate::Clear));
        assert!(s.apply(set(AgentKind::Codex, B)));
        assert!(s.clear());
        assert!(!s.clear());
    }
}
