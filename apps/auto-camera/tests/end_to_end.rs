//! End to end: the built app, run headless on a studio fed by a sync clip
//! (a file source with a white flash and a beep together every two
//! seconds), streams to an RTMP receiver on 127.0.0.1 and records to MP4.
//! What reaches the receiver and what lands on disk are then measured with
//! ffprobe, as a viewer and an editor would get them:
//!
//! * H.264 video at the configured size and 30 fps, and AAC audio;
//! * a frame for every 1/30 s of the run: no gaps or repeats in the
//!   timestamps, and as many frames as the run's length asks;
//! * the picture and the sound together: every beep within EBU R37's
//!   window of its flash (sound at most 40 ms early and 60 ms late), and
//!   no drift: the offsets of one file differ by no more than the one
//!   frame the engine may move the picture by on purpose (see
//!   [`check_file`]);
//! * a file that decodes without a single error.
//!
//! The same measurement proves the sound delay (`output.audio_delay_ms`):
//! a show with one puts every beep that much later against its flash, or
//! earlier for a delay below zero, in the stream and in the recording.
//!
//! Then the same with trouble: the encoder killed mid-show (the app starts
//! it again, the receiver gets a second connection and the recording a
//! second file, each of them whole), and the app stopped by `SIGTERM`
//! (the recording is finished and whole up to the signal).
//!
//! Never a real ingest: the receiver is an ffmpeg on a loopback port this
//! test chose. The tests need ffmpeg and ffprobe and skip without them
//! unless `AC_REQUIRE_FFMPEG` is set. They run one at a time (each is a
//! real-time show), since three at once would measure the machine's load.

#![cfg(unix)]

#[path = "end_to_end/media.rs"]
mod media;

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use media::Receiver;

/// The app built with these tests.
const APP: &str = env!("CARGO_BIN_EXE_auto-camera");

/// Output frame rate of the studio.
const FPS: f64 = 30.0;

/// EBU R37: sound may lead the picture by at most 40 ms ...
const MAX_AUDIO_EARLY_MS: f64 = 40.0;

/// ... and lag it by at most 60 ms.
const MAX_AUDIO_LATE_MS: f64 = 60.0;

/// How exactly a beep's onset is known: its samples at 8 kHz give an
/// eighth of a millisecond, the AAC coding of an onset a millisecond or so.
const ONSET_ERROR_MS: f64 = 2.0;

/// One show at a time.
static SERIAL: Mutex<()> = Mutex::new(());

/// Writes a studio streaming to `url` from a file source playing `clip`,
/// with the lines `more` at the end of its `[output]`.
fn studio(dir: &Path, clip: &Path, url: &str, more: &str) -> PathBuf {
    let path = dir.join("studio.toml");
    let text = format!(
        r#"schema = 1

[[sources]]
id = "cam"
name = "Sync clip"
kind = "file"
path = "{clip}"
loop_playback = true
audio = true

[detector]
kind = "none"

[switcher]
start_on_wide = true

[output]
width = 640
height = 360
fps = 30
video_bitrate_kbps = 1500
audio_source = "cam"
rtmp_url = "{url}"
{more}"#,
        clip = clip.display()
    );
    std::fs::write(&path, text).expect("studio written");
    path
}

/// Everything a test needs: its folder, clip, receiver and studio.
struct Show {
    /// The test's own folder (removed when the test passes).
    dir: PathBuf,
    /// Local RTMP receiver(s).
    receiver: Receiver,
    /// The studio file.
    studio: PathBuf,
    /// Where the app records.
    record: PathBuf,
}

/// Sets up a show in a new folder, or `None` when ffmpeg is missing.
fn show(name: &str) -> Option<Show> {
    show_with(name, "")
}

