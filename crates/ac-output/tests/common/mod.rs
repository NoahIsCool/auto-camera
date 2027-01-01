//! Helpers shared by the integration tests: scratch directories, process
//! checks, synthetic media, ffprobe queries, a retrying `start`, and for
//! the tests that stream, a loopback RTMP receiver and a feed that pushes
//! frames on time and counts the ones it could not ([`Feed::late`]).
//!
//! # What an encode may drop, and from when
//!
//! The encoder is handed frames from the moment ffmpeg is spawned, and
//! ffmpeg takes its first when it has started: one frame waits in its
//! pipe and four in the encoder's queue, so an ffmpeg that needs longer
//! than five frames (a sixth of a second) to start has the frames after
//! them dropped and stood in for by repeats, as the encoder promises for
//! any hiccup (`ac_output`'s "Bounded, non-blocking submission"). On a
//! quiet machine it starts in time. Beside 16 busy loops on 4 cores it
//! often does not: every run of the stream tests then dropped a frame or
//! two in one test or another, and none after ffmpeg had reported a frame
//! of its own; a hosted macOS runner did the same to a recording test.
//! Those drops say how busy the machine was when the show began, and
//! nothing about what a test is about.
//!
//! So a test that claims an outage, a failure or a stall cost no frame
//! counts from a reading at which ffmpeg had started
//! ([`Feed::until_started`], or a later one of its own), leaves out the
//! frames the feed itself pushed late ([`dropped_unasked`]), and claims
//! of the whole encode that every frame pushed reached ffmpeg, as itself
//! or as the repeat that stood in for it ([`assert_kept_up`]).
//!
//! # The receiver
//!
//! The receiver is a second ffmpeg (`-listen 1`) that accepts one
//! publisher on `127.0.0.1` and throws away what it gets. A test binds a
//! port that was just free on the loopback interface, never any other
//! address, and holds its receiver in a [`Receiver`] guard that kills and
//! reaps it when dropped, so a failed assertion leaves no process behind
//! (the encoder's own `Drop` does the same for the sender). Frames go in
//! at the program's real rate, because ffmpeg times its reconnection
//! attempts and its I/O timeout by the wall clock.

#![allow(dead_code)]

use std::collections::HashMap;
use std::fs::File;
use std::io;
use std::net::{Ipv4Addr, TcpListener};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::thread;
use std::time::{Duration, Instant};

use ac_output::{EncoderStats, OutputConfig, OutputError, ProgramEncoder};
use ac_proc::Guarded;

/// Longest wait for ffmpeg to report its first frame.
const START_LIMIT: Duration = Duration::from_secs(20);

