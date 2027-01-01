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
//! Then the same with trouble: the encoder killed mid-show, or told to
//! end (the app starts it again, the receiver gets a second connection
//! and the recording a second file, each of them whole as far as it
//! goes, and the summary and the log name both files with how each
//! ended), and the app stopped by a signal: by `SIGTERM` to the app
//! alone, and by `SIGINT` to its whole process group, as a terminal's
//! Ctrl-C sends it (the recording is finished and whole up to the
//! signal, and the output says nothing else).
//!
//! Releases of ffmpeg differ in what they do when told to end. Most
//! finish their file and exit. Releases 7.0 to 7.1.1, and 8.0, take no
//! notice of one signal where they run without a terminal's input, as
//! the app's ffmpeg does: they go on to the show's end, and only their
//! exit then is a failure's. The test that signals the real ffmpeg takes
//! what that one does, and one more gives the app a stand-in that takes
//! no notice ([`ffmpeg_that_goes_on`]), so that this case is run on
//! every machine whatever ffmpeg it has.
//!
//! These are claims about a show that runs in real time, and a machine
//! that keeps the engine off the CPU cannot give one. The app counts when
//! that happened (ticks started late or skipped, frames the encoder's
//! queue dropped), and its design promises less then: every frame dropped
//! is repaid with a repeat, the picture of a late tick is newer than its
//! sound by the tick's lateness, and both are in step again once the
//! engine has caught up. So the claims are exact for a run whose own
//! counters show every tick on time, and bounded by those promises for
//! one that was starved ([`Load`]): a beep may be outside EBU R37 by what
//! a late tick can cost, and no more beeps than ticks were late. That a
//! show is in step again after a stall is counted to the sample by the
//! engine's own tests, on a clock they control.
//!
//! One thing the app cannot count is a machine whose sleeps end late: a
//! file source then hands out its pictures and its sound late, and to the
//! engine that is simply when they came. The test measures it by itself
//! while each show runs ([`timer`]) and widens every window by what it
//! can cost ([`Load::slop`]): a few milliseconds on a quiet machine,
//! whose worst sleep of a show ends 0.4 to 3 ms late.
//!
//! The same two measures say how many of the clip's flashes a file must
//! hold ([`Load::flashes`]). A flash is three frames long. A machine that
//! keeps time shows every one of them; one whose sleeps end a frame and a
//! half late can hand out all three pictures of a flash between two looks
//! of the engine, and then the flash was never on program: GitHub's Mac
//! runner did that to three flashes of ten in one show, and sleeps 100 ms
//! late (`scripts/coarse_timer.py 100`) to one or two in four shows of
//! nine.
//!
//! Never a real ingest: the receiver is an ffmpeg on a loopback port this
//! test chose. The tests need ffmpeg and ffprobe and skip without them
//! unless `AC_REQUIRE_FFMPEG` is set. They run one at a time (each is a
//! real-time show), since several at once would measure the machine's
//! load.

#![cfg(unix)]

#[path = "end_to_end/media.rs"]
mod media;
#[path = "end_to_end/timer.rs"]
mod timer;

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use ac_proc::Guarded;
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

/// The engine's lag limit (`ac_engine::schedule`): a tick more than this
/// late is skipped, so no picture is further ahead of its sound.
const LAG_LIMIT_MS: f64 = 1000.0;

/// One show at a time.
static SERIAL: Mutex<()> = Mutex::new(());

/// What a run's own counters, and the test's probe of the machine's
/// timer, say of the CPU and the time the show got.
#[derive(Debug, Clone, Copy)]
struct Load {
    /// Ticks the engine started more than half a frame late, and ticks it
    /// skipped after falling too far behind.
    late_ticks: u64,
    /// Frames the encoder's queue dropped, each repaid with a repeat.
    frames_dropped: u64,
    /// How late a sleep ended on this machine while the show ran, at the
    /// worst, in ms ([`timer`]).
    timer_late_ms: f64,
}

impl Load {
    /// The load of the run that printed `summary`, which must be the
    /// latest show started. A count the summary lacks reads as none, which
    /// keeps the claims exact.
    fn of(summary: &serde_json::Value) -> Self {
        let count = |v: &serde_json::Value| v.as_u64().unwrap_or(0);
        let timing = &summary["timing"];
        Self {
            late_ticks: count(&timing["late_ticks"]) + count(&timing["skipped_ticks"]),
            frames_dropped: count(&summary["output"]["frames_dropped"]),
            timer_late_ms: timer::worst_ms(),
        }
    }

