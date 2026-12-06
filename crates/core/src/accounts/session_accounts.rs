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
use std::time::{Duration, Instant};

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

/// Polls without an agent before its record is dropped (a detection flicker must not make
/// a new launch out of the same agent), or this long, whichever comes first.
const ABSENT_POLLS: u32 = 3;
const ABSENT_FOR: Duration = Duration::from_secs(3);

#[derive(Debug)]
struct Record {
    launched: Launched,
    /// The agent this record belongs to (`None`: adopted, not yet seen again).
    tool: Option<Tool>,
    /// Consecutive polls that saw the session without an agent, and when the first was.
    absent: u32,
    absent_since: Option<Instant>,
}

impl Record {
    fn new(launched: Launched, tool: Option<Tool>) -> Record {
        Record {
            launched,
            tool,
            absent: 0,
            absent_since: None,
        }
    }
}

#[derive(Debug, Default)]
pub struct AgentAccounts {
    map: HashMap<SessionId, Record>,
    /// Launches 22nd started on purpose (the launcher typed the agent's command into a new
    /// shell): the account it ran with, used when that agent is first seen in the session.
    expected: HashMap<SessionId, (Tool, Launched)>,
}

impl AgentAccounts {
    /// Agents that were already running when the view attached, with the tool each showed in
    /// that first snapshot: the account is unknown, but the tool is not, so warnings count
    /// them before the first poll.
    pub fn adopt(&mut self, running: impl IntoIterator<Item = (SessionId, Option<Tool>)>) {
        for (id, tool) in running {
            self.map.insert(id, Record::new(Launched::Unknown, tool));
        }
    }

    /// 22nd started `tool` in `session` with `launched` (the account it was told to use, or
    /// the selection at that moment). The agent's first sighting there is recorded as this,
    /// not as whatever the picker says by then. A different agent in the session ignores it.
    pub fn expect(&mut self, session: SessionId, tool: Tool, launched: Launched) {
        self.expected.insert(session, (tool, launched));
    }

    /// One poll of the sessions at `now`: `(session, agent tool or none)`. An agent seen for
    /// the first time gets `selection_of(tool)` (`None`: accounts not loaded yet, try again
    /// next poll). A record survives short gaps without an agent: it is dropped only after
    /// `ABSENT_POLLS` polls in a row or `ABSENT_FOR` without one; a session that is gone is
    /// dropped at once. A re-sighted record (including `Unknown`) is kept as it was, but only for
    /// the same agent tool: another tool in the session replaces it with a fresh snapshot.
    pub fn observe(
        &mut self,
        seen: impl IntoIterator<Item = (SessionId, Option<Tool>)>,
        selection_of: impl Fn(Tool) -> Option<Selection>,
        now: Instant,
    ) {
        let mut live = Vec::new();
        for (id, tool) in seen {
            live.push(id);
            match (tool, self.map.entry(id)) {
                (Some(tool), Entry::Occupied(mut e)) => {
                    let r = e.get_mut();
                    match r.tool {
                        // Another agent in the same terminal (Claude, then Codex): it must
                        // not inherit the first one's account. Start from a fresh snapshot.
                        Some(t) if t != tool => match selection_of(tool) {
                            Some(sel) => *r = Record::new(sel.into(), Some(tool)),
                            None => {
                                e.remove();
                            }
                        },
                        _ => {
                            r.tool = Some(tool);
                            r.absent = 0;
                            r.absent_since = None;
                        }
                    }
                }
                (Some(tool), Entry::Vacant(e)) => match self.expected.remove(&id) {
                    Some((t, launched)) if t == tool => {
                        e.insert(Record::new(launched, Some(tool)));
                    }
                    _ => {
                        if let Some(sel) = selection_of(tool) {
                            e.insert(Record::new(sel.into(), Some(tool)));
                        }
                    }
                },
                (None, Entry::Occupied(mut e)) => {
                    let r = e.get_mut();
                    r.absent += 1;
                    let since = *r.absent_since.get_or_insert(now);
                    if r.absent >= ABSENT_POLLS
                        || now.saturating_duration_since(since) >= ABSENT_FOR
                    {
                        e.remove();
                    }
                }
                (None, Entry::Vacant(_)) => {}
            }
        }
        self.map.retain(|id, _| live.contains(id));
        self.expected.retain(|id, _| live.contains(id));
    }

