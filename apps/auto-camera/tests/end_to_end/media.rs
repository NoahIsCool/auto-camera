//! Media helpers for the end-to-end tests: a sync clip, a local RTMP
//! receiver, and measurements of what came out, all through the ffmpeg and
//! ffprobe on `PATH`.
//!
//! The sync clip is black with a white flash of three frames every two
//! seconds, and silent with a 1 kHz beep of 0.1 s starting on the same
//! instant. In anything made from it the flashes and beeps must still line
//! up: [`flash_onsets`] reads each frame's mean brightness with ffprobe's
//! `signalstats` and [`beep_onsets`] reads the audio as 8 kHz mono samples,
//! so each onset is known to a frame (33 ms) and to an eighth of a
//! millisecond respectively. The clip itself measures 0.1 ms (the first
//! sample over the threshold), which takes two things. The beep is gated
//! per sample (`aevalsrc`): a `volume` filter switches only between its
//! frames of 1024 samples, which put the beeps up to 16 ms after their
//! flashes, in a cycle of four. And the flash is counted in frames
//! (`mod(n, 60) < 3`): `mod(t, 2) < 0.1` holds for a fourth frame from four
//! seconds on, where 123/30 less 4 rounds to just under 0.1.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use ac_proc::Guarded;

/// Seconds between flashes (and between beeps) in the sync clip.
pub const PERIOD_S: f64 = 2.0;

/// Frame rate of the sync clip.
const CLIP_FPS: u32 = 30;

/// Frames a flash lasts.
pub const FLASH_FRAMES: u32 = 3;

/// True when `tool -version` runs. When it does not and `AC_REQUIRE_FFMPEG`
/// is set (CI), panics instead of letting the caller skip.
pub fn have(tool: &str) -> bool {
    let found = Command::new(tool)
        .arg("-version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .finish()
        .is_ok_and(|s| s.success());
    let required = std::env::var_os("AC_REQUIRE_FFMPEG").is_some_and(|v| !v.is_empty() && v != "0");
    assert!(
        found || !required,
        "{tool} is not installed, and AC_REQUIRE_FFMPEG says it must be"
    );
    found
}

/// A fresh, empty folder of its own in the temp directory, its name
/// ending in `name`. The name holds the number of the call: the time
/// alone does not tell two tests apart that start together on a clock
/// that moves in steps of a microsecond, as a Mac's does.
pub fn temp_dir(name: &str) -> PathBuf {
    static CALLS: AtomicU64 = AtomicU64::new(0);
    let call = CALLS.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let dir = std::env::temp_dir().join(format!(
        "auto-camera-e2e-{}-{nanos}-{call}-{name}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).expect("temp dir");
    dir
}

/// A loopback TCP port that nothing listened on a moment ago.
pub fn free_port() -> u16 {
    std::net::TcpListener::bind("127.0.0.1:0")
        .and_then(|l| l.local_addr())
        .map(|a| a.port())
        .expect("a free port")
}

/// Writes the sync clip (640x360, 30 fps, H.264 and AAC at 48 kHz) of
/// `seconds` to `path`.
pub fn write_sync_clip(path: &Path, seconds: u32) {
    let period = (PERIOD_S * f64::from(CLIP_FPS)).round() as u32;
    let video = format!(
        "color=c=black:s=640x360:r={CLIP_FPS}:d={seconds}[b];\
         color=c=white:s=640x360:r={CLIP_FPS}:d={seconds}[w];\
         [b][w]overlay=enable='lt(mod(n\\,{period})\\,{FLASH_FRAMES})'"
    );
    let audio = format!(
        "aevalsrc=exprs='sin(2*PI*1000*t)*lt(mod(t\\,{PERIOD_S})\\,0.1)':\
         sample_rate=48000:duration={seconds}"
    );
    let status = Command::new("ffmpeg")
        .args([
            "-v", "error", "-y", "-f", "lavfi", "-i", &video, "-f", "lavfi", "-i", &audio,
        ])
        .args([
            "-c:v",
            "libx264",
            "-preset",
            "ultrafast",
            "-g",
            "30",
            "-pix_fmt",
            "yuv420p",
        ])
        .args(["-c:a", "aac", "-shortest"])
        .arg(path)
        .finish()
        .expect("ffmpeg runs");
    assert!(status.success(), "the sync clip was not written");
}

/// One stream's facts as ffprobe reports them.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Stream {
    /// Codec name, such as `h264` or `aac`.
    pub codec: String,
    /// Frame rate as a fraction, such as `30/1` (video only).
    pub rate: String,
    /// Width in pixels (video only).
    pub width: u32,
    /// Height in pixels (video only).
    pub height: u32,
    /// Sample rate in Hz (audio only).
    pub sample_rate: u32,
}

/// The video and audio streams of `path`, in file order.
pub fn streams(path: &Path) -> Vec<Stream> {
    let out = Command::new("ffprobe")
        .args(["-v", "error", "-show_entries"])
        .arg("stream=codec_type,codec_name,r_frame_rate,width,height,sample_rate")
        .args(["-of", "compact=p=0:nk=0"])
        .arg(path)
        .answer()
        .expect("ffprobe runs");
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|line| {
            let mut s = Stream::default();
            for field in line.split('|') {
                let (k, v) = field.split_once('=').unwrap_or((field, ""));
                match k {
                    "codec_name" => s.codec = v.to_owned(),
                    "r_frame_rate" => s.rate = v.to_owned(),
                    "width" => s.width = v.parse().unwrap_or(0),
                    "height" => s.height = v.parse().unwrap_or(0),
                    "sample_rate" => s.sample_rate = v.parse().unwrap_or(0),
                    _ => {}
                }
            }
            s
        })
        .collect()
}

/// Presentation times in seconds of every decoded video frame of `path`,
/// with each frame's mean luma (0 to 255).
pub fn frames(path: &Path) -> Vec<(f64, f64)> {
    let graph = format!("movie='{}',signalstats", lavfi_escape(path));
    let out = Command::new("ffprobe")
        .args(["-v", "error", "-f", "lavfi", "-i", &graph])
        .args([
            "-show_entries",
            "frame=pts_time:frame_tags=lavfi.signalstats.YAVG",
        ])
        .args(["-of", "csv=p=0"])
        .answer()
        .expect("ffprobe runs");
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|line| {
            let mut it = line.split(',');
            Some((it.next()?.parse().ok()?, it.next()?.parse().ok()?))
        })
        .collect()
}

