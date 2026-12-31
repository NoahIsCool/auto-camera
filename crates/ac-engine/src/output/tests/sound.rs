//! The program's sound through the controller: the mute, the sound
//! offset's two lines and the meter, as a session sees them.
//!
//! The path's own rules are tested where they are made ([`super::super::sound`],
//! [`super::super::delay`], [`super::super::mute`]). Here: that the
//! controller builds the lines for every encoder from the session's own
//! rate and the output's own frame rate, knows when sound flows (a mute
//! with no encoder taking sound has nothing to fade), lets held pictures
//! go when a session ends, and measures what the encoder is given, not
//! what came in.

use std::sync::Arc;

use ac_core::SourceId;
use ac_media::{AudioBlock, VideoFrame};

use super::*;
use crate::audio::PacedAudio;

/// CD-rate stereo, to tell a rate that is used from 48 kHz assumed.
const CD: AudioFormat = AudioFormat {
    sample_rate: 44_100,
    channels: 2,
};

/// A stereo block of `frames` sample frames at `format`'s rate, every
/// sample 1.
fn ones(format: AudioFormat, frames: usize) -> AudioBlock {
    AudioBlock {
        source: SourceId("board".into()),
        seq: 0,
        pts: Duration::ZERO,
        sample_rate: format.sample_rate,
        channels: format.channels,
        samples: vec![1.0f32; frames * usize::from(format.channels)].into(),
    }
}

/// A program frame of the test settings' size.
pub(super) fn picture(seq: u64) -> VideoFrame {
    let data: Arc<[u8]> = vec![0u8; 64 * 36 * 4].into();
    VideoFrame::new(
        SourceId("program".into()),
        seq,
        Duration::ZERO,
        64,
        36,
        data,
    )
    .unwrap()
}

/// What the controller's sound path gives for one block of 480 sample
/// frames of ones: the sample frames that are still sound, of 480.
fn sound_let_through(c: &mut OutputController) -> usize {
    let out = c.sound.pass(vec![PacedAudio::Block(ones(CD, 480))]);
    out.iter()
        .map(|item| match item {
            PacedAudio::Block(b) => b.samples.iter().step_by(2).filter(|s| **s != 0.0).count(),
            PacedAudio::Silence(_) => 0,
        })
        .sum()
}

#[test]
fn the_mute_is_the_operators_and_shows_in_the_view() {
    let mut c = OutputController::new(settings());
    assert!(!c.view().muted, "not muted until asked");
    c.set_muted(true);
    assert!(c.view().muted);
    // No sound flows, so there is nothing to fade: the mute is reached
    // at once, and a session that starts now is silent from its start.
    assert_eq!(sound_let_through(&mut c), 0);
    // A start that fails (this ffmpeg does not exist) leaves it on.
    c.start(None, Some("/tmp/x.mp4".into()), None).unwrap();
    wait_for(&mut c, |s| matches!(s, OutputState::Failed(_)));
    assert!(c.view().muted);
    c.set_muted(false);
    assert!(!c.view().muted);
    assert_eq!(sound_let_through(&mut c), 480, "and back at once");
}

#[test]
fn a_mute_while_the_encoder_is_still_starting_has_nothing_to_fade() {
    // Starting: the session has its pacer, and no encoder takes sound yet.
    let mut c = OutputController::new(settings());
    c.start(None, Some("/tmp/x.mp4".into()), Some(CD)).unwrap();
    assert_eq!(c.state(), &OutputState::Starting);
    c.set_muted(true);
    // Not one sample of a ramp: the session's first sound is silence.
    assert_eq!(sound_let_through(&mut c), 0);
    c.set_muted(false);
    assert_eq!(sound_let_through(&mut c), 480, "nor a ramp up");
    c.shutdown();
}

#[test]
fn every_encoder_gets_lines_of_its_own_a_restarted_one_too() {
    // 50 ms of picture delay at 25 fps and CD rate: two frames (80 ms) of
    // picture and 30 ms (1,323 sample frames) of sound.
    let mut c = OutputController::new(OutputSettings {
        audio_delay_ms: -50,
        fps: 25,
        ..settings()
    });
    let wanted = Wanted {
        rtmp_url: None,
        record_path: Some("/tmp/x.mp4".into()),
        audio: Some(CD),
    };
    for again in [false, true, true] {
        c.launch(&wanted, again).unwrap();
        assert_eq!(c.sound.held(), 1323, "restart: {again}");
        assert_eq!(c.picture.held(), 0, "restart: {again}");
        // The lead-in first: silence, and the first picture three times.
        let out = c.sound.pass(vec![PacedAudio::Block(ones(CD, 1323))]);
        assert!(
            matches!(out[..], [PacedAudio::Silence(1323)]),
            "restart: {again}: {out:?}"
        );
        let shown: Vec<u64> = (1..=4).map(|n| c.picture.pass(&picture(n)).seq).collect();
        assert_eq!(shown, [1, 1, 1, 2], "restart: {again}");
        // The session now holds sound and pictures the next must not get.
        assert_eq!(c.picture.held(), 2);
    }
    // A session without sound holds nothing back, whatever the setting.
    let silent = Wanted {
        audio: None,
        ..wanted
    };
    c.launch(&silent, false).unwrap();
    assert_eq!((c.sound.held(), c.picture.held()), (0, 0));
    assert_eq!(c.picture.pass(&picture(9)).seq, 9, "no picture held back");
    c.shutdown();
}