    /// Whether the engine was kept off the CPU: not every tick was on time.
    fn starved(&self) -> bool {
        self.late_ticks > 0
    }

    /// The whole frames a picture can slip for the lateness of this
    /// machine's sleeps. The engine keeps its ticks half a frame clear of
    /// the source's frames (`ac_engine::schedule`). Sleeps that end up to
    /// `x` late hand out a picture up to `x` late and leave the engine up
    /// to `x` less sure of where the frames fall: nothing slips while
    /// twice `x` is within that half frame, and beyond it one frame for
    /// each frame's length or part of one.
    fn slips(&self) -> f64 {
        let frame = 1000.0 / FPS;
        ((2.0 * self.timer_late_ms - frame / 2.0) / frame)
            .ceil()
            .max(0.0)
    }

    /// How far a beep may be from its place, either way, for the lateness
    /// of this machine's sleeps alone, in ms ([`timer`]). A picture handed
    /// out late puts its sound early by as much. A session begun on sound
    /// that was handed out late keeps it late, and a source's sound waits
    /// for a sleep of its own and for the picture it goes with, each of
    /// which may end late: twice the lateness. The frames the picture can
    /// slip come on top ([`Load::slips`]).
    fn slop(&self) -> f64 {
        2.0 * self.timer_late_ms + self.slips() * 1000.0 / FPS
    }

    /// EBU R37 as this machine can keep it: how far before and after its
    /// flash a beep may come when its tick ran on time, in ms.
    fn in_step(&self) -> (f64, f64) {
        let slop = self.slop();
        (MAX_AUDIO_EARLY_MS + slop, MAX_AUDIO_LATE_MS + slop)
    }

    /// How far before and after its flash a beep may come, in ms. With
    /// every tick on time that is [`Load::in_step`]. A tick run late shows
    /// the source's newest picture with the sound of its due time, so the
    /// sound may be later by the engine's lag, up to its limit. Earlier it
    /// comes only by the frames that waited in the encoder's queue when it
    /// dropped, which come out later by the repeats owed, at most one for
    /// each frame dropped. (A session begun just after a late tick is not
    /// early: the pacer is told, `ac_engine::audio`.)
    fn window(&self) -> (f64, f64) {
        let (early, late) = self.in_step();
        if !self.starved() {
            return (early, late);
        }
        let repeats_ms = self.frames_dropped as f64 * 1000.0 / FPS;
        (early + repeats_ms, late + LAG_LIMIT_MS)
    }

    /// The most two beeps of one file may differ by before it is drift, in
    /// ms: the one frame the engine may move the picture by on purpose,
    /// and the lateness of this machine's sleeps at each of the two.
    /// `None` for a run that cannot be held to it: one with a tick run
    /// late, or on a machine whose sleeps let the picture slip a frame.
    fn drift_limit(&self) -> Option<f64> {
        let kept_time = !self.starved() && self.slips() == 0.0;
        kept_time.then(|| 1000.0 / FPS + ONSET_ERROR_MS + 2.0 * self.timer_late_ms)
    }

    /// How many of the `whole` flashes that fall within a file it must
    /// hold: all of them on a machine that kept time, and fewer only by
    /// what this run measured.
    ///
    /// A flash is on view from when the source hands out its first
    /// picture until it hands out the first one after it: its three
    /// frames, less how late the first came. The engine takes the
    /// source's newest picture in every tick (and between ticks as often
    /// as its own sleeps let it), and ticks that start on time, at most
    /// half a frame late, are at most a frame and a half apart. So while
    /// this machine's sleeps end less than a frame and a half late, a
    /// flash is on view for longer than two looks can be apart, and one
    /// that no look saw fell in a gap that a tick started late, or
    /// skipped, made: no more flashes are missing than ticks were late.
    /// With sleeps a frame and a half late or more, a flash can pass
    /// between two looks that were both on time, as often as the machine
    /// likes: the file must then hold one, so that the sound is still
    /// measured against a picture.
    fn flashes(&self, whole: usize) -> usize {
        let frame = 1000.0 / FPS;
        let on_view = f64::from(media::FLASH_FRAMES) * frame - self.timer_late_ms;
        if on_view <= 1.5 * frame {
            return 1;
        }
        let late = usize::try_from(self.late_ticks).unwrap_or(usize::MAX);
        whole.saturating_sub(late).max(1)
    }

