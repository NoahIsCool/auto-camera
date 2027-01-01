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
//! The limit is given in bytes and turned into the shell's own blocks,
//! whose size is measured ([`ulimit_block`]): shells do not agree on it,
//! and a test that took one shell's block for granted allowed a file
//! twice the size on the other.
//!
//! Beside a stream the recording must be given up, loudly, while the
//! stream goes on to a loopback receiver (the shared helpers' `Receiver`);
//! alone, its failure must still end the encode, with the reason in the
//! operator's words as the error, whether the failure comes late or (with
//! a limit of nothing) at the file's header.
//!
//! The end of a recording is written at the finish: the fragment ffmpeg
//! was at, and the index after it. A show shorter than one fragment, in a
//! file with room for its header and no more, fails exactly there, and
//! what ffmpeg makes of that depends on its version. ffmpeg 6.1 exits
//! well without a word, alone and beside a stream (7.1 has the same
//! code); 9.1 gives the tee's notice beside a stream and still exits
//! well, and alone it exits badly with a notice of its own. Whichever
//! ffmpeg runs, the encode must not be reported as one whose recording is
//! whole: the final statistics say how the recording ended, read from the
//! file where ffmpeg said nothing
//! ([`EncoderStats::recording_end`](ac_output::EncoderStats)), or the
//! finish fails with the reason.
//!
//! A drive that stalls is another wrapper's doing: it turns the file the
//! encoder took for the recording into a named pipe, and the test is the
//! drive at its far end, which takes what ffmpeg writes or, for a while,
//! nothing. Beside a stream that must cost neither the stream nor the
//! recording a frame.
//!
//! What a failure or a stall costs is counted from a moment at which
//! ffmpeg had started, not from the encoder's start (the shared helpers'
//! "What an encode may drop, and from when"). Beside 16 busy loops on 4
//! cores ffmpeg started too late for the encoder's queue in six runs of
//! six of the stall's test (2 to 7 frames were dropped), and in none of
//! them was a frame dropped later, the stall included; a hosted macOS
//! runner dropped two frames of 140 that way in the test whose file fails
//! at its header, as those loops drop one in most runs of it.
//!
//! So each claim is exact where it applies
//! ([`dropped_unasked`](common::dropped_unasked)): the stall's from the
//! moment the drive stalls; a late failure's from ffmpeg's first report
//! of a frame of its own ([`Feed::until_started`]: within 0.8 s of the
//! show's start beside those loops, where the file reaches its limit
//! after 1.1 s, so the failure is within the claim); and that of a
//! failure at the file's header from the failure, which is ffmpeg's
//! first write. The whole encode's claim is that every frame pushed
//! reached ffmpeg, as itself or as the repeat that stood in for it
//! ([`assert_kept_up`](common::assert_kept_up)).
//!
//! Unix only, because the wrappers are `/bin/sh` scripts; every test
//! returns early (passing) with a note when ffmpeg is missing, unless
//! `AC_REQUIRE_FFMPEG` is set.

#![cfg(unix)]

mod common;

