//! Group boxes: a "person" box drawn around several people is not a person.
//!
//! # Theory
//!
//! Asked for "a person", OWLv2 sometimes also boxes several people at once:
//! a band in a line, a row of a choir. Such a box must not become a
//! subject (framing it frames nobody in particular), and above all it must
//! not hold objects: a guitar on a stand in front of the band lies inside
//! the band's box, and would make "the band" a guitarist. So group boxes
//! are dropped before objects are attached.
//!
//! What tells a group box from a person's is not that other "person" boxes
//! lie inside it. A performer's own box holds other person boxes all the
//! time:
//!
//! * their own parts: OWLv2 also boxes a head and shoulders, a torso or a
//!   pair of legs as "a person", and nested boxes that small survive
//!   non-maximum suppression;
//! * people behind them: for a speaker standing downstage, the band or
//!   choir at the back is smaller and falls inside the speaker's box;
//! * people in front of them: audience heads between the camera and the
//!   stage overlap a performer's legs;
//! * pictures behind them: photos on a projection screen.
//!
//! The first rule here counted boxes ("two or more other people at least
//! 80% inside"), so it dropped exactly those performers, for as long as two
//! such boxes lay inside theirs: the person standing closest to the camera,
//! the one the operator most wants, was not found. A group box is
//! recognised by its *members* instead. It is drawn around people standing
//! next to each other, so it holds at least two person boxes that are
//!
//! * mostly inside it ([`GROUP_CONTAINS`]),
//! * about as tall as it is ([`MEMBER_HEIGHT`]): the box of a line of
//!   people is no taller than its people, while parts, distant people,
//!   heads and photos are much shorter than the performer in front of them,
//!   and
//! * side by side ([`SIDE_BY_SIDE`]): their centres are at least half the
//!   wider one's width apart. Two singers sharing a microphone overlap by
//!   up to half a body and are still two people next to each other, while
//!   a person's parts are stacked above each other, however tall each is
//!   (an upper body and a pair of legs are each half the height): a box
//!   that lies within another's horizontal extent, as a leg, an arm or a
//!   second box on the same person does, has its centre less than half
//!   that box's width from the other's, whatever its own width.
//!
//! All three compare a length with a length along the same axis, so the
//! rule does not depend on the frame's aspect ratio, although coordinates
//! are normalized per axis.
//!
//! # Limits
//!
//! The rule errs towards keeping boxes, because a kept group costs little
//! (a weak extra subject the operator can hide; an object in it still goes
//! to its real holder when that person is boxed too and scores at least as
//! high) and a dropped performer costs the show. So:
//!
//! * a box around people who are small in it is kept: the projection
//!   screen full of photos that OWLv2 sometimes boxes as "a person", a
//!   block of audience seats, a choir standing three rows deep. Nothing in
//!   the boxes tells such a box from a speaker standing in front of those
//!   people. An object lying in it that nobody holds is then attached to
//!   it. (The first rule dropped these, at the price above);
//! * two people who stand right in front of or behind a third, both at
//!   least half that person's height, side by side and mostly inside that
//!   person's box, still make the third a "group". Their boxes would have
//!   to lie almost entirely within the performer's. The same goes for two
//!   narrow parts of one body, each at least half its height, boxed as
//!   people on opposite sides of it (an arm and a leg), which no model
//!   output seen so far contained;
//! * two people who overlap by more than half a body (an embrace, one
//!   right behind the other) are not side by side, and a box around both
//!   is kept.
//!
//! # Invariants
//!
//! * Pure, and independent of the order of the boxes.
//! * Only boxes are compared; scores are carried along untouched.
//! * A list with fewer than three boxes is never changed: a group needs two
//!   members besides itself.

use ac_core::Rect;

use super::overlap_fraction;

/// Fraction of a person's box that must lie inside another box to be one
/// of that box's members.
const GROUP_CONTAINS: f64 = 0.8;

/// Smallest height of a member, as a fraction of the group box's height:
/// people standing in a line are about as tall as the box around them.
const MEMBER_HEIGHT: f64 = 0.5;

/// Two members stand side by side when their centres are at least this
/// fraction of the wider one's width apart, sideways. Neighbours in a line
/// are a whole width apart and two people at one microphone about half;
/// a box inside another's horizontal extent (a part, a duplicate) is
/// always nearer than half.
const SIDE_BY_SIDE: f64 = 0.5;

/// Removes the group boxes from `people`; see the module docs.
pub(super) fn drop_groups(people: &mut Vec<(Rect, f32)>) {
    let groups: Vec<bool> = people
        .iter()
        .map(|(outer, _)| is_group(outer, people))
        .collect();
    let mut flags = groups.into_iter();
    people.retain(|_| !flags.next().unwrap_or(false));
}

/// True when `outer` is drawn around at least two of `people` standing
/// side by side.
fn is_group(outer: &Rect, people: &[(Rect, f32)]) -> bool {
    let members: Vec<&Rect> = people
        .iter()
        .map(|(inner, _)| inner)
        .filter(|inner| {
            *inner != outer
                && inner.h >= MEMBER_HEIGHT * outer.h
                && overlap_fraction(inner, outer) >= GROUP_CONTAINS
        })
        .collect();
    members
        .iter()
        .enumerate()
        .any(|(i, a)| members[i + 1..].iter().any(|b| side_by_side(a, b)))
}

/// True when `a` and `b` stand next to each other rather than above or on
/// top of each other; see [`SIDE_BY_SIDE`].
fn side_by_side(a: &Rect, b: &Rect) -> bool {
    let apart = (a.center().x - b.center().x).abs();
    apart >= SIDE_BY_SIDE * a.w.max(b.w)
}

#[cfg(test)]
mod tests;