    /// Checks the encoder's frame counts in the summary's `output`: no
    /// frame dropped with every tick on time; otherwise every frame pushed
    /// was written, a repeat standing in for each one dropped.
    fn check_frames(&self, output: &serde_json::Value, name: &str) {
        if self.starved() {
            assert_eq!(
                output["frames_written"], output["frames_pushed"],
                "{name}: a frame dropped was not repaid ({self:?}): {output}"
            );
        } else {
            assert_eq!(output["frames_dropped"], 0, "{name}: {output}");
        }
    }
}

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
    start_with(show, seconds, None)
}

/// [`start`], the app running `ffmpeg` for its decoders and its encoder
/// when one is given (`AC_FFMPEG`).
fn start_with(show: &Show, seconds: u32, ffmpeg: Option<&Path>) -> App {
    // From here on the machine's timer is watched for this show.
    timer::begin();
    let mut app = command(show, seconds, ffmpeg);
    App(app.start().expect("the app starts"))
}

/// [`start`], the app leading a process group of its own, as a job that
/// a shell starts does. A signal to that group reaches the app and every
/// child it has not given a group of its own, which is what a terminal's
/// Ctrl-C does.
fn start_as_a_job(show: &Show, seconds: u32) -> App {
    use std::os::unix::process::CommandExt;
    timer::begin();
    let mut app = command(show, seconds, None);
    App(app.process_group(0).start().expect("the app starts"))
}

