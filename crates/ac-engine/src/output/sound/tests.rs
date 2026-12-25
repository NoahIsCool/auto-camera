//! Tests of the program's sound path: what a mute and its taking back do
//! to the sound that goes out, with and without a sound offset, sample for
//! sample; and a model-checked property over random shows.

use std::sync::Arc;
use std::time::Duration;

use ac_core::SourceId;
use ac_media::AudioBlock;

use super::*;

/// The session's rate in these tests, and with it a ramp of 480 frames.
const RATE: u32 = 48_000;

/// The ramp in sample frames at [`RATE`].
const RAMP: usize = 480;

/// A stereo block of `frames` sample frames at [`RATE`] whose samples
/// count up from `first` (above zero), so every sample says where in the
/// stream it was and none is silence.
fn counting(first: u32, frames: usize) -> AudioBlock {
    let samples: Vec<f32> = (0..frames * 2).map(|i| (first + i as u32) as f32).collect();
    AudioBlock {
        source: SourceId("board".into()),
        seq: 7,
        pts: Duration::ZERO,
        sample_rate: RATE,
        channels: 2,
        samples: Arc::from(samples),
    }
}

/// The samples of `items` as the encoder gets them: silence as zeros.
fn samples(items: &[PacedAudio]) -> Vec<f32> {
    let mut out = Vec::new();
    for item in items {
        match item {
            PacedAudio::Block(block) => out.extend_from_slice(&block.samples),
            PacedAudio::Silence(frames) => out.extend(vec![0.0; *frames as usize * 2]),
        }
    }
    out
}

/// Feeds `path` the sound whose samples count up from `first`, `frames`
/// sample frames of it in blocks of 480, and returns what came out.
fn feed(path: &mut SoundPath, first: u32, frames: usize) -> Vec<f32> {
    let mut out = Vec::new();
    for i in 0..frames / 480 {
        let block = counting(first + (i * 960) as u32, 480);
        out.extend(samples(&path.pass(vec![PacedAudio::Block(block)])));
    }
    out
}

/// The samples [`feed`] puts in for `first` and `frames`.
fn fed(first: u32, frames: usize) -> Vec<f32> {
    (0..frames * 2).map(|i| (first + i as u32) as f32).collect()
}

/// A path in a session with a sound delay of `delay` sample frames.
fn session(delay: u64) -> SoundPath {
    let mut path = SoundPath::default();
    path.start(delay, Some(RATE));
    assert_eq!(path.held(), delay);
    assert!(!path.is_muted());
    path
}

/// The gain of the ramp's frame `frame` on the way up.
fn up(frame: usize) -> f32 {
    ((frame + 1) as f32 / RAMP as f32).min(1.0)
}

#[test]
fn a_mute_is_heard_at_once_whatever_the_line_holds() {
    // One second of delay, and one second of sound on its way out.
    let mut path = session(48_000);
    let lead_in = feed(&mut path, 1, 48_000);
    assert!(lead_in.iter().all(|s| *s == 0.0));
    path.set_muted(true, true);
    assert!(path.is_muted());
    assert_eq!(path.held(), 48_000, "the line is as long as it was");
    // Two more seconds come in. What goes out is the oldest held sound
    // under the ramp, and then nothing: not the rest of the held second,
    // and not what came in.
    let out = feed(&mut path, 200_001, 96_000);
    assert_eq!(out.len(), 96_000 * 2, "as many sample frames out as in");
    let held = fed(1, 48_000);
    for frame in 0..RAMP {
        for channel in 0..2 {
            let i = frame * 2 + channel;
            assert_eq!(out[i], held[i] * (1.0 - up(frame)), "frame {frame}");
        }
    }
    assert!(out[RAMP * 2..].iter().all(|s| *s == 0.0));
}

