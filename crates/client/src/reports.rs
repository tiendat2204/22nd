//! Program reports, terminal notices and listening ports received from the daemon, until the
//! app reads them.

use std::collections::{HashMap, VecDeque};

use twenty2nd_proto::{ResumeRef, SessionId, SessionReport, TermNotice};

/// Notices kept until drained; the oldest goes first when more arrive (a flood never grows
/// memory).
pub const MAX_NOTICES: usize = 32;

/// The latest [`SessionReport`] per session and a bounded queue of notices.
#[derive(Debug, Default)]
pub struct ReportCache {
    reports: HashMap<SessionId, SessionReport>,
    notices: VecDeque<(SessionId, TermNotice)>,
    /// The latest `DaemonMsg::Ports` per session (only non-empty sets are kept).
    ports: HashMap<SessionId, Vec<u16>>,
    /// The last `DaemonMsg::Resume` per session (F1); absent until one arrived.
    resume: HashMap<SessionId, Option<ResumeRef>>,
}

impl ReportCache {
    /// Replace the session's report.
    pub fn update(&mut self, id: SessionId, report: SessionReport) {
        self.reports.insert(id, report);
    }

    pub fn get(&self, id: SessionId) -> Option<SessionReport> {
        self.reports.get(&id).cloned()
    }

    /// Replace the session's listening ports.
    pub fn set_ports(&mut self, id: SessionId, ports: Vec<u16>) {
        if ports.is_empty() {
            self.ports.remove(&id);
        } else {
            self.ports.insert(id, ports);
        }
    }

    /// The session's listening ports as last reported (empty when none or unknown).
    pub fn ports(&self, id: SessionId) -> Vec<u16> {
        self.ports.get(&id).cloned().unwrap_or_default()
    }

    /// Keep the session's agent conversation as the daemon last said it.
    pub fn set_resume(&mut self, id: SessionId, resume: Option<ResumeRef>) {
        self.resume.insert(id, resume);
    }

    /// The session's conversation: `None` until the daemon said, `Some(None)` for none.
    pub fn resume(&self, id: SessionId) -> Option<Option<ResumeRef>> {
        self.resume.get(&id).cloned()
    }

    /// Queue a notice; drops the oldest beyond [`MAX_NOTICES`].
    pub fn push_notice(&mut self, id: SessionId, notice: TermNotice) {
        if self.notices.len() >= MAX_NOTICES {
            self.notices.pop_front();
        }
        self.notices.push_back((id, notice));
    }

    /// Every queued notice, oldest first; the queue is then empty.
    pub fn drain(&mut self) -> Vec<(SessionId, TermNotice)> {
        self.notices.drain(..).collect()
    }

    /// Forget the session's report and its queued notices (removed, killed or parked).
    pub fn forget(&mut self, id: SessionId) {
        self.reports.remove(&id);
        self.ports.remove(&id);
        self.resume.remove(&id);
        self.notices.retain(|(s, _)| *s != id);
    }

    /// Keep only the reports and queued notices of sessions for which `keep` is true.
    pub fn retain(&mut self, mut keep: impl FnMut(SessionId) -> bool) {
        self.reports.retain(|id, _| keep(*id));
        self.ports.retain(|id, _| keep(*id));
        self.resume.retain(|id, _| keep(*id));
        self.notices.retain(|(id, _)| keep(*id));
    }

    /// Forget everything (another daemon epoch: ids name other sessions).
    pub fn clear(&mut self) {
        self.reports.clear();
        self.ports.clear();
        self.resume.clear();
        self.notices.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use twenty2nd_proto::{ProgramState, ProgramView};

    fn notice(n: usize) -> TermNotice {
        TermNotice {
            title: None,
            body: format!("n{n}"),
        }
    }

    fn report(state: ProgramState) -> SessionReport {
        SessionReport {
            program: Some(ProgramView {
                state,
                kind: None,
                progress: None,
                app: None,
                title: None,
                msg: None,
            }),
            cwd: Some("/w".into()),
        }
    }

    #[test]
    fn report_cache_keeps_latest_and_caps_notices() {
        let mut c = ReportCache::default();
        assert_eq!(c.get(1), None);
        c.update(1, report(ProgramState::Working));
        c.update(1, report(ProgramState::Done));
        c.update(2, SessionReport::default());
        assert_eq!(c.get(1), Some(report(ProgramState::Done)));
        assert_eq!(c.get(2), Some(SessionReport::default()));

        for n in 0..40 {
            c.push_notice(1, notice(n));
        }
        let drained = c.drain();
        assert_eq!(drained.len(), MAX_NOTICES);
        assert_eq!(drained.first(), Some(&(1, notice(8))), "oldest dropped");
        assert_eq!(drained.last(), Some(&(1, notice(39))));
        assert!(c.drain().is_empty(), "drained once");

        c.push_notice(1, notice(0));
        c.push_notice(2, notice(1));
        c.forget(1);
        assert_eq!(c.get(1), None);
        assert_eq!(c.drain(), vec![(2, notice(1))]);
        c.update(1, SessionReport::default());
        c.update(3, SessionReport::default());
        c.push_notice(1, notice(2));
        c.push_notice(3, notice(3));
        c.retain(|id| id == 3);
        assert_eq!(c.get(1), None);
        assert!(c.get(3).is_some());
        assert_eq!(c.drain(), vec![(3, notice(3))]);
        c.clear();
        assert_eq!(c.get(2), None);
        assert_eq!(c.get(3), None);
    }

    #[test]
    fn ports_follow_the_latest_set_and_are_forgotten_with_the_session() {
        let mut c = ReportCache::default();
        assert!(c.ports(1).is_empty());
        c.set_ports(1, vec![5173]);
        c.set_ports(1, vec![3000, 5173]);
        c.set_ports(2, vec![8080]);
        c.set_ports(3, vec![9000]);
        assert_eq!(c.ports(1), vec![3000, 5173]);
        c.set_ports(2, Vec::new());
        assert!(c.ports(2).is_empty());
        c.forget(1);
        assert!(c.ports(1).is_empty());
        c.set_ports(1, vec![1]);
        c.retain(|id| id == 3);
        assert!(c.ports(1).is_empty());
        assert_eq!(c.ports(3), vec![9000]);
        c.clear();
        assert!(c.ports(3).is_empty());
    }

    /// F1: unknown until the daemon says; its word (a conversation or none) is kept until the
    /// session is forgotten.
    #[test]
    fn resume_is_unknown_until_said() {
        use twenty2nd_proto::{AgentKind, ResumeId};
        let r = ResumeRef {
            agent: AgentKind::Claude,
            id: ResumeId::parse("3f2a9c1e-7b4d-4e8a-9c0f-1a2b3c4d5e6f").unwrap(),
        };
        let mut c = ReportCache::default();
        assert_eq!(c.resume(1), None);
        c.set_resume(1, Some(r.clone()));
        c.set_resume(2, None);
        assert_eq!(c.resume(1), Some(Some(r.clone())));
        assert_eq!(c.resume(2), Some(None));
        c.forget(1);
        assert_eq!(c.resume(1), None);
        c.set_resume(1, Some(r));
        c.retain(|id| id == 2);
        assert_eq!(c.resume(1), None);
        c.clear();
        assert_eq!(c.resume(2), None);
    }
}
