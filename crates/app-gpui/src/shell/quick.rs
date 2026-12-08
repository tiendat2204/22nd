//! F5: the shell's side of the Quick Terminal (`crate::quick`): the window, made on the first
//! show and kept after; the toggles the hotkey, the palette and the core ask for; and the
//! hotkey's registration from `quick_terminal_hotkey`, done again whenever the setting
//! changes (an empty setting unregisters it).

use std::cell::RefCell;
use std::rc::Rc;

use gpui::{AnyWindowHandle, AppContext as _, Context, Entity, WindowHandle};
use twenty2nd_core::quick_terminal::{carbon_hotkey, hotkey};
use twenty2nd_core::workspace::commands::lock_settings;
use twenty2nd_core::workspace::quick::QuickToggle;
use twenty2nd_proto::SessionId;

use super::{SharedCore, Shell};
use crate::quick::{window_options, Hotkeys, QuickView};

/// The shell's Quick Terminal state.
pub struct Quick {
    hotkeys: Rc<dyn Hotkeys>,
    window: Option<(WindowHandle<QuickView>, Entity<QuickView>)>,
    /// The window is on its way (`open_window` is a task).
    opening: bool,
    /// The setting the hotkey was last registered from (`None`: not yet).
    applied: Option<String>,
    /// The session (and start error) the window was last told about.
    seen: (Option<SessionId>, Option<String>),
}

impl Quick {
    pub fn new(hotkeys: Rc<dyn Hotkeys>) -> Quick {
        Quick {
            hotkeys,
            window: None,
            opening: false,
            applied: None,
            seen: (None, None),
        }
    }

    pub fn hotkeys(&self) -> &Rc<dyn Hotkeys> {
        &self.hotkeys
    }

    /// The window, once opened.
    pub fn window(&self) -> Option<AnyWindowHandle> {
        self.window.as_ref().map(|(h, _)| (*h).into())
    }

    /// Its root view, once opened.
    pub fn view(&self) -> Option<&Entity<QuickView>> {
        self.window.as_ref().map(|(_, v)| v)
    }

    /// Register the hotkey `setting` names when it differs from the last one applied (empty:
    /// none). A bad or refused hotkey leaves none and returns the warning to show.
    pub fn sync_hotkey(&mut self, setting: &str) -> Option<String> {
        let setting = setting.trim();
        if self.applied.as_deref() == Some(setting) {
            return None;
        }
        self.applied = Some(setting.to_owned());
        let key = match hotkey(setting) {
            Ok(chord) => chord.and_then(carbon_hotkey),
            Err(e) => {
                let _ = self.hotkeys.set(None);
                return Some(format!("quick_terminal_hotkey: {e}"));
            }
        };
        self.hotkeys
            .set(key)
            .err()
            .map(|e| format!("Quick Terminal hotkey \"{setting}\": {e}"))
    }

    /// Show or hide the window (opening it on the first show).
    pub fn apply(&mut self, toggle: QuickToggle, core: &SharedCore, cx: &mut Context<Shell>) {
        match (toggle, &self.window) {
            (QuickToggle::Show, Some((handle, _))) => {
                let handle = *handle;
                // The calling window may be mid-update: act once it is done.
                cx.defer(move |cx| {
                    handle
                        .update(cx, |v, window, cx| v.present(window, cx))
                        .ok();
                });
            }
            (QuickToggle::Show, None) if !self.opening => self.open(core, cx),
            (QuickToggle::Show, None) => {}
            (QuickToggle::Hide, Some((handle, _))) => {
                let handle = *handle;
                cx.defer(move |cx| {
                    handle
                        .update(cx, |v, window, cx| v.dismiss(window, cx))
                        .ok();
                });
            }
            (QuickToggle::Hide, None) => {}
        }
    }

    fn open(&mut self, core: &SharedCore, cx: &mut Context<Shell>) {
        self.opening = true;
        let root: Rc<RefCell<Option<Entity<QuickView>>>> = Rc::default();
        let options = window_options(cx);
        let task = {
            let core = core.clone();
            let root = Rc::clone(&root);
            cx.open_window(options, move |window, cx| {
                let view = cx.new(|cx| QuickView::new(core, window, cx));
                *root.borrow_mut() = Some(view.clone());
                view
            })
        };
        cx.spawn(async move |this, cx| {
            let opened = task.await;
            this.update(cx, |shell, cx| {
                let view = root.borrow_mut().take();
                shell.quick_opened(opened.map(|h| (h, view)), cx)
            })
            .ok();
        })
        .detach();
    }

    /// After each pump turn: a new (or gone) session, or a start error, redraws the window.
    pub fn after_turn(&mut self, core: &SharedCore, cx: &mut Context<Shell>) {
        let seen = core.with(|c| (c.quick_session(), c.quick_error().map(str::to_owned)));
        if seen != self.seen {
            self.seen = seen;
            self.wake(cx);
        }
    }

    /// Output arrived: the window draws again.
    pub fn wake(&self, cx: &mut Context<Shell>) {
        if let Some((_, view)) = &self.window {
            view.update(cx, |v, cx| v.wake(cx));
        }
    }
}

impl Shell {
    /// The hotkey or the core asked: toggle the window.
    pub(crate) fn toggle_quick(&mut self, cx: &mut Context<Self>) {
        let toggle = self.core.with_mut(|c| c.toggle_quick());
        if let Some(toggle) = toggle {
            self.quick.apply(toggle, &self.core, cx);
        }
    }

    /// Register the hotkey from the settings (feature on only), once per change.
    pub(crate) fn sync_quick_hotkey(&mut self) {
        let setting = self.core.with(|c| {
            if c.features.quick_terminal {
                lock_settings(&c.settings).quick_terminal_hotkey.clone()
            } else {
                String::new()
            }
        });
        if let Some(warning) = self.quick.sync_hotkey(&setting) {
            eprintln!("22nd-gpui: {warning}");
            self.core.with_mut(|c| c.message = Some(warning));
        }
    }

    fn quick_opened(
        &mut self,
        opened: anyhow::Result<(WindowHandle<QuickView>, Option<Entity<QuickView>>)>,
        cx: &mut Context<Self>,
    ) {
        self.quick.opening = false;
        match opened {
            Ok((handle, Some(view))) => {
                self.quick.window = Some((handle, view));
                // Hidden or shown meanwhile: the core says which.
                let toggle = if self.core.with(|c| c.quick_shown()) {
                    QuickToggle::Show
                } else {
                    QuickToggle::Hide
                };
                self.quick.apply(toggle, &self.core, cx);
            }
            Ok((_, None)) => {}
            Err(e) => {
                let message = format!("could not open the Quick Terminal: {e:#}");
                eprintln!("22nd-gpui: {message}");
                self.core.with_mut(|c| {
                    c.quick_hidden();
                    c.message = Some(message);
                });
            }
        }
    }

    /// F5: the Quick Terminal's window, once opened (tests).
    pub fn quick_window(&self) -> Option<AnyWindowHandle> {
        self.quick.window()
    }

    /// F5: its root view, once opened (tests).
    pub fn quick_view(&self) -> Option<Entity<QuickView>> {
        self.quick.view().cloned()
    }
}