#[test]
fn taking_the_mute_back_lets_out_only_what_comes_in_after_it() {
    let mut path = session(48_000);
    feed(&mut path, 1, 48_000);
    path.set_muted(true, true);
    feed(&mut path, 200_001, 96_000);
    path.set_muted(false, true);
    assert!(!path.is_muted());
    // The sound that comes in now goes out the delay later, ramped in;
    // until then the line gives the silence of the mute.
    let out = feed(&mut path, 500_001, 96_000);
    let (silence, sound) = out.split_at(48_000 * 2);
    assert!(silence.iter().all(|s| *s == 0.0), "the delay, silent");
    let wanted = fed(500_001, 48_000);
    for frame in 0..RAMP {
        for channel in 0..2 {
            let i = frame * 2 + channel;
            assert_eq!(sound[i], wanted[i] * up(frame), "frame {frame}");
        }
    }
    assert_eq!(sound[RAMP * 2..], wanted[RAMP * 2..], "then as it came in");
}

#[test]
fn a_mute_shorter_than_the_delay_does_not_let_the_older_sound_out_again() {
    // Muted for a tenth of a second with a second of delay: the sound that
    // was held when the mute came must not come back when it is lifted.
    let mut path = session(48_000);
    feed(&mut path, 1, 48_000);
    path.set_muted(true, true);
    let during = feed(&mut path, 200_001, 4_800);
    path.set_muted(false, true);
    let after = feed(&mut path, 500_001, 96_000);
    assert!(during[RAMP * 2..].iter().all(|s| *s == 0.0));
    // The rest of the hushed line and the muted tenth go out as silence:
    // 48,000 frames in all from the un-mute, since 4,800 went out before.
    let (silence, sound) = after.split_at(48_000 * 2);
    assert!(silence.iter().all(|s| *s == 0.0));
    assert_eq!(sound[0], 500_001.0 * up(0), "then the new sound, ramped in");
    assert_eq!(sound[RAMP * 2..], fed(500_001, 48_000)[RAMP * 2..]);
}

#[test]
fn without_a_delay_the_ramps_are_made_on_what_comes_in() {
    let mut path = session(0);
    let first = counting(1, 480);
    let out = path.pass(vec![PacedAudio::Block(first.clone())]);
    let [PacedAudio::Block(same)] = &out[..] else {
        panic!("{out:?}");
    };
    assert!(Arc::ptr_eq(&same.samples, &first.samples), "untouched");
    path.set_muted(true, true);
    let out = feed(&mut path, 1001, 960);
    let wanted = fed(1001, 480);
    for frame in 0..RAMP {
        assert_eq!(out[frame * 2], wanted[frame * 2] * (1.0 - up(frame)));
    }
    assert!(out[RAMP * 2..].iter().all(|s| *s == 0.0));
    path.set_muted(false, true);
    let out = feed(&mut path, 5001, 960);
    let wanted = fed(5001, 960);
    for frame in 0..RAMP {
        assert_eq!(out[frame * 2], wanted[frame * 2] * up(frame));
    }
    assert_eq!(out[RAMP * 2..], wanted[RAMP * 2..]);
}

#[test]
fn a_line_shorter_than_the_ramp_plays_out_and_the_next_block_fades() {
    // Five milliseconds of delay: no room for a ramp of ten in the line.
    let mut path = session(240);
    let held = counting(1, 240);
    path.pass(vec![PacedAudio::Block(held.clone())]);
    path.set_muted(true, true);
    let out = feed(&mut path, 1001, 1440);
    // The held sound as it was, then the first block that came in under
    // the ramp, then silence: 15 ms after the click at the latest.
    assert_eq!(out[..480], held.samples[..]);
    let wanted = fed(1001, 480);
    for frame in 0..RAMP {
        assert_eq!(
            out[480 + frame * 2],
            wanted[frame * 2] * (1.0 - up(frame)),
            "frame {frame}"
        );
    }
    assert!(out[480 + RAMP * 2..].iter().all(|s| *s == 0.0));
}

