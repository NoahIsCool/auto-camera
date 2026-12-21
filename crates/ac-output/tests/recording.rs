//! A recording that fails in the middle of a show, with real ffmpeg (spec
//! M11, and M14: visible errors).
//!
//! The disk "fills up" through a file size limit: the tests run ffmpeg
//! through a wrapper script that lowers the limit (`ulimit -f`) and
//! ignores the signal that comes with it, so that a write past the limit
//! fails with `File too large`, the error of a file that reached the
//! largest size its file system allows (4 GB on a FAT32 drive, an hour and
//! a half of a 6 Mbit/s program). ffmpeg treats it like any failed write,
//! a full disk included. The picture is noise, which does not compress, so
//! the encoder produces its bitrate and the limit is reached in about a
//! second; the first quarter megabyte is written before that, as in a real
//! recording that fails late.
//!
//! Beside a stream the recording must be given up, loudly, while the
//! stream goes on to a loopback receiver (the shared helpers' `Receiver`);
//! alone, its failure must still end the encode. Unix only, because the
//! wrapper is a `/bin/sh` script; every test returns early (passing) with
//! a note when ffmpeg is missing, unless `AC_REQUIRE_FFMPEG` is set.

#![cfg(unix)]

mod common;

use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::thread;
use std::time::{Duration, Instant};

use ac_output::{Encoder, OutputConfig, OutputError, StreamState};
use common::{Feed, Receiver, free_port};

/// Stream key in the URLs; it must never show in an error.
const KEY: &str = "test-stream-key";

/// Largest file the wrapped ffmpeg may write, in the 512-byte blocks of
/// `ulimit -f`: half a megabyte.
const LIMIT_BLOCKS: u64 = 1000;

/// Longest wait for something ffmpeg does by itself.
const LIMIT: Duration = Duration::from_secs(20);

/// Writes a wrapper around the ffmpeg on the `PATH` whose files cannot
/// grow past [`LIMIT_BLOCKS`], and returns its path.
fn limited_ffmpeg(dir: &Path) -> PathBuf {
    let script = dir.join("ffmpeg");
    let body = format!("#!/bin/sh\ntrap '' XFSZ\nulimit -f {LIMIT_BLOCKS}\nexec ffmpeg \"$@\"\n");
    std::fs::write(&script, body).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    script
}

/// A 30 fps program at a bitrate that reaches the limit in about a second,
/// encoded by the wrapped ffmpeg and recorded to `path`.
fn config(dir: &Path, path: PathBuf) -> OutputConfig {
    OutputConfig {
        ffmpeg: limited_ffmpeg(dir),
        width: 320,
        height: 180,
        fps: 30,
        video_bitrate_kbps: 4000,
        keyframe_seconds: 1,
        encoder: Encoder::Libx264,
        record_path: Some(path),
        ..OutputConfig::default()
    }
}

#[test]
fn a_recording_that_fails_beside_a_stream_is_given_up_and_the_stream_goes_on() {
    if !common::have_ffmpeg() {
        return;
    }
    let dir = common::scratch_dir("recording-fails");
    let path = dir.join("program.mp4");
    let url = format!("rtmp://127.0.0.1:{}/live/{KEY}", free_port());
    let log = dir.join("receiver.log");
    let mut receiver = Receiver::start(&url, &log);
    // Let the receiver listen before the first connection attempt.
    thread::sleep(Duration::from_millis(500));
    let enc = common::start(&OutputConfig {
        rtmp_url: Some(url),
        ..config(&dir, path.clone())
    })
    .unwrap();
    assert_eq!(enc.recording_failure(), None);
    let mut feed = Feed::of(&enc, common::noise);

    let failed = feed
        .until(LIMIT, |_| enc.recording_failure().is_some())
        .unwrap_or_else(|| panic!("the recording never failed: {:?}", enc.stats()));
    assert_eq!(
        enc.recording_failure().as_deref(),
        Some("the file reached the largest size this disk allows")
    );
    assert!(failed.ffmpeg_alive, "{failed:?}");
    let err = failed.last_error.clone().expect("ffmpeg said so");
    assert!(
        err.starts_with("tee: Slave muxer #0 failed: File too large"),
        "{err}"
    );
    assert!(!err.contains(KEY), "key leaked: {err}");

    // The stream is none the worse: it connects (or already has) and the
    // receiver keeps getting it.
    let up = feed
        .until(LIMIT, |s| {
            s.stream.is_some_and(|h| h.state == StreamState::Connected)
        })
        .unwrap_or_else(|| {
            panic!(
                "the stream did not go on: {:?}; receiver: {:?}",
                enc.stats(),
                std::fs::read_to_string(&log)
            )
        });
    let health = up.stream.unwrap();
    assert_eq!((health.outages, health.stalled), (0, false), "{up:?}");
    feed.run(Duration::from_secs(1));
    let later = enc.stats();
    assert!(later.ffmpeg_alive, "{later:?}");
    assert_eq!(later.stream.unwrap().state, StreamState::Connected);
    assert!(
        later.stream.unwrap().bitrate_kbps.is_none_or(|k| k > 0.0),
        "nothing reaches the receiver: {later:?}"
    );
    assert!(later.progress.frame > failed.progress.frame, "{later:?}");
    assert!(receiver.is_running(), "the receiver lost the stream");
    assert!(enc.recording_failure().is_some(), "the loss is final");

    // ffmpeg ends cleanly: the stream was its one destination left.
    let done = enc.finish().unwrap();
    assert_eq!(done.frames_dropped, 0, "{done:?}");
    // What was written before the failure is still there.
    let written = std::fs::metadata(&path).unwrap().len();
    assert!(
        written > 0 && written <= LIMIT_BLOCKS * 512,
        "{written} bytes"
    );
    drop(receiver);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_recording_that_fails_alone_ends_the_encode() {
    if !common::have_ffmpeg() {
        return;
    }
    let dir = common::scratch_dir("recording-fails-alone");
    let path = dir.join("program.mp4");
    let enc = common::start(&config(&dir, path.clone())).unwrap();
    let mut feed = Feed::of(&enc, common::noise);
    let deadline = Instant::now() + LIMIT;
    // ffmpeg exits by itself; a frame it no longer takes says so too.
    while enc.stats().ffmpeg_alive && feed.push().is_ok() {
        assert!(
            Instant::now() < deadline,
            "ffmpeg went on without its only destination: {:?}",
            enc.stats()
        );
    }
    while enc.stats().ffmpeg_alive {
        assert!(Instant::now() < deadline, "ffmpeg never exited");
        thread::sleep(Duration::from_millis(10));
    }
    // Nothing went on, so nothing was "given up": the encode failed.
    assert_eq!(enc.recording_failure(), None);
    let err = enc.finish().unwrap_err();
    assert!(
        matches!(
            &err,
            OutputError::Failed {
                last_error: Some(_),
                ..
            }
        ),
        "{err:?}"
    );
    let written = std::fs::metadata(&path).unwrap().len();
    assert!(
        written > 0 && written <= LIMIT_BLOCKS * 512,
        "{written} bytes"
    );
    std::fs::remove_dir_all(dir).unwrap();
}
