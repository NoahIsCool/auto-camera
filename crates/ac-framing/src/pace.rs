//! The pace of a target: how fast the ideal crop's centre is travelling, as
//! far as a camera should believe it.
//!
//! A framer axis that only chases where its target *is* trails a walking
//! subject for as long as they walk ([`crate::spring`]). To keep up it must
//! carry the target's speed, and the only witness of that speed is the row
//! of targets themselves: one a frame, from a tracker's box. On stage
//! footage that row does four things a speed read off it must survive:
//!
//! * **It trembles.** A standing subject's centre moves about a thousandth
//!   to three thousandths of the crop's width from frame to frame, which
//!   from one frame to the next is a "speed" of a tenth of a width a
//!   second, as fast as a stroll.
//! * **It leaps.** A detector's answer re-seats the box several times a
//!   minute (a tenth of a width or more within one frame, on one recorded
//!   stage once a minute and on another thirty times). A leap is a new
//!   place to go to, at the camera's own pace, not a sprint to keep up
//!   with.
//! * **It stops.** People stop within a step. Whatever speed the camera
//!   still carries after its subject stood still carries it past them.
//! * **It stays.** A source slower than the program, or a tracker with no
//!   new answer for a frame, shows the same target again and then one a
//!   double step on. Read frame by frame that is a subject who stops and
//!   sprints, over and over.
//!
//! # The reading
//!
//! A step of the target, over the time it took, is one *sample* of the
//! speed. A sample faster than the *gate* is a leap and is left out. The
//! others feed two running averages with the time constants [`SLOW`] and
//! [`FAST`], and the pace is **the smaller of the two when they agree in
//! direction, and nothing when they do not**:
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
//! Three things more are asked of a reading before it is believed. Each
//! is there for a row of targets that the rule above reads wrongly, and
//! none changes what a walk reads on a source that shows a new target
//! every frame, as long as none of its steps is a leap or goes backward.
//!
//! # A target that stays
//!
//! A target that is exactly the one before tells nothing new: either the
//! subject stands, or the source had no new frame. Only later frames can
//! say which, so the frame is *waited for*: it makes no sample, and its
//! time is added to the next step's, which is then one sample over all of
//! it. The wait lasts as long as the longest of the last three times
//! between changes of the target, the source's own beat when it has one;
//! a time longer than [`MAX_WAIT`] is nobody's beat and counts as none. A
//! target that stays longer than that *stands*: the whole wait is one
//! sample of no speed, and so is every frame after it, until the target
//! moves again (a step that is measured over its own frame, as before).
//!
//! So a source that shows a new target every frame is never waited for,
//! and the first frame its target stays is a sample of nothing, as it
//! always was. A source at half or a third of the program's rate is read
//! as what it is, the same walk in fewer samples. Read frame by frame it
//! is samples of nothing and of two or three times the pace, which meet
//! the gate at a half or a third of the speed: at 30 frames a second, a
//! camera shown a walk of 0.8 crop widths a second on every third frame
//! carried nothing and was a crop width behind within three seconds. It
//! now travels at the walk's pace, 0.04 behind the walker, of which 0.03
//! is the age of what it is shown.
//!
//! A beat that goes between two lengths is waited for as the longer one
//! while that one comes at least every third time. A source with a clock
//! of its own does that: a camera at 25 frames a second under a program
//! at 60 shows a new place after two ticks, two, three, two and three,
//! and its walk reads within 6 % of its speed. A time that comes after
//! three shorter ones is not waited for: it is read as a stop and a step
//! over its own frame, as every stay was before (27 frames a second under
//! 60: a walk at a crop width a second reads up to 28 % slow). So is the
//! first change of a target, whose beat nothing has shown yet.
//!
//! Waiting has a price, paid at a re-seat on a slower source. A step that
//! is shown a beat after the place before it took that long, as far as
//! anyone can tell: a box re-seated by 0.15 crop widths on a source that
//! shows every third frame did 1.5 crop widths a second, which is a
//! sprint and no leap. The camera takes it up and reframes about twice as
//! fast and as hard as it does at the full rate (0.33 crop widths a
//! second at its fastest, where the plain camera reaches 0.17), and ends
//! on the place all the same. On every third frame anything under a
//! fifth of the crop passes for a step, on every fifth anything under a
//! third. Nothing in the one step tells the two apart: a sprinter shown
//! on every third frame is as far on by the next. Only what follows does
//! (a re-seated box stays, a sprinter goes on), and the slow average is
//! what waits for that: it has taken a quarter of such a step's speed
//! when the next frame is shown, and gives it back if the box stays.
//!
//! # Leaps
//!
//! A leap is left out of the averages, and for one leap in a walk that is
//! right: the walk goes on. But the averages are then blind to anything
//! that happens only in leaps, and two rows of targets fool them:
//!
//! * A box that leaps on every frame (a tracker that flickers between two
//!   places a fifteenth of the crop or more apart) makes no samples at
//!   all: the reading stays what it was before the flicker began, for as
//!   long as it lasts. So **a leap against the way the slow average reads
//!   ages both averages** by the time it took, as a sample of nothing
//!   would age the slow one. A leap the same way does not: someone who
//!   breaks into a run faster than the gate is still going that way, and
//!   the camera keeps the pace it had.
//! * A box that creeps one way and is re-seated the other in one frame,
//!   over and over, is read as its creep, and a subject who walks while
//!   their box is re-seated backward now and then is read as faster than
//!   they are. So every leap's step is kept in a sum that fades with the
//!   time constant [`GIVE`], and the slow average with that sum spread
//!   over [`GIVE`] on top, the pace of **the target's travel as a whole**,
//!   is a third witness: the reading is no larger than it, and nothing
//!   when it points the other way. A leap forward makes the whole larger,
//!   which changes nothing while the walk goes on. A leap backward takes
//!   its own length out of what the camera travels in the second after
//!   it.
//!
//! With a camera that carries the reading, at 30 frames a second: after a
//! walk at half a crop width a second, a flicker of a tenth of the crop
//! left the camera 0.3 crop widths past its subject for as long as it
//! lasted; the camera now runs on 0.14, and is back within 0.05 after two
//! seconds and 0.01 after three. A box that creeps a tenth in six frames
//! and leaps back in the seventh held it 0.31 off, and now 0.02; one that
//! creeps a tenth in two seconds and is re-seated kept it moving all the
//! time, and now lets it rest.
//!
//! The price is paid in three rows where the averages alone were right:
//!
//! * After a single re-seat backward in a walk the camera slows down for
//!   it, and since its spring makes the distance good as well, it is a
//!   seventieth of the crop behind its subject two seconds after a
//!   re-seat of a tenth, and a twentieth after one of 0.3. The further
//!   the leap, the longer: one of two crop widths against a walk at 0.3 a
//!   second leaves no pace for 1.9 s (`GIVE * ln(2 / 0.3)`), and the
//!   camera goes to the new place as one that carries nothing.
//! * A leap is held against a walk the other way that begins within a
//!   second or two of it, just as much: a camera is 0.04 crop widths
//!   further behind a second into a walk at 0.3 that began half a second
//!   after a re-seat of 0.3 the other way.
//! * A walk that goes on under leaps on every frame loses its pace within
//!   two seconds, since no step of it is a sample and every leap back
//!   ages what was read before. The camera then follows by its spring
//!   alone, as the plain camera does, and falls behind a walker faster
//!   than the pan cap for as long as that lasts. The sum of the leaps
//!   reads the walk all the while, but it is a bound and no more: taken
//!   for the pace, it would lead the camera on after a flicker that
//!   began as its subject stopped.
//!
//! # A fast average that has just turned
//!
//! A box that steps back and forth every frame by less than a leap (a
//! twentieth of the crop each way is 1.5 crop widths a second at 30
//! frames a second) drives both averages through nothing on every frame,
//! together, so that they agree on a pace that changes its direction
//! thirty times a second. A walker's fast average does not do that. So
//! **a sample that turns the fast average round reads as no pace**, until
//! the next sample that is no leap says which way it goes on. Turning
//! round for good costs nothing by it: the averages disagree for longer
//! than that anyway.
//!
//! # Invariants
//!
//! * The pace is zero until two targets have been seen in a row, and zero
//!   again after a frame without one ([`Pace::lose`]): a speed is never
//!   read across a gap.
//! * It is finite, never faster than the fastest sample let in (at most
//!   the gate), and never points against the slow average. A target that
//!   is no finite number is passed over: only its frame's time counts. A
//!   step whose speed no number can hold (targets at the two ends of the
//!   numbers, a frame of next to no time) is no sample: only the place is
//!   kept.
//! * The same targets at the same times give the same pace: there is no
//!   clock here but the `dt` handed in. A frame with no time (`dt` of
//!   nothing, less, or no number) is passed over altogether, and what it
//!   shows is read with the next frame that takes time; only a first
//!   target is kept from such a frame.
//! * The averages weigh a sample by `1 - e^(-t / T)`, `t` being the time
//!   the sample covers, so a steady walk reads the same at any frame rate,
//!   and on the frames a slower source shows something new, the same as if
//!   it had been shown on every frame.
//! * A frame that is waited for changes nothing but the time waited: the
//!   pace reads on it what it read the frame before.
//! * No target is waited for longer than [`MAX_WAIT`], and none at all
//!   when its last three changes came a frame apart each and this frame
//!   is as long as those. Sums of frame times are compared to within
//!   [`SLACK`], never to within a share of a frame: a frame of another
//!   length (a tick that was skipped) does not end a wait before the step
//!   is due.