/// [`show`] with the lines `more` at the end of the studio's `[output]`.
fn show_with(name: &str, more: &str) -> Option<Show> {
    if !media::have("ffmpeg") || !media::have("ffprobe") {
        eprintln!("skipped: ffmpeg or ffprobe is not installed");
        return None;
    }
    let dir = media::temp_dir(name);
    let clip = dir.join("sync.mp4");
    media::write_sync_clip(&clip, 20);
    let receiver = Receiver::start(&dir);
    let studio = studio(&dir, &clip, &receiver.url, more);
    let record = dir.join("program.mp4");
    Some(Show {
        dir,
        receiver,
        studio,
        record,
    })
}

/// The app under test. Killed and reaped when dropped, so a test that
/// fails half way leaves no show running: the app's encoder reads the
/// program from the app and ends with it.
struct App(Child);

impl Drop for App {
    fn drop(&mut self) {
        // Both fail harmlessly for an app that has already been waited for.
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// Starts the app headless on `show` for `seconds`.
fn start(show: &Show, seconds: u32) -> App {
    let child = Command::new(APP)
        .arg("--config")
        .arg(&show.studio)
        .args(["--headless", "--seconds", &seconds.to_string(), "--record"])
        .arg(&show.record)
        .arg("--log-dir")
        .arg(show.dir.join("logs"))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("the app starts");
    App(child)
}

/// Waits up to `limit` for the app to exit (killing it after) and returns
/// its exit code and its JSON summary.
fn finish(mut app: App, limit: Duration) -> (Option<i32>, serde_json::Value) {
    let child = &mut app.0;
    let deadline = Instant::now() + limit;
    let status = loop {
        if let Some(status) = child.try_wait().expect("try_wait") {
            break Some(status);
        }
        if Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            break None;
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let mut out = String::new();
    let mut err = String::new();
    use std::io::Read;
    let _ = child.stdout.take().unwrap().read_to_string(&mut out);
    let _ = child.stderr.take().unwrap().read_to_string(&mut err);
    assert!(
        status.is_some(),
        "the app did not exit in time; stderr:\n{err}"
    );
    let summary = serde_json::from_str(&out)
        .unwrap_or_else(|e| panic!("no JSON summary ({e}); stdout:\n{out}\nstderr:\n{err}"));
    (status.and_then(|s| s.code()), summary)
}

/// What one output file was measured as.
#[derive(Debug)]
struct Measured {
    /// Video frame times.
    times: Vec<f64>,
    /// Audio minus picture, per beep, in ms.
    offsets: Vec<f64>,
}

/// Checks the streams, timing, sync and decoding of `path`, expecting at
/// least `min_s` seconds in it, and returns what it measured.
fn check_file(path: &Path, min_s: f64) -> Measured {
    check_file_at(path, min_s, 0.0)
}

/// [`check_file`] for a show whose studio puts the sound `delay_ms` later
/// than the picture (earlier, below zero): the sound is in step when it is
/// that far from the picture.
fn check_file_at(path: &Path, min_s: f64, delay_ms: f64) -> Measured {
    let name = path.display();
    let streams = media::streams(path);
    let video: Vec<_> = streams.iter().filter(|s| s.width > 0).collect();
    let audio: Vec<_> = streams.iter().filter(|s| s.sample_rate > 0).collect();
    assert_eq!(video.len(), 1, "{name}: one video stream: {streams:?}");
    assert_eq!(audio.len(), 1, "{name}: one audio stream: {streams:?}");
    assert_eq!(
        (
            video[0].codec.as_str(),
            video[0].width,
            video[0].height,
            video[0].rate.as_str()
        ),
        ("h264", 640, 360, "30/1"),
        "{name}"
    );
    assert_eq!(audio[0].codec, "aac", "{name}");
    let (errors, first) = media::decode_errors(path);
    assert_eq!(errors, 0, "{name} does not decode cleanly:\n{first}");

    let frames = media::frames(path);
    // The recording's first frame is put at 0 even when the encode's
    // first picture came 21 ms after its first sound (a fragmented MP4 has
    // no edit list to say so; the FLV keeps 0.021): it shows a little
    // longer, and the grid of 1/30 s starts at the second frame.
    let times: Vec<f64> = frames.iter().skip(1).map(|f| f.0).collect();
    let span = times.last().copied().unwrap_or(0.0) - times.first().copied().unwrap_or(0.0);
    assert!(
        span + 1.0 / FPS >= min_s,
        "{name}: {span:.2} s of video, wanted {min_s} s"
    );
    // One frame per 1/30 s: count against span, and every step one frame.
    let expected = (span * FPS).round() as usize + 1;
    assert_eq!(times.len(), expected, "{name}: frames for {span:.3} s");
    for w in times.windows(2) {
        let step = (w[1] - w[0]) * FPS;
        assert!(
            (step - 1.0).abs() < 0.35,
            "{name}: a frame step of {:.1} ms at {:.3} s",
            (w[1] - w[0]) * 1000.0,
            w[0]
        );
    }

    // A file starts somewhere in the clip's loop, so a flash or beep cut
    // at the start is no onset: only those half a second in or later count.
    let first = frames.first().map_or(0.0, |f| f.0) + 0.5;
    let flashes: Vec<f64> = media::flash_onsets(&frames)
        .into_iter()
        .filter(|&t| t >= first)
        .collect();
    let beeps: Vec<f64> = media::beep_onsets(path)
        .into_iter()
        .filter(|&t| t >= first)
        .collect();
    let offsets = media::av_offsets_ms(&flashes, &beeps);
    // A flash every two seconds: all but the partial ones at the ends.
    let wanted = ((span / media::PERIOD_S).floor() as usize)
        .saturating_sub(1)
        .max(1);
    assert!(
        offsets.len() >= wanted,
        "{name}: {} beeps matched to flashes, wanted {wanted} (flashes {flashes:?}, beeps {beeps:?})",
        offsets.len()
    );
    for &o in &offsets {
        assert!(
            (-MAX_AUDIO_EARLY_MS..=MAX_AUDIO_LATE_MS).contains(&(o - delay_ms)),
            "{name}: sound {o:.1} ms off the picture, with a delay of {delay_ms} ms set \
             (EBU R37: -40 to +60 around it): {offsets:?}"
        );
    }
    // The sound is a stream and keeps its place to the sample. The picture
    // is the source's newest at each tick, and the engine may move its
    // ticks by half a frame to keep them off the source's frame boundary;
    // the next such move comes with one picture shown twice, which cancels
    // both (`ac_engine::schedule`). So the picture is at most half a frame
    // newer against the sound, which a flash shows as one whole frame.
    // More than that between two beeps of one file is drift.
    let spread = offsets.iter().copied().fold(f64::MIN, f64::max)
        - offsets.iter().copied().fold(f64::MAX, f64::min);
    assert!(
        spread <= 1000.0 / FPS + ONSET_ERROR_MS,
        "{name}: the sync drifts by {spread:.1} ms: {offsets:?}"
    );
    eprintln!(
        "{name}: {} frames over {span:.2} s, sound minus picture {offsets:.1?} ms",
        times.len()
    );
    Measured { times, offsets }
}

/// The recordings in `dir`: `program.mp4` and its numbered siblings.
fn recordings(dir: &Path) -> Vec<PathBuf> {
    let mut v: Vec<PathBuf> = std::fs::read_dir(dir)
        .expect("dir")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("program") && n.ends_with(".mp4"))
        })
        .collect();
    // program.mp4, then program-2.mp4, program-3.mp4 ... (a plain sort
    // would put "-" before ".").
    v.sort_by_key(|p| (p.as_os_str().len(), p.clone()));
    v
}

