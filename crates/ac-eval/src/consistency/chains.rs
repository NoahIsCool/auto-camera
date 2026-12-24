//! Chains: one thing followed from look to look by its detections alone,
//! and the numbers it had on the way.
//!
//! # Theory
//!
//! "The speaker changed their number" needs something that says it is
//! still the speaker when the number is another one. With labels that is
//! the labelled track. Without them the detector's boxes have to do: a
//! detection *continues* the detection of the look before when the two
//! are on each other ([`on`] at [`Rules::on_iou`]: they overlap by 0.3,
//! or are narrow and near), and a run of such detections, one per look,
//! is a *chain*. The link is made without looking at any subject, so a
//! chain is the same in every build that replays the log, and what a
//! build did to the thing can be read off it.
//!
//! A chain is only as good as its links, so a link is made only where it
//! is the only one possible: the detection is the only one of its look on
//! the chain's last box, and that chain the only one whose last box it is
//! on. Where two detections claim one chain, or one detection could
//! continue two, nobody can say which is which: those chains end there
//! and those detections begin new ones. A chain also ends at a look that
//! looked for its query and has nothing to continue it.
//!
//! # The numbers on a chain
//!
//! At each look a query's detections and its tracking subjects are paired
//! one to one ([`pair`]). A subject may pair with a detection it is on at
//! [`Rules::on_iou`]. A chain first keeps the subject it was paired with
//! at the look before, while that subject is still on its detection; the
//! rest are assigned for the most pairs and then the most overlap (the
//! Hungarian method of [`crate::scorers`]). So a neighbour whose box
//! leans over is paired with its own thing, not with this one, and a
//! second subject that sits on the thing beside its first does not take
//! turns with it.
//!
//! * **chains**: the chains of at least [`Rules::chain_looks`] (three)
//!   looks. They depend on the log alone.
//! * **new numbers**: for each such chain, the distinct subject ids it
//!   was paired with over its looks, less one; nothing for a chain that
//!   never had a subject. A thing that is A, then B, then A again counts
//!   one: it had two numbers.
//!
//! # What this does not see
//!
//! * **Anything that moves fast.** At one look a second, a person who
//!   walks more than about half their width between two looks breaks
//!   their chain with every look. Their change of number is not counted
//!   here: it shows as a subject retired, one created and looks on which
//!   they were uncovered. The same goes for something carried, however
//!   small.
//! * **Things in a crowd.** Where boxes of one prompt overlap each other
//!   by 0.3, links are ambiguous and chains stay short.
//! * **What the detector finds for fewer than three looks running**, and
//!   the number a thing had before a look that missed it: the chain
//!   starts over after the gap.
//!
//! So zero new numbers means no still, clearly separate thing changed its
//! number; it does not mean nothing did. The count can also be lowered
//! without merit, by leaving things uncovered (a chain nobody is on has
//! no numbers), which the uncovered count shows.
//!
//! # At the thresholds
//!
//! A thing that moves by about a third of its width per look (the
//! synthetic demo's fastest subject does) has an overlap with its last
//! box near 0.3: its chain breaks at some looks and holds at others, and
//! chains come out a few looks long. That changes how many chains a log
//! has, the same in every build, and hides number changes across the
//! breaks.
//!
//! # Invariants
//!
//! * A detection is in exactly one chain, and a chain has at most one
//!   detection per look and none on a look it did not last to.
//! * A pairing is one to one: no subject is paired twice at a look.
//! * `new numbers` of a chain is less than the number of its looks.
//! * The chains are a function of the looks, and the pairing of the looks
//!   and the subjects, taken by id. Where two pairings are equally good
//!   (two boxes that one subject overlaps alike), the order of the look's
//!   boxes decides, which is the detector's and part of the log.

use std::collections::BTreeSet;

use ac_core::{Rect, SubjectId};

use super::boxes::{on, overlap};
use super::{Rules, Tally};
use crate::scorers::assign::{FORBIDDEN, minimize};

/// One thing, as far as its detections say; see the module docs.
#[derive(Debug)]
struct Chain {
    /// Its detection at the newest look.
    last: Rect,
    /// The looks it has lasted.
    looks: u64,
    /// Every subject id it was paired with.
    ids: BTreeSet<SubjectId>,
    /// The subject it was paired with at the newest look.
    held: Option<SubjectId>,
}

