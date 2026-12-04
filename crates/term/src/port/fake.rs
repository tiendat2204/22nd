//! A [`PtyPort`] over `std::io::pipe`, driven by the test through a [`FakeChild`].

use std::io::{PipeReader, PipeWriter, Read, Write};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use super::{sealed, ChildWaiter, PtyPort};
use crate::session::{lock, Exit};
use crate::Size;

/// The port side, handed to [`super::PortSession::start`].
pub struct FakePort {
    parts: Mutex<Option<(PipeReader, PipeWriter, FakeWaiter)>>,
    /// The child's output write end; `close` drops it.
    output: Arc<Mutex<Option<PipeWriter>>>,
    resizes: Arc<Mutex<Vec<Size>>>,
    calls: Arc<Mutex<Vec<&'static str>>>,
    closes: Arc<AtomicUsize>,
    terminates: Arc<Mutex<Vec<Duration>>>,
    terminate_result: bool,
    /// How long `terminate` takes (its confirmation wait).
    terminate_delay: Duration,
    dropped: Arc<AtomicBool>,
}

impl Drop for FakePort {
    fn drop(&mut self) {
        self.dropped.store(true, Ordering::SeqCst);
    }
}

/// The test side: plays the child.
pub(crate) struct FakeChild {
    output: Arc<Mutex<Option<PipeWriter>>>,
    input: Arc<Mutex<Vec<u8>>>,
    /// `None` makes the waiter panic.
    exit: Sender<Option<Exit>>,
    pub(crate) resizes: Arc<Mutex<Vec<Size>>>,
    /// `"terminate"` and `"close"`, in call order.
    pub(crate) calls: Arc<Mutex<Vec<&'static str>>>,
    pub(crate) closes: Arc<AtomicUsize>,
    pub(crate) terminates: Arc<Mutex<Vec<Duration>>>,
    /// Set once the port has been dropped.
    pub(crate) port_dropped: Arc<AtomicBool>,
}

pub struct FakeWaiter(Receiver<Option<Exit>>);

impl ChildWaiter for FakeWaiter {
    fn wait(self) -> Exit {
        // The test dropped its handle without firing: the child is gone, code unknown.
        match self.0.recv() {
            Ok(Some(exit)) => exit,
            Ok(None) => panic!("fake waiter told to panic"),
            Err(_) => Exit { code: None },
        }
    }
}

pub(crate) const FAKE_PID: u32 = 4242;

/// A port whose `terminate` answers `terminate_result`, and the child that drives it.
pub(crate) fn fake(terminate_result: bool) -> (FakePort, FakeChild) {
    fake_with(terminate_result, Duration::ZERO)
}

/// [`fake`] whose `terminate` takes `terminate_delay`.
pub(crate) fn fake_with(
    terminate_result: bool,
    terminate_delay: Duration,
) -> (FakePort, FakeChild) {
    let (out_r, out_w) = std::io::pipe().expect("output pipe");
    let (in_r, in_w) = std::io::pipe().expect("input pipe");
    let (exit_tx, exit_rx) = mpsc::channel();
    let output = Arc::new(Mutex::new(Some(out_w)));
    let input = Arc::new(Mutex::new(Vec::new()));
    // Collects everything the session writes to the child, until the session's writer ends.
    std::thread::spawn({
        let input = Arc::clone(&input);
        let mut in_r = in_r;
        move || {
            let mut buf = [0u8; 4096];
            while let Ok(n @ 1..) = in_r.read(&mut buf) {
                lock(&input).extend_from_slice(&buf[..n]);
            }
        }
    });
    let resizes = Arc::new(Mutex::new(Vec::new()));
    let calls = Arc::new(Mutex::new(Vec::new()));
    let closes = Arc::new(AtomicUsize::new(0));
    let terminates = Arc::new(Mutex::new(Vec::new()));
    let dropped = Arc::new(AtomicBool::new(false));
    let port = FakePort {
        parts: Mutex::new(Some((out_r, in_w, FakeWaiter(exit_rx)))),
        output: Arc::clone(&output),
        resizes: Arc::clone(&resizes),
        calls: Arc::clone(&calls),
        closes: Arc::clone(&closes),
        terminates: Arc::clone(&terminates),
        terminate_result,
        terminate_delay,
        dropped: Arc::clone(&dropped),
    };
    let child = FakeChild {
        output,
        input,
        exit: exit_tx,
        resizes,
        calls,
        closes,
        terminates,
        port_dropped: dropped,
    };
    (port, child)
}

impl sealed::Sealed for FakePort {}

impl PtyPort for FakePort {
    type Reader = PipeReader;
    type Writer = PipeWriter;
    type Waiter = FakeWaiter;

    fn split(&mut self) -> anyhow::Result<(PipeReader, PipeWriter, FakeWaiter)> {
        lock(&self.parts)
            .take()
            .ok_or_else(|| anyhow::anyhow!("split twice"))
    }

    fn resize(&self, size: Size) -> anyhow::Result<()> {
        lock(&self.resizes).push(size);
        Ok(())
    }

    fn pid(&self) -> Option<u32> {
        Some(FAKE_PID)
    }

    fn close(&self) {
        lock(&self.calls).push("close");
        self.closes.fetch_add(1, Ordering::SeqCst);
        lock(&self.output).take();
    }

    fn terminate(&self, confirm: Duration) -> bool {
        lock(&self.calls).push("terminate");
        lock(&self.terminates).push(confirm);
        std::thread::sleep(self.terminate_delay);
        self.terminate_result
    }
}

impl FakeChild {
    /// Write `bytes` as the child's output (ignored once the port is closed).
    pub(crate) fn emit(&self, bytes: &[u8]) {
        if let Some(w) = lock(&self.output).as_mut() {
            let _ = w.write_all(bytes);
        }
    }

    /// A second write end of the output pipe: while it lives, the session's reader never sees
    /// EOF, even after `close`.
    pub(crate) fn keep_output_open(&self) -> Option<PipeWriter> {
        lock(&self.output).as_ref().and_then(|w| w.try_clone().ok())
    }

    pub(crate) fn exit(&self, code: Option<i32>) {
        let _ = self.exit.send(Some(Exit { code }));
    }

    pub(crate) fn panic_waiter(&self) {
        let _ = self.exit.send(None);
    }

    /// Wait until the session has written `needle` to the child's input.
    pub(crate) fn wait_input(&self, needle: &[u8]) -> bool {
        wait_for(|| lock(&self.input).windows(needle.len()).any(|w| w == needle))
    }
}

/// Polls `f` every 10 ms for up to 5 s.
pub(crate) fn wait_for(mut f: impl FnMut() -> bool) -> bool {
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(5) {
        if f() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    f()
}
