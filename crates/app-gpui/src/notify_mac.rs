//! Native notifications (G3): a `UNUserNotificationCenter` notifier for a bundled build (an
//! unbundled one keeps the `osascript` notifier), whose clicks open the pane that raised them.
//!
//! The UserNotifications calls themselves are gpui's (`App::show_system_notification` and
//! `App::on_system_notification_response`, gpui_macos `system_notifications.rs`, Apache-2.0):
//! it checks for a bundle identifier, asks for authorization once on the first post, keeps
//! the delegate (clicks on any thread, handed to the main thread) and shows banners while the
//! app is frontmost. That platform API is the seam the tests fake (gpui's test platform).
//!
//! The flow:
//! - [`UnNotifier`] is the glue's `Notifier`. It runs on the delivery worker, so it only
//!   queues a [`Post`] on the [`Bridge`] and wakes the pump; the pump posts it on the main
//!   thread ([`deliver_clicks`]). The post's tag ([`tag`]) carries the session, the daemon
//!   epoch the pump last saw ([`Bridge::epoch`], kept current every turn) and the worktree.
//!   (gpui's API has no `userInfo`; the tag is the request identifier, so a newer post of the
//!   same session in the same epoch replaces the older banner.)
//! - A click comes back as that tag ([`listen`]): it is queued on the bridge and wakes the
//!   pump, which routes it ([`route`]): same epoch → `focus_session` (the one entry point);
//!   a closed pane or another epoch → CHANGES closes and its worktree is selected, nothing
//!   else. Then the app and the window come to the front.
//! - When the epoch changes, the glue's queued notifications are dropped ([`deliver_clicks`]):
//!   raised in the old epoch, they would carry the new epoch's tag with an old session id.
//!   (One the worker is delivering at that instant still can. Rarely, one raised in the same
//!   tick for a new-epoch session is dropped too.) Posts on the bridge are already tagged
//!   and kept.
//!
//! The bridge is one per process (as the notification center is): the delivery worker reaches
//! it without a handle, and each shell's [`Clicks`] attaches its waker to it.

use std::io;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use gpui::{App, SystemNotification, Window};
use twenty2nd_core::notify::NotifyGlue;
use twenty2nd_core::waker::Waker;
use twenty2nd_core::workspace::WorkspaceCore;
use twenty2nd_notify::notifier::sanitize;
use twenty2nd_notify::{default_notifier, default_power, Notification, Notifier, NotifyConfig};
use twenty2nd_proto::SessionId;

use crate::shell::SharedCore;

/// The tag prefix: a response whose tag lacks it is not ours.
const PREFIX: &str = "22nd";

/// Posts waiting for the pump, at most (the oldest goes first).
const MAX_POSTS: usize = 16;

/// Clicks waiting for the pump, at most.
const MAX_CLICKS: usize = 16;

/// A notification's tag: `22nd:<epoch>:<session>:<worktree>` (the worktree last: a path may
/// hold a `:`). Epoch 0 means the epoch was unknown.
pub fn tag(epoch: u64, session: SessionId, worktree: &str) -> String {
    format!("{PREFIX}:{epoch}:{session}:{worktree}")
}

/// A click on one of our notifications.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Click {
    pub epoch: u64,
    pub session: SessionId,
    pub worktree: String,
}

impl Click {
    /// The click a response with `tag` stands for; `None` for a tag that is not ours.
    pub fn parse(tag: &str) -> Option<Click> {
        let mut parts = tag.splitn(4, ':');
        if parts.next()? != PREFIX {
            return None;
        }
        let epoch = parts.next()?.parse().ok()?;
        let session = parts.next()?.parse().ok()?;
        let worktree = parts.next()?.to_owned();
        Some(Click {
            epoch,
            session,
            worktree,
        })
    }
}

/// A notification for the pump to post (text already sanitized).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Post {
    pub tag: String,
    pub title: String,
    pub body: String,
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// What the delivery worker, the click callback and the pump share.
#[derive(Default)]
pub struct Bridge {
    /// The daemon epoch as of the pump's last turn (0: unknown).
    epoch: AtomicU64,
    posts: Mutex<Vec<Post>>,
    clicks: Mutex<Vec<Click>>,
    waker: Mutex<Option<Waker>>,
}

