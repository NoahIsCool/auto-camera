//! The stream against a real RTMP receiver on loopback, left alone for
//! longer than the I/O timeout, killed and started again mid-stream, and
//! against an ingest that accepts the connection and then says nothing,
//! over RTMP and over RTMPS, whose TLS handshake is then never answered
//! (spec M11, and M14: encoder status, visible errors).
//!
//! An ffmpeg whose stream waits on such an ingest cannot end before the
//! attempt it is in has timed out, so a finish that waits less has to
//! kill it. The recording was closed before that, and the finish must
//! say so: that test finishes at a moment its own run found an attempt
//! to have just begun, so that the kill is certain whatever the machine.
//! The tests that want ffmpeg to end by itself finish well into an
//! attempt instead, where that is as certain ([`well_into_an_attempt`]
//! says why the place matters).
//!
//! The receiver and the feed that pushes frames on time are the shared
//! helpers' (`common`), and so is the claim that an outage costs the
//! recording no frame: it is counted from ffmpeg's start, not from the
//! encoder's (their "What an encode may drop, and from when"). Every test
//! that runs ffmpeg returns early (passing) with a note when it is
//! missing, unless `AC_REQUIRE_FFMPEG` is set. Whether the stream's
//! bitrate must be reported is read from `ffmpeg -version` (6.0 and newer
//! write mux statistics), not from the encoder's own probe, so that a
//! probe which misses the option fails the tests.

mod common;

use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::{Duration, Instant};

use ac_output::{
    EncoderStats, OutputConfig, OutputError, RecordingEnd, StreamHealth, StreamState,
    mux_stats_supported,
};
use ac_proc::Guarded;
use common::{Feed, Receiver, assert_kept_up, dropped_unasked, free_port};

/// Stream key in the URLs; it must never show in an error.
const KEY: &str = "test-stream-key";

/// Frames per second of the program.
const FPS: u32 = 30;

/// Longest wait for a state the stream reaches by itself.
const LIMIT: Duration = Duration::from_secs(15);

/// A 30 fps program recorded to `path` and streamed to `url`.
fn config(path: PathBuf, url: String) -> OutputConfig {
    OutputConfig {
        width: 320,
        height: 180,
        fps: FPS,
        video_bitrate_kbps: 800,
        keyframe_seconds: 1,
        encoder: ac_output::Encoder::Libx264,
        record_path: Some(path),
        rtmp_url: Some(url),
        ..OutputConfig::default()
    }
}

/// The stream's health in `stats`.
fn stream(stats: &EncoderStats) -> StreamHealth {
    stats.stream.expect("the encode streams")
}

/// The major number of the release an `ffmpeg -version` listing names
/// (`ffmpeg version 6.1.1-3ubuntu5` gives 6, `ffmpeg version n7.1` 7), or
/// `None` when it names none, as a git snapshot's `N-117000-g…` does.
fn release_major(version: &str) -> Option<u32> {
    let number = version.strip_prefix("ffmpeg version ")?;
    let number = number.strip_prefix('n').unwrap_or(number);
    number
        .split(|c: char| !c.is_ascii_digit())
        .next()?
        .parse()
        .ok()
}

/// True when the ffmpeg on the `PATH` must report the stream's bitrate,
/// because every release from 6.0 on writes mux statistics (a snapshot
/// counts as recent). It is decided from `ffmpeg -version`, not from
/// [`mux_stats_supported`], so a probe that misses the option fails these
/// tests instead of skipping their bitrate checks.
fn bitrate_expected() -> bool {
    let out = Command::new("ffmpeg").arg("-version").answer().unwrap();
    let version = String::from_utf8_lossy(&out.stdout);
    let expected = release_major(&version).is_none_or(|major| major >= 6);
    if expected {
        assert!(
            mux_stats_supported(Path::new("ffmpeg")),
            "the probe misses the mux statistics of {:?}",
            version.lines().next()
        );
    } else {
        eprintln!("note: ffmpeg older than 6.0 has no mux statistics; the bitrate is not checked");
    }
    expected
}

