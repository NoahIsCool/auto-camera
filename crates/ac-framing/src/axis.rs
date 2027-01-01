//! One axis of a framer: a spring behind a dead zone, between two walls,
//! that carries its target's pace while it moves.
//!
//! A [`ShotFramer`](crate::ShotFramer) moves three numbers, the crop's
//! centre across, its centre down and the logarithm of its width, each on
//! an [`Axis`] of its own. An axis is shown a target every frame.
//!
//! # Whether to move at all
//!
//! An axis at rest starts to move when its target is further off than the
//! *band* it is given, and a moving axis comes to rest once it is within
//! [`RELEASE_RATIO`] of that band of its goal. While it moves, its goal is
//! the target of the frame; at rest the goal stays where it was. Sway
//! inside the band moves nothing, and the axis does not twitch at the
//! band's edge.
//!
//! # Where it may be
//!
//! A [`Room`] is the stretch the source picture leaves the axis: a centre
//! stays half a crop away from both edges, a width no wider than the
//! widest crop. The walls act on the spring itself; why, and what the crop
//! as a whole is promised, is in the controller's module docs
//! ([`crate::controller`], "Picture edges").
//!
//! # Following
//!
//! A spring trails a goal that travels at `u` by `2u / y`
//! ([`crate::spring`]), 0.65 s of travel at the default half-life. A
//! speaker who walks at a fifth of the crop's width a second stands an
//! eighth of the crop off the place their shot is composed for, on the
//! side they are heading for, and one who walks faster than the pan cap
//! walks out of their shot. So an axis that is given a [`Carry`] (the two
//! centres; never the zoom) also *carries its target's pace* while it
//! moves: its spring runs in the frame of a goal that travels at that pace
//! ([`Spring::follow`]) and answers only to what is left, the error and
//! the changes of pace.
//!
//! * **The pace** is read off the targets themselves ([`crate::pace`]):
//!   believed slowly, let go of quickly, not fooled by the leaps of a box
//!   that a detector re-seats (a step faster than [`LEAP`] crop widths a
//!   second), and read over the time a target took to change, so that a
//!   source slower than the program is not someone who stops and sprints.
//! * **Only a moving axis asks for it.** At rest the band rules as before:
//!   sway moves nothing, and no tremble in the reading can. A moving axis
//!   comes to rest when it is within the quarter of its band *and* the
//!   pace reads slower than a plain spring could have followed within that
//!   quarter (`band / 4 * y / 2`, 0.03 crop widths a second across). For a
//!   target that stands this is the rule above; behind one that walks on
//!   it keeps a camera that has caught up from stopping, only to start
//!   again a moment later.
//! * **Two caps.** The pace carried is at most [`Carry::most`]
//!   ([`max_follow_speed`](crate::FramerConfig::max_follow_speed)), and
//!   the axis never travels faster than that and its speed cap
//!   ([`max_pan_speed`](crate::FramerConfig::max_pan_speed)) together
//!   ([`Spring::follow`]). Going the target's way that leaves the spring
//!   the speed cap for its own travel on top of the pace. The
//!   specification's peak pan speed (C.4, 0.25 to 0.5 crop widths a
//!   second) is read as that, a limit on how fast a shot *reframes*: as a
//!   limit on all of a camera's travel it leaves everyone who walks
//!   faster outside their shot, which the same specification does not
//!   allow (C.3, head and torso inside the crop). One thing is looser
//!   than that reading: against the target's way the one bound is all
//!   there is, so a target re-seated far behind a fast walker crosses the
//!   crop faster than the speed cap (the picture itself then slows).
//! * **Gradually.** The pace carried changes by at most [`Carry::slew`] a
//!   second ([`PACE_SLEW`] crop widths a second, each second), at rest as
//!   well, where it falls to nothing. The cap moves with what is carried,
//!   and so never takes speed off a camera faster than that. Only the cap
//!   on the pace itself is kept at once: both caps are counted in crop
//!   widths, and a crop that narrows faster than the pace may fall (a
//!   stalled frame of half a second or more, while zooming in on someone
//!   at the fastest pace) takes what is carried down with it.
//! * **Never back to where someone was.** A camera that loses its
//!   subject at speed cannot stop on the spot, and a goal left where they
//!   were last seen would have it run past the place and come back to it.
//!   So while the subject is not seen the goal goes on at the pace the
//!   spring is still told, and from the step on which the spring reaches
//!   it, or runs past it, the goal is wherever the spring is: the camera
//!   glides to a stop along their way, a quarter of a crop width on from
//!   the fastest pace carried and a twentieth from a walk. A goal the
//!   spring has yet to reach is gone to as ever, also one that lies behind
//!   a camera on the move (a box re-seated on the last frame it was
//!   seen): what is not done is to pass a place and return to it.
//! * **Not into a wall.** The ideal crop of someone who walks out of the
//!   picture stops dead at the picture's edge, at walking pace, and a
//!   camera carried along with it would be stopped there by the wall
//!   within one step. So an axis that carries is *eased* toward a wall
//!   ([`Room::ease`]): a step toward a wall ends no nearer to it than a
//!   camera would be that slows down by [`Carry::brake`] every second
//!   ([`WALL_BRAKE`] crop widths a second) and comes to rest on the wall.
//!   Such a camera arrives, exactly and after a finite time (a pan along
//!   an edge rides the edge as before), and at any frame rate it is the
//!   same approach. Taking speed off the pace carried instead (at most
//!   the spring's rate times the room left) does not do: with its goal on
//!   the wall, a spring so driven is underdamped at every gain, crosses
//!   the wall and is stopped by it after all.
//!
//! What is not here: a camera that leads the walker (the specification's
//! look room), a pace kept up while the subject is not seen (dead
//! reckoning: the camera only glides to a stop), a cap on how hard the
//! camera brakes and a shortest hold at rest. And the goal of a moving axis
//! is the target it is shown, also on a frame for which a slower source
//! had nothing new: the pace is read over that frame ([`crate::pace`], "A
//! target that stays"), but the spring chases a goal that is a frame old.
//!
//! What following does on recorded stages, and what it costs, is in the
//! repository's HANDOFF.md ("The camera's following").
//!
//! # How hard it starts
//!
//! A spring starts as hard as its goal is far: sent to a goal a crop
//! width away, a centre travels at its speed cap from its second frame
//! on. So the step the spring takes is held back to what the axis may
//! pick up ([`Caps::pickup`], [`crate::pickup`]): from rest it is at its
//! speed cap no sooner than an even start gets it there. That is done to
//! every axis, the zoom as well, before the walls: a wall that closes in
//! still moves the axis as far as the wall goes. Slowing down is the
//! spring's, the slew's and the brake's as before.
//!
//! An axis that carries a pace is held back in what it picks up *on top
//! of that pace*: the cap is counted in the frame of its goal. Taking up
//! the pace of a subject who walks off is not held back there (how fast
//! the pace carried may change is the slew's business, above). What is
//! eased is the catching up from then on, and the way to a goal that
//! leaps, under a camera that walks as under one that stands.
//!
//! In the picture an axis that carries a pace is held as well
//! ([`Caps::with_pace`]): a centre to [`WITH_A_PACE`] crop widths a
//! second each second, or to its cap where that is more. However the
//! pace it carries comes up, the camera picks up no more than that. It is
//! what taking up the fastest walk asks, so no walk is followed worse for
//! it, however low the cap on top of the pace is set. What it holds is a
//! leap and a pace together, which without it show in the picture at the
//! rate a pace is believed ([`PACE_SLEW`]), and a pace that turns round:
//! behind someone who turns on the spot at a run the pace carried changes
//! at that rate too, and the camera picks the new way up at this one.
//!
//! What is seen of an axis is held by the hold in the picture: with a
//! pace the second cap, and without one the first, whose frame is the
//! picture's then. From one step to the next the speed that its travel
//! shows grows by no more than that cap allows between the middles of
//! the two steps ([`crate::pickup`], "What a viewer sees").
//!
//! # Invariants
//!
//! * An axis without a [`Carry`] and with no cap on what it picks up is a
//!   plain spring behind a dead zone: it carries nothing, and every step
//!   is the one it took before there was following, to the last bit.
//! * An axis that rests on its goal, carrying nothing, stays exactly where
//!   it is for as long as its targets stay inside the band and no wall
//!   pushes it, whatever their pace reads.
//! * In one step the spring moves by at most `(max_speed + |carried|) *
//!   dt` of its own, gains no more on a goal that travels at `carried`
//!   than what it may pick up lets it ([`crate::pickup`], "The rule"),
//!   and with a pace travels no further in the picture than what it may
//!   pick up there lets it ([`Caps::with_pace`]); only a wall that closes
//!   in moves it further.
//! * From one step to the next, the speed an axis's travel shows in the
//!   picture grows, the way it goes, by no more than it may pick up there
//!   between the middles of the two steps: half of each step, at
//!   [`Caps::with_pace`] for a step with a pace and at [`Caps::pickup`]
//!   for one without. That is exact for an axis no wall moves or eases.
//! * An axis that is shown the mirror image of its targets, in the
//!   mirror image of its room, is the mirror image; to the last bit
//!   where the mirror stands at nothing, so that mirroring rounds no
//!   number.
//! * `carried` is finite: zero without a carry, and with one never
//!   larger than `most` in size, and changed by at most `slew * dt` in a
//!   step except where `most` itself fell further than that.
//! * The goal of a moving axis that is shown a target is that target, and
//!   the goal of an axis at rest that is shown one stays where it is. The
//!   goal of an axis that is shown none and has a carry goes on by
//!   `carried * dt` a step (by nothing where that is no finite number: a
//!   step without end, over which nothing is carried any more), and from
//!   the step on which the spring is on it or has passed it, is where the
//!   spring is; with no carry it does not move.
//! * A step that an axis with a carry takes toward a wall, from `room`
//!   short of where that wall stood, ends at least `brake * (T - dt)^2 /
//!   2` short of where the wall stands now, `T = sqrt(2 * room / brake)`
//!   being the time the gentlest stop from there takes; from `dt >= T` on
//!   the wall is its to reach, and when the wall itself came nearer than
//!   that the axis stays where it was. Easing only holds a step back,
//!   never turns it round, and does nothing to a step away from a wall.
//! * After every step the spring is inside the room it was given.
//! * No step leaves the axis a number that is none: in a room that holds
//!   a finite number and closes at a finite speed, the spring's value and
//!   speed, the goal and what is carried are finite after every step,
//!   whatever the time step is (nothing, less, longer or shorter than a
//!   float can work with, no number at all; [`crate::spring`], "Steps and
//!   goals that are none"). A target that is no finite number is taken
//!   for none: its frame is one on which the subject was not seen.

