//! How hard an axis may start: a cap on the speed it picks up.
//!
//! A critically damped spring starts as hard as its goal is far. From
//! rest, an error `e` away, its speed grows by `y² e` a second
//! ([`crate::spring`]): by 9.5 crop widths a second, each second, for
//! every crop width of error at the pan's half-life of 0.45 s. A target
//! half a crop off (a box the detector seats anew, a subject found again
//! elsewhere) has the camera at its speed cap within five frames, one a
//! crop away within two. A picture that stands in one frame and travels
//! at full speed a few frames on reads as a jolt, not as a camera that
//! someone moves. The specification asks for an explicit cap (C.4: the
//! proof of concept's peak of about 1,200 source pixels a second squared
//! was acceptable and 8,759 was rejected; on a 4K source that is 0.31 and
//! 2.3 picture widths, so 1.25 and 9 crop widths for a crop a quarter of
//! the picture wide).
//!
//! # The rule
//!
//! A step is held to three things, each counted the way the step goes,
//! or the axis after it, and all under one number: what the axis may
//! pick up, `pickup` units a second each second.
//!
//! **How far it gets.** No further than something would that had the
//! axis's speed as the step began and picked up `pickup` until it
//! travelled at the most the axis may (`most`):
//!
//! ```text
//! t   = min((most - had) / pickup, dt)          seconds of picking up
//! far = had t + pickup t² / 2 + most (dt - t)
//! ```
//!
//! `had` is the speed the axis had the way this step goes. A step that
//! goes further than `far` is cut to it, and the axis then travels at
//! `had + pickup t`, or slower where its spring says so ("Never ahead").
//! While the spring pulls harder than the cap that is the motion of
//! something that speeds up evenly, exactly and at any frame rate: the
//! steps add up to `pickup t² / 2`, however long each is. A step within
//! `far` is the spring's own, and from the step on which the spring pulls
//! no harder than the cap the motion is the spring's again, from where
//! the even start has brought it.
//!
//! **How fast it ends, by the speed it had.** No faster, the way the axis
//! then goes, than it travelled that way as the step began and `pickup
//! dt`.
//!
//! **How fast it ends, by how far it got.** In a frame that stands: no
//! faster, the way the axis then goes, than the speed the step's own
//! travel shows that way (`travel / dt`; none, if the step went the other
//! way) and `pickup dt / 2`.
//!
//! A step that was cut keeps to the last two by what it was cut to: an
//! even start ends `pickup t` above the speed it began with, and half of
//! that above the speed its travel shows. They are there for the steps
//! that were not cut ("How a step ends").
//!
//! # A step that turns the axis round
//!
//! An axis that travels one way while its spring takes it the other has,
//! the way the step goes, less than no speed. How that counts depends on
//! the frame the hold is counted in ("Two frames").
//!
//! *In a frame that stands* it counts in full. `had` is less than
//! nothing; the axis stands for the `-had / pickup` seconds that losing
//! such a speed takes at the cap, and what is left of the step is its
//! start. It ends no faster the new way than `had + pickup dt`: not at
//! all, if the whole step went on losing the old speed. (It does not go
//! on the old way meanwhile: slowing down is the spring's, and the
//! spring had it turn.) So the one step on which a camera turns is not
//! both the hardest of stops and a start: the speed it keeps changes by
//! `pickup dt` at most toward the way it ends up going.
//!
//! *In a frame that travels* a speed the other way counts for nothing,
//! and the axis starts as from rest there. Such a frame has another pace
//! on every step (it is the pace the spring is told, which follows a
//! subject's), and what the axis "had the other way" in it is in part
//! that change. Counted in full it pins a camera to a pace that falls,
//! and everyone who slows down is followed worse. What such an axis does
//! in the picture is held there, in a frame that stands.
//!
//! # How a step ends
//!
//! The speed a spring ends a step with is a number it keeps for its next
//! step; nobody sees it. What is seen is where the axis is, step after
//! step. The first of the two rules for that number keeps a spring from
//! saying it gained more speed than it may. The second keeps it from
//! saying it travels faster than it was seen to: a step that got
//! `travel` far took the axis along at `travel / dt` on the whole, and an
//! even start that did so ends `pickup dt / 2` above that at most.
//!
//! A spring's own step nearly always keeps to both of itself. It pulls
//! hardest as a step begins, so that a step which picked up more than it
//! may also went further than `far`, and was cut. The exceptions are a
//! step within which the axis turned round, and a step over which the
//! pull on it grew: an axis ahead of a goal whose pace it is still coming
//! up to, or a step long enough to hold a slowing and a start. Such a
//! step is left where the spring put it, and slowed.
//!
//! The second rule is asked only where it says something. In a frame
//! that travels, what the axis gained on the frame over one step says
//! nothing of the next, whose frame is another. And a float tells where a
//! step ended to the last place of that number and no closer, which the
//! rule gives: a step cut to an even start is at the bound exactly, and
//! rounding must not slow it.
//!
//! # What a viewer sees
//!
//! Together the three make the cap one on what is seen. Let `v` be the
//! speed that the travel of a step shows (`travel / dt`), and `w` the
//! same of the step before, counted the way this step goes, and as
//! nothing if that step went the other way. In a frame that stands,
//!
//! ```text
//! v - w <= pickup (dt_before + dt) / 2
//! ```
//!
//! which is the cap times the time between the middles of the two steps
//! (half of each step at the cap it was held to, where those differ).
//! The step before ended no faster than `w + pickup dt_before / 2`, by
//! how far it got; and from that speed this step got no further than
//! `pickup dt / 2` more a second takes it, or less far after a speed the
//! other way. It holds for any spring (one that snaps too), any steps,
//! and whatever the goal does. Over three minutes of the demonstration
//! stage no crop's centre or width picks up more than that between two
//! ticks; with no cap the centres did on 107 pairs of ticks, by up to
//! 1.8 times, and the widths on 221.
//!
//! # Never ahead
//!
//! A cut step ends behind the spring's own, and must not end so fast
//! that the axis later gets ahead of where the spring alone would be:
//! easing is holding back. The difference of two critically damped
//! springs with one goal is itself such a spring's motion about nothing,
//! `(d + (v + y d) t) exp(-y t)` for a difference `d` in place and `v` in
//! speed, and that never changes sign while `v + y d` has the sign of
//! `d`. So a step cut `behind` short may end as fast as the spring's own
//! step did and `y behind` more (`y` being the spring's rate), and no
//! faster. The even start's speed is the lesser nearly always; the
//! spring's is on the step within which its pull falls under the cap, and
//! on a step so long that the spring had all but arrived. (A spring that
//! snaps is on its goal, at rest, after any step: its own step says
//! nothing of a speed, its rate is without end, and so its start is the
//! even one throughout.) That is exact between two springs. The cap on a
//! spring's speed cuts a step's travel and is none of that motion, and
//! with it the two can differ the other way by a hair.
//!
//! # Two frames
//!
//! All of it is counted in a frame that travels at a pace of its own
//! ([`hold_back`]'s `pace`): the step is what the axis gained on that
//! frame, `had` the speed it had on top of the pace, and `most` what the
//! spring's bound in the picture leaves it on top of the pace, the way
//! the step goes. An axis is held twice ([`crate::axis`]).
//!
//! **In the frame of its goal**, which travels at the pace the spring is
//! told ([`Spring::follow`]), it is held to `pickup`. To an axis that is
//! told no pace (the zoom; a centre that carries none) that is the
//! picture's frame, which stands, and all there is. To a centre that
//! carries its subject's pace ([`crate::axis`], "Following") it means
//! that *taking the pace up is not held to it*. Seen from the goal, a
//! camera at rest whose subject walks off is falling behind, and coming
//! up to their pace is slowing down, which is the spring's own as all
//! slowing down is. What is held is the speed the camera picks up on top
//! of the pace, to make good the ground it lost: the catching up is an
//! even start, and a goal that leaps under a camera that walks is gone to
//! as gently as under one that stands.
//!
//! **In the picture's frame** an axis that carries a pace is held as
//! well: a centre to 2.5 crop widths a second each second
//! ([`crate::axis::WITH_A_PACE`]), or to `pickup` where that is set
//! higher. That is what taking up the fastest pace asks (2.55, behind
//! someone who is off at once at a crop width a second), so no walk is
//! followed worse for it, however low `pickup` is set. What it holds is a
//! pace and a leap together: a camera on its way to a box seated anew,
//! while the pace it carries comes up four crop widths a second each
//! second, would pick all of that up in the picture.
//!
//! **Held twice**, a step is cut twice at most, and its speed is then
//! put to the rule of the goal's frame once more ([`no_faster`]): the
//! second cut may leave the axis faster than the first did, since a step
//! further behind may end faster. Each rule for how a step ends keeps
//! the speed within a stretch of speeds, and the three stretches (two in
//! the picture, one on top of the pace) have a speed in common, because
//! each two of them do: the speed the axis had; nothing; and the speed
//! the step's travel shows, which the first cut leaves within what the
//! goal's frame allows, and the second between that and the speed the
//! axis had (nothing, if that was the other way). So putting the speed to
//! them in turn leaves it within all three.
//!
//! # What it costs
//!
//! Time at the start of a long way: a camera that reaches its speed cap
//! `c` after `c / pickup` seconds instead of at once is `c² / (2 pickup)`
//! behind one that started at full speed, 0.032 crop widths at the pan's
//! defaults (a twelfth of a second of travel).
//!
//! Following, it costs nothing up to a brisk walk, and a little behind
//! whoever asks more of a camera than it may pick up. At the pan's
//! default of 2.5 (the controller's tests of starts and turns have each
//! number, and those at half the default):
//!
//! * Someone who is off at once at up to 0.8 crop widths a second, and
//!   someone who stops dead from such a walk, is framed as without a cap,
//!   to the last bit; so, to the fourth decimal, is someone who paces to
//!   and fro and turns no harder than 2.5 crop widths a second each
//!   second.
//! * Behind someone who is off at once at the fastest pace carried, a
//!   crop width a second, the shot is 0.006 of its width further from
//!   them at worst (0.286 for 0.280).
//! * Someone who turns on the spot at a run, without a pause, is up to
//!   0.09 of the crop further from the middle of their shot (0.63 for
//!   0.54 at a crop width a second; nothing at up to 0.6, and nothing
//!   for whoever stands for half a second before they come back).
//!
//! # Only picking up
//!
//! Slowing down is not held back: a step over which a spring goes one
//! way and slows all through is within every one of the rules. That is
//! on purpose. A camera that may not brake as hard as its spring asks
//! runs past its goal and has to come back, which shows more than the
//! braking does, and the spring's own stop is gentle as it is: from its
//! speed cap `c` onto a goal that stands it slows by at most `c y / e`,
//! 0.45 crop widths a second each second at the pan's defaults. What does
//! brake hard is a camera that carries a pace its subject drops (up to
//! four crop widths a second each second, so that it stops where they
//! do) and one before an edge of the picture (two). A cap on those needs
//! room to stop in, which is the specification's look room: a later
//! piece. Nor is there a cap on how fast the picking up itself sets in
//! (jerk): an even start begins at its full rate.
//!
//! A wall that closes in on the axis moves it as far as the wall goes,
//! whatever it may pick up: the crop stays inside the picture first (the
//! walls come after this, [`crate::axis`]).
//!
//! # Invariants
//!
//! All in the frame the hold is counted in:
//!
//! * A step is held back, never pushed on and never turned round: the
//!   value ends between where the frame's own travel alone would have put
//!   it (`from + pace dt`) and where the spring put it.
//! * A step that is cut leaves the axis travelling, on top of the pace,
//!   the way the step went or not at all: no faster than `most`, than
//!   `pickup dt` above what it travelled that way before (a speed the
//!   other way counted as "A step that turns the axis round" says), and
//!   than the spring's own step ended and its rate times what the cut
//!   leaves it behind. Its speed in the picture stays within the spring's
//!   bound.
//! * No step ends with the axis travelling faster on top of the pace, the
//!   way it then goes, than it travelled that way as the step began and
//!   `pickup dt`; in a frame that stands, none ends faster either than
//!   its travel shows that way and `pickup dt / 2` (to the last place of
//!   where it ended); and none ends faster, that way, than the spring's
//!   own step did.
//! * In a frame that stands, the speed a step's travel shows exceeds that
//!   of the step before, the way it goes, by no more than `pickup` times
//!   the time between the middles of the two steps ("What a viewer
//!   sees").
//! * A step within `far` that ends no faster than those rules allow is
//!   left as it is, to the last bit. So is every step over which a spring
//!   went one way and slowed all through; and every step under a
//!   `pickup` that is no positive, finite number (no cap), over a time
//!   that is none, over one without end, and beside a pace that is no
//!   finite number (on which the spring took no step).
//! * The mirror image of a step is held to the mirror image, to the last
//!   bit.
//! * A hold leaves a finite spring finite, whatever numbers it is handed:
//!   where the frame's own travel, or the speed a cut would leave, is
//!   past the largest number, the step is left the spring's.