#[test]
fn held_pictures_are_let_go_when_no_encoder_takes_them() {
    let mut c = OutputController::new(OutputSettings {
        audio_delay_ms: -100,
        ..settings()
    });
    c.start(None, Some("/tmp/x.mp4".into()), Some(CD)).unwrap();
    // What a session that ran would have left in the line.
    for n in 0..3 {
        c.picture.pass(&picture(n));
    }
    assert_eq!(c.picture.held(), 3);
    // The start fails (no such ffmpeg): the session is over.
    wait_for(&mut c, |s| matches!(s, OutputState::Failed(_)));
    c.push(&picture(7), Vec::new(), Duration::ZERO, 0);
    assert_eq!(c.picture.held(), 0, "24 KB here, 25 MB at 1080p");
    c.shutdown();
}

#[test]
fn the_view_names_the_sound_offset_and_a_silent_session_holds_nothing_back() {
    let c = OutputController::new(OutputSettings {
        audio_delay_ms: -40,
        ..settings()
    });
    assert_eq!(c.view().audio_delay_ms, -40);
    // The view also says whether the studio names a program sound at all.
    assert!(!c.view().has_sound);
    let with_sound = OutputController::new(OutputSettings {
        audio_source: Some("board".into()),
        ..settings()
    });
    assert!(with_sound.view().has_sound);
    let stereo = AudioFormat {
        sample_rate: 48_000,
        channels: 2,
    };
    // Two frames of picture at the default 30 fps, the rest as sound.
    assert_eq!(
        c.offset_for(Some(stereo)),
        Offset {
            frames: 2,
            samples: 1280
        }
    );
    // The session's own rate and the output's own frame rate count: CD
    // rate, and the same figure at 25 fps (one frame is 40 ms exactly).
    assert_eq!(
        c.offset_for(Some(CD)),
        Offset {
            frames: 2,
            samples: 1176
        }
    );
    let pal = OutputController::new(OutputSettings {
        audio_delay_ms: -40,
        fps: 25,
        ..settings()
    });
    assert_eq!(
        pal.offset_for(Some(CD)),
        Offset {
            frames: 1,
            samples: 0
        }
    );
    let later = OutputController::new(OutputSettings {
        audio_delay_ms: 255,
        ..settings()
    });
    assert_eq!(
        later.offset_for(Some(CD)),
        Offset {
            frames: 0,
            samples: 11_246
        }
    );
    // Without sound there is nothing for the picture to be late against.
    assert_eq!(c.offset_for(None), Offset::default());
    assert_eq!(
        OutputController::new(settings()).offset_for(Some(stereo)),
        Offset::default()
    );
}

/// Stereo at 48 kHz: one tick of a 30 fps program is 1,600 sample frames.
#[cfg(unix)]
const STEREO: AudioFormat = AudioFormat {
    sample_rate: 48_000,
    channels: 2,
};

/// A session of `settings` with sound that runs on the stand-in ffmpeg.
#[cfg(unix)]
fn running(fake: &fake::FakeFfmpeg, settings: OutputSettings) -> OutputController {
    let mut c = OutputController::new(settings);
    c.start(None, Some(fake.path("show.mp4")), Some(STEREO))
        .unwrap();
    wait_for(&mut c, |s| *s == OutputState::Running);
    assert_eq!(c.state(), &OutputState::Running);
    c
}

/// Tick `n`'s share of a full-scale 1 kHz tone that runs on from tick to
/// tick: 1,600 stereo sample frames.
#[cfg(unix)]
fn tone(n: u64) -> AudioBlock {
    let samples: Vec<f32> = (n * 1600..(n + 1) * 1600)
        .flat_map(|i| {
            let x = (2.0 * std::f64::consts::PI * (i % 48) as f64 / 48.0).sin();
            [x as f32; 2]
        })
        .collect();
    AudioBlock {
        samples: samples.into(),
        ..ones(STEREO, 0)
    }
}