/// The command that runs the app headless on `show` for `seconds`, with
/// `ffmpeg` for its decoders and its encoder when one is given.
fn command(show: &Show, seconds: u32, ffmpeg: Option<&Path>) -> Command {
    let mut app = Command::new(APP);
    if let Some(ffmpeg) = ffmpeg {
        app.env("AC_FFMPEG", ffmpeg);
    }
    app.arg("--config")
        .arg(&show.studio)
        .args(["--headless", "--seconds", &seconds.to_string(), "--record"])
        .arg(&show.record)
        .arg("--log-dir")
        .arg(show.dir.join("logs"))
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    app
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
/// least `min_s` seconds in it from a run under `load`, and returns what
/// it measured.
fn check_file(path: &Path, min_s: f64, load: &Load) -> Measured {
    check_file_at(path, min_s, 0.0, load)
}

/// [`check_file`] for a show whose studio puts the sound `delay_ms` later
/// than the picture (earlier, below zero): the sound is in step when it is
/// that far from the picture.
fn check_file_at(path: &Path, min_s: f64, delay_ms: f64, load: &Load) -> Measured {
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
    // A flash every two seconds: all but the partial ones at the ends,
    // as far as this machine could show them.
    let whole = ((span / media::PERIOD_S).floor() as usize)
        .saturating_sub(1)
        .max(1);
    let wanted = load.flashes(whole);
    assert!(
        offsets.len() >= wanted,
        "{name}: {} beeps matched to flashes, wanted {wanted} ({load:?}; flashes {flashes:?}, beeps {beeps:?})",
        offsets.len()
    );
    let (early, late) = load.window();
    let (lead, lag) = load.in_step();
    let mut outside = 0;
    for &o in &offsets {
        assert!(
            (-early..=late).contains(&(o - delay_ms)),
            "{name}: sound {o:.1} ms off the picture, with a delay of {delay_ms} ms set \
             (-{early:.0} to +{late:.0} around it; EBU R37 is -40 to +60, {load:?}): {offsets:?}"
        );
        let in_step = (-lead..=lag).contains(&(o - delay_ms));
        outside += u64::from(!in_step);
    }
    // Only a tick run late puts a beep outside EBU R37 as this machine
    // can keep it (`Load::in_step`), so there are no more of those than
    // of such ticks: a show a few ticks of which were late is still in
    // step at nearly every beep, and one that is out of step throughout
    // is caught.
    assert!(
        outside <= load.late_ticks,
        "{name}: {outside} beeps outside EBU R37 as this machine can keep it (-{lead:.0} to \
         +{lag:.0} around a delay of {delay_ms} ms, {load:?}): {offsets:?}"
    );
    // The sound is a stream and keeps its place to the sample. The picture
    // is the source's newest at each tick, and the engine may move its
    // ticks by half a frame to keep them off the source's frame boundary;
    // the next such move comes with one picture shown twice, which cancels
    // both (`ac_engine::schedule`). So the picture is at most half a frame
    // newer against the sound, which a flash shows as one whole frame.
    // More than that between two beeps of one file is drift, unless the
    // engine ran late at one of them (the window above bounds that) or
    // the machine's sleeps ended late enough for the picture to slip a
    // frame (`Load::drift_limit`).
    let spread = offsets.iter().copied().fold(f64::MIN, f64::max)
        - offsets.iter().copied().fold(f64::MAX, f64::min);
    assert!(
        load.drift_limit().is_none_or(|limit| spread <= limit),
        "{name}: the sync drifts by {spread:.1} ms ({load:?}): {offsets:?}"
    );
    eprintln!(
        "{name}: {} frames over {span:.2} s, sound minus picture {offsets:.1?} ms \
         (sleeps up to {:.1} ms late)",
        times.len(),
        load.timer_late_ms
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

/// The files of the recording as `output`, a summary's, lists them: each
/// file's name (`(no file)` for a part that left none), its end in a
/// word, and whether the output stopped by itself while it was written.
fn listed(output: &serde_json::Value) -> Vec<(String, String, bool)> {
    let files = output["recordings"].as_array().expect("the list of files");
    files
        .iter()
        .map(|file| {
            let name = file["path"].as_str().map_or_else(
                || "(no file)".to_owned(),
                |path| {
                    let name = Path::new(path).file_name().expect("a file name");
                    name.to_string_lossy().into_owned()
                },
            );
            let end = file["end"].as_str().expect("an end");
            let interrupted = file["interrupted"].as_bool().expect("a flag");
            (name, end.to_owned(), interrupted)
        })
        .collect()
}

/// One listed file: its name, its end in a word, and whether the output
/// stopped by itself while it was written.
fn file(name: &str, end: &str, interrupted: bool) -> (String, String, bool) {
    (name.to_owned(), end.to_owned(), interrupted)
}

/// Everything the app of the show in `dir` wrote to its log files.
fn log_of(dir: &Path) -> String {
    let mut text = String::new();
    for entry in std::fs::read_dir(dir.join("logs")).expect("the log folder") {
        let path = entry.expect("an entry").path();
        text.push_str(&std::fs::read_to_string(path).unwrap_or_default());
    }
    text
}

/// The pids of ffmpeg processes whose command line names `path`.
fn encoders_of(path: &Path) -> Vec<String> {
    // `ps` rather than `/proc`, so that this runs on macOS too; the app's
    // own command line names the path as well, so only ffmpeg counts.
    let out = Command::new("ps")
        .args(["-axo", "pid=,args="])
        .answer()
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

/// The flashes a file must hold: every whole one from a machine that
/// kept time, one fewer for each tick run late or skipped but never none,
/// and one alone once sleeps end so late that a flash can pass between
/// two looks that were on time. (No show runs here.)
#[test]
fn the_flashes_a_file_must_hold_follow_what_the_run_measured() {
    let load = |late_ticks, timer_late_ms| Load {
        late_ticks,
        frames_dropped: 0,
        timer_late_ms,
    };
    for quiet in [0.0, 1.5, 16.0, 49.0] {
        assert_eq!(load(0, quiet).flashes(9), 9, "sleeps {quiet} ms late");
    }
    assert_eq!(load(1, 1.5).flashes(9), 8);
    assert_eq!(load(3, 20.0).flashes(9), 6);
    for many in [8, 9, 10, 474, u64::MAX] {
        assert_eq!(load(many, 1.5).flashes(9), 1, "{many} ticks late");
    }
    for coarse in [51.0, 70.2, 100.3, 133.5, f64::INFINITY] {
        assert_eq!(load(0, coarse).flashes(9), 1, "sleeps {coarse} ms late");
    }
    // Never none: the sound is measured against a picture.
    assert_eq!(load(0, 1.5).flashes(1), 1);
    assert_eq!(load(0, 1.5).flashes(0), 1);
}

#[test]
fn a_show_reaches_the_receiver_and_the_disk_whole_and_in_sync() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let Some(show) = show("sync") else { return };
    let (code, summary) = finish(start(&show, 16), Duration::from_secs(120));
    assert_eq!(code, Some(0), "{summary}");
    assert_eq!(summary["ok"], true, "{summary}");
    let output = &summary["output"];
    let load = Load::of(&summary);
    assert_eq!(output["state"], "finished", "{output}");
    assert_eq!(output["restarts"], 0, "{output}");
    // The recording is one file, which was read as complete.
    let whole = [file("program.mp4", "complete", false)];
    assert_eq!(listed(output), whole, "{output}");
    load.check_frames(output, "sync");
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
    let rec = check_file(&record, 15.0, &load);
    let got = check_file(&received[0], 15.0, &load);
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

/// Writes an ffmpeg for the app into `dir` that takes a second longer to
/// start when it is the file source's audio decoder (the one that writes
/// raw samples to its standard output), and is the real one otherwise.
fn ffmpeg_with_late_sound(dir: &Path) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let path = dir.join("ffmpeg-late-sound");
    let script = "#!/bin/sh\n\
                  case \"$*\" in *' -acodec pcm_f32le '*' pipe:1') sleep 1 ;; esac\n\
                  exec ffmpeg \"$@\"\n";
    std::fs::write(&path, script).expect("the wrapper is written");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
        .expect("the wrapper is made executable");
    path
}

#[test]
fn a_show_whose_sound_starts_a_second_late_is_in_step_all_the_same() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let Some(show) = show("late-sound") else {
        return;
    };
    // The file's audio decoder starts a second after its video decoder
    // (on a busy machine it may by itself), and then delivers the whole
    // second at once: the part the output had put silence in for, and the
    // part from before the output's first frame, which no silence stands
    // for. Before the pacer cut that second part, it stayed in up to the
    // lead limit: every beep of this show was 133 ms late.
    let ffmpeg = ffmpeg_with_late_sound(&show.dir);
    let app = start_with(&show, 14, Some(&ffmpeg));
    let (code, summary) = finish(app, Duration::from_secs(120));
    assert_eq!(code, Some(0), "{summary}");
    assert_eq!(summary["ok"], true, "{summary}");
    let load = Load::of(&summary);
    let Show {
        dir,
        receiver,
        record,
        ..
    } = show;
    let received = receiver.finish();
    assert_eq!(received.len(), 1, "one connection: {received:?}");
    check_file(&record, 12.0, &load);
    check_file(&received[0], 12.0, &load);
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
        let load = Load::of(&summary);
        assert_eq!(output["state"], "finished", "{name}: {output}");
        assert_eq!(output["audio_delay_ms"], delay_ms, "{name}: {output}");
        load.check_frames(output, name);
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
        let rec = check_file_at(&record, 9.0, f64::from(delay_ms), &load);
        let got = check_file_at(&received[0], 9.0, f64::from(delay_ms), &load);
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

/// Writes an ffmpeg for the app into `dir` that is the real one, except
/// that its encoder (the run that reads `pipe:0`) takes no notice of a
/// `SIGTERM`, whatever the real ffmpeg does with one, and exits with 255
/// once the show has ended if it was sent one: what releases 7.0 to
/// 7.1.1, and 8.0, do, on every machine.
///
/// The encoder's process is then a shell with the real ffmpeg beside it.
/// The shell writes its own id down ([`said_pid`]) once a signal finds it
/// ready, counts the signal, waits for its ffmpeg, and exits with 255 if
/// it was signalled and with ffmpeg's own status otherwise.
///
/// A shell gives what it starts beside itself an empty input in place of
/// its own, so the program is handed on as a descriptor of its own (3).
/// A trapped signal ends the shell's `wait` early, so the shell waits
/// again for as long as its ffmpeg is there.
///
/// There is no such stand-in for an ffmpeg that ends when told to: one
/// that takes no notice can only be brought to finish its file by the
/// end of every input, and its sound comes on a connection of its own
/// to the app, which nothing outside the two can close.
fn ffmpeg_that_goes_on(dir: &Path) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let path = dir.join("ffmpeg-that-goes-on");
    let script = "#!/bin/sh\n\
                  case \" $* \" in *' -i pipe:0 '*) ;; *) exec ffmpeg \"$@\" ;; esac\n\
                  told=0\n\
                  trap 'told=1' TERM\n\
                  exec 3<&0\n\
                  ffmpeg \"$@\" <&3 3<&- &\n\
                  encoder=$!\n\
                  echo $$ > \"$0.pid\"\n\
                  while :; do\n\
                  wait \"$encoder\"\n\
                  code=$?\n\
                  kill -0 \"$encoder\" 2>/dev/null || break\n\
                  done\n\
                  [ \"$told\" = 1 ] && exit 255\n\
                  exit \"$code\"\n";
    std::fs::write(&path, script).expect("the stand-in is written");
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755))
        .expect("the stand-in is made executable");
    path
}

