//! `core::waker::Waker` for gpui: callable from any thread, it runs a callback on the foreground
//! for the entity that made it. Wakes are coalesced: a burst before the foreground gets to run
//! gives one callback (an `AtomicBool` marks a wake as pending; the unbounded channel carries
//! only the first of a burst).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use futures::channel::mpsc;
use futures::StreamExt as _;
use gpui::{Context, Window};
use twenty2nd_core::waker::Waker;

fn channel() -> (Waker, mpsc::UnboundedReceiver<()>, Arc<AtomicBool>) {
    let (tx, rx) = mpsc::unbounded::<()>();
    let pending = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&pending);
    let waker = Waker::new(move || {
        if !flag.swap(true, Ordering::AcqRel) {
            // The receiver is gone once the entity is: nothing left to wake.
            let _ = tx.unbounded_send(());
        }
    });
    (waker, rx, pending)
}

/// A waker that calls `on_wake` on the foreground, once per burst, while the entity lives.
pub fn waker_for<T: 'static>(cx: &mut Context<T>, on_wake: fn(&mut T, &mut Context<T>)) -> Waker {
    let (waker, mut rx, pending) = channel();
    cx.spawn(async move |this, cx| {
        while rx.next().await.is_some() {
            // Cleared first: a wake during `on_wake` asks for another turn.
            pending.store(false, Ordering::Release);
            if this.update(cx, on_wake).is_err() {
                break;
            }
        }
    })
    .detach();
    waker
}

/// [`waker_for`] with the window too, for work that opens or replaces views.
pub fn waker_in<T: 'static>(
    window: &mut Window,
    cx: &mut Context<T>,
    on_wake: fn(&mut T, &mut Window, &mut Context<T>),
) -> Waker {
    let (waker, mut rx, pending) = channel();
    cx.spawn_in(window, async move |this, cx| {
        while rx.next().await.is_some() {
            pending.store(false, Ordering::Release);
            if this.update_in(cx, on_wake).is_err() {
                break;
            }
        }
    })
    .detach();
    waker
}

#[cfg(test)]
mod tests {
    use super::*;
    use gpui::{div, AppContext as _, IntoElement, Render};

    struct Counter {
        wakes: usize,
        waker: Option<Waker>,
    }

    impl Render for Counter {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div()
        }
    }

    #[test]
    fn waker_coalesces_bursts() {
        let cx = gpui::TestAppContext::single();
        let counter = cx.update(|cx| {
            cx.new(|cx| {
                let waker = waker_for(cx, |c: &mut Counter, _| c.wakes += 1);
                Counter {
                    wakes: 0,
                    waker: Some(waker),
                }
            })
        });
        let waker = cx.read(|cx| counter.read(cx).waker.clone().unwrap());
        for turn in 1..=3 {
            let w = waker.clone();
            std::thread::spawn(move || (0..100).for_each(|_| w.wake()))
                .join()
                .unwrap();
            cx.run_until_parked();
            assert_eq!(cx.read(|cx| counter.read(cx).wakes), turn);
        }
        cx.run_until_parked();
        assert_eq!(cx.read(|cx| counter.read(cx).wakes), 3, "no wake: no call");
        cx.quit();
    }
}
