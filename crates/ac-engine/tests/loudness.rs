//! Program loudness through the engine runtime (spec M12): a file source
//! whose embedded audio is a known tone is the program audio of a
//! recording, and the snapshot's meter reads the paced audio the encoder
//! is given. Skipped when ffmpeg is not installed.
//!
//! The engine runs in real time ([`start_real_time`]), not on the tests'
//! sped-up clock. Sped up four times, a machine whose sleeps end 25 ms
//! late is 100 ms late to the engine, which is all the pacer rides out:
//! the pacer then fills in silence, and did in one run of three with
//! such sleeps. In real time it takes sleeps 100 ms late
//! (`scripts/coarse_timer.py`; none with 70), or a machine that stands
//! still for longer, as one of GitHub's did for a third of a second.
//!
//! Silence that the pacer fills in is in what the encoder is given, so
//! it is in the reading, and the pacer counts it. The readings are
//! therefore held to what the tone reads with the silence that this run
//! counted ([`Paced`]): to the tone's own level, a twentieth of a decibel
//! either way, on a machine that keeps time, and to exactly as much less
//! as the counted silence makes it on one that does not. A fixed
//! allowance would be loose on the first machine and still fail on the
//! second. A run that is silence for a third of its first three seconds
//! says too little of the meter and fails with that as its reason.

mod common;

use std::path::PathBuf;
use std::process::Command;

use ac_core::ShotId;
use ac_engine::{DetectorSettings, EngineCommand, EngineSnapshot, OutputState};
use ac_proc::Guarded;
use ac_sources::SourceConfig;

use common::{WAIT, have, start_real_time, studio, temp_path};

/// Crest of the clip's tone, in dBFS: on both channels, so it reads this
/// many LUFS too.
const TONE_DBFS: f64 = -20.0;

/// Writes a 320x180 30 fps clip of `seconds` with a stereo 48 kHz 1 kHz
/// tone at [`TONE_DBFS`]. A whole number of seconds is a whole number of
/// cycles, so the clip loops without a click.
fn tone_clip(seconds: u32) -> PathBuf {
    let path = temp_path("tone.mkv");
    let amplitude = 10f64.powf(TONE_DBFS / 20.0);
    let status = Command::new("ffmpeg")
        .args(["-nostdin", "-hide_banner", "-loglevel", "error", "-y"])
        .args(["-f", "lavfi", "-i"])
        .arg(format!("testsrc=size=320x180:rate=30:duration={seconds}"))
        .args(["-f", "lavfi", "-i"])
        // Two channels in the source itself: ffmpeg would spread a mono
        // tone over a stereo pair at −3 dB each.
        .arg(format!(
            "aevalsrc={amplitude}*sin(2*PI*1000*t)|{amplitude}*sin(2*PI*1000*t):s=48000:d={seconds}"
        ))
        .args(["-c:a", "pcm_s16le", "-c:v", "mpeg4", "-q:v", "4"])
        .arg(&path)
        .finish()
        .expect("ffmpeg runs");
    assert!(status.success(), "ffmpeg could not make the clip");
    path
}

/// The meter's and the clip's sample rate, in Hz.
const RATE: f64 = 48_000.0;

/// How far a reading may be from what the paced audio must read, in dB.
/// A clean tone reads within 0.01 dB of its level; the rest is for the
/// moments the weighting filters take to settle where silence meets the
/// tone.
const TOLERANCE: f64 = 0.05;

/// The most silence a run may have counted by the time its short-term
/// window is full, in seconds: more says too little of the meter.
const MOST_SILENCE: f64 = 1.0;

/// Asserts that the `what` reading of `snap` is within `tol` of `want`.
fn near(snap: &EngineSnapshot, what: &str, got: Option<f64>, want: f64, tol: f64) {
    between(snap, what, got, want - tol, want + tol);
}

/// Asserts that the `what` reading of `snap` is from `low` to `high`.
fn between(snap: &EngineSnapshot, what: &str, got: Option<f64>, low: f64, high: f64) {
    let got = got.unwrap_or_else(|| panic!("no {what} reading: {:?}", snap.output));
    assert!(
        low <= got && got <= high,
        "{what}: {got} is not from {low} to {high}: {:?}",
        snap.output
    );
}

/// What the clip's tone reads over a stretch of which the share `silent`
/// (0 to 1) is silence, in LUFS: the tone's level less the power that
/// the silence takes out of the mean.
fn level(silent: f64) -> f64 {
    TONE_DBFS + 10.0 * (1.0 - silent).log10()
}

/// What a session's pacer had given the encoder when a snapshot was
/// taken, in seconds.
#[derive(Debug, Clone, Copy)]
struct Paced {
    /// Everything: the clip's sound and the silence.
    all: f64,
    /// The silence among it.
    silence: f64,
}