/// The process id that the encoder of `stand_in` wrote down
/// ([`ffmpeg_that_goes_on`]), once it has: its shell's, which is the
/// app's ffmpeg to the app. Nothing until the whole line is there.
fn said_pid(stand_in: &Path) -> Vec<String> {
    let mut file = stand_in.as_os_str().to_owned();
    file.push(".pid");
    let said = std::fs::read_to_string(file).unwrap_or_default();
    said.strip_suffix('\n')
        .filter(|pid| !pid.is_empty() && pid.bytes().all(|b| b.is_ascii_digit()))
        .map(str::to_owned)
        .into_iter()
        .collect()
}

/// A show of twenty seconds whose encoder is sent `signal` six seconds
/// in: the real ffmpeg, or the stand-in `ffmpeg` that the app is given
/// for it ([`ffmpeg_that_goes_on`]). Returns the app's exit code and its
/// summary once the show is over.
fn signal_the_encoder_mid_show(
    show: &Show,
    signal: &str,
    ffmpeg: Option<&Path>,
) -> (Option<i32>, serde_json::Value) {
    let app = start_with(show, 20, ffmpeg);
    // Six seconds on air: a start of five seconds counts as a show under
    // way.
    let deadline = Instant::now() + Duration::from_secs(60);
    let mut pids = Vec::new();
    while pids.is_empty() {
        assert!(Instant::now() < deadline, "the encoder never started");
        std::thread::sleep(Duration::from_millis(200));
        pids = match ffmpeg {
            None => encoders_of(&show.record),
            Some(stand_in) => said_pid(stand_in),
        };
    }
    std::thread::sleep(Duration::from_secs(6));
    assert_eq!(pids.len(), 1, "one ffmpeg records: {pids:?}");
    let sent = Command::new("kill")
        .args(["-s", signal, &pids[0]])
        .finish()
        .expect("kill");
    assert!(sent.success());
    finish(app, Duration::from_secs(120))
}

