//! Muting the program's sound (spec M12, "mute"): the gate at the input of
//! the program's sound path ([`super::sound`]).
//!
//! # Theory
//!
//! A muted program still has a sound track. The encoder stamps sound by
//! count (see `ac_output`), so sound that is muted must be replaced by as
//! many sample frames of silence, or everything after it would play early.
//! [`Mute::apply`] does that to one tick's planned sound, item for item.
//!
//! It sits behind the pacer, because pacing must go on as if nothing had
//! happened (its fills, cuts and counters are about what the source
//! delivers), so the sound comes back in step. And it sits ahead of the
//! sound offset's delay line ([`super::delay`]): sound that comes in while
//! the program is muted never enters the line, so it can never go out,
//! however long the line is and whenever the mute is taken back. What the
//! line already holds when the operator mutes is the path's to silence
//! ([`super::sound`]).
//!
//! Sound that stops or starts in the middle of a wave is heard as a click,
//! so a change during a session is a ramp ([`ramped`]): the first block
//! after it fades over [`RAMP`] down to silence, or up from it. A session
//! that starts muted is silent from its first sample ([`Mute::settle`]):
//! there is nothing to fade from. Neither is there after silence the pacer
//! planned (a source that stalled), nor after the path has faded out what
//! its line held: a mute that meets either first is reached there, and no
//! sound follows it.
//!
//! # Invariants
//!
//! * As many items out as in, each with the sample frames it had.
//! * Muted and past the ramp, every block is given as silence; not muted
//!   and past the ramp, every block is given as the very block (its
//!   samples shared). Silence the pacer planned is passed as it is.
//! * Total and pure: no input makes this panic (it runs on the engine
//!   thread), and it reads no clock.

use std::time::Duration;

use ac_media::AudioBlock;

use crate::audio::PacedAudio;

/// How long the sound takes to fade out or in when the mute changes
/// during a session: long enough not to click, too short to hear as a
/// fade.
pub const RAMP: Duration = Duration::from_millis(10);

/// The program's mute; see the module docs.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Mute {
    /// What the operator asked for.
    on: bool,
    /// Whether the newest block given out ended silent. While this
    /// differs from `on`, the ramp is still to come.
    silent: bool,
}

impl Mute {
    /// Mutes (`on`) or unmutes the program from the next block on, with a
    /// ramp.
    pub fn set(&mut self, on: bool) {
        self.on = on;
    }

    /// Whether the program is muted.
    pub fn is_on(&self) -> bool {
        self.on
    }

    /// Takes the state asked for as reached, with no ramp to come: for a
    /// change while no sound flows, and for the start of a session.
    pub fn settle(&mut self) {
        self.silent = self.on;
    }

    /// One tick's planned sound as the mute leaves it.
    pub fn apply(&mut self, items: Vec<PacedAudio>) -> Vec<PacedAudio> {
        if !self.on && !self.silent {
            return items;
        }
        items
            .into_iter()
            .map(|item| match item {
                PacedAudio::Block(block) if block.frames() == 0 => PacedAudio::Block(block),
                PacedAudio::Block(block) if self.silent != self.on => {
                    self.silent = self.on;
                    // A block shorter than the ramp fades over all of it.
                    let ramp = ramp_frames(block.sample_rate).min(block.frames());
                    PacedAudio::Block(ramped(&block, 0, ramp, self.on))
                }
                PacedAudio::Block(block) if self.on => PacedAudio::Silence(block.frames() as u64),
                // Silence the pacer planned leaves nothing to fade out.
                PacedAudio::Silence(frames) if self.on && frames > 0 => {
                    self.silent = true;
                    PacedAudio::Silence(frames)
                }
                other => other,
            })
            .collect()
    }
}

/// [`RAMP`] in sample frames at `rate` sample frames a second, at least
/// one.
pub(super) fn ramp_frames(rate: u32) -> usize {
    ((RAMP.as_secs_f64() * f64::from(rate)).round() as usize).max(1)
}