use crate::pace::Pace;
use crate::pickup;
use crate::spring::Spring;

/// Fraction of the engage band below which a moving axis comes to rest.
pub(crate) const RELEASE_RATIO: f64 = 0.25;

/// The speed of a step of a target, over the time it took and in crop
/// widths per second, beyond which the step is a leap and not travel; see
/// "Following" in the module docs. Twice the fastest walk seen on recorded
/// stages, and a fifteenth of a crop width within one frame at 30 frames a
/// second.
pub(crate) const LEAP: f64 = 2.0;

/// The most the pace a centre carries changes, in crop widths per second
/// each second; see "Following" in the module docs.
pub(crate) const PACE_SLEW: f64 = 4.0;

/// What a centre that carries a pace may pick up in the picture however
/// low its cap on top of the pace, in crop widths per second each second;
/// see "How hard it starts" in the module docs. It is what the fastest
/// pace carried asks of a camera whose subject is off at once (2.55),
/// twice what the specification found acceptable for a crop a quarter of
/// the picture wide (C.4), and the default of the cap on top of the pace
/// as well ([`crate::FramerConfig::max_pan_accel`]).
pub(crate) const WITH_A_PACE: f64 = 2.5;

/// What a centre that may pick up `pickup` on top of the pace it carries
/// may pick up in the picture, both in crop widths per second each
/// second: [`WITH_A_PACE`], or `pickup` where that is more. No cap (zero)
/// where `pickup` is none.
pub(crate) fn with_a_pace(pickup: f64) -> f64 {
    if pickup > 0.0 {
        WITH_A_PACE.max(pickup)
    } else {
        0.0
    }
}

