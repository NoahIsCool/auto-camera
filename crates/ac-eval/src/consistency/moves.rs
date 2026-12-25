//! What the trace shows between the looks, judged by the looks around it:
//! boxes that jump, and trackers that doubt.
//!
//! # Jumps
//!
//! A tracking subject *jumps* on a tick when its box's centre is more
//! than [`Rules::jump_widths`] (half) of its width sideways, or of its
//! height vertically, from where it was on the tick before, by the wider
//! and the taller of its two boxes. A box narrower than
//! [`Rules::narrow_width`] is measured in that width instead of its own,
//! as the subject store measures the travel of a thing somebody carries
//! (`ac_subjects::associate::reidentify`): a microphone ten pixels wide
//! whose box trembles by six has not gone anywhere. Only two steps one
//! tick apart are compared: over a gap in the tick numbers (records were
//! lost) or ticks the clock skipped, a subject may have walked that far.
//!
//! A jump is the box, not the shot (framing smooths it), and it is not a
//! fault by itself. A store that finds its subject has drifted puts it
//! back on its thing, and the engine admits a subject on the frame its
//! look saw and walks it to the present on the next tick: both are jumps,
//! and both are right. A tracker that leaps onto the scenery is a jump
//! too. What tells them apart is where the box lands:
//!
//! * **corrections**: the box landed on a thing.
//! * **wrong jumps**: it landed on nothing.
//!
//! Where things are is known at the looks only, so a jump on a step is
//! judged by the two looks around it:
//!
//! * the *look before*, the newest look placed on an earlier step. One
//!   request is in flight per source, so this is the last look whose
//!   answer the engine can have applied by then, and the one a correction
//!   was made from. The box landed on a thing when it is on a thing of
//!   that look ([`Seen::holds`], at [`Rules::on_iou`]).
//! * the *look after*, the first look placed on the jump's step or a
//!   later one: the first to see the outcome. The box landed on a thing
//!   when the subject is on a thing of that look, with the box it has on
//!   that look's step if it went on tracking from the jump to there
//!   without another jump, and else with the box it landed with.
//!
//! One of the two is enough for a correction: a subject put back on a
//! walker is where the walker is now, not where the look before saw them,
//! and a subject put back on a thing that the next look misses is still
//! where the look before found it. Each look is asked only when it is in
//! reach: placed no more than [`Rules::look_reach_ns`] (three seconds, by
//! the master clock) from the jump's step. A jump with neither look in
//! reach is counted as a jump and not judged, so
//! `corrections + wrong_jumps <= jumps`.
//!
//! # Unsure
//!
//! Where the trace carries the fast tracker's confidence
//! ([`crate::trace::confidence`]), a tracking subject is **tracked** on
//! each tick that has one, and **unsure** on each of those where it is
//! below [`Rules::unsure_below`] (0.5, below which the subject store
//! ignores a tracker's report, so that the box stands still). A doubt is
//! right when the subject is on nothing, and a fault when its thing is
//! there under its box:
//!
//! * **unsure on a thing**: the unsure ticks on which a thing of the
//!   *nearest look* is on the subject's box. The nearest look is the one
//!   placed closest to the tick's step by the master clock, of the newest
//!   placed on or before it and the first placed after it (the earlier,
//!   of two as close), and it is asked only when in reach, as above.
//!
//! A trace without confidences counts none of the three; whether a
//! report's zeros are zeros or an absence is
//! [`Report::certain`](super::Report::certain).
//!
//! # What these do not say, and how they can be lowered
//!
//! * A jump onto a neighbour lands on a thing and counts as a correction:
//!   what went wrong shows where the looks see it, as a thing uncovered
//!   and a subject too many.
//! * A store that drops a drifted subject and admits a new one in its
//!   place never jumps: it retires, creates and, where the thing has a
//!   chain, changes the thing's number instead.
//! * Looks are a second apart. A thing that walked out from under a box
//!   since the nearest look is still "there", and one that walked in is
//!   not: a wrong jump after which the thing walks to the box, or a doubt
//!   about a box that a thing has just left, is misread.
//! * A looping clip jumps at the loop point, once per loop in every
//!   build, and those jumps land on whatever the picture then shows.
//! * At the threshold, a move of just under half a box is no jump and one
//!   of just over it is; a box that shrinks as it is re-anchored is
//!   judged by its larger size. A box that jumped by just over half of
//!   itself still overlaps the place it left by 0.3, and so lands on the
//!   thing it was on.
//! * Unsure falls when the tracker's confidence is not written, or when
//!   subjects are marked lost instead (a lost subject has no tracker),
//!   which the lost count shows.
//!
//! # Invariants
//!
//! * A subject with a box that is not usable ([`super::boxes::usable`])
//!   never jumps and is on no thing.
//! * `corrections + wrong_jumps <= jumps` and
//!   `unsure_on_a_thing <= unsure <= tracked`, in every row.
//! * Nothing overflows: tick numbers and times are compared, never added
//!   without a check.

use ac_core::{Rect, SubjectId};

use super::Rules;
use super::boxes::usable;
use super::looks::Seen;
use super::report::Counts;
use super::timeline::Step;