/// Feeds until the stream is connected, which it must become.
fn connect(feed: &mut Feed, receiver_log: &Path) -> EncoderStats {
    feed.until(LIMIT, |s| stream(s).state == StreamState::Connected)
        .unwrap_or_else(|| {
            panic!(
                "never connected: {:?}; receiver: {:?}",
                feed.enc.stats(),
                std::fs::read_to_string(receiver_log)
            )
        })
}

/// Kills `receiver` and feeds until the stream says so; returns the stats.
fn kill(feed: &mut Feed, receiver: &mut Receiver) -> EncoderStats {
    receiver.kill();
    feed.until(LIMIT, |s| {
        matches!(stream(s).state, StreamState::Reconnecting { .. })
    })
    .unwrap_or_else(|| panic!("no reconnection after the kill: {:?}", feed.enc.stats()))
}

/// Frames in the recording, counted by ffprobe.
fn recorded_frames(path: &Path) -> u32 {
    let video = common::probe(
        path,
        &[
            "-select_streams",
            "v:0",
            "-count_frames",
            "-show_entries",
            "stream=nb_read_frames",
        ],
    );
    video["nb_read_frames"].parse().unwrap()
}

#[test]
fn a_killed_receiver_leaves_the_recording_whole_and_the_stream_reconnecting() {
    if !common::have_ffmpeg() {
        return;
    }
    let dir = common::scratch_dir("stream-kill");
    let path = dir.join("program.mp4");
    let url = format!("rtmp://127.0.0.1:{}/live/{KEY}", free_port());
    let log = dir.join("receiver.log");
    let mut receiver = Receiver::start(&url, &log);
    // Let the receiver listen before the first connection attempt.
    thread::sleep(Duration::from_millis(500));
    let enc = common::start(&config(path.clone(), url)).unwrap();
    let mut feed = Feed::new(&enc);
    let begun = feed.until_started();
    let late_before = feed.late;

    let up = connect(&mut feed, &log);
    assert_eq!(up.last_error, None, "{up:?}");
    assert!(!stream(&up).stalled, "{up:?}");

    let down = kill(&mut feed, &mut receiver);
    let health = stream(&down);
    assert_eq!(health.outages, stream(&up).outages + 1, "{down:?}");
    assert!(!health.stalled);
    if bitrate_expected() {
        assert_eq!(
            health.bitrate_kbps,
            Some(0.0),
            "nothing reaches a dead ingest"
        );
    }
    let err = down.last_error.clone().expect("the outage is reported");
    assert!(
        err.starts_with("fifo: Error opening") || err.starts_with("tcp:"),
        "{err}"
    );
    assert!(!err.contains(KEY), "key leaked: {err}");

    // The recording goes on through the outage, attempt after attempt.
    let retried = feed
        .until(
            LIMIT,
            |s| matches!(stream(s).state, StreamState::Reconnecting { attempt } if attempt >= 2),
        )
        .unwrap_or_else(|| panic!("no second attempt: {:?}", enc.stats()));
    assert_eq!(
        dropped_unasked(&begun, &retried, feed.late - late_before),
        0,
        "{begun:?} to {retried:?}"
    );
    feed.run(Duration::from_millis(500));
    let (pushed, late_since) = (feed.frames, feed.late - late_before);

    let done = enc.finish().unwrap();
    assert_kept_up(&begun, &done, pushed, late_since);
    assert_eq!(done.progress.drop_frames, 0, "{done:?}");
    assert_eq!(stream(&done).state, StreamState::Down, "ffmpeg has exited");
    assert_eq!(recorded_frames(&path), pushed);
    drop(receiver);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_restarted_receiver_is_connected_again_within_five_seconds() {
    if !common::have_ffmpeg() {
        return;
    }
    let dir = common::scratch_dir("stream-restart");
    let path = dir.join("program.mp4");
    let url = format!("rtmp://127.0.0.1:{}/live/{KEY}", free_port());
    let log = dir.join("receiver-1.log");
    let mut receiver = Receiver::start(&url, &log);
    thread::sleep(Duration::from_millis(500));
    let enc = common::start(&config(path.clone(), url.clone())).unwrap();
    let mut feed = Feed::new(&enc);
    let begun = feed.until_started();
    let late_before = feed.late;
    let up = connect(&mut feed, &log);
    let down = kill(&mut feed, &mut receiver);
    assert!(down.last_error.is_some(), "{down:?}");

    let log = dir.join("receiver-2.log");
    receiver = Receiver::start(&url, &log);
    let restarted = Instant::now();
    let again = connect(&mut feed, &log);
    let took = restarted.elapsed();
    assert!(
        took < Duration::from_secs(5),
        "connected again after {took:?}"
    );
    let health = stream(&again);
    assert_eq!(health.reconnects, stream(&up).reconnects + 1, "{again:?}");
    assert!(!health.stalled, "{again:?}");
    assert_eq!(
        again.last_error, None,
        "the recovery clears the stream's error"
    );
    if bitrate_expected() {
        let kbps = health.bitrate_kbps.expect("ffmpeg reports muxed packets");
        assert!(kbps > 0.0, "{again:?}");
    }

    feed.run(Duration::from_millis(500));
    let (pushed, late_since) = (feed.frames, feed.late - late_before);
    let done = enc.finish().unwrap();
    assert_kept_up(&begun, &done, pushed, late_since);
    assert_eq!(recorded_frames(&path), pushed);
    drop(receiver);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_stream_that_is_taken_is_not_given_up_by_the_io_timeout() {
    if !common::have_ffmpeg() {
        return;
    }
    let dir = common::scratch_dir("stream-steady");
    let path = dir.join("program.mp4");
    let url = format!("rtmp://127.0.0.1:{}/live/{KEY}", free_port());
    let log = dir.join("receiver.log");
    let mut receiver = Receiver::start(&url, &log);
    // Let the receiver listen before the first connection attempt.
    thread::sleep(Duration::from_millis(500));
    let enc = common::start(&config(path.clone(), url)).unwrap();
    let mut feed = Feed::new(&enc);
    let begun = feed.until_started();
    let late_before = feed.late;
    let up = connect(&mut feed, &log);

    // The timeout is for an ingest that takes nothing and says nothing: a
    // stream the receiver takes must stay up well past it.
    let timeout = Duration::from_secs(u64::from(ac_output::args::RTMP_IO_TIMEOUT_SECONDS));
    feed.run(timeout + Duration::from_secs(2));
    let steady = enc.stats();
    let health = stream(&steady);
    assert_eq!(health.state, StreamState::Connected, "{steady:?}");
    assert_eq!(health.outages, stream(&up).outages, "{steady:?}");
    assert_eq!(health.reconnects, stream(&up).reconnects, "{steady:?}");
    assert!(!health.stalled, "{steady:?}");
    assert_eq!(steady.last_error, None, "{steady:?}");
    assert!(receiver.is_running(), "{:?}", std::fs::read_to_string(&log));

    let (pushed, late_since) = (feed.frames, feed.late - late_before);
    let done = enc.finish().unwrap();
    assert_kept_up(&begun, &done, pushed, late_since);
    assert_eq!(recorded_frames(&path), pushed);
    drop(receiver);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn version_listings_name_their_release() {
    assert_eq!(
        release_major("ffmpeg version 6.1.1-3ubuntu5 Copyright (c) 2000-2023"),
        Some(6)
    );
    assert_eq!(
        release_major("ffmpeg version 8.0 Copyright (c) 2000-2025"),
        Some(8)
    );
    assert_eq!(release_major("ffmpeg version n7.1-12-g0123abc"), Some(7));
    assert_eq!(release_major("ffmpeg version 5.1.6-0+deb12u1"), Some(5));
    // A git snapshot, another program and nothing name no release.
    assert_eq!(release_major("ffmpeg version N-117000-g0123abc"), None);
    assert_eq!(release_major("ffprobe version 6.1.1"), None);
    assert_eq!(release_major(""), None);
}

/// An ingest that has gone silent: it accepts every connection on a
/// loopback port and then neither reads nor answers, like a network that
/// swallows packets without closing anything.
struct SilentIngest {
    /// The port it listens on.
    port: u16,
    /// Connections accepted so far.
    accepted: std::sync::Arc<std::sync::atomic::AtomicU32>,
    /// When the newest of them was accepted.
    newest: std::sync::Arc<std::sync::Mutex<Option<Instant>>>,
    /// Tells the accepting thread to end.
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// The accepting thread, which holds the connections open.
    thread: Option<thread::JoinHandle<()>>,
}

impl SilentIngest {
    /// Starts listening on a free loopback port.
    fn start() -> Self {
        use std::sync::atomic::Ordering;
        let listener = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        let accepted = std::sync::Arc::new(std::sync::atomic::AtomicU32::new(0));
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let newest = std::sync::Arc::new(std::sync::Mutex::new(None));
        let (count, done, at) = (accepted.clone(), stop.clone(), newest.clone());
        let thread = thread::spawn(move || {
            let mut held = Vec::new();
            while !done.load(Ordering::SeqCst) {
                match listener.accept() {
                    Ok((connection, _)) => {
                        held.push(connection);
                        *at.lock().unwrap() = Some(Instant::now());
                        count.fetch_add(1, Ordering::SeqCst);
                    }
                    Err(_) => thread::sleep(Duration::from_millis(20)),
                }
            }
        });
        Self {
            port,
            accepted,
            newest,
            stop,
            thread: Some(thread),
        }
    }

    /// How long ago the newest connection was accepted, if any was. The
    /// accepting thread looks every 20 ms, so the connection is at least
    /// this old and at most that much older.
    fn newest_accepted(&self) -> Option<Duration> {
        self.newest.lock().unwrap().map(|at| at.elapsed())
    }

    /// Connections accepted so far.
    fn accepted(&self) -> u32 {
        self.accepted.load(std::sync::atomic::Ordering::SeqCst)
    }
}

impl Drop for SilentIngest {
    /// Ends the accepting thread, which closes the connections it held.
    fn drop(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::SeqCst);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// Frames that must have been pushed since an attempt on the silent
/// ingest began before a finish counts as falling well into it: a quarter
/// more than the packets the stream's fifo holds, at a packet a frame or
/// more, so that the fifo has overflowed behind the attempt.
const PILED_UP: u32 = ac_output::args::FIFO_QUEUE_PACKETS * 5 / 4;

/// An attempt that began less than this ago holds ffmpeg for two seconds
/// still: the I/O timeout is five.
const STILL_HELD: Duration = Duration::from_secs(3);

/// An attempt that the ingest accepted less than this ago counts as
/// beginning now.
const FRESH: Duration = Duration::from_millis(200);

/// Pushes frames until a finish would fall well into an attempt on
/// `ingest`: at least [`PILED_UP`] frames were pushed since the attempt
/// began, and it began less than [`STILL_HELD`] ago. A feed that a busy
/// machine kept from pushing that many in time goes on to the next
/// attempt. Returns the connections the ingest has accepted by then.
///
/// Where in an attempt a finish falls decides how ffmpeg ends (read in
/// its fifo muxer, `libavformat/fifo.c`, which is the same in this
/// respect from 6.1 to 9.1). While an attempt holds the fifo's consumer,
/// what the encoder writes for the stream piles up in the fifo, and once
/// more has come than it holds, the consumer throws the pile away when
/// the attempt has failed and, with nothing left to write, ends. A finish
/// that comes earlier leaves it the pile to work off: one packet after
/// each sleep of 10 ms for as long as the wait between two attempts
/// lasts, and with whatever is left then it begins another attempt, five
/// more seconds. On an exact timer sixty packets are gone in 0.6 s of
/// that wait's two seconds. On a timer that ends every sleep 70 ms late
/// (`scripts/coarse_timer.py 70`) every second such finish ran into a
/// further attempt and was killed at the finish's limit, and a hosted
/// macOS runner showed the same. That finish is the kill, which has a
/// test of its own below; this place is the one where ffmpeg's end does
/// not hang on the machine's timer.
fn well_into_an_attempt(feed: &mut Feed<'_>, ingest: &SilentIngest) -> u32 {
    let deadline = Instant::now() + Duration::from_secs(60);
    let mut seen = ingest.accepted();
    // Frames pushed when the attempt to count from began: the one under
    // way only if it has just begun, since its pile is not known else.
    let mut from = ingest
        .newest_accepted()
        .filter(|ago| *ago < FRESH)
        .map(|_| feed.frames);
    loop {
        assert!(
            Instant::now() < deadline,
            "no attempt that the feed kept up with: {:?}, {} connections",
            feed.enc.stats(),
            ingest.accepted()
        );
        feed.push()
            .unwrap_or_else(|e| panic!("ffmpeg stopped: {e}: {:?}", feed.enc.stats()));
        let now = ingest.accepted();
        if now != seen {
            (seen, from) = (now, Some(feed.frames));
        }
        if from.is_none_or(|from| feed.frames - from < PILED_UP) {
            continue;
        }
        if ingest.newest_accepted().is_some_and(|ago| ago < STILL_HELD) {
            return seen;
        }
        // Too late for this attempt: the next one.
        from = None;
    }
}

/// Records to a scratch directory named `name` and streams, over `scheme`
/// (`rtmp` or `rtmps`), to an ingest that accepts and then says nothing:
/// the stream must be given up after the I/O timeout and tried again,
/// while the recording goes on and ffmpeg can still end by itself.
fn stream_to_a_silent_ingest(scheme: &str, name: &str) {
    let dir = common::scratch_dir(name);
    let path = dir.join("program.mp4");
    let ingest = SilentIngest::start();
    let url = format!("{scheme}://127.0.0.1:{}/live/{KEY}", ingest.port);
    let enc = common::start(&config(path.clone(), url)).unwrap();
    let mut feed = Feed::new(&enc);
    let started = Instant::now();
    let begun = feed.until_started();
    let late_before = feed.late;
    // Without an I/O timeout ffmpeg would wait in the handshake for as
    // long as the connection stays open: no error, no retry, only a queue
    // that overflows. With it the stream leaves "connecting" by itself.
    let lost = feed
        .until(Duration::from_secs(10), |s| {
            matches!(stream(s).state, StreamState::Reconnecting { .. }) && ingest.accepted() >= 2
        })
        .unwrap_or_else(|| {
            panic!(
                "the silent ingest was not given up and retried in 10 s: {:?}, {} connections",
                enc.stats(),
                ingest.accepted()
            )
        });
    let took = started.elapsed();
    assert!(
        took >= Duration::from_secs(4),
        "given up before the timeout: {took:?}"
    );
    let health = stream(&lost);
    assert!(health.outages >= 1, "{lost:?}");
    assert_eq!(health.reconnects, 0, "{lost:?}");
    assert!(lost.ffmpeg_alive, "{lost:?}");
    let err = lost.last_error.clone().expect("the outage is reported");
    assert!(err.contains("timed out"), "{err}");
    assert!(!err.contains(KEY), "key leaked: {err}");
    // The next attempt times out the same way, and the one after is made.
    let again = feed
        .until(Duration::from_secs(10), |s| {
            matches!(stream(s).state, StreamState::Reconnecting { attempt } if attempt >= 2)
                && ingest.accepted() >= 3
        })
        .unwrap_or_else(|| {
            panic!(
                "no further attempt: {:?}, {} connections",
                enc.stats(),
                ingest.accepted()
            )
        });
    assert!(again.ffmpeg_alive, "{again:?}");
    // The recording never noticed, and ffmpeg ends without having to be
    // killed although its stream is waiting on the ingest: with the
    // attempt it is in, and without beginning another.
    let connections = well_into_an_attempt(&mut feed, &ingest);
    let (frames, late_since) = (feed.frames, feed.late - late_before);
    let finishing = Instant::now();
    let done = enc.finish();
    let finished_in = finishing.elapsed();
    let done = done.unwrap_or_else(|e| {
        panic!(
            "finish after {finished_in:?}: {e}; the ingest had accepted {connections} connections before it and {} after",
            ingest.accepted()
        )
    });
    assert_kept_up(&begun, &done, frames, late_since);
    assert_eq!(done.exit_code, Some(0), "{done:?}");
    assert_eq!(recorded_frames(&path), frames, "the recording is whole");
    assert_eq!(
        ingest.accepted(),
        connections,
        "ffmpeg began another attempt while it finished ({finished_in:?})"
    );
    assert!(
        finished_in < ac_output::DEFAULT_FINISH_TIMEOUT,
        "{finished_in:?}"
    );
    drop(ingest);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn an_ingest_that_goes_silent_is_given_up_and_retried_within_ten_seconds() {
    if !common::have_ffmpeg() {
        return;
    }
    stream_to_a_silent_ingest("rtmp", "silent");
}

/// How long the finish of the test below waits for ffmpeg: well under
/// the stream's I/O timeout of five seconds, which is how long ffmpeg
/// stays in an attempt on an ingest that says nothing.
const SHORT_FINISH: Duration = Duration::from_secs(2);

/// For this long an attempt on the ingest counts as just begun: ffmpeg
/// is then held in it for twice [`SHORT_FINISH`] still.
const JUST_BEGUN: Duration = Duration::from_secs(1);

#[test]
fn an_ffmpeg_killed_while_its_stream_waits_leaves_a_whole_recording_and_says_so() {
    if !common::have_ffmpeg() {
        return;
    }
    let dir = common::scratch_dir("silent-killed");
    let path = dir.join("program.mp4");
    let ingest = SilentIngest::start();
    let url = format!("rtmp://127.0.0.1:{}/live/{KEY}", ingest.port);
    let enc = common::start(&config(path.clone(), url)).unwrap();
    let mut feed = Feed::new(&enc);
    let begun = feed.until_started();
    let late_before = feed.late;
    // The first attempt will do when ffmpeg was quick to report its first
    // frame; on a machine where it was not, the next one comes after the
    // timeout and the wait between attempts.
    feed.until(Duration::from_secs(30), |_| {
        ingest.newest_accepted().is_some_and(|ago| ago < JUST_BEGUN)
    })
    .unwrap_or_else(|| panic!("no attempt on the ingest: {:?}", enc.stats()));
    let (frames, late_since) = (feed.frames, feed.late - late_before);
    let err = enc.finish_with_timeout(SHORT_FINISH).unwrap_err();
    assert_eq!(
        err.to_string(),
        "ffmpeg did not finish within 2 s and was killed; the recording is complete"
    );
    let OutputError::Timeout(killed) = err else {
        panic!("{err:?}");
    };
    let end = killed.stats.recording_end.clone();
    assert_eq!(end, Some(RecordingEnd::Complete), "{killed:?}");
    // The statistics are the final ones, and the file is the whole show.
    assert!(!killed.stats.ffmpeg_alive, "{killed:?}");
    assert_kept_up(&begun, &killed.stats, frames, late_since);
    assert_eq!(recorded_frames(&path), frames, "the recording is whole");
    drop(ingest);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn an_rtmps_ingest_that_never_answers_the_handshake_is_given_up_and_retried_too() {
    if !common::have_ffmpeg() {
        return;
    }
    // The services that want RTMPS are the usual ones, and there the
    // timeout has to reach the connection through the TLS layer: the
    // client's hello is never answered.
    stream_to_a_silent_ingest("rtmps", "silent-tls");
}