/// The pids of ffmpeg processes whose command line names `path`.
fn encoders_of(path: &Path) -> Vec<String> {
    // `ps` rather than `/proc`, so that this runs on macOS too; the app's
    // own command line names the path as well, so only ffmpeg counts.
    let out = Command::new("ps")
        .args(["-axo", "pid=,args="])
        .output()
        .expect("ps runs");
    let wanted = path.display().to_string();
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .filter_map(|line| {
            let (pid, args) = line.trim().split_once(' ')?;
            let program = args.split_whitespace().next()?;
            (program.ends_with("ffmpeg") && args.contains(&wanted)).then(|| pid.to_owned())
        })
        .collect()
}

#[test]
fn a_show_reaches_the_receiver_and_the_disk_whole_and_in_sync() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let Some(show) = show("sync") else { return };
    let (code, summary) = finish(start(&show, 16), Duration::from_secs(120));
    assert_eq!(code, Some(0), "{summary}");
    assert_eq!(summary["ok"], true, "{summary}");
    let output = &summary["output"];
    assert_eq!(output["state"], "finished", "{output}");
    assert_eq!(output["restarts"], 0, "{output}");
    assert_eq!(output["frames_dropped"], 0, "{output}");
    assert_eq!(output["stream"]["outages"], 0, "{output}");
    assert!(
        !output["rtmp_url"]
            .as_str()
            .unwrap_or("")
            .contains("test-stream-key"),
        "the summary hides the stream key: {output}"
    );
    let Show {
        dir,
        receiver,
        record,
        ..
    } = show;
    let received = receiver.finish();
    assert_eq!(received.len(), 1, "one connection: {received:?}");
    let rec = check_file(&record, 15.0);
    let got = check_file(&received[0], 15.0);
    // The stream and the recording are one encode: the same frames.
    let pushed = output["frames_written"].as_u64().unwrap_or(0) as usize;
    assert_eq!(
        rec.times.len() + 1,
        pushed,
        "every frame written is in the file"
    );
    assert!(
        got.times.len().abs_diff(rec.times.len()) <= 1,
        "stream {} frames, recording {}",
        got.times.len(),
        rec.times.len()
    );
    let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
    assert!(
        (mean(&got.offsets) - mean(&rec.offsets)).abs() < 5.0,
        "the stream's sync is the recording's: {:?} {:?}",
        got.offsets,
        rec.offsets
    );
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn a_sound_delay_moves_the_sound_against_the_picture_in_the_stream_and_the_file() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // Later by 240 ms is all sound held back. Earlier by 120 ms is the
    // picture held for four frames (133.3 ms) and the sound for the
    // 13.3 ms that is too much. This test sees that each figure moves the
    // sound the right way by about that much, in the stream and in the
    // file; its window is too wide for the 13.3 ms, which the engine's
    // own tests count to the sample.
    for (name, delay_ms) in [("sound-later", 240_i32), ("picture-later", -120)] {
        let more = format!("audio_delay_ms = {delay_ms}\n");
        let Some(show) = show_with(name, &more) else {
            return;
        };
        let (code, summary) = finish(start(&show, 10), Duration::from_secs(120));
        assert_eq!(code, Some(0), "{name}: {summary}");
        assert_eq!(summary["ok"], true, "{name}: {summary}");
        let output = &summary["output"];
        assert_eq!(output["state"], "finished", "{name}: {output}");
        assert_eq!(output["audio_delay_ms"], delay_ms, "{name}: {output}");
        assert_eq!(output["frames_dropped"], 0, "{name}: {output}");
        let Show {
            dir,
            receiver,
            record,
            ..
        } = show;
        let received = receiver.finish();
        assert_eq!(received.len(), 1, "{name}: one connection: {received:?}");
        // Without the delay these fail: a show's own sound is 3 to 47 ms
        // behind its picture, far outside the window around either delay.
        let rec = check_file_at(&record, 9.0, f64::from(delay_ms));
        let got = check_file_at(&received[0], 9.0, f64::from(delay_ms));
        let mean = |v: &[f64]| v.iter().sum::<f64>() / v.len() as f64;
        assert!(
            (mean(&got.offsets) - mean(&rec.offsets)).abs() < 5.0,
            "{name}: the stream's sync is the recording's: {:?} {:?}",
            got.offsets,
            rec.offsets
        );
        // Holding the picture back costs no frame: one for every 1/30 s.
        let pushed = output["frames_written"].as_u64().unwrap_or(0) as usize;
        assert_eq!(rec.times.len() + 1, pushed, "{name}: every frame written");
        let _ = std::fs::remove_dir_all(dir);
    }
}

