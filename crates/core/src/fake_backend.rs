//! Test-only `Backend` that records every call and serves canned screens.

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard};

use twenty2nd_client::{Backend, ConnectionState, TaggedError, Wakeup};
use twenty2nd_proto::{
    SessionDetail, SessionId, SessionInfo, SessionReport, SpawnSpec, TermNotice,
};
use twenty2nd_term::{Screen, Size};

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Call {
    Spawn(String),
    Attach(SessionId),
    Detach(SessionId),
    Write(SessionId, Vec<u8>),
    Resize(SessionId, Size),
    Scroll(SessionId, i32),
    Kill(SessionId),
    Park(SessionId, std::time::Duration),
    Unpark(SessionId),
    JumpPrompt(SessionId, i8),
    /// A call recorded by another fake sharing the log (e.g. a recording `Workspace`).
    Other(String),
}

pub type CallLog = Arc<Mutex<Vec<Call>>>;

pub fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

#[derive(Default)]
pub struct FakeBackend {
    pub log: CallLog,
    pub screens: Mutex<BTreeMap<SessionId, Screen>>,
    pub infos: Mutex<BTreeMap<SessionId, SessionInfo>>,
    pub next: Mutex<SessionId>,
    /// When set, `kill` fails (after recording the call).
    pub fail_kill: Mutex<bool>,
    /// Per-session kill that forgets the session at once, then takes this long before it
    /// answers (and is recorded): a second kill meanwhile hears "no such session", as from a
    /// daemon that drops a session before its processes are gone.
    pub kill_delay: Mutex<BTreeMap<SessionId, std::time::Duration>>,
    /// The daemon epoch the app's epoch source reports (`None`: not known yet).
    pub epoch: Mutex<Option<u64>>,
    /// How long `spawn`, `sessions` and `kill` take (a slow or stuck daemon).
    pub delay: Mutex<std::time::Duration>,
    /// New sessions start with a prompt (`%` at the origin) instead of a blank screen.
    pub prompt_on_spawn: Mutex<bool>,
    /// Every spawn's full spec, in order.
    pub specs: Mutex<Vec<SpawnSpec>>,
    /// What `detail` answers per session.
    pub details: Mutex<BTreeMap<SessionId, SessionDetail>>,
    /// The thread of every `detail` call, in order.
    pub detail_threads: Mutex<Vec<std::thread::ThreadId>>,
    /// What `report` answers per session (`set_report`).
    pub reports: Mutex<BTreeMap<SessionId, SessionReport>>,
    /// What `ports` answers per session (`set_ports`).
    pub ports: Mutex<BTreeMap<SessionId, Vec<u16>>>,
    /// What `resume` answers per session (F1).
    pub resumes: Mutex<BTreeMap<SessionId, Option<twenty2nd_proto::ResumeRef>>>,
    /// Notices `take_notices` hands out next (`push_notice`).
    pub notices: Mutex<Vec<(SessionId, TermNotice)>>,
    /// When set, `park` and `unpark` fail (after recording the call).
    pub fail_park: Mutex<bool>,
    /// `park` of these sessions fails (after recording the call); `unpark` is unaffected.
    pub refuse_park: Mutex<std::collections::BTreeSet<SessionId>>,
    /// Parked sessions: hidden from `sessions`, until unparked.
    pub parked: Mutex<std::collections::BTreeSet<SessionId>>,
    /// When set, `tagged_sessions` is `Unsupported`, as from a daemon built before
    /// `ListTagged` that answers `UNKNOWN_REQUEST`.
    pub tagged_unsupported: Mutex<bool>,
    /// When set, `tagged_sessions` fails with `Other`, as when the daemon does not answer in
    /// time or drops the connection.
    pub tagged_timeout: Mutex<bool>,
    /// Every `tagged_sessions` tag asked, in order.
    pub tagged_asked: Mutex<Vec<String>>,
    /// Sessions that appear (as started or unparked by another client) right after the next
    /// `tagged_sessions` answer is taken, so they are not in it.
    pub appear_after_tagged: Mutex<Vec<SessionInfo>>,
    /// What `jump_prompt` answers.
    pub jump_moves: Mutex<bool>,
    /// A spawn whose cwd is one of these fails (a directory that cannot be entered).
    pub fail_spawn_in: Mutex<Vec<std::path::PathBuf>>,
}

impl FakeBackend {
    pub fn with_log(log: CallLog) -> Self {
        FakeBackend {
            log,
            ..FakeBackend::default()
        }
    }

    pub fn calls(&self) -> Vec<Call> {
        lock(&self.log).clone()
    }

