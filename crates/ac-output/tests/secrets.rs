//! The stream key against a real ffmpeg: whatever ffmpeg logs about a URL
//! of an awkward shape (user info, a slash after the key, a query), neither
//! the app's log nor the encoder's status may show one of its secrets (spec
//! M14: visible errors).
//!
//! This test has a binary of its own because it listens to the whole
//! process's log. ffmpeg's lines are forwarded by the encoder's reader
//! thread, which only a global `tracing` subscriber hears, and that
//! subscriber must be in place before the first event of the process. The
//! stream goes to a loopback port nothing listens on, so ffmpeg names the
//! URL when it opens its output and again at every refused attempt.
//!
//! It returns early (passing) with a note when ffmpeg is missing, unless
//! `AC_REQUIRE_FFMPEG` is set.

mod common;

use std::fmt::Write as _;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ac_output::{OutputConfig, StreamState};
use common::{Feed, free_port};
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Metadata, Subscriber};

/// The secrets of the URL: password, key, token and user name.
const SECRETS: [&str; 4] = ["pa55word", "KEYxyz987", "TOKabc123", "streamer"];

/// One logged event: its target and its message.
type Logged = (String, String);

/// A subscriber that keeps every event of every thread.
struct Capture {
    /// The events, in order.
    events: Arc<Mutex<Vec<Logged>>>,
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
        let entry = (event.metadata().target().to_owned(), text);
        self.events.lock().unwrap().push(entry);
    }
    fn enter(&self, _: &Id) {}
    fn exit(&self, _: &Id) {}
}

/// Asserts that `text`, found in `place`, shows none of the secrets.
fn shows_no_secret(place: &str, text: &str) {
    for secret in SECRETS {
        assert!(!text.contains(secret), "{place} shows {secret:?}: {text}");
    }
}

#[test]
fn neither_the_log_nor_the_status_shows_a_secret_of_the_url() {
    if !common::have_ffmpeg() {
        return;
    }
    let events = Arc::new(Mutex::new(Vec::new()));
    let capture = Capture {
        events: events.clone(),
        spans: AtomicU64::new(0),
    };
    tracing::subscriber::set_global_default(capture).expect("no other subscriber in this binary");

    let dir = common::scratch_dir("secrets");
    let port = free_port();
    let url = format!(
        "rtmps://streamer:pa55word@127.0.0.1:{port}/live/KEYxyz987/?token=TOKabc123&s_bl=1"
    );
    let shown = format!("rtmps://<redacted>@127.0.0.1:{port}/live/<redacted>");
    let config = OutputConfig {
        width: 320,
        height: 180,
        fps: 30,
        video_bitrate_kbps: 800,
        keyframe_seconds: 1,
        encoder: ac_output::Encoder::Libx264,
        record_path: Some(dir.join("program.mp4")),
        rtmp_url: Some(url),
        ..OutputConfig::default()
    };
    shows_no_secret("the config's Debug", &format!("{config:?}"));

    let enc = common::start(&config).unwrap();
    shows_no_secret("the encoder's Debug", &format!("{enc:?}"));
    let mut feed = Feed::new(&enc);
    // ffmpeg opens the stream at its header and again at the first packet,
    // refused at once both times; the limit only bounds a broken run.
    let stats = feed
        .until(Duration::from_secs(10), |s| {
            matches!(
                s.stream.map(|h| h.state),
                Some(StreamState::Reconnecting { attempt }) if attempt >= 2
            ) && s.last_error.is_some()
        })
        .unwrap_or_else(|| panic!("the stream never failed twice: {:?}", enc.stats()));
    let error = stats.last_error.clone().unwrap();
    assert!(error.contains(&shown), "{error}");
    shows_no_secret("the status", &format!("{stats:?}"));
    let stats = enc.finish().unwrap();
    shows_no_secret("the final status", &format!("{stats:?}"));

    let events = events.lock().unwrap();
    let ffmpeg: Vec<&Logged> = events
        .iter()
        .filter(|(target, _)| target == "ac_output::ffmpeg")
        .collect();
    // ffmpeg named the URL when it opened its output (whole, in the tee's
    // quoting) and at each refused attempt; the log has both, made safe.
    let opened = ffmpeg
        .iter()
        .filter(|(_, text)| text.contains("Output #0, tee") && text.contains(&shown))
        .count();
    let refused = ffmpeg
        .iter()
        .filter(|(_, text)| text.contains(&format!("Error opening {shown}")))
        .count();
    assert_eq!(opened, 1, "{ffmpeg:?}");
    assert!(refused >= 2, "{ffmpeg:?}");
    // Where the stream goes stays readable in what ffmpeg says besides.
    let host = format!("Cannot open connection tls://127.0.0.1:{port}");
    assert!(
        ffmpeg.iter().any(|(_, text)| text.contains(&host)),
        "{ffmpeg:?}"
    );
    for (target, text) in events.iter() {
        shows_no_secret(target, text);
    }
    drop(events);
    let _ = std::fs::remove_dir_all(dir);
}