impl Bridge {
    /// The process's bridge.
    pub fn global() -> &'static Arc<Bridge> {
        static BRIDGE: OnceLock<Arc<Bridge>> = OnceLock::new();
        BRIDGE.get_or_init(|| Arc::new(Bridge::default()))
    }

    pub fn epoch(&self) -> u64 {
        self.epoch.load(Ordering::Acquire)
    }

    /// The epoch the notifier stamps from now on. Posts already queued keep their tags.
    pub fn set_epoch(&self, epoch: u64) {
        self.epoch.store(epoch, Ordering::Release);
    }

    /// Wake the pump that attached last (if any).
    fn wake(&self) {
        let waker = lock(&self.waker).clone();
        if let Some(w) = waker {
            w.wake();
        }
    }

    /// A new shell's pump: queued work of an earlier one is dropped.
    fn attach(&self, waker: Waker) {
        lock(&self.posts).clear();
        lock(&self.clicks).clear();
        *lock(&self.waker) = Some(waker);
    }

    /// Queue `post` (replacing a queued one with the same tag) and wake the pump.
    pub fn post(&self, post: Post) {
        {
            let mut posts = lock(&self.posts);
            if let Some(slot) = posts.iter_mut().find(|p| p.tag == post.tag) {
                *slot = post;
            } else {
                if posts.len() >= MAX_POSTS {
                    posts.remove(0);
                }
                posts.push(post);
            }
        }
        self.wake();
    }

    /// Queue the click on `tag` (ignored when the tag is not ours) and wake the pump.
    pub fn click(&self, tag: &str) {
        let Some(click) = Click::parse(tag) else {
            return;
        };
        {
            let mut clicks = lock(&self.clicks);
            if clicks.len() >= MAX_CLICKS {
                clicks.remove(0);
            }
            clicks.push(click);
        }
        self.wake();
    }

    pub fn take_posts(&self) -> Vec<Post> {
        std::mem::take(&mut *lock(&self.posts))
    }

    pub fn take_clicks(&self) -> Vec<Click> {
        std::mem::take(&mut *lock(&self.clicks))
    }
}

/// The glue's notifier inside a bundle: queues the notification for the pump to post
/// through `UNUserNotificationCenter` (never blocks the delivery worker).
pub struct UnNotifier {
    bridge: Arc<Bridge>,
}

impl UnNotifier {
    /// On the process's bridge.
    pub fn new() -> UnNotifier {
        UnNotifier::on(Arc::clone(Bridge::global()))
    }

    pub fn on(bridge: Arc<Bridge>) -> UnNotifier {
        UnNotifier { bridge }
    }

    /// True only inside an app bundle with an identifier (UserNotifications aborts outside
    /// one); an unbundled build keeps the `osascript` notifier.
    pub fn available() -> bool {
        available()
    }
}

impl Default for UnNotifier {
    fn default() -> Self {
        UnNotifier::new()
    }
}

impl Notifier for UnNotifier {
    fn notify(&self, n: &Notification) -> io::Result<()> {
        self.bridge.post(Post {
            tag: tag(self.bridge.epoch(), n.session, &n.worktree),
            title: sanitize(&n.title),
            body: sanitize(&n.body),
        });
        Ok(())
    }

    fn name(&self) -> &'static str {
        "user-notifications"
    }
}

/// Whether this process runs from an app bundle with an identifier (asked once).
#[cfg(target_os = "macos")]
pub fn available() -> bool {
    static BUNDLED: OnceLock<bool> = OnceLock::new();
    *BUNDLED.get_or_init(|| {
        use objc2::msg_send;
        use objc2::runtime::{AnyClass, AnyObject};
        let Some(class) = AnyClass::get(c"NSBundle") else {
            return false;
        };
        objc2::rc::autoreleasepool(|_| {
            // SAFETY: `mainBundle` and `bundleIdentifier` are thread-safe getters returning
            // borrowed (+0) objects or nil, used only for a null check inside the pool.
            unsafe {
                let bundle: *mut AnyObject = msg_send![class, mainBundle];
                if bundle.is_null() {
                    return false;
                }
                let id: *mut AnyObject = msg_send![bundle, bundleIdentifier];
                !id.is_null()
            }
        })
    })
}

#[cfg(not(target_os = "macos"))]
pub fn available() -> bool {
    false
}

/// The notifier for a build that is `bundled` or not.
pub fn notifier_for(bundled: bool) -> Box<dyn Notifier + Send> {
    if bundled {
        Box::new(UnNotifier::new())
    } else {
        default_notifier()
    }
}

/// The app's notifications for data root `root` (`ShellServices::production`): as
/// `NotifyGlue::start`, with [`UnNotifier`] inside a bundle.
pub fn start_glue(root: &Path) -> NotifyGlue {
    NotifyGlue::new(
        NotifyConfig::load(root),
        Some(root.to_owned()),
        notifier_for(available()),
        default_power(),
    )
}

/// The clicks waiting for the pump (on the bridge) and the pump's waker: the bridge wakes it
/// after queueing a click or a post, so either is handled while the app is idle.
pub struct Clicks {
    bridge: Arc<Bridge>,
    waker: Option<Waker>,
    /// The epoch this pump last saw (its own: other shells on the bridge do not count).
    seen: Option<u64>,
}

/// The bridge a shell uses instead of the process's (tests: each Harness its own, so
/// parallel tests never share epochs or queues).
pub struct AppBridge(pub Arc<Bridge>);