    pub fn add_session(&self, info: SessionInfo) {
        lock(&self.infos).insert(info.id, info);
    }

    /// Act as a freshly started daemon: every session is gone, ids start over at 1, and
    /// the epoch becomes unknown until `set_epoch`.
    pub fn restart_daemon(&self) {
        lock(&self.infos).clear();
        lock(&self.screens).clear();
        *lock(&self.next) = 0;
        *lock(&self.epoch) = None;
    }

    /// Put `text` at the top-left of session `id`'s screen (output arriving).
    pub fn show_text(&self, id: SessionId, text: &str) {
        if let Some(screen) = lock(&self.screens).get_mut(&id) {
            for (cell, ch) in screen.cells.iter_mut().zip(text.chars()) {
                cell.ch = ch;
            }
        }
    }

    /// Session `id`'s report from now on (as if the daemon sent it).
    pub fn set_report(&self, id: SessionId, report: SessionReport) {
        lock(&self.reports).insert(id, report);
    }

    /// Session `id`'s listening ports from now on (as if the daemon sent `Ports`).
    pub fn set_ports(&self, id: SessionId, ports: Vec<u16>) {
        lock(&self.ports).insert(id, ports);
    }

    /// Queue a notice from session `id` for the next `take_notices`.
    pub fn push_notice(&self, id: SessionId, notice: TermNotice) {
        lock(&self.notices).push((id, notice));
    }

    pub fn set_epoch(&self, epoch: Option<u64>) {
        *lock(&self.epoch) = epoch;
    }

    fn stall(&self) {
        let d = *lock(&self.delay);
        if !d.is_zero() {
            std::thread::sleep(d);
        }
    }

    fn record(&self, call: Call) {
        lock(&self.log).push(call);
    }
}

/// A blank screen of `size` with the cursor at the origin.
pub fn blank_screen(size: Size) -> Screen {
    let cell = twenty2nd_term::Cell {
        ch: ' ',
        zerowidth: Vec::new(),
        fg: twenty2nd_term::Rgb(0xfa, 0xfa, 0xfa),
        bg: twenty2nd_term::Rgb(0x09, 0x09, 0x0b),
        bold: false,
        italic: false,
        underline: false,
        inverse: false,
        dim: false,
        hidden: false,
        wide: false,
        wide_spacer: false,
    };
    Screen {
        size,
        cells: vec![cell; size.cols as usize * size.rows as usize],
        wrapped: vec![false; size.rows as usize],
        cursor: (0, 0),
        cursor_visible: true,
        app_cursor: false,
        alt_screen: false,
        bracketed_paste: false,
        display_offset: 0,
    }
}

impl Backend for FakeBackend {
    fn spawn(&self, spec: SpawnSpec, size: Size) -> anyhow::Result<SessionId> {
        self.stall();
        if let Some(cwd) = &spec.command.cwd {
            if lock(&self.fail_spawn_in).contains(cwd) {
                anyhow::bail!("cannot enter {}", cwd.display());
            }
        }
        let id = {
            let mut next = lock(&self.next);
            *next += 1;
            *next
        };
        self.record(Call::Spawn(spec.tag.clone()));
        lock(&self.specs).push(spec.clone());
        let mut screen = blank_screen(size);
        if *lock(&self.prompt_on_spawn) {
            screen.cells[0].ch = '%';
        }
        lock(&self.screens).insert(id, screen);
        self.add_session(SessionInfo {
            id,
            tag: spec.tag,
            title: None,
            size,
            exit: None,
            status: Default::default(),
        });
        Ok(id)
    }

    fn sessions(&self) -> anyhow::Result<Vec<SessionInfo>> {
        self.stall();
        let parked = lock(&self.parked).clone();
        Ok(lock(&self.infos)
            .values()
            .filter(|i| !parked.contains(&i.id))
            .cloned()
            .collect())
    }

    fn attach(&self, id: SessionId) -> anyhow::Result<()> {
        self.record(Call::Attach(id));
        Ok(())
    }

    fn detach(&self, id: SessionId) {
        self.record(Call::Detach(id));
    }

    fn write(&self, id: SessionId, bytes: &[u8]) -> anyhow::Result<()> {
        self.record(Call::Write(id, bytes.to_vec()));
        Ok(())
    }

    fn resize(&self, id: SessionId, size: Size) -> anyhow::Result<()> {
        self.record(Call::Resize(id, size));
        Ok(())
    }

    fn scroll(&self, id: SessionId, lines: i32) -> anyhow::Result<()> {
        self.record(Call::Scroll(id, lines));
        Ok(())
    }