/// How fast a centre that carries its target's pace slows down before an
/// edge of the picture, in crop widths per second each second; see
/// "Following" in the module docs. Half a crop width of warning at the
/// fastest a camera travels, a twentieth at a brisk walk.
pub(crate) const WALL_BRAKE: f64 = 2.0;

/// The stretch of one axis the source picture leaves the crop, with a wall
/// at either end; see "Picture edges" in the controller's module docs.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Room {
    /// The lowest value allowed.
    pub(crate) lo: f64,
    /// The highest value allowed; never below `lo`.
    pub(crate) hi: f64,
    /// Speed at which both walls close in on the middle of the room, in
    /// units per second: positive while the crop grows, negative while it
    /// shrinks, zero for walls that stand.
    pub(crate) closing: f64,
}

impl Room {
    /// The room of the log-width: nothing wider than `widest`, the widest
    /// crop the picture holds. There is no wall on the narrow side: how far
    /// a shot may zoom in is the target's business ([`mod@crate::compose`]).
    pub(crate) fn of_log_width(widest: f64) -> Self {
        Self {
            lo: f64::NEG_INFINITY,
            hi: widest.ln(),
            closing: 0.0,
        }
    }

    /// The room of the centre of a crop that reaches `half` of the picture
    /// to either side of it, while `half` grows by `closing` per second. A
    /// crop as large as the picture has one place to be, the middle.
    pub(crate) fn of_centre(half: f64, closing: f64) -> Self {
        let half = half.min(0.5);
        Self {
            lo: half,
            hi: 1.0 - half,
            closing,
        }
    }

