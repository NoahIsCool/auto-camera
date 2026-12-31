//! The two reader threads: stdout carries `-progress` reports and mux
//! statistics, stderr carries ffmpeg's log.
//!
//! The progress reader owns the progress parser and the bitrate window and
//! publishes a report (with the muxed bitrate beside it) at every block
//! terminator, twice a second. For a recording it then wakes the size
//! reader, which works out the recording's bitrate on a thread of its own:
//! the progress reader never touches the recording's drive, so a drive
//! that does not answer cannot keep it from reading (`recording_size`
//! module). The stderr reader owns the stream monitor:
//! it parses every line ([`LogLine`]), sends it to the app's log
//! (`forward` module), records the errors (redacted, and
//! marked as the stream's when an object of the stream logged them), feeds
//! the monitor with the media time of the newest progress report and
//! publishes a copy after each event. A reconnection clears the stream's
//! error. It also watches for the tee giving the recording up beside a
//! stream ([`crate::recording`]) and keeps the reason. In an encode that
//! only records, the reason the recording cannot be written becomes the
//! error and stays it: ffmpeg is on its way out, and what it logs after
//! the reason (`Error muxing a packet`) only tells of that. When stderr
//! ends, ffmpeg has exited and every line it wrote has been recorded,
//! and the reader says so to the error record
//! ([`Shared::error_output_ended`]). Neither holds a lock across a read,
//! and neither reads anything but its pipe.

use std::io::{BufRead, BufReader, Read};
use std::sync::Arc;
use std::sync::atomic::Ordering;

use super::forward::forward;
use super::{Shared, Wake, lock};
use crate::config::redact;
use crate::logline::LogLine;
use crate::progress::{BitrateWindow, ProgressParser, STREAM_BITRATE_WINDOW, parse_mux_line};
use crate::recording;
use crate::stream::{StreamEvent, StreamMonitor, is_stream_line};

/// Calls `f` with each line of `input` (lossily decoded) until end of file.
fn for_each_line(input: impl Read, mut f: impl FnMut(&str)) {
    let mut reader = BufReader::new(input);
    let mut line = Vec::new();
    loop {
        line.clear();
        match reader.read_until(b'\n', &mut line) {
            Ok(0) | Err(_) => return,
            Ok(_) => f(&String::from_utf8_lossy(&line)),
        }
    }
}

/// Parses ffmpeg's `-progress` stream from stdout into [`Shared::progress`],
/// and its mux statistics into [`Shared::muxed_kbps`].
///
/// When ffmpeg reports no bitrate (the tee case) and a recording exists,
/// each report with a media time wakes the size reader through `size`,
/// after the report is published: the recording's average so far is then
/// worked out on that thread and joins the report in [`Shared::progress`].
/// This thread does not wait for it. Returning drops `size`, which ends
/// the size reader.
pub fn progress_reader(stdout: impl Read, shared: Arc<Shared>, size: Option<Wake>) {
    let mut parser = ProgressParser::new();
    let mut window = BitrateWindow::new(STREAM_BITRATE_WINDOW);
    for_each_line(stdout, |line| {
        if let Some((time, bytes)) = parse_mux_line(line) {
            window.push(time, bytes);
        } else if let Some(report) = parser.feed(line) {
            let unmeasured = report.bitrate_kbps.is_none() && report.out_time.is_some();
            *lock(&shared.muxed_kbps) = window.kbps();
            *lock(&shared.progress) = report;
            if unmeasured && let Some(size) = &size {
                size.wake();
            }
        }
    });
    shared.stdout_closed.store(true, Ordering::SeqCst);
}

/// A line as the operator and the log read it: `context: message`,
/// without the object's address and the level tag, stream key redacted.
fn line_text(line: &LogLine, rtmp_url: Option<&str>) -> String {
    let text = match line.context {
        Some(context) => format!("{context}: {}", line.message),
        None => line.message.to_owned(),
    };
    redact(&text, rtmp_url)
}

/// What the stderr reader watches the log for, besides errors.
#[derive(Debug, Clone, Default)]
pub struct Watch {
    /// The stream's URL, whose key is kept out of every line.
    pub rtmp_url: Option<String>,
    /// The stream's monitor, when the encode streams.
    pub monitor: Option<StreamMonitor>,
    /// The recording's tee slave, when the tee goes on without it
    /// ([`isolated_recording_slave`](crate::args::isolated_recording_slave)).
    pub recording_slave: Option<usize>,
    /// The recording is the encode's only destination, so ffmpeg ends
    /// when it cannot be written ([`recording::fatal`]).
    pub recording_alone: bool,
}