    /// Running agents per account they were launched with (`Account` launches only: the
    /// system login and unknown launches belong to no 22nd account).
    pub fn counts(&self) -> HashMap<(Tool, AccountId), usize> {
        let mut out = HashMap::new();
        for r in self.map.values() {
            if let (Some(tool), Launched::Account(id)) = (r.tool, &r.launched) {
                *out.entry((tool, id.clone())).or_insert(0) += 1;
            }
        }
        out
    }

    /// Running agents per tool whose account is not known (adopted after an app restart, or
    /// seen before the accounts loaded): any of them may be using any account of the tool.
    pub fn unknown_counts(&self) -> HashMap<Tool, usize> {
        let mut out = HashMap::new();
        for r in self.map.values() {
            if let (Some(tool), Launched::Unknown) = (r.tool, &r.launched) {
                *out.entry(tool).or_insert(0) += 1;
            }
        }
        out
    }

    pub fn get(&self, id: SessionId) -> Option<&Launched> {
        self.map.get(&id).map(|r| &r.launched)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn acct(s: &str) -> AccountId {
        AccountId::parse(s).unwrap()
    }

    fn pick(id: &str) -> impl Fn(Tool) -> Option<Selection> {
        let id = acct(id);
        move |_| Some(Selection::Account(id.clone()))
    }

    /// Polls `n` times in a row, 100 ms apart from `t0`.
    fn polls(
        a: &mut AgentAccounts,
        id: SessionId,
        tool: Option<Tool>,
        n: u32,
        sel: impl Fn(Tool) -> Option<Selection>,
        t0: Instant,
    ) {
        for i in 0..n {
            a.observe(
                [(id, tool)],
                &sel,
                t0 + Duration::from_millis(100 * u64::from(i)),
            );
        }
    }

    #[test]
    fn records_at_first_sight_and_ignores_later_picker_changes() {
        let mut a = AgentAccounts::default();
        let id: SessionId = 7;
        let t = Instant::now();
        a.observe([(id, Some(Tool::Claude))], pick("a"), t);
        assert_eq!(a.get(id), Some(&Launched::Account(acct("a"))));
        a.observe([(id, Some(Tool::Claude))], pick("b"), t);
        assert_eq!(a.get(id), Some(&Launched::Account(acct("a"))));
    }

    #[test]
    fn detection_flicker_keeps_the_launch_account() {
        let mut a = AgentAccounts::default();
        let id: SessionId = 7;
        let t = Instant::now();
        a.observe([(id, Some(Tool::Claude))], pick("a"), t);
        // One poll without the agent, the owner picks B, the agent is seen again.
        a.observe([(id, None)], pick("b"), t + Duration::from_millis(500));
        assert_eq!(a.get(id), Some(&Launched::Account(acct("a"))));
        a.observe(
            [(id, Some(Tool::Claude))],
            pick("b"),
            t + Duration::from_secs(1),
        );
        assert_eq!(a.get(id), Some(&Launched::Account(acct("a"))));
        // The gap counter starts over after a sighting: two more misses are still a flicker.
        polls(&mut a, id, None, 2, pick("b"), t + Duration::from_secs(2));
        assert_eq!(a.get(id), Some(&Launched::Account(acct("a"))));
    }

    #[test]
    fn a_new_launch_after_three_polls_without_the_agent_records_again() {
        let mut a = AgentAccounts::default();
        let id: SessionId = 7;
        let t = Instant::now();
        a.observe([(id, Some(Tool::Codex))], |_| Some(Selection::System), t);
        polls(&mut a, id, None, 3, pick("b"), t);
        assert_eq!(a.get(id), None);
        a.observe(
            [(id, Some(Tool::Codex))],
            pick("b"),
            t + Duration::from_secs(1),
        );
        assert_eq!(a.get(id), Some(&Launched::Account(acct("b"))));
    }

    #[test]
    fn three_seconds_without_the_agent_also_drop_the_record() {
        let mut a = AgentAccounts::default();
        let id: SessionId = 7;
        let t = Instant::now();
        a.observe([(id, Some(Tool::Codex))], |_| Some(Selection::System), t);
        a.observe([(id, None)], pick("b"), t);
        a.observe([(id, None)], pick("b"), t + Duration::from_secs(3));
        assert_eq!(a.get(id), None);
    }

    #[test]
    fn a_session_that_is_gone_is_dropped_at_once() {
        let mut a = AgentAccounts::default();
        let t = Instant::now();
        a.observe([(7, Some(Tool::Codex))], |_| Some(Selection::System), t);
        a.observe([], |_| None, t);
        assert_eq!(a.get(7), None);
    }

    #[test]
    fn adopted_agents_stay_unknown_when_resighted() {
        let mut a = AgentAccounts::default();
        let id: SessionId = 3;
        let t = Instant::now();
        a.adopt([(id, None)]);
        a.observe([(id, Some(Tool::Claude))], |_| Some(Selection::System), t);
        assert_eq!(a.get(id), Some(&Launched::Unknown));
        // A flicker does not turn it into a recorded launch either.
        a.observe([(id, None)], |_| Some(Selection::System), t);
        a.observe([(id, Some(Tool::Claude))], |_| Some(Selection::System), t);
        assert_eq!(a.get(id), Some(&Launched::Unknown));
        // Only after it really exited does a new launch record.
        polls(&mut a, id, None, 3, |_| Some(Selection::System), t);
        a.observe([(id, Some(Tool::Claude))], |_| Some(Selection::System), t);
        assert_eq!(a.get(id), Some(&Launched::System));
    }

    #[test]
    fn another_tool_in_the_same_session_gets_a_fresh_record() {
        let mut a = AgentAccounts::default();
        let id: SessionId = 7;
        let t = Instant::now();
        a.observe([(id, Some(Tool::Claude))], pick("a"), t);
        // Claude exits and Codex starts in the same terminal within the gap tolerance.
        a.observe([(id, None)], pick("b"), t);
        a.observe([(id, Some(Tool::Codex))], pick("b"), t);
        assert_eq!(a.get(id), Some(&Launched::Account(acct("b"))));
        // Even with no miss in between, a changed tool is a new launch.
        a.observe([(id, Some(Tool::Claude))], |_| Some(Selection::System), t);
        assert_eq!(a.get(id), Some(&Launched::System));
        // An adopted agent that turns into another tool is recorded afresh too.
        a.adopt([(9, None)]);
        a.observe([(9, Some(Tool::Claude))], pick("a"), t);
        assert_eq!(a.get(9), Some(&Launched::Unknown));
        a.observe([(9, Some(Tool::Codex))], pick("b"), t);
        assert_eq!(a.get(9), Some(&Launched::Account(acct("b"))));
    }

    #[test]
    fn nothing_is_recorded_while_accounts_are_not_loaded() {
        let mut a = AgentAccounts::default();
        a.observe([(1, Some(Tool::Claude))], |_| None, Instant::now());
        assert_eq!(a.get(1), None);
    }

    #[test]
    fn adopted_agents_count_by_the_tool_of_the_first_snapshot() {
        let mut a = AgentAccounts::default();
        a.adopt([(1, Some(Tool::Claude)), (2, Some(Tool::Codex)), (3, None)]);
        // No poll yet: the tools are already known.
        let u = a.unknown_counts();
        assert_eq!(u.get(&Tool::Claude), Some(&1));
        assert_eq!(u.get(&Tool::Codex), Some(&1));
        // A later sighting of the same tool keeps the record; another tool replaces it.
        let t0 = Instant::now();
        a.observe(
            [(1, Some(Tool::Claude)), (2, Some(Tool::Claude))],
            |_| Some(Selection::System),
            t0,
        );
        assert_eq!(a.get(1), Some(&Launched::Unknown));
        assert_eq!(a.get(2), Some(&Launched::System));
    }

    #[test]
    fn adopted_agents_count_as_unknown_per_tool() {
        let mut a = AgentAccounts::default();
        let t0 = Instant::now();
        a.adopt([(1, None), (2, None), (3, None)]);
        // Seen again by the first poll after the restart: tool known, account not.
        a.observe(
            [
                (1, Some(Tool::Claude)),
                (2, Some(Tool::Claude)),
                (3, Some(Tool::Codex)),
            ],
            pick("side"),
            t0,
        );
        let u = a.unknown_counts();
        assert_eq!(u.get(&Tool::Claude), Some(&2));
        assert_eq!(u.get(&Tool::Codex), Some(&1));
        assert!(a.counts().is_empty(), "no account is known for them");
        a.expect(4, Tool::Claude, Launched::Account(acct("work")));
        a.observe(
            [
                (1, Some(Tool::Claude)),
                (2, Some(Tool::Claude)),
                (3, Some(Tool::Codex)),
                (4, Some(Tool::Claude)),
            ],
            pick("side"),
            t0,
        );
        assert_eq!(a.unknown_counts().get(&Tool::Claude), Some(&2));
    }

    #[test]
    fn counts_running_agents_per_account() {
        let mut a = AgentAccounts::default();
        let t0 = Instant::now();
        a.expect(1, Tool::Claude, Launched::Account(acct("work")));
        a.expect(2, Tool::Claude, Launched::Account(acct("work")));
        a.expect(3, Tool::Codex, Launched::Account(acct("work")));
        a.expect(4, Tool::Claude, Launched::System);
        a.observe(
            [1, 2, 3, 4].map(|i| (i, Some(if i == 3 { Tool::Codex } else { Tool::Claude }))),
            pick("side"),
            t0,
        );
        let c = a.counts();
        assert_eq!(c.get(&(Tool::Claude, acct("work"))), Some(&2));
        assert_eq!(c.get(&(Tool::Codex, acct("work"))), Some(&1));
        assert_eq!(c.len(), 2, "the system login counts for no account");
        // An agent that ended is not counted.
        a.observe([(1, None), (2, Some(Tool::Claude))], pick("side"), t0);
        a.observe([(1, None), (2, Some(Tool::Claude))], pick("side"), t0);
        a.observe([(1, None), (2, Some(Tool::Claude))], pick("side"), t0);
        assert_eq!(a.counts().get(&(Tool::Claude, acct("work"))), Some(&1));
    }

    #[test]
    fn an_expected_launch_beats_the_pickers_choice() {
        let mut a = AgentAccounts::default();
        let t0 = Instant::now();
        a.expect(7, Tool::Claude, Launched::Account(acct("work")));
        // Not an agent yet: the expectation waits.
        a.observe([(7, None)], pick("side"), t0);
        assert_eq!(a.get(7), None);
        a.observe([(7, Some(Tool::Claude))], pick("side"), t0);
        assert_eq!(a.get(7), Some(&Launched::Account(acct("work"))));
        // Spent: it is not applied twice, and another tool's sighting ignores it.
        let mut b = AgentAccounts::default();
        b.expect(8, Tool::Claude, Launched::System);
        b.observe([(8, Some(Tool::Codex))], pick("side"), t0);
        assert_eq!(b.get(8), Some(&Launched::Account(acct("side"))));
        // A session that vanished forgets it.
        let mut c = AgentAccounts::default();
        c.expect(9, Tool::Claude, Launched::System);
        c.observe([], pick("side"), t0);
        c.observe([(9, Some(Tool::Claude))], pick("side"), t0);
        assert_eq!(c.get(9), Some(&Launched::Account(acct("side"))));
    }
}