    /// The value in the room nearest to `value`.
    pub(crate) fn nearest(&self, value: f64) -> f64 {
        value.max(self.lo).min(self.hi)
    }

    /// Slows the step `spring` took from `from` in `dt` seconds down to an
    /// approach that can still stop at the wall ahead: seen from the wall,
    /// no faster than something that loses `brake` units a second each
    /// second and comes to rest on it, so that `brake * t * t / 2` of room
    /// is left `t` seconds before it arrives.
    ///
    /// `was` are the walls, low and high, as they stood when the step
    /// began. The approach is measured from those: a spring that was on a
    /// wall is not held back from following it as it gives way, and one
    /// that comes to a wall arrives on it in finite time, exactly. Only the
    /// spring's own step toward a wall is slowed, never turned round; a
    /// step that starts on or past a wall, and a wall that closes in on
    /// the spring, are [`Self::confine`]'s business.
    pub(crate) fn ease(
        &self,
        was: (f64, f64),
        spring: &mut Spring,
        from: f64,
        brake: f64,
        dt: f64,
    ) {
        if !(brake > 0.0 && dt > 0.0) {
            return;
        }
        // Toward the high wall (1) or the low one (-1): the room that was
        // left, and where that wall was and is.
        let (toward, wall_was, wall) = if spring.value > from {
            (1.0, was.1, self.hi)
        } else {
            (-1.0, was.0, self.lo)
        };
        let room = toward * (wall_was - from);
        if !(room > 0.0 && room.is_finite()) {
            return;
        }
        // How long the gentlest stop from the fastest approach takes.
        let time = (2.0 * room / brake).sqrt();
        if dt >= time {
            return;
        }
        let left = time - dt;
        let nearest = wall - toward * brake * left * left / 2.0;
        if toward * (spring.value - nearest) <= 0.0 {
            return;
        }
        if toward * (nearest - from) <= 0.0 {
            // The wall closes in faster than that: stay, and let it come.
            spring.value = from;
            spring.velocity = 0.0;
        } else {
            // Over a step too short to tell a wall's speed by (what it
            // moved, over that step, is past the largest number), the
            // wall counts as one that stands.
            let wall_speed = Some((wall - wall_was) / dt)
                .filter(|speed| speed.is_finite())
                .unwrap_or(0.0);
            spring.value = nearest;
            spring.velocity = toward * (brake * left + toward * wall_speed).max(0.0);
        }
    }

    /// Puts `spring` back in the room if it left: at the wall it crossed,
    /// travelling into that wall no faster than the wall itself moves.
    pub(crate) fn confine(&self, spring: &mut Spring) {
        if spring.value < self.lo {
            spring.value = self.lo;
            spring.velocity = spring.velocity.max(self.closing);
        } else if spring.value > self.hi {
            spring.value = self.hi;
            spring.velocity = spring.velocity.min(-self.closing);
        }
    }
}

/// How an axis carries its target's pace on one step, in the axis's own
/// units; see "Following" in the module docs.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Carry {
    /// The fastest pace carried, per second.
    pub(crate) most: f64,
    /// The speed of a step of the target, over the time it took, from
    /// which the step is a leap, per second.
    pub(crate) leap: f64,
    /// The most the pace carried changes, per second each second.
    pub(crate) slew: f64,
    /// How fast the axis slows down before a wall, per second each second;
    /// see [`Room::ease`].
    pub(crate) brake: f64,
}

/// The caps on an axis's own travel on one step, in the axis's units.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Caps {
    /// The fastest it travels, per second, on top of the pace it carries.
    pub(crate) speed: f64,
    /// The most its speed picks up on top of the pace it carries, per
    /// second each second; see "How hard it starts" in the module docs. No
    /// positive, finite number: no cap.
    pub(crate) pickup: f64,
    /// The most its speed picks up in the picture while it carries a
    /// pace, per second each second ([`with_a_pace`], for a centre). No
    /// positive, finite number: no cap.
    pub(crate) with_pace: f64,
}

/// One axis with dead-zone hysteresis.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Axis {
    /// The critically damped spring that moves the value.
    pub(crate) spring: Spring,
    /// Where the spring is heading; it follows the target only while moving.
    pub(crate) goal: f64,
    /// The target left the dead band and the axis is travelling to it.
    pub(crate) moving: bool,
    /// The target's pace, read off the targets of the frames so far.
    pub(crate) pace: Pace,
    /// The pace the spring was told on the last step, per second: zero for
    /// an axis that carries none.
    pub(crate) carried: f64,
    /// The walls, low and high, of the room of the last step, and before
    /// the first those of the room the axis was made in: where the walls
    /// stand as the next step begins.
    pub(crate) walls: (f64, f64),
}

