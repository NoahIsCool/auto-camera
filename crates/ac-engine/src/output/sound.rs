//! The program's sound between the pacer and the encoder: the operator's
//! mute and the sound offset's delay line as one path (spec M12).
//!
//! # Theory
//!
//! Two things stand between what the pacer plans and what the encoder is
//! given. The sound offset holds the sound back by a fixed number of
//! sample frames ([`SoundDelay`]), so the line always holds sound that has
//! come in and has not gone out yet: up to two seconds of it. The mute
//! ([`Mute`]) replaces sound by silence. How the two are put together
//! decides what a mute means while a delay is set, and two wrong answers
//! are close at hand:
//!
//! * Mute only what comes in, and the line empties its sound into the
//!   stream for the whole delay after the click, while the window says the
//!   program is silent.
//! * Mute only what goes out, and taking the mute back lets out the sound
//!   that came in during the last of it: the end of the very thing the
//!   operator muted.
//!
//! So the path does both. Sound that comes in while the program is muted
//! is replaced before it enters the line ([`Mute::apply`]). And at the
//! moment the operator mutes, what the line holds is silenced where it
//! lies, behind a short ramp ([`SoundDelay::hush`]). The result:
//!
//! * A mute is heard at once, whatever the delay. With a delay it even
//!   reaches back: the sound of the last moments, which had not gone out
//!   yet, never does. The operator has the delay as time to react.
//! * Taking the mute back lets out only what comes in from then on. It
//!   goes through the line like all sound, so it is heard the delay later,
//!   together with its own pictures.
//! * Nothing that came in while the program was muted is ever given out.
//!
//! The ramps keep the sound from stopping or starting in the middle of a
//! wave. On the way out the ramp is made on the line's oldest sound, the
//! next to go out; a line too short to hold a ramp (a delay under
//! [`RAMP`](super::mute::RAMP), or none) leaves it to the first block that
//! comes in, which then goes out a ramp's length late at most. On the way
//! in it is made on the first block let through.
//!
//! A session's first sound must not be the tail of a ramp, so a new
//! session takes the mute as it stands, with nothing left to fade
//! ([`SoundPath::start`]); so does a change while no encoder takes sound.
//!
//! # Invariants
//!
//! * [`SoundPath::pass`] gives out exactly as many sample frames as it is
//!   given, whatever the mute does meanwhile: the counts are the encoder's
//!   clock.
//! * While the program is muted, and for the line's length after the mute
//!   is taken back, everything given out past the ramp is silence.
//! * Total and pure: no input makes this panic (it runs on the engine
//!   thread), and it reads no clock.

use super::delay::SoundDelay;
use super::mute::{self, Mute};
use crate::audio::PacedAudio;

/// The program's sound path of the output; see the module docs.
#[derive(Debug, Clone)]
pub struct SoundPath {
    /// The operator's mute, at the line's input. It outlasts sessions.
    mute: Mute,
    /// The session's sound offset.
    line: SoundDelay,
    /// Sample frames a second of the session's sound, which gives the
    /// ramp its length; `None` before the first session and in one
    /// without sound.
    rate: Option<u32>,
}

impl Default for SoundPath {
    fn default() -> Self {
        Self {
            mute: Mute::default(),
            line: SoundDelay::new(0),
            rate: None,
        }
    }
}

impl SoundPath {
    /// Starts an encoder session: a new line that holds sound back by
    /// `delay` sample frames, for sound at `rate` sample frames a second
    /// (`None` for a session without sound), and the mute as it stands
    /// with no ramp to come. Every encoder counts from zero, so every one
    /// gets the line's lead-in afresh.
    pub fn start(&mut self, delay: u64, rate: Option<u32>) {
        self.line = SoundDelay::new(delay);
        self.rate = rate;
        self.mute.settle();
    }

    /// Whether the program is muted.
    pub fn is_muted(&self) -> bool {
        self.mute.is_on()
    }

    /// Mutes or unmutes the program. `flowing` says an encoder is taking
    /// sound: then a mute silences what the line holds behind a ramp and a
    /// mute taken back ramps the next sound in; otherwise the change is
    /// reached at once (see the module docs).
    pub fn set_muted(&mut self, muted: bool, flowing: bool) {
        let was = self.mute.is_on();
        self.mute.set(muted);
        if !flowing {
            self.mute.settle();
            return;
        }
        if muted && !was {
            let ramp = self.rate.map_or(0, mute::ramp_frames) as u64;
            // The line made the ramp: what comes in follows silence.
            if self.line.hush(ramp) {
                self.mute.settle();
            }
        }
    }

    /// Takes one tick's planned sound and gives out as many sample frames
    /// for the encoder: the mute first, then the line.
    pub fn pass(&mut self, planned: Vec<PacedAudio>) -> Vec<PacedAudio> {
        self.line.pass(self.mute.apply(planned))
    }

    /// Sample frames the line holds: the session's sound delay.
    pub fn held(&self) -> u64 {
        self.line.held()
    }
}

#[cfg(test)]
mod tests;