/// Whether a box that went from `before` to `after` in one tick jumped;
/// see the module docs.
fn jumped(before: &Rect, after: &Rect, rules: &Rules) -> bool {
    if !(usable(before) && usable(after)) {
        return false;
    }
    let (a, b) = (before.center(), after.center());
    let width = before.w.max(after.w).max(rules.narrow_width);
    (a.x - b.x).abs() > rules.jump_widths * width
        || (a.y - b.y).abs() > rules.jump_widths * before.h.max(after.h)
}

/// The looks around one step: `seen` are a source's placed looks in the
/// order of their steps, and `next` the index of the first one placed on
/// the step `at` or later.
#[derive(Clone, Copy)]
struct Around<'s, 'a> {
    /// The source's steps.
    steps: &'s [Step<'a>],
    /// Its placed looks.
    seen: &'s [Seen<'a>],
    /// The index of the step asked about.
    at: usize,
    /// The index in `seen` of the first look placed on `at` or later.
    next: usize,
}

impl<'s, 'a> Around<'s, 'a> {
    /// How far `look` is from the step, on the master clock.
    fn gap(&self, look: &Seen<'_>) -> std::time::Duration {
        self.steps[look.step].pts.abs_diff(self.steps[self.at].pts)
    }

    /// `look` if it is in reach of the step.
    fn in_reach(&self, look: Option<&'s Seen<'a>>, rules: &Rules) -> Option<&'s Seen<'a>> {
        look.filter(|look| self.gap(look) <= rules.look_reach())
    }

    /// The newest look placed on an earlier step, if it is in reach.
    fn before(&self, rules: &Rules) -> Option<&'s Seen<'a>> {
        let look = self.next.checked_sub(1).and_then(|i| self.seen.get(i));
        self.in_reach(look, rules)
    }

    /// The first look placed on the step or a later one, if it is in
    /// reach.
    fn after(&self, rules: &Rules) -> Option<&'s Seen<'a>> {
        self.in_reach(self.seen.get(self.next), rules)
    }

    /// The look placed closest to the step, if it is in reach: the
    /// earlier of two as close.
    fn nearest(&self, rules: &Rules) -> Option<&'s Seen<'a>> {
        let before = self.next.checked_sub(1).and_then(|i| self.seen.get(i));
        let after = self.seen.get(self.next);
        let nearest = match (before, after) {
            (Some(before), Some(after)) if self.gap(after) < self.gap(before) => Some(after),
            (before, after) => before.or(after),
        };
        self.in_reach(nearest, rules)
    }

    /// The box subject `id` has on step `to`, which is `at` or later, if
    /// it went on tracking from `at` to there without another jump.
    fn carried(&self, id: SubjectId, to: usize, rules: &Rules) -> Option<Rect> {
        let mut bbox = self.steps[self.at].tracked(id)?.bbox;
        for step in self.steps.get(self.at + 1..=to)? {
            let next = step.tracked(id)?.bbox;
            if jumped(&bbox, &next, rules) {
                return None;
            }
            bbox = next;
        }
        Some(bbox)
    }

    /// Whether subject `id`, which jumped on the step and landed with the
    /// box `landing`, landed on a thing; `None` when no look is in reach
    /// to judge by. See the module docs.
    fn landed(&self, id: SubjectId, landing: &Rect, rules: &Rules) -> Option<bool> {
        let (before, after) = (self.before(rules), self.after(rules));
        if before.is_none() && after.is_none() {
            return None;
        }
        let on_before = before.is_some_and(|look| look.holds(landing, rules));
        let on_after = || {
            after.is_some_and(|look| {
                let bbox = self.carried(id, look.step, rules).unwrap_or(*landing);
                look.holds(&bbox, rules)
            })
        };
        Some(on_before || on_after())
    }
}

/// Counts the jumps of `steps`, one source's, and the ticks on which its
/// trackers were unsure, each judged by the looks of `seen` (the source's
/// placed looks, in the order of their steps), into `counts`, in the row
/// of the query each subject had on the tick; see the module docs.
pub(super) fn score(steps: &[Step<'_>], seen: &[Seen<'_>], rules: &Rules, counts: &mut Counts) {
    let mut next = 0;
    for (at, step) in steps.iter().enumerate() {
        while seen.get(next).is_some_and(|look| look.step < at) {
            next += 1;
        }
        let around = Around {
            steps,
            seen,
            at,
            next,
        };
        for (subject, confidence) in step.confident() {
            let row = counts.row(&subject.query);
            row.tracked += 1;
            if f64::from(confidence) < rules.unsure_below {
                row.unsure += 1;
                let nearest = around.nearest(rules);
                let there = nearest.is_some_and(|look| look.holds(&subject.bbox, rules));
                row.unsure_on_a_thing += u64::from(there);
            }
        }
        let previous = at.checked_sub(1).map(|i| &steps[i]);
        let Some(previous) =
            previous.filter(|p| p.tick.checked_add(1) == Some(step.tick) && step.skipped == 0)
        else {
            continue;
        };
        for subject in step.tracking() {
            let moved = previous.tracked(subject.id);
            if !moved.is_some_and(|before| jumped(&before.bbox, &subject.bbox, rules)) {
                continue;
            }
            let landed = around.landed(subject.id, &subject.bbox, rules);
            let row = counts.row(&subject.query);
            row.jumps += 1;
            row.corrections += u64::from(landed == Some(true));
            row.wrong_jumps += u64::from(landed == Some(false));
        }
    }
}

#[cfg(test)]
mod tests;
