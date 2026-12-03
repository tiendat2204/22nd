//! Which account each running agent was launched with. The shims pick the account when the
//! agent starts, from the sidebar's selection at that moment; later picker changes must not
//! change what a running pane shows. So the selection is recorded when an agent is first seen
//! in a session, and forgotten when the agent exits. An agent already running when 22nd
//! attached (adopted from an earlier run) has no record: its account is unknown (`—`).
//!
//! Known small race: the shim reads the selection at exec time and 22nd snapshots it when the
//! next sessions poll sees the agent, so a pick made in that gap (about a second) is recorded
//! for the wrong launch. The shim has no cheap, credential-free channel to report its choice.

use std::collections::hash_map::Entry;
use std::collections::HashMap;

use twenty2nd_accounts::{AccountId, Selection, Tool};
use twenty2nd_proto::SessionId;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Launched {
    /// Could not be established.
    Unknown,
    System,
    Account(AccountId),
}

impl From<Selection> for Launched {
    fn from(s: Selection) -> Launched {
        match s {
            Selection::System => Launched::System,
            Selection::Account(id) => Launched::Account(id),
        }
    }
}

#[derive(Debug, Default)]
pub struct AgentAccounts {
    map: HashMap<SessionId, Launched>,
}

impl AgentAccounts {
    /// Agents that were already running when the view attached: account unknown.
    pub fn adopt(&mut self, running: impl IntoIterator<Item = SessionId>) {
        for id in running {
            self.map.insert(id, Launched::Unknown);
        }
    }

    /// One poll of the sessions: `(session, agent tool or none)`. An agent seen for the first
    /// time gets `selection_of(tool)` (`None`: accounts not loaded yet, try again next poll);
    /// a session whose agent is gone, or that is gone itself, is forgotten.
    pub fn observe(
        &mut self,
        seen: impl IntoIterator<Item = (SessionId, Option<Tool>)>,
        selection_of: impl Fn(Tool) -> Option<Selection>,
    ) {
        let mut live = Vec::new();
        for (id, tool) in seen {
            let Some(tool) = tool else {
                continue;
            };
            live.push(id);
            if let Entry::Vacant(e) = self.map.entry(id) {
                if let Some(sel) = selection_of(tool) {
                    e.insert(sel.into());
                }
            }
        }
        self.map.retain(|id, _| live.contains(id));
    }

    pub fn get(&self, id: SessionId) -> Option<&Launched> {
        self.map.get(&id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn acct(s: &str) -> AccountId {
        AccountId::parse(s).unwrap()
    }

    #[test]
    fn records_at_first_sight_and_ignores_later_picker_changes() {
        let mut a = AgentAccounts::default();
        let id: SessionId = 7;
        a.observe([(id, Some(Tool::Claude))], |_| {
            Some(Selection::Account(acct("a")))
        });
        assert_eq!(a.get(id), Some(&Launched::Account(acct("a"))));
        // The owner picks B in the sidebar: the running agent still shows A.
        a.observe([(id, Some(Tool::Claude))], |_| {
            Some(Selection::Account(acct("b")))
        });
        assert_eq!(a.get(id), Some(&Launched::Account(acct("a"))));
    }

    #[test]
    fn a_new_launch_after_the_agent_exits_records_again() {
        let mut a = AgentAccounts::default();
        let id: SessionId = 7;
        a.observe([(id, Some(Tool::Codex))], |_| Some(Selection::System));
        assert_eq!(a.get(id), Some(&Launched::System));
        a.observe([(id, None)], |_| Some(Selection::System));
        assert_eq!(a.get(id), None);
        a.observe([(id, Some(Tool::Codex))], |_| {
            Some(Selection::Account(acct("b")))
        });
        assert_eq!(a.get(id), Some(&Launched::Account(acct("b"))));
    }

    #[test]
    fn adopted_agents_are_unknown_until_they_exit() {
        let mut a = AgentAccounts::default();
        let id: SessionId = 3;
        a.adopt([id]);
        a.observe([(id, Some(Tool::Claude))], |_| Some(Selection::System));
        assert_eq!(a.get(id), Some(&Launched::Unknown));
        a.observe([(id, None)], |_| Some(Selection::System));
        a.observe([(id, Some(Tool::Claude))], |_| Some(Selection::System));
        assert_eq!(a.get(id), Some(&Launched::System));
    }

    #[test]
    fn nothing_is_recorded_while_accounts_are_not_loaded() {
        let mut a = AgentAccounts::default();
        let id: SessionId = 1;
        a.observe([(id, Some(Tool::Claude))], |_| None);
        assert_eq!(a.get(id), None);
    }
}