#[test]
fn an_encoder_killed_mid_show_comes_back_on_the_stream_and_in_a_second_whole_file() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let Some(show) = show("killed") else { return };
    let app = start(&show, 20);
    // Six seconds on air (a start of five seconds counts as a show under
    // way), then kill it as an out-of-memory kill would.
    let deadline = Instant::now() + Duration::from_secs(60);
    let mut pids = Vec::new();
    while pids.is_empty() {
        assert!(Instant::now() < deadline, "the encoder never started");
        std::thread::sleep(Duration::from_millis(200));
        pids = encoders_of(&show.record);
    }
    std::thread::sleep(Duration::from_secs(6));
    assert_eq!(pids.len(), 1, "one ffmpeg records: {pids:?}");
    let killed = Command::new("kill")
        .args(["-KILL", &pids[0]])
        .status()
        .expect("kill");
    assert!(killed.success());
    let (code, summary) = finish(app, Duration::from_secs(120));
    assert_eq!(code, Some(0), "{summary}");
    assert_eq!(summary["ok"], true, "a restarted output is ok: {summary}");
    assert_eq!(summary["output"]["restarts"], 1, "{}", summary["output"]);
    let Show { dir, receiver, .. } = show;
    let files = recordings(&dir);
    assert_eq!(files.len(), 2, "the killed file and the next: {files:?}");
    // The killed encoder's file is whole up to its last fragment. A
    // fragment ends at each keyframe (every 2 s by default), so of the six
    // seconds or more on air at least three must be there. Before the MP4
    // slave flushed every packet, this file held 28 bytes: on a picture as
    // simple as this one, six seconds of program fitted in ffmpeg's write
    // buffer, and a crash lost all of it.
    check_file(&files[0], 3.0);
    check_file(&files[1], 8.0);
    let received = receiver.finish();
    assert_eq!(
        received.len(),
        2,
        "the stream connected again: {received:?}"
    );
    check_file(&received[0], 3.0);
    check_file(&received[1], 8.0);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn sigterm_mid_show_leaves_a_finished_recording_up_to_the_signal() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let Some(show) = show("sigterm") else { return };
    let app = start(&show, 60);
    let deadline = Instant::now() + Duration::from_secs(60);
    while encoders_of(&show.record).is_empty() {
        assert!(Instant::now() < deadline, "the encoder never started");
        std::thread::sleep(Duration::from_millis(200));
    }
    std::thread::sleep(Duration::from_secs(8));
    let pid = app.0.id().to_string();
    assert!(
        Command::new("kill")
            .args(["-TERM", &pid])
            .status()
            .unwrap()
            .success()
    );
    let (code, summary) = finish(app, Duration::from_secs(60));
    assert_eq!(code, Some(130), "{summary}");
    assert_eq!(
        summary["output"]["state"], "finished",
        "{}",
        summary["output"]
    );
    assert!(encoders_of(&show.record).is_empty(), "no encoder is left");
    let Show {
        dir,
        receiver,
        record,
        ..
    } = show;
    let rec = check_file(&record, 7.0);
    let span = rec.times.last().unwrap() - rec.times[0];
    assert!(span < 12.0, "the recording ends at the signal: {span:.2} s");
    let received = receiver.finish();
    assert_eq!(received.len(), 1, "{received:?}");
    check_file(&received[0], 7.0);
    let _ = std::fs::remove_dir_all(dir);
}