#[test]
fn a_session_starts_as_muted_as_the_program_is_with_nothing_to_fade() {
    // A mute that was still waiting for its ramp when the session ended.
    let mut path = session(0);
    path.set_muted(true, true);
    path.start(0, Some(RATE));
    assert!(path.is_muted(), "the mute outlasts the session");
    let out = path.pass(vec![PacedAudio::Block(counting(1, 480))]);
    assert!(matches!(out[..], [PacedAudio::Silence(480)]), "{out:?}");
    // And the other way round: a mute taken back, then a new session.
    path.set_muted(false, true);
    path.start(0, Some(RATE));
    let block = counting(1, 480);
    let out = path.pass(vec![PacedAudio::Block(block.clone())]);
    let [PacedAudio::Block(same)] = &out[..] else {
        panic!("{out:?}");
    };
    assert!(Arc::ptr_eq(&same.samples, &block.samples));
    // A new session's line is its own: the lead-in, not the last session's
    // sound.
    let mut path = session(960);
    feed(&mut path, 1, 960);
    path.start(960, Some(RATE));
    assert_eq!(path.held(), 960);
    assert!(feed(&mut path, 5001, 960).iter().all(|s| *s == 0.0));
}

#[test]
fn a_change_while_no_encoder_takes_sound_is_reached_at_once() {
    let mut path = session(0);
    path.set_muted(true, false);
    let out = path.pass(vec![PacedAudio::Block(counting(1, 480))]);
    assert!(matches!(out[..], [PacedAudio::Silence(480)]), "{out:?}");
    path.set_muted(false, false);
    let block = counting(1, 480);
    let out = path.pass(vec![PacedAudio::Block(block.clone())]);
    let [PacedAudio::Block(same)] = &out[..] else {
        panic!("{out:?}");
    };
    assert!(Arc::ptr_eq(&same.samples, &block.samples));
    // Before any session there is no rate for a ramp, and nothing to
    // panic about.
    let mut path = SoundPath::default();
    path.set_muted(true, true);
    path.set_muted(false, true);
    assert_eq!(path.held(), 0);
}

#[test]
fn muting_twice_or_unmuting_twice_changes_nothing_more() {
    let mut path = session(48_000);
    feed(&mut path, 1, 48_000);
    path.set_muted(true, true);
    let once = feed(&mut path, 200_001, 480);
    path.set_muted(true, true);
    // The ramp is not made a second time on the silence behind it, and
    // nothing comes back.
    let twice = feed(&mut path, 300_001, 480);
    assert!(once[..960].iter().any(|s| *s != 0.0), "the ramp");
    assert!(twice.iter().all(|s| *s == 0.0));
    path.set_muted(false, true);
    path.set_muted(false, true);
    let out = feed(&mut path, 500_001, 96_000);
    assert!(out[..(48_000 - 960) * 2].iter().all(|s| *s == 0.0));
}

/// A small deterministic generator (xorshift), so a failing case repeats.
struct Dice(u64);

impl Dice {
    /// The next number below `n`.
    fn below(&mut self, n: u64) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0 % n
    }
}

/// What must come out for one sample frame that went in.
#[derive(Debug, Clone, Copy, PartialEq)]
enum Fate {
    /// The very samples.
    Whole,
    /// Its samples or less of them: it lay in a ramp.
    Faded,
    /// Silence.
    Silent,
}

/// The path's rules written down a second time, frame by frame, for the
/// property below: the fate of every sample frame fed so far.
struct Model {
    /// The line's length in sample frames.
    delay: usize,
    /// The program is muted.
    on: bool,
    /// The newest sound let in ended silent.
    silent: bool,
    /// The fate of every sample frame fed, in order.
    fates: Vec<Fate>,
}

impl Model {
    /// A model of a session with a line of `delay` sample frames.
    fn new(delay: usize) -> Self {
        Self {
            delay,
            on: false,
            silent: false,
            fates: Vec::new(),
        }
    }

