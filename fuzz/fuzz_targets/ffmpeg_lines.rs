//! What ffmpeg prints, line by line: the log line splitter, the recording
//! and stream failure readers, the progress reader, the mux line reader,
//! frame rates and the device listing. None may panic on any line.
//!
//! The reason of a recording that the tee gave up passes the stream key's
//! filter where it quotes ffmpeg. The input's first line is taken as the
//! stream's address, so the filter meets any address with any line.
#![no_main]

use std::time::Duration;

use ac_output::logline::LogLine;
use ac_output::progress::{ProgressParser, parse_mux_line};
use ac_output::{recording, stream};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    let text = String::from_utf8_lossy(data);
    let mut progress = ProgressParser::new();
    let mut monitor = stream::StreamMonitor::new(Duration::from_secs(2), 1);
    let url = text.lines().next();
    for (i, raw) in text.lines().enumerate() {
        let line = LogLine::parse(raw);
        let _ = recording::failure(&line, 0, None);
        let _ = recording::failure(&line, 0, url);
        let _ = recording::fatal(&line);
        let _ = stream::is_stream_line(&line);
        let _ = stream::is_recording_line(&line);
        let _ = monitor.event(&line);
        let _ = monitor.feed(&line, Duration::from_millis(i as u64 * 40));
        let _ = progress.feed(raw);
        let _ = parse_mux_line(raw);
        let _ = ac_sources::FrameRate::parse(raw);
        let _ = recording::plain_reason(raw);
    }
    let _ = ac_sources::capture::devices::parse_device_list(&text);
});