impl gpui::Global for AppBridge {}

impl Default for Clicks {
    /// A bridge of its own, no waker (a pump no shell made).
    fn default() -> Self {
        Clicks {
            bridge: Arc::new(Bridge::default()),
            waker: None,
            seen: None,
        }
    }
}

impl Clicks {
    /// Clicks on the process's bridge that wake the pump through `waker` (the shell's core
    /// waker).
    pub fn new(waker: Waker) -> Clicks {
        Clicks::on(Arc::clone(Bridge::global()), waker)
    }

    pub fn on(bridge: Arc<Bridge>, waker: Waker) -> Clicks {
        bridge.attach(waker.clone());
        Clicks {
            bridge,
            waker: Some(waker),
            seen: None,
        }
    }

    /// The shell's clicks: on the app's [`AppBridge`] when set, else the process's bridge.
    pub fn for_app(waker: Waker, cx: &App) -> Clicks {
        match cx.try_global::<AppBridge>() {
            Some(b) => Clicks::on(Arc::clone(&b.0), waker),
            None => Clicks::new(waker),
        }
    }

    /// Tell the bridge `epoch` (what the notifier stamps); true when it is not the epoch this
    /// pump saw last turn (also on its first turn).
    pub fn epoch_changed(&mut self, epoch: u64) -> bool {
        self.bridge.set_epoch(epoch);
        self.seen.replace(epoch) != Some(epoch)
    }

    /// The pump's waker (`None` only in a `Default` pump that no shell made).
    pub fn waker(&self) -> Option<&Waker> {
        self.waker.as_ref()
    }

    pub fn bridge(&self) -> &Arc<Bridge> {
        &self.bridge
    }
}

/// Hand the platform's notification responses (the delegate's clicks, on the main thread)
/// to `clicks`' bridge.
pub fn listen(clicks: &Clicks, cx: &App) {
    let bridge = Arc::clone(&clicks.bridge);
    cx.on_system_notification_response(move |response, _| bridge.click(&response.tag));
}

/// Where a click went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Routed {
    /// Its pane is focused.
    Pane,
    /// Only its worktree is selected (another epoch, or the pane is gone).
    Worktree,
    /// Nothing known: nothing changed.
    Nothing,
}

/// The epoch session ids belong to right now (0 while it is unknown).
pub fn current_epoch(core: &WorkspaceCore) -> u64 {
    if core.epoch_pending {
        0
    } else {
        core.epoch.unwrap_or(0)
    }
}

/// Route `click`: in the current epoch, `focus_session`; otherwise (or when no pane shows the
/// session) CHANGES closes and its worktree is selected if the workspace knows it, as
/// `focus_session` does. A click never types anything.
///
/// A stale click (another epoch, or its pane is gone) acts like a sidebar click on that
/// worktree: `select` runs as it does there, so a worktree with no tabs left gets a new shell
/// (owner decision C3, 2026-12-07). As with a sidebar click, no shell opens when that worktree
/// is already the selected one: `select` returns early.
pub fn route(core: &mut WorkspaceCore, click: &Click) -> Routed {
    let epoch = current_epoch(core);
    if click.epoch != 0 && click.epoch == epoch && core.focus_session(click.session) {
        return Routed::Pane;
    }
    let path = Path::new(&click.worktree);
    let known = core.layout.worktrees.contains_key(path) || core.snapshot.find(path).is_some();
    if !known {
        return Routed::Nothing;
    }
    if core.changes.is_some() {
        core.close_changes();
    }
    core.select(path);
    Routed::Worktree
}

