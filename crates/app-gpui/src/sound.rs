//! System sounds for program status (G3): one coalescing slot, played on the main thread.
//!
//! The core queues at most one sound per phase, and only for a notification the matrix wants
//! a sound for (`NotifyGlue::take_sounds`; every `sound` switch is off by default). Each pump
//! turn takes them out of the core (one step), keeps the most urgent in the slot (Error over
//! Blocked over Done; Working has none), and plays that one: a burst plays one sound, never a
//! chord. The sounds are the system's (`NSSound soundNamed:`): "Basso" (error), "Ping"
//! (blocked), "Glass" (done). A named system sound still playing ignores another `play`.

use std::rc::Rc;

use gpui::{App, Global};
use twenty2nd_notify::Phase;

use crate::shell::SharedCore;

/// Where sounds go: the system's, or a test's recorder.
pub trait SoundOut {
    fn play(&self, name: &'static str);

    /// What the speaker is ("system", "silent"; a test's recorder keeps the default).
    fn name(&self) -> &'static str {
        "custom"
    }
}

/// The app's speaker, when a test sets one (the shell otherwise plays system sounds, or
/// none under tests and `test-support`).
pub struct Sounds(pub Rc<dyn SoundOut>);

impl Global for Sounds {}

/// The system sound for `phase` (none for Working).
pub fn sound_name(phase: Phase) -> Option<&'static str> {
    match phase {
        Phase::Error => Some("Basso"),
        Phase::Blocked => Some("Ping"),
        Phase::Done => Some("Glass"),
        Phase::Working => None,
    }
}

/// How urgent `phase`'s sound is (higher wins the slot).
fn urgency(phase: Phase) -> u8 {
    match phase {
        Phase::Error => 3,
        Phase::Blocked => 2,
        Phase::Done => 1,
        Phase::Working => 0,
    }
}

/// `NSSound soundNamed:` then `play`. Main thread only.
pub struct SystemSounds;

impl SoundOut for SystemSounds {
    fn name(&self) -> &'static str {
        "system"
    }

    #[cfg(target_os = "macos")]
    fn play(&self, name: &'static str) {
        use objc2::msg_send;
        use objc2::runtime::{AnyClass, AnyObject, Bool};
        use objc2::MainThreadMarker;
        use objc2_foundation::NSString;
        let on_main = MainThreadMarker::new().is_some();
        debug_assert!(on_main, "sounds play on the main thread");
        if !on_main {
            return;
        }
        let Some(class) = AnyClass::get(c"NSSound") else {
            return;
        };
        objc2::rc::autoreleasepool(|_| {
            let name = NSString::from_str(name);
            // SAFETY: AppKit on the main thread; `soundNamed:` returns a shared (+0) sound or
            // nil, which `play` is sent to only when non-nil, inside the pool.
            unsafe {
                let sound: *mut AnyObject = msg_send![class, soundNamed: &*name];
                if !sound.is_null() {
                    let _: Bool = msg_send![sound, play];
                }
            }
        });
    }

    #[cfg(not(target_os = "macos"))]
    fn play(&self, _name: &'static str) {}
}

/// The sound player: one slot, the speaker.
pub struct Player {
    slot: Option<Phase>,
    out: Rc<dyn SoundOut>,
}

/// Plays nothing (tests and `test-support`: no test reaches the system's sounds).
pub struct SilentSounds;

impl SoundOut for SilentSounds {
    fn play(&self, _name: &'static str) {}

    fn name(&self) -> &'static str {
        "silent"
    }
}

impl Default for Player {
    /// The system's sounds in the app; silence under tests and `test-support`.
    fn default() -> Self {
        if cfg!(any(test, feature = "test-support")) {
            Player::new(Rc::new(SilentSounds))
        } else {
            Player::new(Rc::new(SystemSounds))
        }
    }
}

impl Player {
    pub fn new(out: Rc<dyn SoundOut>) -> Player {
        Player { slot: None, out }
    }

    /// The app's player: a test's [`Sounds`] if set, else the default (the system's; silent
    /// under tests and `test-support`).
    pub fn for_app(cx: &App) -> Player {
        match cx.try_global::<Sounds>() {
            Some(s) => Player::new(Rc::clone(&s.0)),
            None => Player::default(),
        }
    }

    /// The speaker's name ([`SoundOut::name`]).
    pub fn speaker(&self) -> &'static str {
        self.out.name()
    }

    /// Put the most urgent of `phases` in the slot (a less urgent one there is replaced).
    pub fn offer(&mut self, phases: impl IntoIterator<Item = Phase>) {
        for p in phases {
            if sound_name(p).is_none() {
                continue;
            }
            if self.slot.is_none_or(|s| urgency(p) > urgency(s)) {
                self.slot = Some(p);
            }
        }
    }

    /// Play the slot's sound, if any, and empty it.
    pub fn play(&mut self) {
        if let Some(name) = self.slot.take().and_then(sound_name) {
            self.out.play(name);
        }
    }
}

/// Play what the core queued since the last turn (read out of the core first, then played).
pub fn play_pending(player: &mut Player, core: &SharedCore) {
    let queued = core.with_mut(|c| c.notify.take_sounds());
    player.offer(queued);
    player.play();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::RefCell;

    #[derive(Default)]
    struct Heard(RefCell<Vec<&'static str>>);

    impl SoundOut for Heard {
        fn play(&self, name: &'static str) {
            self.0.borrow_mut().push(name);
        }
    }

    fn player() -> (Player, Rc<Heard>) {
        let heard = Rc::new(Heard::default());
        (Player::new(heard.clone()), heard)
    }

    /// Several sounds in one turn play once: the most urgent.
    #[test]
    fn sounds_coalesce_to_one_slot() {
        let (mut p, heard) = player();
        p.offer([Phase::Done, Phase::Blocked]);
        p.offer([Phase::Working, Phase::Done]);
        p.play();
        assert_eq!(*heard.0.borrow(), ["Ping"]);
        p.play();
        assert_eq!(heard.0.borrow().len(), 1, "the slot is empty after playing");
        p.offer([Phase::Done, Phase::Error, Phase::Blocked]);
        p.play();
        assert_eq!(*heard.0.borrow(), ["Ping", "Basso"]);
    }

    /// FU1: no test can play a real sound: the default speaker is silent under tests.
    #[test]
    fn default_player_is_silent_under_tests() {
        assert_eq!(Player::default().speaker(), "silent");
        assert_eq!(SystemSounds.name(), "system");
    }

    #[test]
    fn each_phase_has_its_system_sound() {
        assert_eq!(sound_name(Phase::Blocked), Some("Ping"));
        assert_eq!(sound_name(Phase::Error), Some("Basso"));
        assert_eq!(sound_name(Phase::Done), Some("Glass"));
        assert_eq!(sound_name(Phase::Working), None);
        let (mut p, heard) = player();
        p.offer([Phase::Working]);
        p.play();
        assert!(heard.0.borrow().is_empty());
    }
}
