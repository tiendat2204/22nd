//! The focused text input's IME entry points, for the test Harness: gpui has no public way to
//! reach the platform input handler from a test, so a view that takes text input (the text field,
//! the terminal) calls [`register`] when it takes focus, and `Harness::ime` drives marked text
//! through the same `EntityInputHandler` methods AppKit calls.
//!
//! Only with the `test-support` feature (the tests turn it on); without it [`register`] does
//! nothing and [`drive`] finds no input.

use gpui::{App, Entity, EntityInputHandler, Window};

/// One IME call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ImeStep {
    /// `setMarkedText`: the composition so far.
    Mark(String),
    /// `insertText`: the composition is committed.
    Commit(String),
    /// `unmarkText`.
    Unmark,
}

#[cfg(feature = "test-support")]
mod probe {
    use std::rc::Rc;

    use gpui::{App, Global, Window};

    use super::ImeStep;

    /// Returns `false` once the registered view is gone.
    pub type Drive = Rc<dyn Fn(ImeStep, &mut Window, &mut App) -> bool>;

    /// The registered input, if any (held weakly: the probe never keeps a view alive).
    #[derive(Clone, Default)]
    pub struct ImeProbe(pub Option<Drive>);

    impl Global for ImeProbe {}
}

/// Make `entity` the input `Harness::ime` drives (`test-support` only; otherwise a no-op).
#[cfg_attr(
    not(feature = "test-support"),
    allow(unused_variables, reason = "a no-op without test-support")
)]
pub fn register<V: EntityInputHandler>(entity: &Entity<V>, cx: &mut App) {
    #[cfg(feature = "test-support")]
    {
        let weak = entity.downgrade();
        let drive: probe::Drive = std::rc::Rc::new(move |step, window, cx| {
            weak.update(cx, |v, cx| match step {
                ImeStep::Mark(text) => {
                    let caret = text.encode_utf16().count();
                    v.replace_and_mark_text_in_range(None, &text, Some(caret..caret), window, cx);
                }
                ImeStep::Commit(text) => v.replace_text_in_range(None, &text, window, cx),
                ImeStep::Unmark => v.unmark_text(window, cx),
            })
            .is_ok()
        });
        cx.set_global(probe::ImeProbe(Some(drive)));
    }
}

/// Run one IME step on the registered input; `false` when none is registered (or it is gone).
#[cfg_attr(
    not(feature = "test-support"),
    allow(unused_variables, reason = "nothing to drive without test-support")
)]
pub fn drive(step: ImeStep, window: &mut Window, cx: &mut App) -> bool {
    #[cfg(feature = "test-support")]
    {
        let Some(drive) = cx.try_global::<probe::ImeProbe>().and_then(|p| p.0.clone()) else {
            return false;
        };
        drive(step, window, cx)
    }
    #[cfg(not(feature = "test-support"))]
    false
}