/// One pump turn's notification work: keep the bridge's epoch current (a change drops what
/// waits from the old epoch), post what the notifier queued, then route the clicks that came
/// in (the core in one step, then the app and window come forward). Returns whether a click
/// changed anything (the pump redraws).
pub fn deliver_clicks(
    clicks: &mut Clicks,
    core: &SharedCore,
    window: &mut Window,
    cx: &mut App,
) -> bool {
    if clicks.epoch_changed(core.with(current_epoch)) {
        // What the core raised before the change is not posted with the new epoch's tag.
        // (Rare: one raised in this same tick for a new-epoch session is dropped too.)
        core.with(|c| c.notify.drop_queued());
    }
    for p in clicks.bridge.take_posts() {
        cx.show_system_notification(SystemNotification {
            tag: p.tag.into(),
            title: p.title.into(),
            body: p.body.into(),
            actions: Vec::new(),
        });
    }
    let taken = clicks.bridge.take_clicks();
    if taken.is_empty() {
        return false;
    }
    let routed: Vec<Routed> = core.with_mut(|c| taken.iter().map(|k| route(c, k)).collect());
    // The app comes forward for any click (macOS activates it for a banner click anyway).
    cx.activate(true);
    window.activate_window();
    routed.iter().any(|r| *r != Routed::Nothing)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;
    use twenty2nd_notify::Reason;

    fn counter() -> (Arc<AtomicUsize>, Waker) {
        let n = Arc::new(AtomicUsize::new(0));
        let m = Arc::clone(&n);
        (
            n,
            Waker::new(move || {
                m.fetch_add(1, Ordering::SeqCst);
            }),
        )
    }

    fn note(session: SessionId, title: &str) -> Notification {
        Notification {
            session,
            worktree: "/r/a:b".into(),
            title: title.into(),
            body: "Allow Bash?".into(),
            reason: Reason::Waiting,
            banner: true,
        }
    }

    /// The handle the click callback uses wakes the pump's waker.
    #[test]
    fn clicks_wake_the_pump() {
        let (n, waker) = counter();
        let clicks = Clicks::on(Arc::new(Bridge::default()), waker);
        clicks
            .waker()
            .expect("a shell's clicks have a waker")
            .wake();
        assert_eq!(n.load(Ordering::SeqCst), 1);
        clicks.bridge().click(&tag(1, 2, "/w"));
        assert_eq!(n.load(Ordering::SeqCst), 2);
        assert!(Clicks::default().waker().is_none());
    }

    /// A test binary is not a bundle: the shell keeps today's `osascript` notifier.
    #[test]
    fn unbundled_build_uses_osascript() {
        assert!(!available());
        assert!(!UnNotifier::available());
        assert_eq!(notifier_for(available()).name(), "osascript");
        assert_eq!(notifier_for(true).name(), "user-notifications");
    }

    #[test]
    fn tag_round_trips_and_rejects_foreign_tags() {
        let t = tag(7, 42, "/r/a:b/c");
        assert_eq!(
            Click::parse(&t),
            Some(Click {
                epoch: 7,
                session: 42,
                worktree: "/r/a:b/c".into()
            })
        );
        assert_eq!(Click::parse("other:1:2:/w"), None);
        assert_eq!(Click::parse("22nd:x:2:/w"), None);
        assert_eq!(Click::parse("22nd:1:2"), None);
        let bridge = Bridge::default();
        bridge.click("thread-1");
        assert!(bridge.take_clicks().is_empty());
    }

    /// The notifier only queues (sanitized, stamped with the bridge's epoch), replaces a
    /// queued post of the same session, and wakes the pump.
    #[test]
    fn un_notifier_queues_and_wakes() {
        let bridge = Arc::new(Bridge::default());
        let (n, waker) = counter();
        let _clicks = Clicks::on(Arc::clone(&bridge), waker);
        bridge.set_epoch(9);
        let un = UnNotifier::on(Arc::clone(&bridge));
        un.notify(&note(3, "first")).unwrap();
        un.notify(&note(3, "x\u{202E}y")).unwrap();
        un.notify(&note(4, "other")).unwrap();
        assert_eq!(n.load(Ordering::SeqCst), 3);
        let posts = bridge.take_posts();
        assert_eq!(posts.len(), 2);
        assert_eq!(posts[0].tag, tag(9, 3, "/r/a:b"));
        assert_eq!(posts[0].title, "xy");
        assert_eq!(posts[0].body, "Allow Bash?");
        assert!(bridge.take_posts().is_empty());
    }

    /// FU1: each pump sees its own epoch changes (another shell on the same bridge does
    /// not make one), and the bridge's posts, already tagged, are kept across a change.
    #[test]
    fn epoch_changes_are_per_pump_and_keep_tagged_posts() {
        let bridge = Arc::new(Bridge::default());
        let (_n, w) = counter();
        let mut a = Clicks::on(Arc::clone(&bridge), w.clone());
        let mut b = Clicks::on(Arc::clone(&bridge), w);
        assert!(a.epoch_changed(1), "a's first turn");
        assert!(b.epoch_changed(2), "b's first turn");
        assert!(!a.epoch_changed(1), "b's epoch is not a's change");
        assert_eq!(bridge.epoch(), 1);
        bridge.post(Post {
            tag: tag(1, 3, "/w"),
            title: String::new(),
            body: String::new(),
        });
        assert!(a.epoch_changed(2));
        assert_eq!(bridge.take_posts().len(), 1, "tagged posts are kept");
    }

    #[test]
    fn queues_are_bounded() {
        let bridge = Bridge::default();
        for i in 0..40 {
            bridge.post(Post {
                tag: tag(1, i, "/w"),
                title: String::new(),
                body: String::new(),
            });
            bridge.click(&tag(1, i, "/w"));
        }
        assert_eq!(bridge.take_posts().len(), MAX_POSTS);
        let clicks = bridge.take_clicks();
        assert_eq!(clicks.len(), MAX_CLICKS);
        assert_eq!(clicks.last().unwrap().session, 39);
    }
}