/// What `show` came to when its encoder ended mid-show, from the app's
/// exit code and summary: the output came back on the stream and in a
/// second file, and the summary and the log name both files with how
/// each ended: the first as `first_end` says, in a word and in the log's
/// words, with at least `first_s` seconds in it.
fn the_output_came_back(
    show: Show,
    (code, summary): (Option<i32>, serde_json::Value),
    first_end: (&str, &str),
    first_s: f64,
) {
    assert_eq!(code, Some(0), "{summary}");
    assert_eq!(summary["ok"], true, "a restarted output is ok: {summary}");
    let output = &summary["output"];
    assert_eq!(output["restarts"], 1, "{output}");
    assert_eq!(output["state"], "finished", "{output}");
    let load = Load::of(&summary);
    let Show { dir, receiver, .. } = show;
    let files = recordings(&dir);
    assert_eq!(files.len(), 2, "the first file and the next: {files:?}");
    // The summary names both files and says how each ended: the first
    // stops where its encoder went, and the run's own stop finished the
    // second.
    let (word, words) = first_end;
    assert_eq!(
        listed(output),
        [
            file("program.mp4", word, true),
            file("program-2.mp4", "complete", false)
        ],
        "{output}"
    );
    // So does the log, a line a file, the first at the moment it was read
    // and so before the second.
    let log = log_of(&dir);
    let first = format!("recording {}: {words}", files[0].display());
    let second = format!("recording {}: complete", files[1].display());
    let at = |line: &str| {
        log.find(line)
            .unwrap_or_else(|| panic!("no {line:?} in:\n{log}"))
    };
    assert!(at(&first) < at(&second), "{log}");
    check_file(&files[0], first_s, &load);
    check_file(&files[1], 8.0, &load);
    let received = receiver.finish();
    assert_eq!(
        received.len(),
        2,
        "the stream connected again: {received:?}"
    );
    check_file(&received[0], first_s, &load);
    check_file(&received[1], 8.0, &load);
    let _ = std::fs::remove_dir_all(dir);
}

