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
//! In one step an axis gets no further than something would that had the
//! axis's speed as the step began and picked up `pickup` units a second,
//! each second, until it travelled at the most the axis may (`most`):
//!
//! ```text
//! t   = min((most - had) / pickup, dt)          seconds of picking up
//! far = had t + pickup t² / 2 + most (dt - t)
//! ```
//!
//! `had` is the speed the axis had *the way this step goes*: nothing, if
//! it stood or travelled the other way. A step that goes further than
//! `far` is cut to it, and the axis then travels at `had + pickup t`, or
//! at the speed the spring's own step ended with where that is less.
//! While the spring pulls harder than the cap that is the motion of
//! something that speeds up evenly, exactly and at any frame rate: the
//! steps add up to `pickup t² / 2`, however long each is. A step within
//! `far` is the spring's own, and from the step on which the spring pulls
//! no harder than the cap the motion is the spring's again, from where the
//! even start has brought it.
//!
//! And an axis ends no step faster, the way it then goes, than it
//! travelled that way as the step began and `pickup dt`. A step that was
//! cut keeps to that by what it was cut to. One that was not nearly
//! always does of itself: a spring that pulls an axis on pulls hardest as
//! the step begins, so that a step which picked up more also went further
//! than `far`. The exception is the step within which an axis turns
//! round. It was losing ground, the spring pulls it about, and it ends
//! the step gaining, by as much as it was losing at most, while the step
//! as a whole went nowhere. Such a step is left where the spring put it
//! and slowed to what an even start from rest has come to in the step's
//! time.
//!
//! The spring's own speed is the lesser on the step within which its pull
//! falls under the cap, and on a step so long that the spring had all but
//! arrived. Taking it keeps the hold from ever speeding an axis up: a cut
//! step ends behind the spring's in place *and* no faster, and from such a
//! state a critically damped spring never gets ahead of one that was not
//! held. (The difference of two such springs with one goal is itself such
//! a spring's motion about nothing, `(d + (v + y d) t) exp(-y t)`: one
//! that is behind by `d` and not faster, `v` and `d` of one sign, stays
//! behind, and each cut adds to both.) So a spring eased on its way to a
//! goal is never further along than the same spring left alone. That is
//! exact between two springs; the cap on a spring's speed cuts a step's
//! travel and is none of that motion, and with it the two can differ the
//! other way by a hair.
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
//! picture's frame, and all there is. To a centre that carries its
//! subject's pace ([`crate::axis`], "Following") it means that *taking
//! the pace up is not held to it*. Seen from the goal, a camera at rest
//! whose subject walks off is falling behind, and coming up to their pace
//! is slowing down, which is the spring's own as all slowing down is.
//! What is held is the speed the camera picks up on top of the pace, to
//! make good the ground it lost: the catching up is an even start, and a
//! goal that leaps under a camera that walks is gone to as gently as
//! under one that stands.
//!
//! So a walker is followed nearly as without the cap. No step is held
//! until the camera travels at the pace it carries, and for anyone who
//! walks at up to half a crop width a second that is their pace by then:
//! they are as far from the middle of their shot at worst as without a
//! cap, to the last bit. Behind a faster walker what is carried is still
//! short of their pace at that moment (a pace is believed gradually), so
//! the camera has ground to make good while they still pull away, and
//! the even catching up lets them a little further: a thousandth of a
//! crop width at 0.6 crop widths a second and a fiftieth at one, the
//! fastest pace carried (0.31 of the crop off the middle for 0.29), and
//! up to a twentieth on a source that shows a fast walk at a fifth of the
//! program's rate, where a pace is read later. A cap of the same size
//! counted in the picture's frame costs far more: it left the walker at
//! a crop width a second 0.47 off the middle at worst.
//!
//! **In the picture's frame** an axis that carries a pace is held as well:
//! a centre to 2.5 crop widths a second each second
//! ([`crate::axis::WITH_A_PACE`]), twice the default of `pickup`, or to
//! `pickup` where that is set higher. Going with its subject, a camera
//! picks up no more than that in the picture, whatever the pace it is told
//! does. It is what the fastest walk asks. Behind someone who is off at
//! once at a crop width a second, a camera without any cap picks up 2.55
//! crop widths a second each second at most, and 1.4 to 2 behind slower
//! walks, so no walk is followed worse for it (0.0005 crop widths further
//! from the middle, in that one case). What it holds is a pace and a leap
//! together: a camera at its speed cap on the way to a box seated anew,
//! while the pace it carries comes up four crop widths a second each
//! second, picks all of that up in the picture. Three minutes of the
//! demonstration stage had 46 ticks on which a camera picked up over 2.6,
//! and 3.8 at most; held, it has 2, at 2.7, each the tick after a camera
//! turned round (where a tick's travel tells the speed it ended with a
//! little short).
//!
//! What the cap costs is time at the start of a long way: a camera that
//! reaches its speed cap `c` after `c / pickup` seconds instead of at once
//! is `c² / (2 pickup)` behind one that started at full speed, 0.064 crop
//! widths at the defaults (a sixth of a second of travel).
//!
//! # Only picking up
//!
//! Slowing down is not held back: a step that goes less far than the
//! axis was travelling is within `far` always. That is on purpose. A
//! camera that may not brake as hard as its spring asks runs past its
//! goal and has to come back, which shows more than the braking does, and
//! the spring's own stop is gentle as it is: from its speed cap `c` onto a
//! goal that stands it slows by at most `c y / e`, 0.45 crop widths a
//! second each second at the pan's defaults. What does brake hard is a
//! camera that carries a pace its subject drops (up to four crop widths a
//! second each second, so that it stops where they do) and one before an
//! edge of the picture (two). A cap on those needs room to stop in, which
//! is the specification's look room: a later piece.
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
//!   `pickup dt` above what it travelled that way before, and than the
//!   spring's own step ended. Its speed in the picture stays within the
//!   spring's bound.
//! * No step ends with the axis travelling faster on top of the pace, the
//!   way it then goes, than it travelled that way as the step began and
//!   `pickup dt`; and none with it faster, that way, than the spring's
//!   own step ended.
//! * A step within `far` that picks up no more than that is left as it
//!   is, to the last bit; so is every step under a `pickup` that is no
//!   positive, finite number (no cap), over a time that is none, over one
//!   without end, and beside a pace that is no finite number (on which
//!   the spring took no step).