    fn kill(&self, id: SessionId) -> anyhow::Result<()> {
        let slow = lock(&self.kill_delay).get(&id).copied();
        if let Some(d) = slow {
            if lock(&self.infos).remove(&id).is_none() {
                anyhow::bail!(twenty2nd_proto::no_such_session(id));
            }
            std::thread::sleep(d);
            self.record(Call::Kill(id));
            lock(&self.screens).remove(&id);
            return Ok(());
        }
        self.stall();
        self.record(Call::Kill(id));
        if *lock(&self.fail_kill) {
            anyhow::bail!("kill {id}: operation not permitted");
        }
        lock(&self.infos).remove(&id);
        lock(&self.screens).remove(&id);
        // As the daemon: a parked session can be killed too.
        lock(&self.parked).remove(&id);
        Ok(())
    }

    fn screen(&self, id: SessionId) -> Option<Screen> {
        lock(&self.screens).get(&id).cloned()
    }

    fn info(&self, id: SessionId) -> Option<SessionInfo> {
        lock(&self.infos).get(&id).cloned()
    }

    fn detail(&self, id: SessionId) -> Option<SessionDetail> {
        lock(&self.detail_threads).push(std::thread::current().id());
        lock(&self.details).get(&id).cloned()
    }

    fn report(&self, id: SessionId) -> Option<SessionReport> {
        lock(&self.reports).get(&id).cloned()
    }

    fn ports(&self, id: SessionId) -> Vec<u16> {
        lock(&self.ports).get(&id).cloned().unwrap_or_default()
    }

    fn resume(&self, id: SessionId) -> Option<Option<twenty2nd_proto::ResumeRef>> {
        lock(&self.resumes).get(&id).cloned()
    }

    fn take_notices(&self) -> Vec<(SessionId, TermNotice)> {
        std::mem::take(&mut *lock(&self.notices))
    }

    fn park(&self, id: SessionId, ttl: std::time::Duration) -> anyhow::Result<()> {
        self.record(Call::Park(id, ttl));
        if *lock(&self.fail_park) || lock(&self.refuse_park).contains(&id) {
            anyhow::bail!("park {id}: refused");
        }
        lock(&self.parked).insert(id);
        Ok(())
    }

    fn unpark(&self, id: SessionId) -> anyhow::Result<()> {
        self.record(Call::Unpark(id));
        // Unknown, expired (`fail_park`) or never parked: typed, as from the daemon.
        if *lock(&self.fail_park) || !lock(&self.parked).remove(&id) {
            return Err(twenty2nd_client::NoSuchSession(id).into());
        }
        Ok(())
    }

    /// As the daemon: live and parked sessions with that tag, in one answer.
    fn tagged_sessions(&self, tag: &str) -> Result<Vec<SessionId>, TaggedError> {
        self.stall();
        lock(&self.tagged_asked).push(tag.to_owned());
        if *lock(&self.tagged_unsupported) {
            return Err(TaggedError::Unsupported);
        }
        if *lock(&self.tagged_timeout) {
            return Err(anyhow::anyhow!("daemon did not answer within 5 s").into());
        }
        let ids = lock(&self.infos)
            .values()
            .filter(|i| i.tag == tag)
            .map(|i| i.id)
            .collect();
        for info in std::mem::take(&mut *lock(&self.appear_after_tagged)) {
            self.add_session(info);
        }
        Ok(ids)
    }

    fn jump_prompt(&self, id: SessionId, dir: i8) -> bool {
        self.record(Call::JumpPrompt(id, dir));
        *lock(&self.jump_moves)
    }

    fn connection(&self) -> ConnectionState {
        ConnectionState::Connected
    }

    fn set_wakeup(&self, _f: Wakeup) {}
}

/// `FakeBackend` seen through one daemon epoch, as the daemon link's scoped view: session
/// commands (and listing) are refused once the fake's epoch is another one, and nothing is
/// recorded for a refused command.
pub struct ScopedFake {
    pub inner: Arc<FakeBackend>,
    pub epoch: u64,
}

impl ScopedFake {
    fn check(&self) -> anyhow::Result<()> {
        let current = *lock(&self.inner.epoch);
        if current != Some(self.epoch) {
            anyhow::bail!(
                "belongs to daemon epoch {}, not the current {current:?}",
                self.epoch
            );
        }
        Ok(())
    }
}

impl Backend for ScopedFake {
    fn spawn(&self, spec: SpawnSpec, size: Size) -> anyhow::Result<SessionId> {
        self.inner.spawn(spec, size)
    }