/// What the output's note quotes of ffmpeg's last errors, when `note` is
/// the one for an ffmpeg that exited with 255 over a recording and a
/// stream it had finished: nothing, or the errors after a colon. `None`
/// for any other note.
///
/// What ffmpeg wrote is the machine's: nothing where the show went well,
/// but on GitHub's virtual Macs every encode of the system's own encoder
/// begins with a line about the machine's video driver, which a show of
/// twenty seconds still has among its last errors when it ends.
fn said_at_a_bad_exit(note: &str) -> Option<&str> {
    let said = note
        .strip_prefix(
            "The recording is complete. As it finished, ffmpeg exited with exit status: 255",
        )?
        .strip_suffix(". The last moments of the stream may not have gone out.")?;
    (said.is_empty() || said.starts_with(": ")).then_some(said)
}

#[test]
fn a_bad_exits_note_is_read_with_and_without_words_of_ffmpegs() {
    let note = |said: &str| {
        format!(
            "The recording is complete. As it finished, ffmpeg exited with exit status: \
             255{said}. The last moments of the stream may not have gone out."
        )
    };
    assert_eq!(said_at_a_bad_exit(&note("")), Some(""));
    // As a virtual Mac of GitHub's had it.
    let driver = ": IOServiceMatchingfailed for: AppleM2ScalerParavirtDriver";
    assert_eq!(said_at_a_bad_exit(&note(driver)), Some(driver));
    // Another status, other words, a note cut short, no note.
    assert_eq!(said_at_a_bad_exit(&note("").replace("255", "1")), None);
    assert_eq!(said_at_a_bad_exit(&note(" and more")), None);
    assert_eq!(said_at_a_bad_exit(&note("5")), None);
    let whole = note("");
    assert_eq!(said_at_a_bad_exit(&whole[..whole.len() - 1]), None);
    assert_eq!(
        said_at_a_bad_exit("The recording is complete. ffmpeg did not finish within 8 s."),
        None
    );
    assert_eq!(said_at_a_bad_exit(""), None);
}

/// What `show` came to when its encoder took no notice of the signal,
/// from the app's exit code and summary: a show like any other, whole
/// and in sync in its one file and its one connection, but for what the
/// output says of ffmpeg's exit, which was a failure's once the show had
/// ended.
fn the_show_went_on(show: Show, (code, summary): (Option<i32>, serde_json::Value)) {
    assert_eq!(code, Some(0), "{summary}");
    assert_eq!(summary["ok"], true, "{summary}");
    let output = &summary["output"];
    let load = Load::of(&summary);
    assert_eq!(output["state"], "finished", "{output}");
    assert_eq!(output["restarts"], 0, "{output}");
    let whole = [file("program.mp4", "complete", false)];
    assert_eq!(listed(output), whole, "{output}");
    load.check_frames(output, "went on");
    assert_eq!(output["stream"]["outages"], 0, "{output}");
    // The signal was counted: ffmpeg's exit says so, and the output
    // passes it on beside a recording that it read as complete. Most
    // ffmpegs wrote no error on the way, and then none may be quoted.
    assert_eq!(output["exit_code"], 255, "{output}");
    let note = output["finish_note"].as_str().unwrap_or_default();
    let said = said_at_a_bad_exit(note).unwrap_or_else(|| panic!("the note: {output}"));
    assert!(
        said.is_empty() || !output["last_error"].is_null(),
        "{said:?} is quoted, and ffmpeg wrote no error: {output}"
    );
    let Show {
        dir,
        receiver,
        record,
        ..
    } = show;
    assert_eq!(recordings(&dir), std::slice::from_ref(&record), "one file");
    let log = log_of(&dir);
    let line = format!("recording {}: complete", record.display());
    assert!(log.contains(&line), "no {line:?} in:\n{log}");
    assert!(!log.contains("stopped unexpectedly"), "{log}");
    let received = receiver.finish();
    assert_eq!(received.len(), 1, "one connection: {received:?}");
    check_file(&record, 19.0, &load);
    check_file(&received[0], 19.0, &load);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn an_encoder_killed_mid_show_comes_back_on_the_stream_and_in_a_second_whole_file() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let Some(show) = show("killed") else { return };
    // As an out-of-memory kill would. The killed encoder's file is whole
    // up to its last fragment. A fragment ends at each keyframe (every
    // 2 s by default), so of the six seconds or more on air at least
    // three must be there. Before the MP4 slave flushed every packet,
    // this file held 28 bytes: on a picture as simple as this one, six
    // seconds of program fitted in ffmpeg's write buffer, and a crash
    // lost all of it.
    let cut = "stops where the output stopped unexpectedly: its last moments may be missing";
    let ended = signal_the_encoder_mid_show(&show, "KILL", None);
    the_output_came_back(show, ended, ("cut", cut), 3.0);
}