/// Escapes a path for a `movie=` source inside single quotes.
fn lavfi_escape(path: &Path) -> String {
    path.display()
        .to_string()
        .replace('\\', "\\\\")
        .replace('\'', "\\'")
}

/// Times at which the picture turns from dark to bright (mean luma
/// crossing 128 upwards), from [`frames`].
pub fn flash_onsets(frames: &[(f64, f64)]) -> Vec<f64> {
    let mut prev = 0.0;
    let mut out = Vec::new();
    for &(t, y) in frames {
        if y > 128.0 && prev <= 128.0 {
            out.push(t);
        }
        prev = y;
    }
    out
}

/// Sample rate the audio is decoded at for [`beep_onsets`].
const ONSET_RATE: u32 = 8000;

/// Times at which a beep starts in the first audio stream of `path`: the
/// first sample above a quarter of the beep's level after at least 0.5 s
/// below it. Times count from the file's start time, as the video's do.
pub fn beep_onsets(path: &Path) -> Vec<f64> {
    let out = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(path)
        .args(["-map", "0:a:0", "-ac", "1", "-ar", &ONSET_RATE.to_string()])
        .args(["-f", "s16le", "-"])
        .answer()
        .expect("ffmpeg runs");
    let samples: Vec<i16> = out
        .stdout
        .chunks_exact(2)
        .map(|b| i16::from_le_bytes([b[0], b[1]]))
        .collect();
    let peak = samples.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0);
    let threshold = (peak / 4).max(64);
    let start = audio_start(path);
    let quiet_needed = (ONSET_RATE / 2) as usize;
    let mut quiet = quiet_needed;
    let mut out = Vec::new();
    for (i, s) in samples.iter().enumerate() {
        if s.unsigned_abs() > threshold {
            if quiet >= quiet_needed {
                out.push(start + i as f64 / f64::from(ONSET_RATE));
            }
            quiet = 0;
        } else {
            quiet += 1;
        }
    }
    out
}

/// Start time in seconds of the first audio stream of `path`.
fn audio_start(path: &Path) -> f64 {
    let out = Command::new("ffprobe")
        .args(["-v", "error", "-select_streams", "a:0"])
        .args(["-show_entries", "stream=start_time", "-of", "csv=p=0"])
        .arg(path)
        .answer()
        .expect("ffprobe runs");
    String::from_utf8_lossy(&out.stdout)
        .trim()
        .parse()
        .unwrap_or(0.0)
}

/// For each beep that has a flash within half a period, the beep's time
/// minus the flash's in milliseconds: positive when the sound is late.
pub fn av_offsets_ms(flashes: &[f64], beeps: &[f64]) -> Vec<f64> {
    beeps
        .iter()
        .filter_map(|&b| {
            let f = flashes
                .iter()
                .copied()
                .min_by(|x, y| (x - b).abs().total_cmp(&(y - b).abs()))?;
            ((b - f).abs() < PERIOD_S / 2.0).then_some((b - f) * 1000.0)
        })
        .collect()
}

