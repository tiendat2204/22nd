//! Agent hook reports: the daemon side of `ClientMsg::HookReport`.
//!
//! A hook connection's first (and only) frame is `HookReport`, accepted in place of `Hello` on
//! `daemon.sock` (so the socket's 0600 mode and the same-uid check in `server::accept_one`
//! apply to it as to any client). `conn::serve` hands the frame here and closes the
//! connection; nothing is sent back and the connection never becomes a client.
//!
//! Scaffold: reports are dropped. S7 fills this in: look the token up among the live
//! sessions' tokens with `HookToken::ct_eq` (an unknown token is dropped silently), then apply
//! `report` through the same `program::parse_report` → `Records::apply` path as PTY-scanned
//! OSC 7501. Never log the token or the report text, only lengths or the session id.

use twenty2nd_proto::{HookReportBody, HookToken};

use crate::registry::Registry;

/// Apply one hook report. Scaffold: dropped, nothing logged.
pub(crate) fn on_hook_report(_registry: &Registry, _token: HookToken, _report: HookReportBody) {
    #[cfg(test)]
    tests::RECEIVED.with(|r| r.set(r.get() + 1));
}

#[cfg(test)]
pub(crate) mod tests {
    use std::cell::Cell;

    thread_local! {
        /// Reports that reached `on_hook_report` on this thread (conn unit tests run `serve`
        /// on the test thread).
        pub(crate) static RECEIVED: Cell<u32> = const { Cell::new(0) };
    }
}