    fn sessions(&self) -> anyhow::Result<Vec<SessionInfo>> {
        self.check()?;
        let out = self.inner.sessions()?;
        self.check()?;
        Ok(out)
    }

    fn attach(&self, id: SessionId) -> anyhow::Result<()> {
        self.check()?;
        self.inner.attach(id)
    }

    fn detach(&self, id: SessionId) {
        if self.check().is_ok() {
            self.inner.detach(id);
        }
    }

    fn write(&self, id: SessionId, bytes: &[u8]) -> anyhow::Result<()> {
        self.check()?;
        self.inner.write(id, bytes)
    }

    fn resize(&self, id: SessionId, size: Size) -> anyhow::Result<()> {
        self.check()?;
        self.inner.resize(id, size)
    }

    fn scroll(&self, id: SessionId, lines: i32) -> anyhow::Result<()> {
        self.check()?;
        self.inner.scroll(id, lines)
    }

    fn kill(&self, id: SessionId) -> anyhow::Result<()> {
        self.check()?;
        self.inner.kill(id)
    }

    fn screen(&self, id: SessionId) -> Option<Screen> {
        self.check().ok()?;
        self.inner.screen(id)
    }

    fn info(&self, id: SessionId) -> Option<SessionInfo> {
        self.check().ok()?;
        self.inner.info(id)
    }

    fn detail(&self, id: SessionId) -> Option<SessionDetail> {
        self.check().ok()?;
        self.inner.detail(id)
    }

    fn report(&self, id: SessionId) -> Option<SessionReport> {
        self.check().ok()?;
        self.inner.report(id)
    }

    fn ports(&self, id: SessionId) -> Vec<u16> {
        if self.check().is_err() {
            return Vec::new();
        }
        self.inner.ports(id)
    }

    fn resume(&self, id: SessionId) -> Option<Option<twenty2nd_proto::ResumeRef>> {
        self.check().ok()?;
        self.inner.resume(id)
    }

    fn take_notices(&self) -> Vec<(SessionId, TermNotice)> {
        if self.check().is_err() {
            return Vec::new();
        }
        self.inner.take_notices()
    }

    fn park(&self, id: SessionId, ttl: std::time::Duration) -> anyhow::Result<()> {
        self.check()?;
        self.inner.park(id, ttl)
    }

    fn unpark(&self, id: SessionId) -> anyhow::Result<()> {
        self.check()?;
        self.inner.unpark(id)
    }

    fn tagged_sessions(&self, tag: &str) -> Result<Vec<SessionId>, TaggedError> {
        self.check()?;
        let out = self.inner.tagged_sessions(tag)?;
        self.check()?;
        Ok(out)
    }

    fn jump_prompt(&self, id: SessionId, dir: i8) -> bool {
        self.check().is_ok() && self.inner.jump_prompt(id, dir)
    }

    fn connection(&self) -> ConnectionState {
        self.inner.connection()
    }

    fn set_wakeup(&self, f: Wakeup) {
        self.inner.set_wakeup(f);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec() -> SpawnSpec {
        SpawnSpec {
            command: twenty2nd_term::CommandSpec::login_shell(),
            tag: "/w".into(),
        }
    }

    /// Parked sessions leave `sessions()` until unparked; a failed unpark is the typed
    /// `NoSuchSession`, as from the daemon.
    #[test]
    fn fake_park_hides_and_unpark_errors_are_typed() {
        let fake = FakeBackend::default();
        let size = Size { cols: 80, rows: 24 };
        let a = fake.spawn(spec(), size).unwrap();
        let b = fake.spawn(spec(), size).unwrap();
        fake.park(a, std::time::Duration::from_secs(30)).unwrap();
        let ids: Vec<SessionId> = fake.sessions().unwrap().iter().map(|i| i.id).collect();
        assert_eq!(ids, vec![b]);
        let err = fake.unpark(b).expect_err("never parked");
        assert_eq!(
            err.downcast_ref::<twenty2nd_client::NoSuchSession>(),
            Some(&twenty2nd_client::NoSuchSession(b))
        );
        fake.unpark(a).unwrap();
        assert_eq!(fake.sessions().unwrap().len(), 2);
        *lock(&fake.fail_park) = true;
        fake.park(a, std::time::Duration::from_secs(30))
            .unwrap_err();
        assert!(fake
            .unpark(a)
            .unwrap_err()
            .is::<twenty2nd_client::NoSuchSession>());
        assert_eq!(
            fake.calls()
                .iter()
                .filter(|c| matches!(c, Call::Park(..) | Call::Unpark(_)))
                .count(),
            5
        );
    }
}
