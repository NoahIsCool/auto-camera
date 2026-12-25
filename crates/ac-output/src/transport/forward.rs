//! ffmpeg's stderr in the app's log.
//!
//! # Theory
//!
//! The stderr reader already parses every line ffmpeg logs ([`LogLine`]);
//! [`forward`] hands each one on as a `tracing` event of target
//! [`TARGET`], at the severity ffmpeg tagged it with, so the app's log
//! holds the encoder's own account of a session (stream mapping, encoder
//! settings, every reconnection attempt) beside the engine's. This crate
//! only emits events: whoever installed a subscriber (the app) decides
//! where they go, and without one an event costs a check.
//!
//! # Invariants
//!
//! * The text is the one the operator reads for an error (the reader's
//!   `line_text`): the object's class and the message, stream key
//!   redacted, so no secret reaches the log.
//! * Severities follow ffmpeg's tags: panic, fatal and error are errors,
//!   warning a warning, info info, verbose and debug debug, trace trace.
//!   An untagged line is a warning: it was written around ffmpeg's logger
//!   (or by a stand-in), and every such line was an error while ffmpeg
//!   logged errors only (see [`crate::logline`]), but it carries no
//!   severity to be sure of.

use crate::logline::{Level, LogLine};

/// The target of ffmpeg's lines in the log.
pub const TARGET: &str = "ac_output::ffmpeg";

/// Sends `line`, read as `text`, to the log; see the module docs.
pub fn forward(line: &LogLine, text: &str) {
    match line.level {
        Some(Level::Panic | Level::Fatal | Level::Error) => {
            tracing::error!(target: TARGET, "{text}");
        }
        Some(Level::Warning) | None => tracing::warn!(target: TARGET, "{text}"),
        Some(Level::Info) => tracing::info!(target: TARGET, "{text}"),
        Some(Level::Verbose | Level::Debug) => tracing::debug!(target: TARGET, "{text}"),
        Some(Level::Trace) => tracing::trace!(target: TARGET, "{text}"),
    }
}

#[cfg(test)]
mod tests {
    use std::cell::Cell;
    use std::fmt::Write as _;
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::sync::{Arc, Mutex, PoisonError, mpsc};
    use std::thread;
    use std::time::Duration;

    use tracing::callsite::Identifier;
    use tracing::field::{Field, Visit};
    use tracing::span::{Attributes, Id, Record};
    use tracing::subscriber::Interest;
    use tracing::{Event, Metadata, Subscriber};

    use super::*;
    use crate::transport::{Shared, Watch, stderr_reader};

    /// One captured event: its level, target and message.
    type Captured = (tracing::Level, String, String);

    /// A subscriber that keeps every event with the call site it came
    /// from, for the assertions below.
    #[derive(Default)]
    struct Capture {
        /// The events and their call sites, in order.
        events: Arc<Mutex<Vec<(Identifier, Captured)>>>,
        /// Next span id (spans are not used, but must get ids).
        spans: AtomicU64,
    }