impl Axis {
    /// An axis at rest at `value`, in `room`.
    pub(crate) fn new(value: f64, half_life: f64, max_speed: f64, room: &Room) -> Self {
        Self {
            spring: Spring::new(value, half_life, max_speed),
            goal: value,
            moving: false,
            pace: Pace::new(),
            carried: 0.0,
            walls: (room.lo, room.hi),
        }
    }

    /// Updates the goal if the target left the band, steps the spring
    /// under `caps` and keeps it in `room`. A moving axis comes to rest
    /// near its goal, or near the wall of `room` that keeps it from its
    /// goal. With a `carry` the moving axis also carries its target's
    /// pace, and comes to rest only once that pace reads slow, and without
    /// a target (or with one that is no finite number) it glides to a stop
    /// and takes its goal along. See "Following" and "How hard it starts"
    /// in the module docs.
    pub(crate) fn step(
        &mut self,
        target: Option<f64>,
        band: f64,
        caps: Caps,
        carry: Option<Carry>,
        dt: f64,
        room: &Room,
    ) {
        // A target that is no number is none: the frame is one on which
        // the subject was not seen.
        let target = target.filter(|target| target.is_finite());
        // What the target's pace reads now, and how much of it is wanted.
        let (mut reading, mut wanted) = (0.0, 0.0);
        match target {
            Some(target) => {
                if let Some(carry) = carry {
                    self.pace.observe(target, dt, carry.leap);
                    reading = self.pace.get();
                }
                let error = (target - self.spring.value).abs();
                if !self.moving && error > band {
                    self.moving = true;
                }
                if self.moving {
                    self.goal = target;
                    wanted = reading;
                }
            }
            None => self.pace.lose(),
        }
        self.carried = match carry {
            Some(carry) => {
                let change = carry.slew * dt.max(0.0);
                let slewed = wanted.max(self.carried - change).min(self.carried + change);
                // Never more than this step may carry: that caps what is
                // wanted, and what was carried before, should the cap
                // itself have fallen by more than the change allowed.
                slewed.max(-carry.most).min(carry.most)
            }
            None => 0.0,
        };
        // The goal of a subject that is not seen goes on at the pace the
        // spring is told. `before` is where the spring stands to it as the
        // step begins.
        let from = self.spring.value;
        let before = from - self.goal;
        let unseen = carry.is_some() && target.is_none();
        if unseen && dt > 0.0 {
            // Over a step without end the slew has left nothing to carry,
            // and nothing times no end is no number: the goal then stays.
            let travel = self.carried * dt;
            if travel.is_finite() {
                self.goal += travel;
            }
        }
        self.spring.max_speed = caps.speed;
        let was = self.spring.velocity;
        self.spring.follow(self.goal, self.carried, dt);
        // Held to what it may pick up: on top of the pace it carries, and
        // with a pace in the picture as well.
        let bound = self.spring.bound(self.carried);
        pickup::hold_back(
            &mut self.spring,
            from,
            was,
            self.carried,
            bound,
            caps.pickup,
            dt,
        );
        if self.carried != 0.0 {
            let with = caps.with_pace;
            pickup::hold_back(&mut self.spring, from, was, 0.0, bound, with, dt);
            // A step cut there may end the faster for being further
            // behind: not faster on top of its pace than the first hold
            // let it (`pickup`, "Two frames").
            pickup::no_faster(&mut self.spring, from, was, self.carried, caps.pickup, dt);
        }
        if let Some(carry) = carry {
            room.ease(self.walls, &mut self.spring, from, carry.brake, dt);
        }
        room.confine(&mut self.spring);
        self.walls = (room.lo, room.hi);
        // Nor is it gone back to: a spring that was on it, or ran past it
        // on this step, keeps it.
        let after = self.spring.value - self.goal;
        if unseen && before * after <= 0.0 {
            self.goal = self.spring.value;
        }
        let reachable = room.nearest(self.goal);
        // The pace a plain spring trails by exactly the release distance:
        // slower than this, the target is one to come to rest on.
        let walking =
            carry.is_some() && reading.abs() >= band * RELEASE_RATIO * self.spring.rate() / 2.0;
        if self.moving && !walking && (reachable - self.spring.value).abs() < band * RELEASE_RATIO {
            self.moving = false;
        }
    }
}

#[cfg(test)]
mod tests;