impl Paced {
    /// What the pacer of `snap` counts. The meter must have measured
    /// exactly that much: its timeline is the encoder's.
    fn of(snap: &EngineSnapshot) -> Self {
        let out = &snap.output;
        let stats = out.audio.expect("the session paces audio");
        let frames = stats.pushed + stats.silence;
        let measured = out.loudness.expect("a reading").measured.as_secs_f64();
        assert_eq!((measured * RATE).round() as u64, frames, "{out:?}");
        Self {
            all: frames as f64 / RATE,
            silence: stats.silence as f64 / RATE,
        }
    }

    /// The least and the most that the short-term reading may be: its
    /// window is the last three seconds, and of the silence only what
    /// came before those can be outside it.
    fn short_term(self) -> (f64, f64) {
        /// The short-term window, in seconds.
        const WINDOW: f64 = 3.0;
        let most = self.silence.min(WINDOW);
        let least = (self.silence - (self.all - WINDOW).max(0.0)).max(0.0);
        (
            level(most / WINDOW) - TOLERANCE,
            level(least / WINDOW) + TOLERANCE,
        )
    }

    /// The least and the most that the integrated reading may be. It is
    /// the mean over blocks of 400 ms that begin every 100 ms, so a
    /// moment of silence is in at most four of them; the gate only takes
    /// the quietest blocks out, which raises the mean.
    fn integrated(self) -> (f64, f64) {
        let blocks = ((self.all / 0.1).floor() - 3.0).max(1.0);
        let silent = (4.0 * self.silence / (0.4 * blocks)).min(1.0);
        (level(silent) - TOLERANCE, TONE_DBFS + TOLERANCE)
    }
}

#[test]
fn the_snapshot_meters_the_program_audio() {
    if !have("ffmpeg") {
        eprintln!("skipped: ffmpeg is not installed");
        return;
    }
    let clip = tone_clip(4);
    let record = temp_path("loudness.mp4");
    let mut config = studio(1);
    config.sources[0].input = SourceConfig::File {
        path: clip.clone(),
        loop_playback: true,
        max_width: None,
        audio: true,
        start_s: None,
        duration_s: None,
    };
    config.detector = DetectorSettings::None;
    config.queries.clear();
    config.output.audio_source = Some("stage".into());
    let engine = start_real_time(config);
    let h = engine.handle();
    let wide = ShotId("stage/wide".into());
    let idle = h
        .wait_until(WAIT, |s| s.shot(&wide).is_some_and(|v| v.available))
        .expect("the source delivers frames");
    assert_eq!(idle.output.loudness, None, "no session, no meter");
    h.send(EngineCommand::StartOutput {
        rtmp_url: None,
        record_path: Some(record.clone()),
    })
    .unwrap();
    // The short-term window needs 3 s of program audio.
    let live = h
        .wait_until(WAIT, |s| {
            s.output.state == OutputState::Running
                && s.output.loudness.is_some_and(|l| l.short_term.is_some())
        })
        .expect("the meter fills its short-term window");
    let reading = live.output.loudness.unwrap();
    let paced = Paced::of(&live);
    assert!(
        paced.silence < MOST_SILENCE,
        "the machine kept the sound waiting: {paced:?} is too much silence to read the meter by"
    );
    let (low, high) = paced.short_term();
    between(&live, "short-term", reading.short_term, low, high);
    let (low, high) = paced.integrated();
    between(&live, "integrated", reading.integrated, low, high);
    near(&live, "sample peak", reading.sample_peak, TONE_DBFS, 0.05);
    let (tp, sp) = (reading.true_peak.unwrap(), reading.sample_peak.unwrap());
    assert!(tp >= sp && tp < TONE_DBFS + 3.0, "{tp} vs {sp}");
    // Silence the pacer inserted counts too: the meter's timeline is the
    // encoder's, which follows the video frames pushed.
    let video = live.output.frames_pushed as f64 / 30.0;
    let audio = reading.measured.as_secs_f64();
    assert!(
        (audio - video).abs() < 0.25,
        "{audio} s of audio, {video} s of video"
    );

    h.send(EngineCommand::StopOutput).unwrap();
    let done = h
        .wait_until(WAIT, |s| {
            !matches!(s.output.state, OutputState::Stopping | OutputState::Running)
        })
        .expect("the encoder finishes");
    assert_eq!(
        done.output.state,
        OutputState::Finished,
        "{:?}",
        done.output
    );
    // The session's readings stay, final, after it ends.
    let last = done.output.loudness.expect("the session's readings");
    assert!(last.measured >= reading.measured);
    let (low, high) = Paced::of(&done).integrated();
    between(&done, "integrated", last.integrated, low, high);
    let report = engine.shutdown().unwrap();
    assert_eq!(report.final_snapshot.output.loudness, Some(last));
    let _ = std::fs::remove_file(&record);
    let _ = std::fs::remove_file(&clip);
}