    /// Collects an event's message.
    struct Message<'a>(&'a mut String);

    impl Visit for Message<'_> {
        fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
            if field.name() == "message" {
                let _ = write!(self.0, "{value:?}");
            }
        }
    }

    impl Subscriber for Capture {
        fn enabled(&self, _: &Metadata<'_>) -> bool {
            true
        }
        fn new_span(&self, _: &Attributes<'_>) -> Id {
            Id::from_u64(self.spans.fetch_add(1, Ordering::Relaxed) + 1)
        }
        fn record(&self, _: &Id, _: &Record<'_>) {}
        fn record_follows_from(&self, _: &Id, _: &Id) {}
        fn event(&self, event: &Event<'_>) {
            let mut text = String::new();
            event.record(&mut Message(&mut text));
            let meta = event.metadata();
            let entry = (*meta.level(), meta.target().to_owned(), text);
            self.events.lock().unwrap().push((meta.callsite(), entry));
        }
        fn enter(&self, _: &Id) {}
        fn exit(&self, _: &Id) {}
    }

    /// How many runs [`heard`] gives a closure to emit the same events
    /// twice running. Every run past the second needs another thread to
    /// register one more of the closure's call sites at the wrong moment.
    const RUNS: usize = 50;

    /// Held by a test while it listens. `tracing` keeps its list of
    /// subscribers for the whole process, and
    /// [`a_site_another_thread_is_still_registering_loses_no_event`] must
    /// be the only listener while it holds a registration open.
    static LISTENING: Mutex<()> = Mutex::new(());

    /// The events `f` emits on this thread; see [`heard`].
    fn captured(f: impl Fn()) -> Vec<Captured> {
        let _alone = LISTENING.lock().unwrap_or_else(PoisonError::into_inner);
        heard(f)
    }

    /// The events `f` emits on this thread, for a caller that holds
    /// [`LISTENING`].
    ///
    /// `tracing` caches for the whole process whether anyone listens to a
    /// call site, and the thread that reaches a site first works the
    /// answer out from its own subscriber. Another test's thread has none,
    /// so it caches "nobody" for a site this test listens to, and the
    /// site's events are dropped before any subscriber sees them.
    /// Rebuilding the cache on this thread puts every registered site
    /// right, but not a site whose registration is still under way on the
    /// other thread: that thread writes its "nobody" when it gets on,
    /// after the rebuild.
    ///
    /// So `f` runs, with a rebuild before every run but the first, until
    /// two runs in a row brought events from the same call sites in the
    /// same order. Those two are whole. A site is registered once, so
    /// another thread's answer is written to it at most once, and what is
    /// lost are the site's events between that write and this thread's
    /// next rebuild: all of them in one run. Of two runs in a row at most
    /// one lost events of a given site, and the other then has more of
    /// that site's events. `f` must emit the same events every time.
    fn heard(f: impl Fn()) -> Vec<Captured> {
        let capture = Capture::default();
        let events = capture.events.clone();
        let run = || {
            events.lock().unwrap().clear();
            f();
            std::mem::take(&mut *events.lock().unwrap())
        };
        tracing::subscriber::with_default(capture, || {
            let mut before = run();
            for _ in 1..RUNS {
                tracing::callsite::rebuild_interest_cache();
                let now = run();
                if now.iter().map(|e| &e.0).eq(before.iter().map(|e| &e.0)) {
                    return now.into_iter().map(|(_, event)| event).collect();
                }
                before = now;
            }
            panic!("the closure does not emit the same events twice running");
        })
    }

    #[test]
    fn every_stderr_line_reaches_the_log_redacted_at_its_severity() {
        let url = "rtmp://host/live/super-secret";
        let stderr = b"[info] Stream mapping:\n\
            [fifo @ 0x1] [error] Error opening rtmp://host/live/super-secret: refused\n\
            [flv @ 0x2] [warning] Failed to update header\r[tcp @ 0x3] [debug] probing\n\
            [trace] deep\n\
            fake ffmpeg failed on purpose\n\
            [fifo @ 0x1] [fatal] key super-secret rejected\n\n";
        let events = captured(|| {
            let watch = Watch {
                rtmp_url: Some(url.into()),
                ..Watch::default()
            };
            stderr_reader(&stderr[..], Arc::new(Shared::default()), watch);
        });
        use tracing::Level as L;
        let want = [
            (L::INFO, "Stream mapping:"),
            (
                L::ERROR,
                "fifo: Error opening rtmp://host/live/<redacted>: refused",
            ),
            (L::WARN, "flv: Failed to update header"),
            (L::DEBUG, "tcp: probing"),
            (L::TRACE, "deep"),
            (L::WARN, "fake ffmpeg failed on purpose"),
            (L::ERROR, "fifo: key <redacted> rejected"),
        ];
        assert_eq!(events.len(), want.len(), "{events:?}");
        for ((level, target, text), (want_level, want_text)) in events.iter().zip(want) {
            assert_eq!((*level, text.as_str()), (want_level, want_text));
            assert_eq!(target, TARGET);
        }
        assert!(events.iter().all(|(_, _, t)| !t.contains("super-secret")));
    }

    #[test]
    fn without_a_subscriber_forwarding_is_a_no_op() {
        let line = LogLine::parse("[error] nobody listens");
        forward(&line, "nobody listens");
    }

    /// The target of [`line`]'s call site, which only the test below
    /// reaches.
    const HELD: &str = "ac_output::ffmpeg::tests::held";

    /// How long the held registration waits to be let go, and the test
    /// for the other thread: far longer than either takes.
    const HELD_WAIT: Duration = Duration::from_secs(20);

    /// Emits one event through a call site of the test below's own.
    fn line() {
        tracing::error!(target: HELD, "held");
    }

    /// A subscriber that listens to nothing and keeps the registration of
    /// [`line`]'s call site waiting until it is let go: the place where
    /// the scheduler put another test's thread to sleep in the run that
    /// lost a line.
    struct Holds {
        /// Told when the registration has reached this subscriber.
        reached: mpsc::Sender<()>,
        /// Lets the registration go on.
        go: Mutex<mpsc::Receiver<()>>,
        /// Whether the registration has been held. Only the first
        /// question about the site is its registration; later ones come
        /// from other threads' rebuilds and are answered at once.
        held: AtomicBool,
    }

    impl Subscriber for Holds {
        fn register_callsite(&self, meta: &'static Metadata<'static>) -> Interest {
            if meta.target() == HELD && !self.held.swap(true, Ordering::SeqCst) {
                self.reached.send(()).unwrap();
                // Bounded, so that a test that fails cannot keep a thread
                // inside `tracing` for good.
                let _ = self.go.lock().unwrap().recv_timeout(HELD_WAIT);
            }
            Interest::never()
        }
        fn enabled(&self, _: &Metadata<'_>) -> bool {
            false
        }
        fn new_span(&self, _: &Attributes<'_>) -> Id {
            Id::from_u64(1)
        }
        fn record(&self, _: &Id, _: &Record<'_>) {}
        fn record_follows_from(&self, _: &Id, _: &Id) {}
        fn event(&self, _: &Event<'_>) {}
        fn enter(&self, _: &Id) {}
        fn exit(&self, _: &Id) {}
    }

    #[test]
    fn a_site_another_thread_is_still_registering_loses_no_event() {
        let _alone = LISTENING.lock().unwrap_or_else(PoisonError::into_inner);
        let (reached, is_held) = mpsc::channel();
        let (go, let_go) = mpsc::channel();
        // Reaches the site first, listens to nothing, and stays in the
        // middle of registering it.
        let other = thread::spawn(move || {
            let holds = Holds {
                reached,
                go: Mutex::new(let_go),
                held: AtomicBool::new(false),
            };
            tracing::subscriber::with_default(holds, line);
        });
        is_held
            .recv_timeout(HELD_WAIT)
            .expect("the other thread reaches the site");
        let other = Cell::new(Some(other));
        let runs = Cell::new(0);
        let events = heard(|| {
            line();
            runs.set(runs.get() + 1);
            if runs.get() == 2 {
                // After a rebuild and between two events of one run, the
                // other thread gets on and writes down that nobody
                // listens to the site.
                go.send(()).unwrap();
                other.take().unwrap().join().unwrap();
            }
            line();
        });
        assert_eq!(events.len(), 2, "{events:?}");
        // Whole, lacking the second event, whole, whole again.
        assert_eq!(
            runs.get(),
            4,
            "the registration was not held open: does a test listen without `LISTENING`?"
        );
    }
}