/// The ticks `ticks` of a running session: a picture each, and each
/// tick's share of the tone. Returns the meter's reading after them.
#[cfg(unix)]
fn loud_ticks(c: &mut OutputController, ticks: std::ops::Range<u64>) -> ac_audio::LoudnessReading {
    for n in ticks {
        c.push(&picture(n), vec![tone(n)], Duration::ZERO, 0);
    }
    c.view().loudness.expect("a session with sound has a meter")
}

#[cfg(unix)]
#[test]
fn the_meter_reads_the_lead_in_of_a_sound_delay_as_the_silence_it_is() {
    let fake = fake::FakeFfmpeg::new("meter-delay");
    // Half a second: fifteen ticks' sound is held before any goes out.
    let mut c = running(
        &fake,
        OutputSettings {
            audio_delay_ms: 500,
            ..fake.settings()
        },
    );
    let lead = loud_ticks(&mut c, 0..15);
    assert_eq!(lead.measured, Duration::from_millis(500));
    assert_eq!(lead.sample_peak, None, "full scale came in, none went out");
    // The sixteenth tick gives the encoder the first tick's sound.
    let heard = loud_ticks(&mut c, 15..16);
    assert!(heard.sample_peak.is_some_and(|p| p > -0.1), "{heard:?}");
    c.shutdown();
}

#[cfg(unix)]
#[test]
fn the_meter_reads_a_muted_program_as_the_silence_it_is() {
    let fake = fake::FakeFfmpeg::new("meter-mute");
    let mut c = OutputController::new(fake.settings());
    c.set_muted(true);
    c.start(None, Some(fake.path("show.mp4")), Some(STEREO))
        .unwrap();
    wait_for(&mut c, |s| *s == OutputState::Running);
    let muted = loud_ticks(&mut c, 0..30);
    assert_eq!(muted.measured, Duration::from_secs(1));
    assert_eq!(muted.sample_peak, None, "full scale came in, none went out");
    assert_eq!(muted.momentary, None);
    // Taken back: the tone, at the loudness of a full-scale sine.
    c.set_muted(false);
    let heard = loud_ticks(&mut c, 30..60);
    assert!(heard.sample_peak.is_some_and(|p| p > -0.1), "{heard:?}");
    assert!(heard.momentary.is_some_and(|l| l > -4.0), "{heard:?}");
    // Muted in mid-show: one ramp, and once the meter's filters have come
    // to rest its last 400 ms hold nothing, though the tone keeps coming.
    c.set_muted(true);
    let again = loud_ticks(&mut c, 60..90);
    assert_eq!(again.momentary, None, "{again:?}");
    c.shutdown();
}

#[cfg(unix)]
#[test]
fn a_session_is_told_how_late_the_tick_before_it_took_the_audio_it_threw_away() {
    let fake = fake::FakeFfmpeg::new("short-start");
    let mut c = OutputController::new(fake.settings());
    // The pacer's silence and lead after the first three ticks of a
    // session whose encoder was still starting for two ticks, the second
    // of which took its audio `late_ms` late: the session's own ticks are
    // on time and bring what the source made since.
    let session = |c: &mut OutputController, late_ms: u64| {
        c.start(None, Some(fake.path("show.mp4")), Some(STEREO))
            .unwrap();
        // No encoder yet: the audio of these ticks is thrown away.
        c.push(&picture(0), vec![tone(0)], Duration::from_millis(90), 0);
        let late = Duration::from_millis(late_ms);
        c.push(&picture(1), vec![tone(1)], late, 0);
        wait_for(c, |s| *s == OutputState::Running);
        let made = (100 - late_ms as usize) * 48;
        for (n, frames) in [(2, 0), (3, 0), (4, made)] {
            let audio = (frames > 0).then(|| ones(STEREO, frames));
            c.push(&picture(n), audio.into_iter().collect(), Duration::ZERO, 0);
        }
        let audio = c.view().audio.expect("a session with sound");
        assert_eq!(audio.dropped, 0, "{late_ms} ms: {audio:?}");
        c.stop().unwrap();
        wait_for(c, |s| *s == OutputState::Finished);
        (audio.silence, audio.lead_ms)
    };
    // 70 ms late: the session begins with 70 ms of silence, and its sound
    // is on the target, not 70 ms ahead of its place.
    assert_eq!(session(&mut c, 70), (3360, 0));
    // The latest tick is the one that counts, for every session anew: on
    // time, there is no silence, and within the tolerance none either.
    assert_eq!(session(&mut c, 0), (0, 0));
    assert_eq!(session(&mut c, 20), (0, -20));
    c.shutdown();
}