/// `block` under a linear ramp of `ramp` sample frames of which `done`
/// have been given out before it: fading down to silence (`out`) or up
/// from it. Past the ramp's end a block that fades out is silent and one
/// that fades in is as it was. The gain of the ramp's frame `k`, counted
/// from 0, is `(k + 1) / ramp` on the way up and one less that on the way
/// down, so a ramp down ends on a frame of silence and a ramp up on a
/// frame at full level.
pub(super) fn ramped(block: &AudioBlock, done: usize, ramp: usize, out: bool) -> AudioBlock {
    let channels = usize::from(block.channels).max(1);
    let ramp = ramp.max(1) as f32;
    let samples: Vec<f32> = block
        .samples
        .chunks(channels)
        .enumerate()
        .flat_map(|(frame, chunk)| {
            let up = (done.saturating_add(frame).saturating_add(1) as f32 / ramp).min(1.0);
            let gain = if out { 1.0 - up } else { up };
            chunk.iter().map(move |s| s * gain)
        })
        .collect();
    AudioBlock {
        samples: samples.into(),
        ..block.clone()
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use ac_core::SourceId;

    use super::*;

    /// A stereo 48 kHz block of `frames` sample frames, every sample 1.
    fn ones(frames: usize) -> AudioBlock {
        AudioBlock {
            source: SourceId("board".into()),
            seq: 3,
            pts: Duration::from_millis(40),
            sample_rate: 48_000,
            channels: 2,
            samples: Arc::from(vec![1.0f32; frames * 2]),
        }
    }

    /// The block of a planned item.
    fn block_of(item: &PacedAudio) -> &AudioBlock {
        match item {
            PacedAudio::Block(block) => block,
            other => panic!("expected a block, got {other:?}"),
        }
    }

    #[test]
    fn an_unmuted_program_passes_the_very_blocks() {
        let mut mute = Mute::default();
        assert!(!mute.is_on());
        let block = ones(480);
        let out = mute.apply(vec![
            PacedAudio::Block(block.clone()),
            PacedAudio::Silence(7),
        ]);
        assert!(Arc::ptr_eq(&block_of(&out[0]).samples, &block.samples));
        assert!(matches!(out[1], PacedAudio::Silence(7)));
    }

    #[test]
    fn muting_fades_the_first_block_out_and_gives_silence_after_it() {
        let mut mute = Mute::default();
        mute.set(true);
        assert!(mute.is_on());
        // A block longer than the ramp: 480 frames of fade, then silence.
        let out = mute.apply(vec![
            PacedAudio::Block(ones(1000)),
            PacedAudio::Block(ones(480)),
            PacedAudio::Silence(5),
        ]);
        let first = block_of(&out[0]);
        assert_eq!(first.frames(), 1000);
        assert_eq!((first.pts, first.seq), (Duration::from_millis(40), 3));
        let left: Vec<f32> = first.samples.iter().step_by(2).copied().collect();
        assert!(
            left[0] < 1.0 && left[0] > 0.99,
            "starts at full: {}",
            left[0]
        );
        assert!(left.windows(2).all(|w| w[1] <= w[0]), "never louder again");
        assert!((left[239] - 0.5).abs() < 0.01, "half way: {}", left[239]);
        assert!(
            left[479..].iter().all(|s| *s == 0.0),
            "silent from the ramp's end"
        );
        assert_eq!(first.samples[0], first.samples[1], "both channels alike");
        // Everything after it is silence of the same length.
        assert!(matches!(out[1], PacedAudio::Silence(480)));
        assert!(matches!(out[2], PacedAudio::Silence(5)));
        let out = mute.apply(vec![PacedAudio::Block(ones(480))]);
        assert!(matches!(out[..], [PacedAudio::Silence(480)]));
    }

    #[test]
    fn unmuting_fades_the_first_block_in_and_passes_the_rest() {
        let mut mute = Mute::default();
        mute.set(true);
        mute.settle();
        assert!(matches!(
            mute.apply(vec![PacedAudio::Block(ones(480))])[..],
            [PacedAudio::Silence(480)]
        ));
        mute.set(false);
        let next = ones(480);
        let out = mute.apply(vec![
            PacedAudio::Silence(9),
            PacedAudio::Block(ones(480)),
            PacedAudio::Block(next.clone()),
        ]);
        // Planned silence is passed on, and does not use the ramp up.
        assert!(matches!(out[0], PacedAudio::Silence(9)));
        let left: Vec<f32> = block_of(&out[1])
            .samples
            .iter()
            .step_by(2)
            .copied()
            .collect();
        assert!(
            left[0] > 0.0 && left[0] < 0.01,
            "starts near silence: {}",
            left[0]
        );
        assert!(left.windows(2).all(|w| w[1] >= w[0]), "never quieter again");
        assert_eq!(left[479], 1.0, "full at the ramp's end");
        assert!(Arc::ptr_eq(&block_of(&out[2]).samples, &next.samples));
        // And from then on nothing is touched.
        let after = ones(100);
        let out = mute.apply(vec![PacedAudio::Block(after.clone())]);
        assert!(Arc::ptr_eq(&block_of(&out[0]).samples, &after.samples));
    }

    #[test]
    fn a_session_that_starts_muted_is_silent_from_its_first_sample() {
        let mut mute = Mute::default();
        mute.set(true);
        mute.settle();
        let out = mute.apply(vec![PacedAudio::Block(ones(480))]);
        assert!(matches!(out[..], [PacedAudio::Silence(480)]));
        // And one that starts unmuted after a mute has nothing to fade in.
        mute.set(false);
        mute.settle();
        let block = ones(480);
        let out = mute.apply(vec![PacedAudio::Block(block.clone())]);
        assert!(Arc::ptr_eq(&block_of(&out[0]).samples, &block.samples));
    }

    #[test]
    fn a_block_shorter_than_the_ramp_fades_over_all_of_it() {
        let mut mute = Mute::default();
        mute.set(true);
        let out = mute.apply(vec![PacedAudio::Block(ones(4))]);
        let left: Vec<f32> = block_of(&out[0])
            .samples
            .iter()
            .step_by(2)
            .copied()
            .collect();
        assert_eq!(left, [0.75, 0.5, 0.25, 0.0]);
        // An empty block is passed on and is not taken for the ramp.
        let mut mute = Mute::default();
        mute.set(true);
        let out = mute.apply(vec![PacedAudio::Block(ones(0)), PacedAudio::Block(ones(4))]);
        assert_eq!(block_of(&out[0]).frames(), 0);
        assert_eq!(block_of(&out[1]).samples[0], 0.75);
    }

    #[test]
    fn a_mute_taken_back_before_any_sound_came_changes_nothing() {
        let mut mute = Mute::default();
        mute.set(true);
        mute.set(false);
        let block = ones(480);
        let out = mute.apply(vec![PacedAudio::Block(block.clone())]);
        assert!(Arc::ptr_eq(&block_of(&out[0]).samples, &block.samples));
    }

    #[test]
    fn a_mute_that_meets_planned_silence_first_needs_no_fade() {
        // The source stalled and the pacer fills in: the program is
        // silent already, so the sound that comes back is not let through
        // for a fade.
        let mut mute = Mute::default();
        mute.set(true);
        let out = mute.apply(vec![PacedAudio::Silence(960)]);
        assert!(matches!(out[..], [PacedAudio::Silence(960)]));
        let out = mute.apply(vec![PacedAudio::Block(ones(480))]);
        assert!(matches!(out[..], [PacedAudio::Silence(480)]));
        // Silence of no length says nothing about the program.
        let mut mute = Mute::default();
        mute.set(true);
        let out = mute.apply(vec![PacedAudio::Silence(0), PacedAudio::Block(ones(480))]);
        assert!(matches!(out[0], PacedAudio::Silence(0)));
        let faded = block_of(&out[1]);
        assert!(faded.samples[0] > 0.99 && faded.samples[958] == 0.0);
        // Taking a mute back after planned silence still fades in: the
        // sound that comes back starts in the middle of a wave.
        let mut mute = Mute::default();
        mute.set(true);
        mute.settle();
        mute.set(false);
        let out = mute.apply(vec![PacedAudio::Silence(960), PacedAudio::Block(ones(480))]);
        assert!(matches!(out[0], PacedAudio::Silence(960)));
        let first = block_of(&out[1]).samples[0];
        assert!(first > 0.0 && first < 0.01, "fades in from {first}");
    }

    #[test]
    fn a_block_with_no_channels_or_rate_does_not_panic() {
        let mut odd = ones(4);
        odd.channels = 0;
        odd.sample_rate = 0;
        let mut mute = Mute::default();
        mute.set(true);
        let out = mute.apply(vec![PacedAudio::Block(odd)]);
        assert_eq!(out.len(), 1);
    }
}