use crate::spring::Spring;

/// How far something gets the way a step goes in `dt` seconds, and how
/// fast it travels then, whose velocity that way is `had` as the step
/// begins and rises by `pickup` a second, each second, until it is `most`;
/// see "The rule" in the module docs. A `had` of less than nothing is a
/// speed the other way: it stands for as long as losing that takes.
/// `had` is less than `most`, which is not less than nothing and may be
/// without end; `pickup` and `dt` are positive and finite.
fn reach(had: f64, pickup: f64, most: f64, dt: f64) -> (f64, f64) {
    // The time it stands, and the speed and the time it sets off with.
    let stands = (-had / pickup).clamp(0.0, dt);
    let (from, left) = (had.max(0.0), dt - stands);
    let time = (most - from) / pickup;
    if time < left {
        ((from + most) / 2.0 * time + most * (left - time), most)
    } else {
        // Where the two accounts meet, rounding must not put the speed
        // past the most.
        (
            (from + pickup * left / 2.0) * left,
            (had + pickup * dt).max(0.0).min(most),
        )
    }
}

/// The speed an axis that travelled at `was` had the way `way` (one, or
/// minus one) in a frame that travels at `pace`, as a step counts it; see
/// "A step that turns the axis round" in the module docs. In a frame that
/// stands, a speed the other way is less than nothing; in one that
/// travels it is nothing, as is a speed that is no number in either.
fn along(was: f64, pace: f64, way: f64) -> f64 {
    let had = (was - pace) * way;
    if pace == 0.0 && !had.is_nan() {
        had
    } else {
        had.max(0.0)
    }
}

