//! Things: what a look found, each thing once however many prompts boxed
//! it.
//!
//! # Theory
//!
//! A detector answers prompt by prompt. Asked for "person" and for
//! "speaker" it puts two boxes on the one who speaks, and the two are one
//! thing found twice. A scorer that takes each box for a thing asks for a
//! subject per box: a store that keeps one subject on that person, as it
//! should, then leaves a "speaker" uncovered at every look, and a store
//! that drops the person's subject for a new one of the other prompt
//! changes nothing that such a scorer can see. So the unit of truth here
//! is the *thing*: the boxes of one look that are the same place.
//!
//! Two boxes of *different* prompts are one thing when they coincide:
//! they overlap by an IoU of at least [`Rules::thing_iou`] (a half).
//! [`things`] joins such boxes, best overlap first, and never joins two
//! boxes of one prompt: where a prompt has two boxes it saw two things,
//! and a third prompt's box that lies over both goes with the one it
//! overlaps more. So a thing has at most one box per prompt. The subject
//! store reasons the same way when it gives a subject a second prompt
//! instead of making a second subject (`ac_subjects::associate`), with a
//! stricter gate of its own.
//!
//! Overlap alone decides, also for narrow boxes: two narrow boxes that
//! are merely near each other may be a microphone and its stand. Every
//! other question about a thing is asked of its boxes with the rules of
//! [`boxes`](super::boxes):
//!
//! * a subject's box is *on a thing* when it is on any of its boxes
//!   ([`Thing::under`]);
//! * a thing *continues* a thing of an earlier look when a box of the one
//!   is on a box of the other of the same prompt, or coincides with one
//!   of another prompt ([`Thing::continues`]). The gate across prompts is
//!   the one that joins boxes within a look: with a lower one, two things
//!   that a look tells apart (a person and the instrument they hold, say,
//!   overlapping by 0.4) would each continue the other at the next look,
//!   and no link would be the only one.
//!
//! # Too many subjects
//!
//! [`surplus`] answers how many subjects are on things that others
//! already have, and which: of the subjects that are on a thing, those
//! left over when subjects and things are paired off one to one, as many
//! as can be. The number does not depend on the pairing taken (it is the
//! subjects on a thing less the size of the largest pairing); which
//! subjects are left over does, so the pairing is built in the order of
//! their ids and a subject that has its thing keeps one: the lowest
//! numbers stay, and the ones too many are the newest that can be.
//!
//! # What this cannot tell
//!
//! * Two prompts that box one thing differently (a "person" from head to
//!   foot and a "singer" from the waist up) overlap by less than a half
//!   and are two things, each wanting a subject.
//! * Two people whom two prompts box as one each, standing in each
//!   other's boxes by a half, may be joined crosswise. The count of
//!   things is the same; which box goes with which is not known.
//! * Joining goes through a chain: of three prompts' boxes, the first and
//!   the third are in one thing when each coincides with the second.
//!
//! # Invariants
//!
//! * Every usable box of a look is in exactly one thing, and a thing has
//!   one box per prompt, sorted by prompt. The things are in the order of
//!   their first boxes in the look.
//! * [`things`] is a function of the boxes in their order; where two
//!   pairs overlap alike, the earlier boxes are joined first.
//! * [`Thing::under`] with a lower gate holds wherever it holds with a
//!   higher one, and [`surplus`] returns each subject at most once, in
//!   ascending id when the subjects are given so.

use std::collections::VecDeque;

use ac_core::{QueryId, Rect};

use super::Rules;
use super::boxes::{on, overlap};

/// One thing at one look: the boxes of the prompts that found it; see the
/// module docs.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct Thing<'a> {
    /// Its boxes with their prompts, sorted by prompt, one per prompt.
    boxes: Vec<(&'a QueryId, Rect)>,
}

impl<'a> Thing<'a> {
    /// The prompts that boxed it, sorted, each once.
    pub(super) fn queries(&self) -> impl Iterator<Item = &'a QueryId> + '_ {
        self.boxes.iter().map(|(query, _)| *query)
    }

    /// Whether `bbox` is on the thing at the IoU `gate`: on any of its
    /// boxes ([`on`]).
    pub(super) fn under(&self, bbox: &Rect, gate: f64, rules: &Rules) -> bool {
        self.boxes.iter().any(|(_, b)| on(b, bbox, gate, rules))
    }

    /// The most that `bbox` overlaps any of its boxes, as an IoU.
    pub(super) fn overlap(&self, bbox: &Rect) -> f64 {
        let overlaps = self.boxes.iter().map(|(_, b)| overlap(b, bbox));
        overlaps.fold(0.0, f64::max)
    }

