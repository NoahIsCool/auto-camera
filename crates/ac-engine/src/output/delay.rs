//! The sound offset: program sound moved against the program picture by
//! holding one of the two back (spec M12, "A/V-synced to program video
//! with a manual offset"; recording details, "signed offset applied as a
//! non-negative delay").
//!
//! # Theory
//!
//! The encoder stamps both of its inputs by count: frame `n` is at
//! `n / fps` and sample frame `n` at `n / rate` (see `ac_output`). The
//! sound and the picture of one moment therefore meet in the output when
//! they are handed over at the same counts, and the only way to move one
//! against the other without touching the counts is to hand over *older*
//! sound, or older pictures, at the same counts. That is a delay line:
//! what goes in comes out a fixed number of items later, and until then
//! the line gives out a lead-in in its place (silence for sound, the first
//! picture for pictures). Each call gives out exactly as much as it is
//! given, so the pacer's arithmetic ([`crate::audio`]) and the encoded
//! timeline never see the delay.
//!
//! A soundboard is usually heard before the cameras show the same moment
//! (a capture chain takes two to four frames, an audio interface a few
//! milliseconds), so the common case is a positive offset: the sound later,
//! held in [`SoundDelay`], which costs a few hundred kilobytes a second.
//! The other way round the picture is held, in [`PictureDelay`], and a
//! held picture is a whole program frame (8 MB at 1080p). Pictures can
//! only be held by whole frames, so [`Offset::of`] holds them for the next
//! whole frame at or beyond what is asked and the sound for the rest:
//! `-40` ms at 30 fps is two frames of picture (66.7 ms) and 26.7 ms of
//! sound, 40 ms between them to the sample.
//!
//! # Why not in ffmpeg
//!
//! ffmpeg can shift an input's timestamps (`-itsoffset`), and silence
//! pushed once ahead of the sound would shift everything after it too.
//! Both leave one input ahead of the other for the whole session: at any
//! moment the encoder has been handed more of it than it can use. Where
//! that surplus waits is ffmpeg's business: its newer schedulers stop
//! reading an input that runs more than a tenth of a second ahead, the
//! surplus then backs up through the pipe into this process's bounded
//! queues, and those drop when they are full (`ac_output`), which costs
//! sound or pictures for good. A fragmented MP4 also loses a track's start
//! offset. Held here, the delay costs a known amount of memory and no
//! version of ffmpeg can tell it is there.
//!
//! # Invariants
//!
//! * [`SoundDelay::pass`] gives out exactly as many sample frames as it is
//!   given, in order, and every sample frame it is given comes out exactly
//!   its delay later or not at all (the session ended first). Nothing is
//!   resampled or mixed: a block that is not split is the very block (its
//!   samples shared), and a split block is two copies of its halves.
//! * [`PictureDelay::pass`] gives out one frame per frame: the frame from
//!   its delay of calls ago, or the first frame it was ever given until
//!   that many have come.
//! * A delay of zero gives back what it was given, untouched.
//! * [`SoundDelay::hush`] changes what the line's sample frames hold, never
//!   how many there are: the counts stay the encoder's.
//! * Total and pure: no input makes these panic (they run on the engine
//!   thread, where a panic ends the show), and they read no clock.

use std::collections::VecDeque;

use ac_media::VideoFrame;

use super::mute;
use crate::audio::{self, PacedAudio};

/// How a session holds its picture and its sound back for a sound offset.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Offset {
    /// Program frames the picture is held back by.
    pub frames: u32,
    /// Sample frames the sound is held back by.
    pub samples: u64,
}

impl Offset {
    /// The delays that put the sound `delay_ms` later than the picture
    /// (earlier, for a negative figure) in a program of `fps` frames and
    /// `rate` sample frames a second: the sound alone for a positive
    /// figure, to the nearest sample frame; for a negative one the picture
    /// by the next whole frame at or beyond it and the sound by the rest
    /// (see the module docs). A rate of zero frames a second is taken as
    /// one, as the pacer takes it.
    pub fn of(delay_ms: i32, fps: u32, rate: u32) -> Self {
        let (fps, rate) = (u64::from(fps.max(1)), u64::from(rate));
        let ms = u64::from(delay_ms.unsigned_abs());
        if delay_ms >= 0 {
            return Self {
                frames: 0,
                samples: (ms * rate + 500) / 1000,
            };
        }
        let frames = (ms * fps).div_ceil(1000);
        // `frames / fps - ms / 1000` seconds of sound, to the nearest
        // sample frame; not negative, since the frames cover the figure.
        let rest = (frames * 1000).saturating_sub(ms * fps);
        Self {
            frames: u32::try_from(frames).unwrap_or(u32::MAX),
            samples: (rest * rate + 500 * fps) / (1000 * fps),
        }
    }

    /// The offset between the two delays as the output shows it, in
    /// milliseconds: how much later than the picture the sound is.
    pub fn sound_later_ms(&self, fps: u32, rate: u32) -> f64 {
        let sound = if rate == 0 {
            0.0
        } else {
            self.samples as f64 * 1000.0 / f64::from(rate)
        };
        sound - f64::from(self.frames) * 1000.0 / f64::from(fps.max(1))
    }
}

/// A delay line for planned program sound; see the module docs.
#[derive(Debug, Clone)]
pub struct SoundDelay {
    /// What is held, oldest first. Its sample frames always add up to the
    /// delay: the lead-in's silence at first, later the newest sound.
    held: VecDeque<PacedAudio>,
}