use crate::spring::Spring;

/// How far something gets in `dt` seconds that travels at `had` and picks
/// up `pickup` a second, each second, until it travels at `most`, and how
/// fast it travels then; see "The rule" in the module docs. `had` is less
/// than `most`, which may be without end; `pickup` and `dt` are positive
/// and finite.
fn reach(had: f64, pickup: f64, most: f64, dt: f64) -> (f64, f64) {
    let time = (most - had) / pickup;
    if time < dt {
        ((had + most) / 2.0 * time + most * (dt - time), most)
    } else {
        // Where the two accounts meet, rounding must not put the speed
        // past the most.
        (
            (had + pickup * dt / 2.0) * dt,
            (had + pickup * dt).min(most),
        )
    }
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
    // No cap, no time, or a time without end, over which any speed is
    // picked up; and no step, beside a pace that is none.
    let capped = pickup > 0.0 && pickup.is_finite();
    if !(capped && dt > 0.0 && dt.is_finite() && pace.is_finite()) {
        return;
    }
    // In that frame: what the spring gained on it, and which way.
    let drift = pace * dt;
    let step = spring.value - from - drift;
    let way = step.signum();
    // The speed it had on top of the pace the way this step goes, and the
    // most the spring's bound leaves it that way.
    let had = ((was - pace) * way).max(0.0);
    let most = bound - pace * way;
    // (At its most already, the spring's own cap rules the step.)
    if had < most {
        let (far, speed) = reach(had, pickup, most, dt);
        if step.abs() > far {
            // The speed the spring's own step ended with, on top of the
            // pace and the way the step went.
            let own = ((spring.velocity - pace) * way).max(0.0);
            spring.value = from + drift + far * way;
            spring.velocity = pace + speed.min(own) * way;
        }
    }
    // No step ends faster, the way the axis then goes, than it went that
    // way before and what it may pick up; which a step that is not cut
    // can, when the axis turned round within it.
    let after = spring.velocity - pace;
    let may = ((was - pace) * after.signum()).max(0.0) + pickup * dt;
    if after.abs() > may {
        spring.velocity = pace + may.copysign(after);
    }
}

#[cfg(test)]
mod tests;
