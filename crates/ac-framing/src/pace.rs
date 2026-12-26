//! The pace of a target: how fast the ideal crop's centre is travelling, as
//! far as a camera should believe it.
//!
//! A framer axis that only chases where its target *is* trails a walking
//! subject for as long as they walk ([`crate::spring`]). To keep up it must
//! carry the target's speed, and the only witness of that speed is the row
//! of targets themselves: one a frame, from a tracker's box. On stage
//! footage that row does three things a speed read off it must survive:
//!
//! * **It trembles.** A standing subject's centre moves about a thousandth
//!   to three thousandths of the crop's width from frame to frame, which
//!   from one frame to the next is a "speed" of a tenth of a width a
//!   second, as fast as a stroll.
//! * **It leaps.** A detector's answer re-seats the box several times a
//!   minute (a tenth of a width or more within one frame, on one recorded
//!   stage four times a minute and on another thirty). A leap is a new
//!   place to go to, at the camera's own pace, not a sprint to keep up
//!   with.
//! * **It stops.** People stop within a step. Whatever speed the camera
//!   still carries after its subject stood still carries it past them.
//!
//! # The reading
//!
//! Each frame's step, over the frame's time, is one sample of the speed. A
//! sample faster than the *gate* is a leap and is left out. The others feed
//! two running averages with the time constants [`SLOW`] and [`FAST`], and
//! the pace is **the smaller of the two when they agree in direction, and
//! nothing when they do not**:
//!
//! * the slow average is the one that has to be persuaded, so tremble and
//!   a single step do not start the camera (a walk shows in it after a
//!   few tenths of a second, about when the walker leaves the dead zone);
//! * the fast average is the one that lets go, so a subject who stops, or
//!   turns back, takes the pace away within its own short time instead of
//!   the slow one's;
//! * while the two disagree the subject is turning round, and a camera
//!   that carried either would carry the wrong way.
//!
//! It was chosen on recorded stage footage, the camera's path computed
//! from the ideal crops of five minutes of a sermon: a camera that carried
//! this reading was 0.04 crop widths behind the walking speaker on average
//! and 0.10 at the 95th percentile, against 0.10 and 0.23 for one that
//! carried nothing. Its hardest acceleration was the same (5.7 against 5.6
//! crop widths a second each second, both at leaps of the box), and the
//! hardest thousandth of its frames rose from 0.9 to 1.5. The median slope
//! of the last 0.4 s (Theil and Sen's line), which needs no gate, was no
//! closer, turned the camera back more often and accelerated it harder.
//!
//! # A target shown twice
//!
//! A source slower than the program, or a tracker that holds its box for
//! a frame, shows the same target on two frames: a sample of nothing and
//! then one of twice the pace. The averages read the pace all the same,
//! with a ripple of about a tenth of it (between 0.86 and 1.05 of the
//! pace at 30 frames a second), but a sample of twice the pace meets the
//! gate at half the speed, and a walk faster than that is then read as
//! leaps: not followed, as if nothing were carried.
//!
//! # Leaps in a row
//!
//! A leap leaves the averages as they are. For one leap in a walk that
//! is right: the walk goes on. It is wrong for a box that leaps on every
//! frame (a tracker that flickers between two places a fifteenth of the
//! crop or more apart, at 30 frames a second), which holds the reading at
//! what it was for as long as the flicker lasts, and for a box that
//! creeps one way and is re-seated the other in one frame, over and over,
//! of which only the creep is read. A camera then carries a pace its
//! subject does not have, and stands off them by two thirds of a second
//! of it. Neither was seen on the recorded stages (a camera's distance
//! from a standing subject did not grow on any of them); a reading that
//! is also held to the target's travel as a whole, leaps included, is
//! the cure to try, and is not built.
//!
//! # Invariants
//!
//! * The pace is zero until two targets have been seen in a row, and zero
//!   again after a frame without one ([`Pace::lose`]): a speed is never
//!   read across a gap.
//! * It is finite, and never faster than the fastest sample let in: at
//!   most the gate. A target that is no finite number makes no sample.
//! * The same targets at the same times give the same pace: there is no
//!   clock here but the `dt` handed in. Samples with no time between them
//!   (`dt <= 0`) are not samples; only their position is kept.
//! * The averages weigh a sample by `1 - e^(-dt / T)`, so a steady walk
//!   reads the same at any frame rate.

/// Time constant, in seconds, of the average that has to be persuaded that
/// a target travels.
pub(crate) const SLOW: f64 = 0.35;

/// Time constant, in seconds, of the average that says a target no longer
/// travels.
pub(crate) const FAST: f64 = 0.12;

/// The speed of one axis's target, read off the targets it is shown; see
/// the module docs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Pace {
    /// The target of the frame before, when there was one.
    last: Option<f64>,
    /// The average with the time constant [`SLOW`], in units per second.
    slow: f64,
    /// The average with the time constant [`FAST`], in units per second.
    fast: f64,
}

impl Pace {
    /// No target seen yet: no pace.
    pub(crate) fn new() -> Self {
        Self {
            last: None,
            slow: 0.0,
            fast: 0.0,
        }
    }

    /// Takes in the target of a frame `dt` seconds after the one before. A
    /// step faster than `gate` units per second is a leap, not travel, and
    /// leaves the averages as they are.
    pub(crate) fn observe(&mut self, target: f64, dt: f64, gate: f64) {
        if let Some(last) = self.last
            && dt > 0.0
        {
            let sample = (target - last) / dt;
            if sample.is_finite() && sample.abs() <= gate {
                self.slow += (sample - self.slow) * weight(dt, SLOW);
                self.fast += (sample - self.fast) * weight(dt, FAST);
            }
        }
        self.last = Some(target);
    }

    /// A frame without a target: what was known of the pace is gone.
    pub(crate) fn lose(&mut self) {
        *self = Self::new();
    }

    /// The pace, in units per second; see "The reading" in the module docs.
    pub(crate) fn get(&self) -> f64 {
        if self.slow * self.fast > 0.0 {
            self.slow.abs().min(self.fast.abs()).copysign(self.slow)
        } else {
            0.0
        }
    }
}

/// The weight of a sample `dt` seconds long in an average with the time
/// constant `time`.
fn weight(dt: f64, time: f64) -> f64 {
    1.0 - (-dt / time).exp()
}

#[cfg(test)]
mod tests;