use std::fs::File;
use std::io::Read;
use std::os::unix::fs::{FileTypeExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use ac_output::recording_end::end_of;
use ac_output::{Encoder, OutputConfig, OutputError, RecordingEnd, StreamState};
use ac_proc::Guarded;
use common::{Feed, Receiver, assert_kept_up, dropped_unasked, free_port};

/// Stream key in the URLs; it must never show in an error.
const KEY: &str = "test-stream-key";

/// Largest file the wrapped ffmpeg may write, in bytes: half a megabyte,
/// and a whole number of blocks at either block size ([`ulimit_block`]).
const LIMIT_BYTES: u64 = 512_000;

/// Longest wait for something ffmpeg does by itself.
const LIMIT: Duration = Duration::from_secs(20);

/// The size in bytes of one block of `ulimit -f` in this machine's
/// `/bin/sh`, measured in `dir`.
///
/// POSIX counts the limit in 512-byte blocks, and so does dash, the `sh`
/// of Debian and Ubuntu. bash counts 1024-byte blocks unless it is a
/// recent one in POSIX mode, and the `sh` of macOS is an old bash: there
/// the same number allows a file twice the size. So the block is measured
/// instead of assumed. A shell limited to one block writes more than any
/// shell's block holds, a byte at a time, so that the file ends at the
/// limit whether the system cuts the write that crosses it short or
/// refuses it whole; what reached the file is one block.
fn ulimit_block(dir: &Path) -> u64 {
    let probe = dir.join("ulimit-block");
    let script = "trap '' XFSZ\nulimit -f 1\ndd if=/dev/zero of=\"$0\" bs=1 count=4096";
    let status = Command::new("/bin/sh")
        .args(["-c", script])
        .arg(&probe)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .finish()
        .unwrap();
    let block = std::fs::metadata(&probe).unwrap().len();
    std::fs::remove_file(&probe).unwrap();
    assert!(
        matches!(block, 512 | 1024),
        "`ulimit -f 1` let a file grow to {block} bytes ({status})"
    );
    block
}

/// Writes a wrapper around the ffmpeg on the `PATH` whose files cannot
/// grow past `bytes` bytes (a whole number of blocks at either block
/// size, see [`ulimit_block`]), and returns its path.
fn limited_ffmpeg(dir: &Path, bytes: u64) -> PathBuf {
    let block = ulimit_block(dir);
    assert_eq!(bytes % block, 0, "{bytes} bytes in blocks of {block}");
    let blocks = bytes / block;
    let script = dir.join("ffmpeg");
    let body = format!("#!/bin/sh\ntrap '' XFSZ\nulimit -f {blocks}\nexec ffmpeg \"$@\"\n");
    std::fs::write(&script, body).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    script
}

/// A 30 fps program at a bitrate that reaches [`LIMIT_BYTES`] in about a
/// second, recorded to `path` by an ffmpeg whose files cannot grow past
/// `bytes` bytes.
fn config(dir: &Path, path: PathBuf, bytes: u64) -> OutputConfig {
    OutputConfig {
        ffmpeg: limited_ffmpeg(dir, bytes),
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
        ..config(&dir, path.clone(), LIMIT_BYTES)
    })
    .unwrap();
    assert_eq!(enc.recording_failure(), None);
    let mut feed = Feed::of(&enc, common::noise);
    // The counters once ffmpeg has started: what was dropped until now
    // was dropped while it did (see the module docs). The file reaches
    // its limit after that, so the failure is within the claim made at
    // the end.
    let begun = feed.until_started();
    let late_before = feed.late;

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

    // ffmpeg ends cleanly: the stream was its one destination left. It
    // took every frame as it came, through the failure and after it.
    let (frames, late_since) = (feed.frames, feed.late - late_before);
    let done = enc.finish().unwrap();
    assert_kept_up(&begun, &done, frames, late_since);
    // What was written before the failure is still there, and the
    // finish says that the file ends at the failure.
    let written = std::fs::metadata(&path).unwrap().len();
    assert!(written > 0 && written <= LIMIT_BYTES, "{written} bytes");
    let why = "the file reached the largest size this disk allows".to_owned();
    assert_eq!(
        done.recording_end,
        Some(RecordingEnd::GivenUp(why)),
        "{done:?}"
    );
    drop(receiver);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_recording_that_cannot_start_beside_a_stream_is_given_up_and_leaves_no_file() {
    if !common::have_ffmpeg() {
        return;
    }
    let dir = common::scratch_dir("recording-fails-at-once-streaming");
    let path = dir.join("program.mp4");
    let url = format!("rtmp://127.0.0.1:{}/live/{KEY}", free_port());
    let log = dir.join("receiver.log");
    let mut receiver = Receiver::start(&url, &log);
    // Let the receiver listen before the first connection attempt.
    thread::sleep(Duration::from_millis(500));
    // Not a byte may be written, as on a disk that is full when the show
    // starts: the file's header fails, on the recording's own thread.
    let enc = common::start(&OutputConfig {
        rtmp_url: Some(url),
        ..config(&dir, path.clone(), 0)
    })
    .unwrap();
    let mut feed = Feed::of(&enc, common::noise);
    // The counters as the recording is given up. The header was ffmpeg's
    // first write, so ffmpeg has started, and what was dropped until now
    // was dropped while it did (see the module docs).
    let failed = feed
        .until(LIMIT, |_| enc.recording_failure().is_some())
        .unwrap_or_else(|| panic!("the recording never failed: {:?}", enc.stats()));
    let late_before = feed.late;
    assert_eq!(
        enc.recording_failure().as_deref(),
        Some("the file reached the largest size this disk allows")
    );
    // The stream is the recording's failure none the worse.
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
    assert!(up.ffmpeg_alive, "{up:?}");
    feed.run(Duration::from_secs(1));
    assert!(receiver.is_running(), "the receiver lost the stream");
    // ffmpeg took every frame as it came from the failure on.
    let (frames, late_since) = (feed.frames, feed.late - late_before);
    let done = enc.finish().unwrap();
    assert_kept_up(&failed, &done, frames, late_since);
    // The empty file that took the name is not left behind, and the
    // finish says so: nobody is sent to look for it.
    assert!(!path.exists(), "{:?}", std::fs::metadata(&path));
    let never = "the file reached the largest size this disk allows".to_owned();
    assert_eq!(
        done.recording_end,
        Some(RecordingEnd::NeverBegun(never)),
        "{done:?}"
    );
    drop(receiver);
    std::fs::remove_dir_all(dir).unwrap();
}

/// Largest file of the encode whose recording fails at its end: room
/// for the file's header, which is under two thousand bytes, and not for
/// a fragment of the show. A whole number of blocks at either block size
/// ([`ulimit_block`]).
const HEADER_ROOM_BYTES: u64 = 16_384;

/// Frames of the show whose recording fails at its end: fewer than a
/// keyframe interval ([`config`]: 30 frames), so that the show is one
/// fragment, which ffmpeg writes when it is told to finish.
const SHORT_SHOW_FRAMES: u32 = 20;

/// Starts an encode whose recording has room for its header and no
/// more, beside a stream nobody takes when `streams`, and pushes a show
/// shorter than one fragment: its only writes come at the finish, and
/// they fail. Returns the encoder, the scratch folder and the file.
fn short_show_without_room(dir: &Path, streams: bool) -> (ac_output::ProgramEncoder, PathBuf) {
    let path = dir.join("program.mp4");
    // Nothing listens there. The stream is a destination of ffmpeg's all
    // the same, so the recording's failure does not end the encode.
    let url = format!("rtmp://127.0.0.1:{}/live/{KEY}", free_port());
    let enc = common::start(&OutputConfig {
        rtmp_url: streams.then_some(url),
        ..config(dir, path.clone(), HEADER_ROOM_BYTES)
    })
    .unwrap();
    for i in 0..SHORT_SHOW_FRAMES {
        enc.push_video(&common::noise(320, 180, i)).unwrap();
        thread::sleep(Duration::from_millis(33));
    }
    // Nothing of the show has been written yet, so nothing has failed.
    assert_eq!(enc.recording_failure(), None, "{:?}", enc.stats());
    assert!(enc.stats().ffmpeg_alive, "{:?}", enc.stats());
    (enc, path)
}

/// Asserts that the file of [`short_show_without_room`] has its header
/// and what fitted of the show, and no end.
fn assert_cut_at_the_limit(path: &Path) {
    let written = std::fs::metadata(path).unwrap().len();
    assert!(
        written > 0 && written <= HEADER_ROOM_BYTES,
        "{written} bytes"
    );
    assert_eq!(end_of(path), RecordingEnd::Cut);
}

#[test]
fn a_recording_whose_end_cannot_be_written_beside_a_stream_is_not_reported_whole() {
    if !common::have_ffmpeg() {
        return;
    }
    let dir = common::scratch_dir("recording-fails-at-the-end-streaming");
    let (enc, path) = short_show_without_room(&dir, true);
    // ffmpeg exits well either way: the stream was a destination still.
    let done = enc.finish().unwrap();
    assert_eq!(done.exit_code, Some(0), "{done:?}");
    assert!(!format!("{done:?}").contains(KEY), "key leaked: {done:?}");
    // An ffmpeg that says nothing of the failure (6.1, 7.1) leaves the
    // file as the only witness, and it was read. One that gives the tee's
    // notice as it finishes (9.1) is taken at its word.
    let said = RecordingEnd::GivenUp("the file reached the largest size this disk allows".into());
    let end = done.recording_end.clone();
    assert!(
        end == Some(RecordingEnd::Cut) || end == Some(said),
        "{done:?}"
    );
    assert_cut_at_the_limit(&path);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_recording_alone_whose_end_cannot_be_written_is_not_reported_whole() {
    if !common::have_ffmpeg() {
        return;
    }
    let dir = common::scratch_dir("recording-fails-at-the-end-alone");
    let (enc, path) = short_show_without_room(&dir, false);
    match enc.finish() {
        // An ffmpeg that does not notice exits well without a word (6.1,
        // 7.1): the file is the only witness, and it was read.
        Ok(done) => {
            assert_eq!(done.exit_code, Some(0), "{done:?}");
            assert_eq!(done.recording_end, Some(RecordingEnd::Cut), "{done:?}");
            assert_eq!(done.last_error, None, "{done:?}");
        }
        // One that notices ends badly and says why (9.1): the reason is
        // the error, in the operator's words, and the file was read all
        // the same.
        Err(OutputError::Failed {
            last_error, stats, ..
        }) => {
            assert_eq!(
                last_error.as_deref(),
                Some(
                    "the end of the recording could not be written: \
                     the file reached the largest size this disk allows"
                )
            );
            assert_eq!(stats.recording_end, Some(RecordingEnd::Cut), "{stats:?}");
        }
        Err(other) => panic!("{other:?}"),
    }
    assert_cut_at_the_limit(&path);
    std::fs::remove_dir_all(dir).unwrap();
}

/// The reason ffmpeg's `File too large` is given to the operator as.
const TOO_LARGE: &str =
    "the recording could not be written: the file reached the largest size this disk allows";

/// Feeds `enc`, whose only destination is a recording that cannot be
/// written, until its ffmpeg has exited by itself, and returns the error
/// its finish reports. Panics if ffmpeg goes on.
fn fail_alone(enc: ac_output::ProgramEncoder) -> OutputError {
    let deadline = Instant::now() + LIMIT;
    {
        let mut feed = Feed::of(&enc, common::noise);
        // ffmpeg exits by itself; a frame it no longer takes says so too.
        while enc.stats().ffmpeg_alive && feed.push().is_ok() {
            assert!(
                Instant::now() < deadline,
                "ffmpeg went on without its only destination: {:?}",
                enc.stats()
            );
        }
    }
    while enc.stats().ffmpeg_alive {
        assert!(Instant::now() < deadline, "ffmpeg never exited");
        thread::sleep(Duration::from_millis(10));
    }
    // Nothing went on, so nothing was "given up": the encode failed, and
    // the reason is its error rather than the line ffmpeg ended on.
    assert_eq!(enc.recording_failure(), None);
    assert_eq!(enc.stats().last_error.as_deref(), Some(TOO_LARGE));
    enc.finish().unwrap_err()
}

#[test]
fn a_recording_that_fails_alone_ends_the_encode() {
    if !common::have_ffmpeg() {
        return;
    }
    let dir = common::scratch_dir("recording-fails-alone");
    let path = dir.join("program.mp4");
    let enc = common::start(&config(&dir, path.clone(), LIMIT_BYTES)).unwrap();
    let err = fail_alone(enc);
    assert!(
        matches!(&err, OutputError::Failed { last_error: Some(why), .. } if why == TOO_LARGE),
        "{err:?}"
    );
    // What the error says of the file is what the file says: it holds
    // the show up to the failure, and has no end.
    let text = err.to_string();
    let tail = "; the end of the recording may be missing";
    assert!(text.ends_with(tail), "{text}");
    let OutputError::Failed { stats, .. } = err else {
        unreachable!();
    };
    assert_eq!(stats.recording_end, Some(RecordingEnd::Cut), "{stats:?}");
    let written = std::fs::metadata(&path).unwrap().len();
    assert!(written > 0 && written <= LIMIT_BYTES, "{written} bytes");
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_recording_alone_whose_header_cannot_be_written_ends_the_encode_and_leaves_no_file() {
    if !common::have_ffmpeg() {
        return;
    }
    let dir = common::scratch_dir("recording-fails-at-once");
    let path = dir.join("program.mp4");
    // Not a byte may be written: the header fails, as on a disk that is
    // full when the show starts.
    let enc = common::start(&config(&dir, path.clone(), 0)).unwrap();
    let err = fail_alone(enc);
    assert!(
        matches!(&err, OutputError::Failed { last_error: Some(why), .. } if why == TOO_LARGE),
        "{err:?}"
    );
    let text = err.to_string();
    assert!(text.ends_with("; nothing was recorded"), "{text}");
    let OutputError::Failed { stats, .. } = err else {
        unreachable!();
    };
    assert_eq!(stats.recording_end, Some(RecordingEnd::Empty), "{stats:?}");
    // The empty file that took the name is not left behind.
    assert!(!path.exists(), "{:?}", std::fs::metadata(&path));
    std::fs::remove_dir_all(dir).unwrap();
}

/// How long the stalled drive takes nothing: several times the second
/// within which a stream waiting behind the recording's writes stops, and
/// well within the queue of the recording's fifo.
const STALL: Duration = Duration::from_secs(6);

/// Writes a wrapper around the ffmpeg on the `PATH` that first turns the
/// empty file the encoder took for the recording, `recording`, into a
/// named pipe, and returns its path. The encoder's probes of ffmpeg come
/// before that file exists and pass through.
fn piped_ffmpeg(dir: &Path, recording: &Path) -> PathBuf {
    // Its own name: `config` writes the wrapper with the size limit.
    let script = dir.join("ffmpeg-piped");
    let file = recording.to_str().unwrap();
    assert!(!file.contains('\''), "the script quotes the path: {file}");
    let body = format!(
        "#!/bin/sh\nif [ -f '{file}' ] && [ ! -s '{file}' ]; then\n\
         rm '{file}' && mkfifo '{file}' || exit 1\nfi\nexec ffmpeg \"$@\"\n"
    );
    std::fs::write(&script, body).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    script
}

/// The drive at the far end of the pipe that [`piped_ffmpeg`] makes of
/// `recording`: a thread that takes what ffmpeg writes, except while
/// `held`, counts it in `taken`, and returns all of it once ffmpeg has
/// closed the file. It sets `idle` while it honours a hold: a read that was
/// already waiting when the hold began still returns what ffmpeg writes
/// next, so a hold is only in force once `idle` is set.
fn drive(
    recording: PathBuf,
    held: Arc<AtomicBool>,
    taken: Arc<AtomicUsize>,
    idle: Arc<AtomicBool>,
) -> JoinHandle<Vec<u8>> {
    thread::spawn(move || {
        let deadline = Instant::now() + LIMIT;
        while !std::fs::metadata(&recording).is_ok_and(|m| m.file_type().is_fifo()) {
            assert!(Instant::now() < deadline, "no pipe at {recording:?}");
            thread::sleep(Duration::from_millis(5));
        }
        // Returns once ffmpeg has opened its end.
        let mut pipe = File::open(&recording).unwrap();
        let mut all = Vec::new();
        let mut chunk = vec![0; 64 * 1024];
        loop {
            if held.load(Ordering::SeqCst) {
                idle.store(true, Ordering::SeqCst);
                thread::sleep(Duration::from_millis(5));
                continue;
            }
            idle.store(false, Ordering::SeqCst);
            match pipe.read(&mut chunk).unwrap() {
                0 => return all,
                n => {
                    all.extend_from_slice(&chunk[..n]);
                    taken.store(all.len(), Ordering::SeqCst);
                }
            }
        }
    })
}

#[test]
fn a_drive_that_stalls_costs_neither_the_stream_nor_the_recording_a_frame() {
    if !common::have_ffmpeg() {
        return;
    }
    let dir = common::scratch_dir("recording-stalls");
    let path = dir.join("program.mp4");
    let url = format!("rtmp://127.0.0.1:{}/live/{KEY}", free_port());
    let log = dir.join("receiver.log");
    let mut receiver = Receiver::start(&url, &log);
    // Let the receiver listen before the first connection attempt.
    thread::sleep(Duration::from_millis(500));
    let (held, taken, idle) = (Arc::default(), Arc::default(), Arc::<AtomicBool>::default());
    let drive = drive(
        path.clone(),
        Arc::clone(&held),
        Arc::clone(&taken),
        Arc::clone(&idle),
    );
    let enc = common::start(&OutputConfig {
        ffmpeg: piped_ffmpeg(&dir, &path),
        video_bitrate_kbps: 1500,
        rtmp_url: Some(url),
        ..config(&dir, path.clone(), LIMIT_BYTES)
    })
    .unwrap();
    assert_eq!(enc.config().record_path.as_deref(), Some(path.as_path()));
    let mut feed = Feed::of(&enc, common::noise);
    feed.until(LIMIT, |s| {
        s.stream.is_some_and(|h| h.state == StreamState::Connected)
            && taken.load(Ordering::SeqCst) > 0
    })
    .unwrap_or_else(|| {
        panic!(
            "the stream did not connect or nothing was recorded: {:?}; receiver: {:?}",
            enc.stats(),
            std::fs::read_to_string(&log)
        )
    });

    // The drive stops taking anything (once its read under way, if any,
    // has returned). What is under way to it fills the pipe within a
    // moment, and from then on ffmpeg's writes wait.
    held.store(true, Ordering::SeqCst);
    // The counters as the stall begins: what was dropped until now was
    // dropped while ffmpeg started (see the module docs).
    let stalled = feed
        .until(LIMIT, |_| idle.load(Ordering::SeqCst))
        .expect("the drive holds");
    let late_before = feed.late;
    feed.run(Duration::from_secs(1));
    let (before, written) = (enc.stats(), taken.load(Ordering::SeqCst));
    feed.run(STALL - Duration::from_secs(1));
    let (during, late_during) = (enc.stats(), feed.late - late_before);
    assert_eq!(
        taken.load(Ordering::SeqCst),
        written,
        "the drive took data while it stalled"
    );
    // The stream went on all the while: ffmpeg kept muxing at the
    // program's rate, the encoder took every frame, and the receiver has
    // its publisher.
    // (ffmpeg reports its progress twice a second, so the count is
    // coarse; behind a waiting recording it would not move at all.)
    let muxed = during.progress.frame - before.progress.frame;
    let due = (STALL.as_secs() - 1) * 30;
    assert!(
        muxed >= due / 2,
        "{muxed} of {due} frames in the stall: {during:?}"
    );
    assert_eq!(
        dropped_unasked(&stalled, &during, late_during),
        0,
        "frames dropped while the drive stalled ({late_during} of them pushed late): \
         {stalled:?} to {during:?}"
    );
    let health = during.stream.unwrap();
    assert_eq!(health.state, StreamState::Connected, "{during:?}");
    assert_eq!((health.outages, health.stalled), (0, false), "{during:?}");
    assert!(receiver.is_running(), "the receiver lost the stream");
    assert!(
        during.ffmpeg_alive && during.last_error.is_none(),
        "{during:?}"
    );
    assert_eq!(enc.recording_failure(), None, "a stall is not a failure");

    // The drive answers again: what waited is written, and the recording
    // has every frame of the program, those of the stall included.
    held.store(false, Ordering::SeqCst);
    feed.run(Duration::from_secs(1));
    let (frames, late_since) = (feed.frames, feed.late - late_before);
    let done = enc.finish().unwrap();
    assert_eq!(
        dropped_unasked(&stalled, &done, late_since),
        0,
        "frames dropped since the drive stalled ({late_since} of them pushed late): \
         {stalled:?} to {done:?}"
    );
    // Whatever ffmpeg's start cost, a repeat stood in for every frame
    // dropped, so ffmpeg was given a frame for every one pushed.
    assert_eq!(done.frames_repeated, done.frames_dropped, "{done:?}");
    assert_eq!(done.frames_written, u64::from(frames), "{done:?}");
    let recorded = dir.join("recorded.mp4");
    std::fs::write(&recorded, drive.join().unwrap()).unwrap();
    let video = common::probe(
        &recorded,
        &[
            "-select_streams",
            "v:0",
            "-count_frames",
            "-show_entries",
            "stream=nb_read_frames",
        ],
    );
    assert_eq!(video["nb_read_frames"], frames.to_string(), "{done:?}");
    drop(receiver);
    std::fs::remove_dir_all(dir).unwrap();
}