impl Chain {
    /// Counts the chain into `tally` now that it has ended.
    fn close(&self, rules: &Rules, tally: &mut Tally) {
        if self.looks >= rules.chain_looks {
            tally.chains += 1;
            tally.new_numbers += (self.ids.len() as u64).saturating_sub(1);
        }
    }
}

/// The chains of one query on one source that the newest look continued
/// or began.
#[derive(Debug, Default)]
pub(super) struct Chains {
    /// The chains with a detection at the newest look, in its order.
    active: Vec<Chain>,
}

/// For each detection of `found`, the chain of `active` it continues: the
/// one chain whose last box it is on, when no other detection is on that
/// box; see the module docs.
fn continued(active: &[Chain], found: &[Rect], rules: &Rules) -> Vec<Option<usize>> {
    let linked = |c: &Chain, d: &Rect| on(&c.last, d, rules.on_iou, rules);
    found
        .iter()
        .map(|d| {
            let mut chains = (0..active.len()).filter(|&c| linked(&active[c], d));
            let chain = chains.next().filter(|_| chains.next().is_none())?;
            let claims = found.iter().filter(|o| linked(&active[chain], o)).count();
            (claims == 1).then_some(chain)
        })
        .collect()
}

/// Pairs the detections `found` with `subjects` one to one, and returns
/// each detection's subject. `held[d]` is the subject that detection
/// `d`'s chain was paired with at the look before, which it keeps while
/// that subject is on it; see the module docs.
pub(super) fn pair(
    found: &[Rect],
    subjects: &[(SubjectId, Rect)],
    held: &[Option<SubjectId>],
    rules: &Rules,
) -> Vec<Option<SubjectId>> {
    let mut paired: Vec<Option<SubjectId>> = vec![None; found.len()];
    let mut free = vec![true; subjects.len()];
    for (d, bbox) in found.iter().enumerate() {
        let kept = held.get(d).copied().flatten();
        if let Some(s) = subjects.iter().position(|(id, _)| Some(*id) == kept)
            && free[s]
            && on(bbox, &subjects[s].1, rules.on_iou, rules)
        {
            paired[d] = kept;
            free[s] = false;
        }
    }
    let rows: Vec<usize> = (0..found.len()).filter(|&d| paired[d].is_none()).collect();
    let cols: Vec<usize> = (0..subjects.len()).filter(|&s| free[s]).collect();
    let cost: Vec<Vec<f64>> = rows
        .iter()
        .map(|&d| {
            cols.iter()
                .map(|&s| {
                    let (a, b) = (&found[d], &subjects[s].1);
                    if on(a, b, rules.on_iou, rules) {
                        1.0 - overlap(a, b)
                    } else {
                        FORBIDDEN
                    }
                })
                .collect()
        })
        .collect();
    for (r, c) in minimize(&cost) {
        if cost[r][c] < FORBIDDEN {
            paired[rows[r]] = Some(subjects[cols[c]].0);
        }
    }
    paired
}

impl Chains {
    /// Takes in a look that found `found` for the query while its
    /// tracking subjects were `subjects`: continues, ends and begins
    /// chains, and counts those that ended into `tally`.
    pub(super) fn look(
        &mut self,
        found: &[Rect],
        subjects: &[(SubjectId, Rect)],
        rules: &Rules,
        tally: &mut Tally,
    ) {
        let continues = continued(&self.active, found, rules);
        let held: Vec<Option<SubjectId>> = continues
            .iter()
            .map(|c| c.and_then(|c| self.active[c].held))
            .collect();
        let paired = pair(found, subjects, &held, rules);
        let mut ending: Vec<Option<Chain>> = std::mem::take(&mut self.active)
            .into_iter()
            .map(Some)
            .collect();
        for (d, bbox) in found.iter().enumerate() {
            let mut chain = continues[d]
                .and_then(|c| ending[c].take())
                .unwrap_or_else(|| Chain {
                    last: *bbox,
                    looks: 0,
                    ids: BTreeSet::new(),
                    held: None,
                });
            chain.last = *bbox;
            chain.looks += 1;
            chain.held = paired[d];
            chain.ids.extend(paired[d]);
            self.active.push(chain);
        }
        for chain in ending.into_iter().flatten() {
            chain.close(rules, tally);
        }
    }

    /// Ends every chain, after the last look, and counts them into
    /// `tally`.
    pub(super) fn finish(&mut self, rules: &Rules, tally: &mut Tally) {
        for chain in self.active.drain(..) {
            chain.close(rules, tally);
        }
    }
}

#[cfg(test)]
mod tests;
