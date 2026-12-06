//! The focused text input's IME entry points, for the test Harness: gpui has no public way to
//! reach the platform input handler from a test, so a view that takes text input (the text field,
//! the terminal) registers itself here when it takes focus, and `Harness::ime` drives marked
//! text through the same `EntityInputHandler` methods AppKit calls. Costs one `Global` write per
//! focus change.

use std::rc::Rc;

use gpui::{App, Entity, EntityInputHandler, Global, Window};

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

type Drive = Rc<dyn Fn(ImeStep, &mut Window, &mut App)>;

/// The registered input, if any.
#[derive(Clone, Default)]
pub struct ImeProbe(Option<Drive>);

impl Global for ImeProbe {}

/// Make `entity` the input `Harness::ime` drives.
pub fn register<V: EntityInputHandler>(entity: &Entity<V>, cx: &mut App) {
    let entity = entity.clone();
    let drive: Drive = Rc::new(move |step, window, cx| {
        entity.update(cx, |v, cx| match step {
            ImeStep::Mark(text) => {
                let caret = text.encode_utf16().count();
                v.replace_and_mark_text_in_range(None, &text, Some(caret..caret), window, cx);
            }
            ImeStep::Commit(text) => v.replace_text_in_range(None, &text, window, cx),
            ImeStep::Unmark => v.unmark_text(window, cx),
        });
    });
    cx.set_global(ImeProbe(Some(drive)));
}

/// Run one IME step on the registered input; `false` when none is registered.
pub fn drive(step: ImeStep, window: &mut Window, cx: &mut App) -> bool {
    let Some(drive) = cx.try_global::<ImeProbe>().and_then(|p| p.0.clone()) else {
        return false;
    };
    drive(step, window, cx);
    true
}