/// Whether a hold counts at all: under a cap that is one (`pickup` a
/// positive, finite number), over a time that is one, and beside a pace
/// that is a number. With no cap, no time or a time without end (over
/// which any speed is picked up), there is nothing to hold; beside a pace
/// that is none the spring took no step.
fn counts(pickup: f64, pace: f64, dt: f64) -> bool {
    let capped = pickup > 0.0 && pickup.is_finite();
    capped && dt > 0.0 && dt.is_finite() && pace.is_finite()
}

/// Holds the step `spring` took in `dt` seconds from `from`, where it
/// travelled at `was`, back to what it may pick up (`pickup`) in a frame
/// that travels at `pace`: the pace the spring was told on that step, for
/// the frame of its goal, or nothing, for the picture's. `bound` is the
/// fastest the spring travels in the picture ([`Spring::bound`]). See the
/// module docs.
pub(crate) fn hold_back(
    spring: &mut Spring,
    from: f64,
    was: f64,
    pace: f64,
    bound: f64,
    pickup: f64,
    dt: f64,
) {
    if !counts(pickup, pace, dt) {
        return;
    }
    // Where the frame's own travel alone puts the axis; past the largest
    // number there is nothing to hold a step back to.
    let drift = pace * dt;
    let rest = from + drift;
    if !rest.is_finite() {
        return;
    }
    // In that frame: what the spring gained on it, and which way.
    let step = spring.value - from - drift;
    let way = step.signum();
    // The speed it had on top of the pace the way this step goes, and the
    // most the spring's bound leaves it that way.
    let had = along(was, pace, way);
    let most = bound - pace * way;
    // (At its most already, the spring's own cap rules the step.)
    if had < most {
        let (far, speed) = reach(had, pickup, most, dt);
        if step.abs() > far {
            // The speed the spring's own step ended with, on top of the
            // pace and the way the step went, and what the cut leaves the
            // axis behind it: a spring that far behind may be that much
            // faster, times its rate, and still never be ahead.
            let own = ((spring.velocity - pace) * way).max(0.0);
            let behind = step.abs() - far;
            let velocity = pace + speed.min(own + spring.rate() * behind) * way;
            // (Past the largest number there is no speed to hold a step
            // to: such a step is left the spring's.)
            if velocity.is_finite() {
                spring.value = rest + far * way;
                spring.velocity = velocity;
            }
        }
    }
    no_faster(spring, from, was, pace, pickup, dt);
}