impl SoundDelay {
    /// A line that holds sound back by `samples` sample frames.
    pub fn new(samples: u64) -> Self {
        let mut held = VecDeque::new();
        if samples > 0 {
            held.push_back(PacedAudio::Silence(samples));
        }
        Self { held }
    }

    /// Takes one tick's planned sound and gives out as many sample frames
    /// of older sound (of silence, at the start), oldest first.
    pub fn pass(&mut self, items: Vec<PacedAudio>) -> Vec<PacedAudio> {
        if self.held.is_empty() {
            return items;
        }
        let mut due: u64 = items.iter().map(frames_of).sum();
        self.held.extend(items);
        let mut out = Vec::new();
        while due > 0 {
            // Never empty here: what is held is the delay plus what came.
            let Some(front) = self.held.pop_front() else {
                break;
            };
            let n = frames_of(&front);
            if n <= due {
                due -= n;
                if n > 0 {
                    out.push(front);
                }
            } else {
                let (head, tail) = split(front, due);
                out.push(head);
                self.held.push_front(tail);
                due = 0;
            }
        }
        out
    }

    /// Silences what the line holds, for a mute that must be heard at
    /// once: the first `ramp` sample frames due out keep their sound under
    /// a ramp down to nothing ([`mute::ramped`]), so the sound does not
    /// stop in the middle of a wave, and everything held behind them
    /// becomes silence of the same length. Silence in the ramp's way ends
    /// it: the program is silent from there already.
    ///
    /// Returns false, and leaves the line as it is, when it holds fewer
    /// than `ramp` sample frames: there is no room for the fade here, and
    /// it has to be made on what comes in.
    pub fn hush(&mut self, ramp: u64) -> bool {
        let total = self.held();
        if ramp == 0 || total < ramp {
            return false;
        }
        let whole = usize::try_from(ramp).unwrap_or(usize::MAX);
        let mut done: u64 = 0;
        let mut faded = VecDeque::new();
        for item in std::mem::take(&mut self.held) {
            if done >= ramp {
                break;
            }
            match item {
                PacedAudio::Block(block) if block.frames() > 0 => {
                    let take = (block.frames() as u64).min(ramp - done);
                    let start = usize::try_from(done).unwrap_or(usize::MAX);
                    let head = audio::only_start(&block, take);
                    faded.push_back(PacedAudio::Block(mute::ramped(&head, start, whole, true)));
                    done += take;
                }
                PacedAudio::Silence(frames) if frames > 0 => done = ramp,
                _ => {}
            }
        }
        let kept: u64 = faded.iter().map(frames_of).sum();
        if total > kept {
            faded.push_back(PacedAudio::Silence(total - kept));
        }
        self.held = faded;
        true
    }

    /// Sample frames held now: the delay.
    pub fn held(&self) -> u64 {
        self.held.iter().map(frames_of).sum()
    }
}

/// A delay line for program frames; see the module docs.
#[derive(Debug, Clone)]
pub struct PictureDelay {
    /// How many frames a frame is held for.
    frames: usize,
    /// The newest frames, oldest first, at most `frames` of them between
    /// calls.
    held: VecDeque<VideoFrame>,
}

impl PictureDelay {
    /// A line that holds pictures back by `frames` program frames.
    pub fn new(frames: u32) -> Self {
        Self {
            frames: usize::try_from(frames).unwrap_or(usize::MAX),
            held: VecDeque::new(),
        }
    }

    /// Takes one tick's program frame and gives the frame to encode in its
    /// place: the one taken `frames` calls ago, or the first one there was
    /// until that many have come. A frame is its pixels behind a shared
    /// pointer, so nothing is copied; the frames held are the
    /// compositor's own buffers, which is why the core has its pool keep
    /// that many more (`Compositor::reserve_program`).
    pub fn pass(&mut self, frame: &VideoFrame) -> VideoFrame {
        if self.frames == 0 {
            return frame.clone();
        }
        self.held.push_back(frame.clone());
        let oldest = if self.held.len() > self.frames {
            self.held.pop_front()
        } else {
            self.held.front().cloned()
        };
        oldest.unwrap_or_else(|| frame.clone())
    }

    /// Lets go of the frames held, keeping the delay: for the time between
    /// sessions, when a held frame is only memory (8 MB each at 1080p).
    pub fn clear(&mut self) {
        self.held = VecDeque::new();
    }

    /// Frames held now.
    pub fn held(&self) -> usize {
        self.held.len()
    }
}

/// The sample frames of one planned item.
fn frames_of(item: &PacedAudio) -> u64 {
    match item {
        PacedAudio::Block(block) => block.frames() as u64,
        PacedAudio::Silence(frames) => *frames,
    }
}

/// `item` as its first `n` sample frames and the rest (`n` is less than
/// what it holds).
fn split(item: PacedAudio, n: u64) -> (PacedAudio, PacedAudio) {
    match item {
        PacedAudio::Silence(frames) => (
            PacedAudio::Silence(n),
            PacedAudio::Silence(frames.saturating_sub(n)),
        ),
        PacedAudio::Block(block) => (
            PacedAudio::Block(audio::only_start(&block, n)),
            PacedAudio::Block(audio::without_start(&block, n)),
        ),
    }
}

#[cfg(test)]
mod tests;