/// Time constant, in seconds, of the average that has to be persuaded that
/// a target travels.
pub(crate) const SLOW: f64 = 0.35;

/// Time constant, in seconds, of the average that says a target no longer
/// travels.
pub(crate) const FAST: f64 = 0.12;

/// Time constant, in seconds, with which a leap's step fades from the sum
/// of leaps, and the time over which that sum is spread to make a speed of
/// it; see "Leaps" in the module docs.
pub(crate) const GIVE: f64 = 1.0;

/// The longest time between two changes of a target, in seconds, that is
/// taken for its source's beat; see "A target that stays" in the module
/// docs. A source that shows four new targets a second is the slowest one
/// waited for.
pub(crate) const MAX_WAIT: f64 = 0.25;

/// The share of a time by which a sum of frame times may miss it and still
/// be that time. Frame times are rounded when they are made (a program's
/// tick is a whole number of nanoseconds), so six of them need not add up
/// to the same number twice, nor fifteen sixtieths of a second to a
/// quarter. A millionth is a hundred times such rounding and far less than
/// any frame.
pub(crate) const SLACK: f64 = 1e-6;

/// The speed of one axis's target, read off the targets it is shown; see
/// the module docs.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Pace {
    /// The target last shown, when there was one.
    last: Option<f64>,
    /// The average with the time constant [`SLOW`], in units per second.
    slow: f64,
    /// The average with the time constant [`FAST`], in units per second.
    fast: f64,
    /// The steps of the leaps so far, each fading with the time constant
    /// [`GIVE`], in units.
    undone: f64,
    /// Seconds for which `last` has been the target.
    idle: f64,
    /// `last` has stayed longer than it was waited for: every frame it
    /// stays on is a sample of no speed.
    standing: bool,
    /// The last three times between changes of the target, in seconds,
    /// the latest one last; zero for a time longer than [`MAX_WAIT`], and
    /// before there was one.
    beats: [f64; 3],
    /// The last sample let into the averages turned the fast one round.
    turned: bool,
}