/// Lets the step `spring` took in `dt` seconds from `from`, before which
/// it travelled at `was`, end no faster in a frame that travels at
/// `pace`, the way the axis then goes, than its velocity that way was and
/// what it may pick up (`pickup`); and, in a frame that stands, no faster
/// than the step's own travel shows and half of what it may pick up: the
/// second half of the rule, which a step that is cut keeps of itself. It
/// is [`hold_back`]'s last act, and changes no value; see "How a step
/// ends" in the module docs, and "Two frames" there for where it is
/// asked for again.
pub(crate) fn no_faster(spring: &mut Spring, from: f64, was: f64, pace: f64, pickup: f64, dt: f64) {
    if !counts(pickup, pace, dt) {
        return;
    }
    let after = spring.velocity - pace;
    let way = after.signum();
    let mut may = (along(was, pace, way) + pickup * dt).max(0.0);
    if pace == 0.0 {
        // The speed the step's travel shows, the way the axis now goes:
        // none, if the step went the other way. A float tells where the
        // step ended to the last place of that number and no closer,
        // which is given: a step cut to an even start is at this bound
        // exactly, and rounding must not slow it.
        let travel = ((spring.value - from) * way).max(0.0);
        let shown = (travel + spring.value.abs() * f64::EPSILON) / dt;
        may = may.min(shown + pickup * dt / 2.0);
    }
    if after.abs() > may {
        spring.velocity = pace + may.copysign(after);
    }
}

#[cfg(test)]
mod tests;