    /// Whether the thing continues `earlier`, a thing of an earlier look:
    /// two of their boxes of one prompt are on each other at
    /// [`Rules::on_iou`], or two of different prompts coincide; see the
    /// module docs.
    pub(super) fn continues(&self, earlier: &Thing<'_>, rules: &Rules) -> bool {
        self.boxes.iter().any(|(query, bbox)| {
            earlier.boxes.iter().any(|(other, then)| {
                if query == other {
                    on(bbox, then, rules.on_iou, rules)
                } else {
                    overlap(bbox, then) >= rules.thing_iou
                }
            })
        })
    }
}

/// The things among `found`, the usable boxes of one look with their
/// prompts, in the look's order; see the module docs.
pub(super) fn things<'a>(found: &[(&'a QueryId, Rect)], rules: &Rules) -> Vec<Thing<'a>> {
    // The pairs that coincide, best overlap first, then in box order.
    let mut pairs: Vec<(f64, usize, usize)> = Vec::new();
    for (i, (query, bbox)) in found.iter().enumerate() {
        for (j, (other, next)) in found.iter().enumerate().skip(i + 1) {
            let shared = overlap(bbox, next);
            if query != other && shared >= rules.thing_iou {
                pairs.push((shared, i, j));
            }
        }
    }
    pairs.sort_by(|a, b| b.0.total_cmp(&a.0).then((a.1, a.2).cmp(&(b.1, b.2))));
    // Each box's group, named by its first box, and each group's boxes.
    let mut group: Vec<usize> = (0..found.len()).collect();
    let mut members: Vec<Vec<usize>> = (0..found.len()).map(|i| vec![i]).collect();
    for (_, i, j) in pairs {
        let (keep, gone) = (group[i].min(group[j]), group[i].max(group[j]));
        let same_prompt = |a: &usize, b: &usize| found[*a].0 == found[*b].0;
        let clash = members[keep]
            .iter()
            .any(|a| members[gone].iter().any(|b| same_prompt(a, b)));
        if keep == gone || clash {
            continue;
        }
        let moved = std::mem::take(&mut members[gone]);
        for &member in &moved {
            group[member] = keep;
        }
        members[keep].extend(moved);
    }
    members
        .into_iter()
        .filter(|boxes| !boxes.is_empty())
        .map(|boxes| {
            let mut boxes: Vec<(&QueryId, Rect)> = boxes.into_iter().map(|i| found[i]).collect();
            boxes.sort_by(|a, b| a.0.cmp(b.0));
            Thing { boxes }
        })
        .collect()
}

/// A largest one-to-one pairing of `lefts` items with items on the other
/// side, where `allowed[l]` lists the ones item `l` may take, numbered
/// below `rights`: for each left item, the one it got. The items are
/// taken in order and one that got its pair keeps a pair, so the ones
/// left without are the latest that can be.
fn pairing(allowed: &[Vec<usize>], rights: usize) -> Vec<Option<usize>> {
    let mut owner: Vec<Option<usize>> = vec![None; rights];
    let mut mate: Vec<Option<usize>> = vec![None; allowed.len()];
    for start in 0..allowed.len() {
        // Breadth first along alternating paths: from a left item to
        // every right one it may take, and from a taken one to its owner.
        let mut reached_from: Vec<Option<usize>> = vec![None; rights];
        let mut queue = VecDeque::from([start]);
        let mut free = None;
        'search: while let Some(left) = queue.pop_front() {
            for &right in &allowed[left] {
                if right >= rights || reached_from[right].is_some() {
                    continue;
                }
                reached_from[right] = Some(left);
                match owner[right] {
                    Some(next) => queue.push_back(next),
                    None => {
                        free = Some(right);
                        break 'search;
                    }
                }
            }
        }
        // Back along the path: each left item on it takes the right one
        // it reached, and gives up the one it had to the item before it.
        while let Some(right) = free {
            let Some(left) = reached_from[right] else {
                break;
            };
            free = mate[left].replace(right);
            owner[right] = Some(left);
        }
    }
    mate
}

/// The subjects too many for `things`: of `subjects` (id and box, in
/// ascending id), those plainly on a thing (at [`Rules::double_iou`], or
/// narrow and near) that are left over when subjects and things are
/// paired off one to one; see the module docs. Returns their indexes in
/// `subjects`, ascending.
pub(super) fn surplus<I>(
    things: &[Thing<'_>],
    subjects: &[(I, Rect)],
    rules: &Rules,
) -> Vec<usize> {
    let allowed: Vec<Vec<usize>> = subjects
        .iter()
        .map(|(_, bbox)| {
            let plainly = |t: &usize| things[*t].under(bbox, rules.double_iou, rules);
            (0..things.len()).filter(plainly).collect()
        })
        .collect();
    let mate = pairing(&allowed, things.len());
    (0..subjects.len())
        .filter(|&s| !allowed[s].is_empty() && mate[s].is_none())
        .collect()
}

#[cfg(test)]
mod tests;