/// Sends every line of stderr to the log, records the error lines, and
/// watches every line for what `watch` names: the stream's monitor runs
/// over it, the tee giving the recording up is kept with its reason, and
/// the reason a recording that is the only destination cannot be written
/// is the error from then on; see the module docs. The end of stderr is
/// ffmpeg's exit, and the end of what it had to say.
pub fn stderr_reader(stderr: impl Read, shared: Arc<Shared>, watch: Watch) {
    let Watch {
        rtmp_url,
        mut monitor,
        recording_slave,
        recording_alone,
    } = watch;
    // Why the only destination cannot be written, once ffmpeg has said so.
    let mut cause: Option<String> = None;
    for_each_line(stderr, |line| {
        for piece in line.split('\r').map(str::trim).filter(|p| !p.is_empty()) {
            let parsed = LogLine::parse(piece);
            let text = line_text(&parsed, rtmp_url.as_deref());
            forward(&parsed, &text);
            if parsed.is_error() {
                if recording_alone && cause.is_none() {
                    cause = recording::fatal(&parsed);
                }
                match &cause {
                    Some(cause) => shared.record_cause(cause),
                    None if is_stream_line(&parsed) => shared.record_stream_error(&text),
                    None => shared.record_error(&text),
                }
            }
            if let Some(slave) = recording_slave
                && let Some(why) = recording::failure(&parsed, slave, rtmp_url.as_deref())
            {
                shared.record_recording_failure(why);
            }
            let Some(monitor) = &mut monitor else {
                continue;
            };
            let now = lock(&shared.progress).out_time.unwrap_or_default();
            if let Some(event) = monitor.feed(&parsed, now) {
                if event == StreamEvent::Reconnected {
                    shared.clear_stream_error();
                }
                shared.publish_stream(*monitor);
            }
        }
    });
    shared.error_output_ended();
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::stream::StreamState;
    use std::time::Duration;

    #[test]
    fn progress_reports_and_mux_statistics_are_published() {
        let shared = Arc::new(Shared::default());
        let stdout = b"frame=5\nfps=30\nout_time_us=166666\nprogress=continue\n\
                       mux 0 0 1000\nmux 0 0.25 1000\nmux 1 0.5 500\n\
                       frame=15\nprogress=end\n";
        progress_reader(&stdout[..], shared.clone(), None);
        let p = shared.progress();
        assert_eq!(p.frame, 15);
        assert!(p.ended);
        assert_eq!(p.bitrate_kbps, None);
        // 2500 bytes over half a second of media.
        assert_eq!(shared.muxed_kbps(), Some(40.0));
        assert!(shared.stdout_closed.load(Ordering::SeqCst));

        // Without mux statistics there is no muxed bitrate.
        let shared = Arc::new(Shared::default());
        progress_reader(&b"frame=1\nprogress=end\n"[..], shared.clone(), None);
        assert_eq!(shared.muxed_kbps(), None);
    }

    #[test]
    fn errors_are_kept_redacted_and_without_tags() {
        let shared = Arc::new(Shared::default());
        let url = "rtmp://host/live/super-secret";
        let stderr = b"first\r\n\
            [fifo @ 0x55629163f840] [error] Error opening rtmp://host/live/super-secret: refused\n\
            [fifo @ 0x55629163f840] [info] Recovery failed: refused\n\
            [flv @ 0x556291640380] [warning] Failed to update header with correct duration.\n\n";
        let watch = Watch {
            rtmp_url: Some(url.into()),
            ..Watch::default()
        };
        stderr_reader(&stderr[..], shared.clone(), watch);
        // Info and warning lines are not errors.
        assert_eq!(
            shared.last_error().as_deref(),
            Some("fifo: Error opening rtmp://host/live/<redacted>: refused")
        );
        assert_eq!(shared.stream(), None, "no monitor without a stream");

        let shared = Arc::new(Shared::default());
        stderr_reader(
            &b"fake ffmpeg failed on purpose\n"[..],
            shared.clone(),
            Watch::default(),
        );
        assert_eq!(
            shared.last_error().as_deref(),
            Some("fake ffmpeg failed on purpose")
        );
    }

    /// What ffmpeg 9.1 ends on, with the encoder's log settings, when a
    /// queue length stands before an input.
    const REFUSAL: &str = "[error] Option thread_queue_size (set the maximum number of queued \
        packets per stream on the muxer) cannot be applied to input url pipe:0 -- you are \
        trying to apply an input option to an output file or vice versa. Move this option \
        before the file it belongs to.\n\
        [error] Error parsing options for input file pipe:0.\n\
        [fatal] Error opening input files: Invalid argument\n";

    #[test]
    fn what_ffmpeg_ends_on_is_kept_whole_with_the_cause_first() {
        let shared = Arc::new(Shared::default());
        assert!(!lock(&shared.error_log).has_ended() && !shared.errors().2);
        stderr_reader(REFUSAL.as_bytes(), shared.clone(), Watch::default());
        let (newest, burst, _) = shared.errors();
        // The newest line alone does not say why.
        assert_eq!(
            newest.as_deref(),
            Some("Error opening input files: Invalid argument")
        );
        assert_eq!(burst.len(), 3, "{burst:?}");
        assert!(burst[0].starts_with("Option thread_queue_size (set the maximum number"));
        assert!(burst[0].ends_with("Move this option before the file it belongs to."));
        assert_eq!(burst[1], "Error parsing options for input file pipe:0.");
        assert_eq!(burst[2], "Error opening input files: Invalid argument");
        // The end of stderr is ffmpeg's exit and the end of what it had
        // to say, and the record is told both.
        assert!(lock(&shared.error_log).has_ended());
        assert!(shared.errors().2);
    }

    #[test]
    fn no_line_of_what_ffmpeg_ended_on_shows_the_stream_key() {
        let shared = Arc::new(Shared::default());
        let stderr = b"[rtmp @ 0x1] [error] Cannot open rtmp://host/live/super-secret\n\
            [info] rtmp://host/live/super-secret is not an error\n\
            [fifo @ 0x2] [error] Error opening rtmp://host/live/super-secret: refused\n\
            [tee @ 0x3] [warning] nor is rtmp://host/live/super-secret here\n\
            [tee @ 0x3] [error] Slave rtmp://host/live/super-secret failed\n\
            [out#0/tee @ 0x4] [fatal] Nothing written to rtmp://host/live/super-secret\n";
        let watch = Watch {
            rtmp_url: Some("rtmp://host/live/super-secret".into()),
            ..Watch::default()
        };
        stderr_reader(&stderr[..], shared.clone(), watch.clone());
        // The lines that were not the stream's are what ffmpeg ended on.
        assert_eq!(
            shared.errors().1,
            [
                "tee: Slave rtmp://host/live/<redacted> failed",
                "out#0/tee: Nothing written to rtmp://host/live/<redacted>",
            ]
        );
        // And the stream's are, when there are no others.
        let shared = Arc::new(Shared::default());
        let stderr = b"[rtmp @ 0x1] [error] Cannot open rtmp://host/live/super-secret\n\
            [fifo @ 0x2] [error] Error opening rtmp://host/live/super-secret: refused\n";
        stderr_reader(&stderr[..], shared.clone(), watch);
        assert_eq!(
            shared.errors().1,
            [
                "rtmp: Cannot open rtmp://host/live/<redacted>",
                "fifo: Error opening rtmp://host/live/<redacted>: refused",
            ]
        );
    }

    #[test]
    fn the_monitor_follows_the_log_and_a_reconnection_clears_the_error() {
        let shared = Arc::new(Shared::default());
        shared.record_error("aac: an older error");
        let monitor = StreamMonitor::new(Duration::from_secs(3), 1);
        let stderr = b"[tcp @ 0x1] [error] Connection to tcp://h:1935 failed: refused\n\
            [fifo @ 0x2] [error] Error opening rtmp://h/app/key-1234: refused\n\
            [fifo @ 0x2] [info] Recovery failed: refused\n";
        let watching = |monitor| Watch {
            monitor: Some(monitor),
            ..Watch::default()
        };
        stderr_reader(&stderr[..], shared.clone(), watching(monitor));
        let health = shared.stream().unwrap().health(None, true, None);
        assert_eq!(health.state, StreamState::Reconnecting { attempt: 2 });
        assert!(
            shared
                .last_error()
                .unwrap()
                .starts_with("fifo: Error opening")
        );

        let monitor = shared.stream().unwrap();
        let stderr = b"[fifo @ 0x2] [info] Recovery successful\n";
        stderr_reader(&stderr[..], shared.clone(), watching(monitor));
        let health = shared.stream().unwrap().health(None, true, None);
        assert_eq!(health.state, StreamState::Connected);
        assert_eq!((health.outages, health.reconnects), (1, 1));
        // The outage's lines are no part of what ffmpeg would end on.
        let (newest, burst, _) = shared.errors();
        assert_eq!(newest.as_deref(), Some("aac: an older error"));
        assert_eq!(burst, ["aac: an older error"]);
    }

    #[test]
    fn a_recording_given_up_beside_a_stream_is_kept_with_its_first_reason() {
        let stderr = b"[tee @ 0x1] [error] Slave muxer #0 failed: No space left on device, \
            continuing with 1/2 slaves.\n\
            [fifo @ 0x2] [info] Recovery successful\n\
            [tee @ 0x1] [error] Slave muxer #0 failed: Input/output error, continuing with 1/2 slaves.\n";
        let shared = Arc::new(Shared::default());
        let monitor = StreamMonitor::new(Duration::from_secs(3), 1);
        let watch = Watch {
            monitor: Some(monitor),
            recording_slave: Some(0),
            ..Watch::default()
        };
        stderr_reader(&stderr[..], shared.clone(), watch);
        assert_eq!(
            shared.recording_failure().as_deref(),
            Some("the disk is full")
        );
        // The stream is not the recording: it goes on, and its
        // reconnection does not clear the recording's fate.
        let health = shared.stream().unwrap().health(None, true, None);
        assert_eq!(health.state, StreamState::Connected);
        assert!(shared.last_error().unwrap().starts_with("tee: Slave muxer"));

        // An encode that only records has no slave to go on without: the
        // same line is only an error (ffmpeg exits right after it).
        let shared = Arc::new(Shared::default());
        stderr_reader(&stderr[..], shared.clone(), Watch::default());
        assert_eq!(shared.recording_failure(), None);
        assert!(shared.last_error().is_some());
    }

    #[test]
    fn the_reason_a_recording_alone_cannot_be_written_stays_the_error() {
        let alone = || Watch {
            recording_alone: true,
            ..Watch::default()
        };
        // As ffmpeg 6.1 ends when a write fails in the middle of a
        // recording, with the two lines ffmpeg 7.1 adds.
        let late = b"[libx264 @ 0x1] [error] an older error\n\
            [tee @ 0x2] [error] All tee outputs failed.\n\
            [vost#0:0/libx264 @ 0x3] [error] Error submitting a packet to the muxer: \
            No space left on device\n\
            [out#0/tee @ 0x4] [error] Error muxing a packet\n\
            [out#0/tee @ 0x4] [error] Task finished with error code: -28 (No space left on device)\n\
            [out#0/tee @ 0x4] [error] Terminating thread with return code -28 (No space left on device)\n\
            [info] Conversion failed!\n";
        let shared = Arc::new(Shared::default());
        stderr_reader(&late[..], shared.clone(), alone());
        assert_eq!(
            shared.last_error().as_deref(),
            Some("the recording could not be written: the disk is full")
        );
        // It alone is what ffmpeg ended on: not the line before it, and
        // not the lines ffmpeg wrote after it.
        assert_eq!(
            shared.errors().1,
            ["the recording could not be written: the disk is full"]
        );
        // Nothing went on without it, so nothing was "given up".
        assert_eq!(shared.recording_failure(), None);

        // As it ends when the header cannot be written; the first reason
        // stays.
        let early = b"[tee @ 0x2] [error] Slave '[f=mp4]file:/rec/a.mp4': error writing header: \
            Read-only file system\n\
            [tee @ 0x2] [error] All tee outputs failed.\n\
            [out#0/tee @ 0x4] [error] Could not write header (incorrect codec parameters ?): \
            Read-only file system\n\
            [vost#0:0/libx264 @ 0x3] [error] Error submitting a packet to the muxer: \
            Input/output error\n\
            [out#0/tee @ 0x4] [error] Nothing was written into output file, because at least \
            one of its streams received no packets.\n";
        let shared = Arc::new(Shared::default());
        stderr_reader(&early[..], shared.clone(), alone());
        assert_eq!(
            shared.last_error().as_deref(),
            Some("the recording could not be written: the disk is read-only")
        );

        // Until ffmpeg names a reason, the newest error line is the error.
        let shared = Arc::new(Shared::default());
        stderr_reader(
            &b"[libx264 @ 0x1] [error] an older error\n[tee @ 0x2] [error] All tee outputs failed.\n"[..],
            shared.clone(),
            alone(),
        );
        assert_eq!(
            shared.last_error().as_deref(),
            Some("tee: All tee outputs failed.")
        );
        assert_eq!(
            shared.errors().1,
            ["libx264: an older error", "tee: All tee outputs failed."]
        );

        // With a stream the muxer's refusal is not known to be the
        // recording's: the lines stay what they are.
        let shared = Arc::new(Shared::default());
        stderr_reader(&late[..], shared.clone(), Watch::default());
        let last = "out#0/tee: Terminating thread with return code -28 (No space left on device)";
        assert_eq!(shared.last_error().as_deref(), Some(last));
        assert_eq!(
            shared.errors().1,
            [
                "libx264: an older error",
                "tee: All tee outputs failed.",
                "…",
                last
            ]
        );
    }
}