    /// The operator mutes or unmutes while an encoder takes sound.
    fn set_muted(&mut self, muted: bool) {
        let was = self.on;
        self.on = muted;
        if !(muted && !was) || self.delay < RAMP {
            return;
        }
        // What the line holds: the newest `delay` frames fed. Its first
        // ramp's worth fades, the rest is silenced.
        self.silent = true;
        let held = self.fates.len().saturating_sub(self.delay);
        // The line's oldest frames may still be the lead-in.
        let lead_in = self.delay - (self.fates.len() - held);
        for (i, fate) in self.fates[held..].iter_mut().enumerate() {
            *fate = if lead_in + i < RAMP && *fate != Fate::Silent {
                Fate::Faded
            } else {
                Fate::Silent
            };
        }
    }

    /// A block of `frames` sample frames of sound comes in.
    fn block(&mut self, frames: usize) {
        if frames == 0 {
            return;
        }
        let fate = if self.silent != self.on {
            self.silent = self.on;
            Fate::Faded
        } else if self.on {
            Fate::Silent
        } else {
            Fate::Whole
        };
        self.fates.extend(std::iter::repeat_n(fate, frames));
    }

    /// The pacer's own silence comes in, `frames` sample frames of it.
    fn silence(&mut self, frames: usize) {
        if frames > 0 && self.on {
            self.silent = true;
        }
        self.fates.extend(std::iter::repeat_n(Fate::Silent, frames));
    }
}

#[test]
fn random_shows_never_let_muted_sound_out_and_keep_every_count() {
    for seed in 1..=60u64 {
        let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
        // A third of the shows have no delay, a third one shorter than
        // the ramp, a third one of up to a tenth of a second.
        let delay = match seed % 3 {
            0 => 0,
            1 => dice.below(RAMP as u64) as usize,
            _ => RAMP + dice.below(4_800) as usize,
        };
        let mut path = session(delay as u64);
        let mut model = Model::new(delay);
        let mut fed_samples: Vec<f32> = Vec::new();
        let mut out: Vec<f32> = Vec::new();
        let mut next = 1u32;
        for step in 0..80 {
            if dice.below(5) == 0 {
                let muted = dice.below(2) == 0;
                path.set_muted(muted, true);
                model.set_muted(muted);
                assert_eq!(path.is_muted(), muted);
            }
            let mut items = Vec::new();
            for _ in 0..dice.below(4) {
                let frames = dice.below(700) as usize;
                if dice.below(6) == 0 {
                    items.push(PacedAudio::Silence(frames as u64));
                    fed_samples.extend(vec![0.0; frames * 2]);
                    model.silence(frames);
                } else {
                    let block = counting(next, frames);
                    next += frames as u32 * 2;
                    fed_samples.extend_from_slice(&block.samples);
                    items.push(PacedAudio::Block(block));
                    model.block(frames);
                }
            }
            out.extend(samples(&path.pass(items)));
            assert_eq!(out.len(), fed_samples.len(), "seed {seed}, step {step}");
            assert_eq!(path.held(), delay as u64, "seed {seed}, step {step}");
        }
        // Frame for frame: the lead-in, then every frame fed, the line's
        // length later, with the fate the rules give it. (The model has
        // the last word on the frames still in the line, which a later
        // mute could yet silence; those have not come out.)
        let frames_out = out.len() / 2;
        for frame in 0..frames_out {
            let got = (out[frame * 2], out[frame * 2 + 1]);
            if frame < delay {
                assert_eq!(got, (0.0, 0.0), "seed {seed}: lead-in frame {frame}");
                continue;
            }
            let j = frame - delay;
            let was = (fed_samples[j * 2], fed_samples[j * 2 + 1]);
            match model.fates[j] {
                Fate::Whole => assert_eq!(got, was, "seed {seed}: frame {j}"),
                Fate::Silent => assert_eq!(got, (0.0, 0.0), "seed {seed}: frame {j}"),
                Fate::Faded => assert!(
                    (0.0..=was.0).contains(&got.0) && (0.0..=was.1).contains(&got.1),
                    "seed {seed}: frame {j} is {got:?} of {was:?}"
                ),
            }
        }
    }
}