impl Pace {
    /// No target seen yet: no pace.
    pub(crate) fn new() -> Self {
        Self {
            last: None,
            slow: 0.0,
            fast: 0.0,
            undone: 0.0,
            idle: 0.0,
            standing: false,
            beats: [0.0; 3],
            turned: false,
        }
    }

    /// Takes in the target of a frame `dt` seconds after the one before. A
    /// step faster than `gate` units per second, over the time it took, is
    /// a leap and not travel; a target that is the one before is waited
    /// for, or stands. See the module docs.
    pub(crate) fn observe(&mut self, target: f64, dt: f64, gate: f64) {
        let Some(last) = self.last else {
            if target.is_finite() {
                self.last = Some(target);
            }
            return;
        };
        let timed = dt > 0.0;
        if !timed {
            // No time, no frame: what it shows is read with the next one.
            return;
        }
        self.idle += dt;
        if !target.is_finite() {
            // No number, no target: only the frame's time counts.
            return;
        }
        if target != last {
            // Over the time it was waited for, or over its own frame when
            // the wait had run out and been counted as standing.
            let span = if self.standing { dt } else { self.idle };
            // The time is a beat either way: that is how a beat is first
            // learnt, and how one that grew longer is.
            let beat = if self.idle <= MAX_WAIT * (1.0 + SLACK) {
                self.idle
            } else {
                0.0
            };
            self.beats = [self.beats[1], self.beats[2], beat];
            self.sample(target - last, span, gate);
            self.last = Some(target);
            self.idle = 0.0;
            self.standing = false;
        } else if self.standing {
            self.sample(0.0, dt, gate);
        } else if self.idle > self.beat() * (1.0 - SLACK) {
            // The change was due by now and did not come.
            self.sample(0.0, self.idle, gate);
            self.standing = true;
        }
    }

    /// The time a target that stays is waited for: the longest of the
    /// last beats, in seconds.
    fn beat(&self) -> f64 {
        self.beats.iter().copied().fold(0.0, f64::max)
    }

    /// Takes in one sample: a `step` of the target that took `span`
    /// seconds, which is more than none.
    fn sample(&mut self, step: f64, span: f64, gate: f64) {
        let speed = step / span;
        if !speed.is_finite() {
            // Nothing to average and nothing to sum.
            return;
        }
        self.undone *= (-span / GIVE).exp();
        if speed.abs() <= gate {
            let was = self.fast;
            self.slow += (speed - self.slow) * weight(span, SLOW);
            self.fast += (speed - self.fast) * weight(span, FAST);
            self.turned = self.fast * was < 0.0;
        } else {
            if speed * self.slow < 0.0 {
                let kept = (-span / SLOW).exp();
                self.slow *= kept;
                self.fast *= kept;
            }
            self.undone += step;
        }
    }

    /// A frame without a target: what was known of the pace is gone.
    pub(crate) fn lose(&mut self) {
        *self = Self::new();
    }

    /// The pace, in units per second; see "The reading" in the module docs
    /// and the three sections after it.
    pub(crate) fn get(&self) -> f64 {
        let whole = self.slow + self.undone / GIVE;
        if self.turned || self.slow * self.fast <= 0.0 || self.slow * whole <= 0.0 {
            return 0.0;
        }
        self.slow
            .abs()
            .min(self.fast.abs())
            .min(whole.abs())
            .copysign(self.slow)
    }
}

/// The weight of a sample `span` seconds long in an average with the time
/// constant `time`.
fn weight(span: f64, time: f64) -> f64 {
    1.0 - (-span / time).exp()
}

#[cfg(test)]
mod tests;