/// A fresh, empty directory under Cargo's per-target scratch space.
pub fn scratch_dir(name: &str) -> PathBuf {
    static NEXT: AtomicU32 = AtomicU32::new(0);
    let n = NEXT.fetch_add(1, Ordering::SeqCst);
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("ac-output-{name}-{}-{n}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// True while a process with this id exists (signal 0 probes without
/// delivering anything; a reaped child no longer exists).
pub fn process_exists(pid: u32) -> bool {
    Command::new("kill")
        .args(["-0", &pid.to_string()])
        .stderr(std::process::Stdio::null())
        .finish()
        .is_ok_and(|s| s.success())
}

/// `ProgramEncoder::start`, retried while the executable is briefly busy.
///
/// A script written by a test can be momentarily held open for writing by a
/// process another test thread is forking, which makes `exec` fail with
/// `ETXTBSY`; that is a property of the test harness, not of the encoder.
pub fn start(config: &OutputConfig) -> Result<ProgramEncoder, OutputError> {
    for _ in 0..50 {
        match ProgramEncoder::start(config.clone()) {
            Err(OutputError::Io(e)) if e.kind() == io::ErrorKind::ExecutableFileBusy => {
                thread::sleep(Duration::from_millis(20));
            }
            other => return other,
        }
    }
    ProgramEncoder::start(config.clone())
}

/// A moving gradient so consecutive frames differ.
pub fn frame(width: u32, height: u32, index: u32) -> Vec<u8> {
    let mut data = Vec::with_capacity(width as usize * height as usize * 4);
    for y in 0..height {
        for x in 0..width {
            data.extend_from_slice(&[(x + index * 4) as u8, (y * 2) as u8, (index * 8) as u8, 255]);
        }
    }
    data
}

/// Noise, different in every frame: a picture that does not compress, so
/// the encoder really produces its target bitrate.
pub fn noise(width: u32, height: u32, index: u32) -> Vec<u8> {
    let pixels = width as usize * height as usize;
    let mut state = (u64::from(index) + 1).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    let mut data = Vec::with_capacity(pixels * 4);
    for _ in 0..pixels {
        // xorshift64: cheap, and random enough to defeat the encoder.
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        let b = state.to_le_bytes();
        data.extend_from_slice(&[b[0], b[1], b[2], 255]);
    }
    data
}

/// `seconds` of an interleaved sine at `hz`, amplitude 0.5.
pub fn sine(sample_rate: u32, channels: u16, hz: f32, seconds: f32) -> Vec<f32> {
    let frames = (sample_rate as f32 * seconds) as usize;
    let mut out = Vec::with_capacity(frames * channels as usize);
    for n in 0..frames {
        let v = 0.5 * (std::f32::consts::TAU * hz * n as f32 / sample_rate as f32).sin();
        out.extend(std::iter::repeat_n(v, channels as usize));
    }
    out
}

/// True when ffmpeg (with libx264) and ffprobe are on the `PATH`; prints a
/// skip notice otherwise, or panics when `AC_REQUIRE_FFMPEG` is set (CI), so
/// a runner without the tools cannot pass by skipping.
pub fn have_ffmpeg() -> bool {
    let ffprobe = Command::new("ffprobe")
        .arg("-version")
        .answer()
        .is_ok_and(|o| o.status.success());
    let x264 = ac_output::detect_encoder(Path::new("ffmpeg"), ac_output::Encoder::Libx264).is_ok();
    let required = std::env::var_os("AC_REQUIRE_FFMPEG").is_some_and(|v| !v.is_empty() && v != "0");
    if !(ffprobe && x264) {
        assert!(
            !required,
            "ffmpeg with libx264 and ffprobe are required (AC_REQUIRE_FFMPEG)"
        );
        eprintln!("skipping: needs ffmpeg with libx264 and ffprobe on the PATH");
    }
    ffprobe && x264
}

/// Runs ffprobe on `path` and returns the `key=value` lines it prints.
pub fn probe(path: &Path, args: &[&str]) -> HashMap<String, String> {
    let out = Command::new("ffprobe")
        .args(["-v", "error"])
        .args(args)
        .args(["-of", "default=noprint_wrappers=1"])
        .arg(path)
        .answer()
        .unwrap();
    assert!(out.status.success(), "ffprobe failed: {out:?}");
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|l| l.split_once('='))
        .map(|(k, v)| (k.to_owned(), v.to_owned()))
        .collect()
}

/// A numeric ffprobe field.
pub fn num(map: &HashMap<String, String>, key: &str) -> f64 {
    map.get(key)
        .unwrap_or_else(|| panic!("ffprobe gave no {key}: {map:?}"))
        .parse()
        .unwrap_or_else(|_| panic!("{key} is not a number: {map:?}"))
}

/// A receiving ffmpeg; killed and reaped when dropped.
pub struct Receiver {
    /// The ffmpeg process.
    child: Child,
}

impl Receiver {
    /// Starts a receiver for `url`, logging to `log`.
    pub fn start(url: &str, log: &Path) -> Self {
        let child = Command::new("ffmpeg")
            .args(["-hide_banner", "-nostdin", "-loglevel", "error"])
            .args(["-listen", "1", "-i", url, "-c", "copy", "-f", "null", "-"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(File::create(log).unwrap())
            .start()
            .unwrap();
        Self { child }
    }

    /// Kills the receiver (as a crash would) and reaps it.
    pub fn kill(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }

    /// True while the receiver runs: it has not lost its publisher.
    pub fn is_running(&mut self) -> bool {
        matches!(self.child.try_wait(), Ok(None))
    }
}

impl Drop for Receiver {
    /// Kills and reaps the receiver, also when a test fails.
    fn drop(&mut self) {
        self.kill();
    }
}

/// A loopback port that was free a moment ago.
pub fn free_port() -> u16 {
    TcpListener::bind((Ipv4Addr::LOCALHOST, 0))
        .unwrap()
        .local_addr()
        .unwrap()
        .port()
}

/// Pushes program frames to an encoder on time, at its configured rate
/// and size.
///
/// On time is the feed's intent, and the machine's to grant: a feed that
/// is kept off the CPU for longer than a frame lasts pushes the frames it
/// owes back to back when it runs again, faster than the program's rate,
/// as the engine does with the ticks it fell behind by. The encoder's
/// queue holds four frames, so such a burst can overflow it whatever
/// ffmpeg does, and the encoder then drops and repeats as designed. The
/// feed counts those frames ([`Feed::late`]), so that a test can tell
/// drops the feed brought about itself from drops that mean ffmpeg did not
/// take frames at the program's rate.
pub struct Feed<'a> {
    /// The encoder.
    pub enc: &'a ProgramEncoder,
    /// Frames pushed so far.
    pub frames: u32,
    /// Frames pushed more than one frame period after they were due, when
    /// the next frame was due already: the feed had fallen behind.
    pub late: u32,
    /// When the first frame was due.
    started: Instant,
    /// The picture of frame `index`: `(width, height, index)`.
    picture: fn(u32, u32, u32) -> Vec<u8>,
}

impl<'a> Feed<'a> {
    /// A feed of the moving gradient ([`frame`]) whose first frame is due
    /// now.
    pub fn new(enc: &'a ProgramEncoder) -> Self {
        Self::of(enc, frame)
    }

    /// A feed of `picture` whose first frame is due now.
    pub fn of(enc: &'a ProgramEncoder, picture: fn(u32, u32, u32) -> Vec<u8>) -> Self {
        Self {
            enc,
            frames: 0,
            late: 0,
            started: Instant::now(),
            picture,
        }
    }

    /// Waits until the next frame is due and pushes it, counting it as
    /// late when that is more than a frame period after it was due; an
    /// error when ffmpeg takes no more frames.
    pub fn push(&mut self) -> Result<(), OutputError> {
        let config = self.enc.config();
        let period = Duration::from_secs_f64(1.0 / f64::from(config.fps));
        let due =
            self.started + Duration::from_secs_f64(f64::from(self.frames) / f64::from(config.fps));
        thread::sleep(due.saturating_duration_since(Instant::now()));
        let picture = (self.picture)(config.width, config.height, self.frames);
        let late = Instant::now().saturating_duration_since(due) > period;
        self.enc.push_video(&picture)?;
        self.frames += 1;
        self.late += u32::from(late);
        Ok(())
    }

    /// Pushes frames on time until `done` holds for the encoder's stats,
    /// or for `limit`; returns the stats that satisfied it. Panics when
    /// ffmpeg stops taking frames.
    pub fn until(
        &mut self,
        limit: Duration,
        done: impl Fn(&EncoderStats) -> bool,
    ) -> Option<EncoderStats> {
        let deadline = Instant::now() + limit;
        loop {
            self.push()
                .unwrap_or_else(|e| panic!("ffmpeg stopped: {e}: {:?}", self.enc.stats()));
            let stats = self.enc.stats();
            if done(&stats) {
                return Some(stats);
            }
            if Instant::now() >= deadline {
                return None;
            }
        }
    }

    /// Pushes frames on time for `span`.
    pub fn run(&mut self, span: Duration) {
        self.until(span, |_| false);
    }

    /// Pushes frames on time until ffmpeg reports a frame of its own, and
    /// returns the encoder's stats then. ffmpeg has started by then and
    /// takes frames as they come, so what the encoder dropped until now,
    /// it dropped while ffmpeg started (see the module docs).
    pub fn until_started(&mut self) -> EncoderStats {
        let begun = self.until(START_LIMIT, |s| s.progress.frame > 0);
        begun.unwrap_or_else(|| panic!("ffmpeg reported no frame: {:?}", self.enc.stats()))
    }
}

/// The frames the encoder dropped between two readings of its counters,
/// `from` and `to`, beyond those the feed brought about itself: it pushed
/// `late` frames in that time back to back, behind its clock, and each of
/// those can find the queue of four full whatever ffmpeg does
/// ([`Feed::late`]). Every other drop means that ffmpeg did not take
/// frames at the program's rate. With a feed on time (`late` is 0), this is
/// every frame dropped: the claim is exact unless the test's own thread
/// was kept off the CPU.
pub fn dropped_unasked(from: &EncoderStats, to: &EncoderStats, late: u32) -> u64 {
    (to.frames_dropped - from.frames_dropped).saturating_sub(u64::from(late))
}

/// Asserts that ffmpeg took frames at the program's rate from the reading
/// `from`, taken once it had started, to the end of the encode, `done`:
/// the encoder dropped none in that time but the `late` ones the feed
/// pushed behind its clock ([`dropped_unasked`]). And over the whole
/// encode, whatever ffmpeg's start cost, a repeat stood in for every
/// frame dropped, so that ffmpeg was given a frame for each of the
/// `frames` pushed.
pub fn assert_kept_up(from: &EncoderStats, done: &EncoderStats, frames: u32, late: u32) {
    assert_eq!(
        dropped_unasked(from, done, late),
        0,
        "frames dropped after ffmpeg had started ({late} of them pushed late): \
         {from:?} to {done:?}"
    );
    assert_eq!(done.frames_repeated, done.frames_dropped, "{done:?}");
    assert_eq!(done.frames_written, u64::from(frames), "{done:?}");
}