#[test]
fn an_encoder_told_to_end_mid_show_leaves_finished_files_and_the_show_goes_on() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let Some(show) = show("ended") else { return };
    // As someone's `killall ffmpeg` would. What ffmpeg does then depends
    // on its release (see the module docs), and this test takes what the
    // one at hand does. Most finish their file and exit as from a
    // failure: the output is started again all the same, and the first
    // file is whole up to there, so that nothing of the six seconds on
    // air is missing but what the encoder had not yet been given. The
    // others take no notice, and the show is in its one file.
    let ended = signal_the_encoder_mid_show(&show, "TERM", None);
    if ended.1["output"]["restarts"] == 0 {
        eprintln!("note: this ffmpeg took no notice of the signal; the show went on");
        the_show_went_on(show, ended);
    } else {
        let whole = "complete up to where the output stopped unexpectedly";
        the_output_came_back(show, ended, ("complete", whole), 5.0);
    }
}

#[test]
fn an_encoder_that_takes_no_notice_when_told_to_end_records_the_whole_show() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let Some(show) = show("goes-on") else { return };
    // The other case, on every machine whatever its ffmpeg does: nothing
    // is lost and nothing is started again; only ffmpeg's exit at the
    // end of the show is a failure's, and the output says so.
    let ffmpeg = ffmpeg_that_goes_on(&show.dir);
    let ended = signal_the_encoder_mid_show(&show, "TERM", Some(&ffmpeg));
    the_show_went_on(show, ended);
}

/// A show of a minute that a signal ends 8 s in: `SIGTERM` to the app
/// alone, or, `from_the_terminal`, `SIGINT` to the process group the app
/// leads. Either way the app exits with 130, its output is finished and
/// has nothing to add, no encoder is left, and the recording and the
/// stream are whole up to the signal.
fn a_signal_ends_the_show(name: &str, from_the_terminal: bool) {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let Some(show) = show(name) else { return };
    let app = if from_the_terminal {
        start_as_a_job(&show, 60)
    } else {
        start(&show, 60)
    };
    let deadline = Instant::now() + Duration::from_secs(60);
    while encoders_of(&show.record).is_empty() {
        assert!(Instant::now() < deadline, "the encoder never started");
        std::thread::sleep(Duration::from_millis(200));
    }
    std::thread::sleep(Duration::from_secs(8));
    let pid = app.0.id().to_string();
    // A group is named by its leader's id with a minus sign before it.
    let (signal, to) = if from_the_terminal {
        ("INT", format!("-{pid}"))
    } else {
        ("TERM", pid)
    };
    let sent = Command::new("kill")
        .args(["-s", signal, "--", &to])
        .finish()
        .unwrap();
    assert!(sent.success(), "kill -s {signal} -- {to}");
    let (code, summary) = finish(app, Duration::from_secs(60));
    assert_eq!(code, Some(130), "{summary}");
    let output = &summary["output"];
    assert_eq!(output["state"], "finished", "{output}");
    // An ffmpeg that the signal reached as well would have ended the
    // recording by itself and exited as from a failure, which a note
    // would say, and the list of files as well.
    assert!(output["finish_note"].is_null(), "{output}");
    let whole = [file("program.mp4", "complete", false)];
    assert_eq!(listed(output), whole, "{output}");
    assert!(encoders_of(&show.record).is_empty(), "no encoder is left");
    let load = Load::of(&summary);
    let Show {
        dir,
        receiver,
        record,
        ..
    } = show;
    let rec = check_file(&record, 7.0, &load);
    let span = rec.times.last().unwrap() - rec.times[0];
    assert!(span < 12.0, "the recording ends at the signal: {span:.2} s");
    let received = receiver.finish();
    assert_eq!(received.len(), 1, "{received:?}");
    check_file(&received[0], 7.0, &load);
    let _ = std::fs::remove_dir_all(dir);
}

#[test]
fn sigterm_mid_show_leaves_a_finished_recording_up_to_the_signal() {
    a_signal_ends_the_show("sigterm", false);
}

#[test]
fn a_terminals_interrupt_mid_show_leaves_a_finished_recording_too() {
    // Ctrl-C goes to every process of the terminal's foreground group.
    // The encoder leads a group of its own, so the app alone ends it.
    a_signal_ends_the_show("ctrl-c", true);
}