/// Number of errors ffmpeg reports decoding every frame of `path`, with
/// the first few of them.
pub fn decode_errors(path: &Path) -> (usize, String) {
    let out = Command::new("ffmpeg")
        .args(["-v", "error", "-i"])
        .arg(path)
        .args(["-f", "null", "-"])
        .answer()
        .expect("ffmpeg runs");
    let text = String::from_utf8_lossy(&out.stderr).into_owned();
    let n = text.lines().filter(|l| !l.trim().is_empty()).count();
    let n = if out.status.success() { n } else { n.max(1) };
    (n, text.lines().take(5).collect::<Vec<_>>().join("\n"))
}

/// Local RTMP receivers on one port, one after the other: each accepts one
/// publisher and copies what it sends into its own numbered FLV file, so a
/// publisher that reconnects lands in the next file. Dropping it stops the
/// receivers it started (and only those).
pub struct Receiver {
    /// The URL to publish to.
    pub url: String,
    /// Files written so far, in order.
    files: std::sync::Arc<std::sync::Mutex<Vec<PathBuf>>>,
    /// Tells the respawning thread to stop.
    stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    /// The respawning thread.
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Receiver {
    /// Starts receivers on a free port, writing `dir/received-N.flv`, and
    /// waits until the first one listens.
    pub fn start(dir: &Path) -> Self {
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::{Arc, Mutex};
        let port = free_port();
        let url = format!("rtmp://127.0.0.1:{port}/live/test-stream-key");
        let files = Arc::new(Mutex::new(Vec::new()));
        let stop = Arc::new(AtomicBool::new(false));
        let (dir, u, f, s) = (dir.to_path_buf(), url.clone(), files.clone(), stop.clone());
        let thread = std::thread::spawn(move || {
            let mut n = 0;
            while !s.load(Ordering::SeqCst) {
                n += 1;
                let file = dir.join(format!("received-{n}.flv"));
                let mut child = listen(&u, &file);
                f.lock().unwrap().push(file);
                while child.try_wait().ok().flatten().is_none() {
                    if s.load(Ordering::SeqCst) {
                        // Give a publisher that is ending a moment to finish.
                        std::thread::sleep(Duration::from_millis(500));
                        let _ = child.kill();
                    }
                    std::thread::sleep(Duration::from_millis(20));
                }
                let _ = child.wait();
            }
        });
        // Built before the wait, so that a receiver that never listens is
        // stopped by the drop.
        let receiver = Self {
            url,
            files,
            stop,
            thread: Some(thread),
        };
        // A receiver takes one publisher, so asking whether it listens by
        // connecting would end its session. Ask by trying to take its port
        // instead, which fails exactly while someone holds it. (A receiver
        // whose own attempt at the port meets this probe fails, and the
        // thread above starts the next.)
        let deadline = Instant::now() + Duration::from_secs(10);
        while std::net::TcpListener::bind(("127.0.0.1", port)).is_ok() {
            assert!(Instant::now() < deadline, "the receiver never listened");
            std::thread::sleep(Duration::from_millis(50));
        }
        receiver
    }

    /// Stops the receivers and returns the files that hold any video.
    pub fn finish(mut self) -> Vec<PathBuf> {
        self.halt();
        let files = self.files.lock().unwrap().clone();
        files
            .into_iter()
            .filter(|f| std::fs::metadata(f).is_ok_and(|m| m.len() > 0))
            .filter(|f| streams(f).iter().any(|s| s.codec == "h264"))
            .collect()
    }

    /// Stops the respawning thread and its receiver.
    fn halt(&mut self) {
        self.stop.store(true, std::sync::atomic::Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for Receiver {
    fn drop(&mut self) {
        self.halt();
    }
}

/// One ffmpeg that listens for one RTMP publisher on `url` and copies it
/// into `file`.
fn listen(url: &str, file: &Path) -> Child {
    Command::new("ffmpeg")
        .args([
            "-v", "error", "-y", "-listen", "1", "-timeout", "60", "-i", url,
        ])
        .args(["-c", "copy", "-f", "flv"])
        .arg(file)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .start()
        .expect("ffmpeg starts")
}

#[test]
fn temporary_folders_of_one_name_differ_whatever_the_clock_reads() {
    // With the clock's reading struck out of each name, the field after
    // the process's id, the names must still differ: the time alone
    // does not tell apart two tests that start together, and a look at
    // whole names would pass on a fine clock by luck.
    let pid = format!("-{}-", std::process::id());
    let mut seen = std::collections::HashSet::new();
    for _ in 0..50 {
        let path = temp_dir("same");
        std::fs::remove_dir(&path).expect("the folder was made, and is empty");
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let (before, after) = name.split_once(&pid).expect("the process's id");
        let (_time, rest) = after.split_once('-').expect("the time");
        assert!(rest.ends_with("-same"), "{name} has nothing but the time");
        let timeless = format!("{before}{pid}{rest}");
        assert!(seen.insert(timeless), "only the time tells {name} apart");
    }
}
