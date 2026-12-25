//! Chains: one thing followed from look to look by what the detector
//! found alone, and the numbers it had on the way.
//!
//! # Theory
//!
//! "The speaker changed their number" needs something that says it is
//! still the speaker when the number is another one. With labels that is
//! the labelled track. Without them the detector has to do: a thing
//! *continues* a thing of the look before when two of their boxes are the
//! same place ([`Thing::continues`]: boxes of one prompt that overlap by
//! [`Rules::on_iou`] or are narrow and near, or boxes of two prompts that
//! coincide), and a run of such things, one per look, is a *chain*. The
//! link is made without looking at any subject, so a chain is the same in
//! every build that replays the log, and what a build did to the thing
//! can be read off it.
//!
//! A chain is a chain of things, not of one prompt's boxes
//! ([`things`](super::things)): the person found as "person" at one look
//! and as "person" and "speaker" at the next is one chain, and the number
//! they have is whatever subject is on them, under whichever prompt it is
//! listed. A store that retires their "person" subject and makes a
//! "speaker" subject in its place has changed their number, and that is
//! counted once, however many prompts box them.
//!
//! A chain is only as good as its links, so a link is made only where it
//! is the only one possible: the thing is the only one of its look that
//! continues the chain's newest thing, and that chain the only one it
//! continues. Where two things claim one chain, or one thing could
//! continue two, nobody can say which is which: those chains end there
//! and those things begin new ones. A chain also ends at a look that
//! looked for one of the prompts of its newest thing and has nothing to
//! continue it. A look that looked for none of them says nothing about
//! the thing: the chain waits, and that look is not one of its looks.
//!
//! # The numbers on a chain
//!
//! At each look the things and the source's tracking subjects, of any
//! prompt, are paired one to one ([`pair`]). A subject may pair with a
//! thing it is on at [`Rules::on_iou`]. A chain first keeps the subject
//! it was paired with at its look before, while that subject is still on
//! its thing; the rest are assigned for the most pairs and then the most
//! overlap (the Hungarian method of [`crate::scorers`]). So a neighbour
//! whose box leans over is paired with its own thing, not with this one,
//! and a second subject that sits on the thing beside its first does not
//! take turns with it.
//!
//! * **chains**: the chains of at least [`Rules::chain_looks`] (three)
//!   looks. They depend on the log alone.
//! * **new numbers**: for each such chain, the distinct subject ids it
//!   was paired with over its looks, less one; nothing for a chain that
//!   never had a subject. A thing that is A, then B, then A again counts
//!   one: it had two numbers.
//!
//! Both are counted once for the source, and in the row of every prompt
//! that boxed the chain at any of its looks.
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
//! * A thing is in exactly one chain, and a chain has at most one thing
//!   per look and none on a look it did not last to.
//! * A pairing is one to one: no subject is paired twice at a look.
//! * `new numbers` of a chain is less than the number of its looks.
//! * The chains are a function of the looks, and the pairing of the looks
//!   and the subjects, taken by id. Where two pairings are equally good
//!   (two things that one subject overlaps alike), the order of the
//!   look's boxes decides, which is the detector's and part of the log.
//!   Only the things and subjects that have a pair to make are in that
//!   order: a box nobody is on, wherever the detector lists it, changes
//!   no other thing's subject. So when two subjects have one box, on one
//!   thing whose chain held neither, the thing's number is the lower id,
//!   the older subject.

use std::collections::BTreeSet;

use ac_core::{QueryId, Rect, SubjectId};

use super::Rules;
use super::report::Counts;
use super::things::Thing;
use crate::scorers::assign::{FORBIDDEN, minimize};

/// One thing, as far as the looks say; see the module docs.
#[derive(Debug)]
struct Chain<'a> {
    /// The thing at its newest look.
    last: Thing<'a>,
    /// The looks it has lasted.
    looks: u64,
    /// Every prompt that boxed it at one of its looks.
    queries: BTreeSet<&'a QueryId>,
    /// Every subject id it was paired with.
    ids: BTreeSet<SubjectId>,
    /// The subject it was paired with at its newest look.
    held: Option<SubjectId>,
}

impl Chain<'_> {
    /// Counts the chain into `counts` now that it has ended: once for
    /// the source, and in the row of each of its prompts.
    fn close(&self, rules: &Rules, counts: &mut Counts) {
        if self.looks < rules.chain_looks {
            return;
        }
        let new = (self.ids.len() as u64).saturating_sub(1);
        let whole = counts.whole();
        whole.chains += 1;
        whole.new_numbers += new;
        for query in &self.queries {
            let row = counts.row(query);
            row.chains += 1;
            row.new_numbers += new;
        }
    }
}

/// The chains of one source that have not ended.
#[derive(Debug, Default)]
pub(super) struct Chains<'a> {
    /// The chains the newest look continued or began, in the order of its
    /// things, then those that wait.
    active: Vec<Chain<'a>>,
}

/// For each thing of `things`, the chain of `active` it continues: the
/// one chain whose newest thing it continues, when no other thing of the
/// look continues that one; see the module docs.
fn continued(active: &[Chain<'_>], things: &[Thing<'_>], rules: &Rules) -> Vec<Option<usize>> {
    let linked = |c: &Chain<'_>, t: &Thing<'_>| t.continues(&c.last, rules);
    things
        .iter()
        .map(|t| {
            let mut chains = (0..active.len()).filter(|&c| linked(&active[c], t));
            let chain = chains.next().filter(|_| chains.next().is_none())?;
            let claims = things.iter().filter(|o| linked(&active[chain], o)).count();
            (claims == 1).then_some(chain)
        })
        .collect()
}

/// Pairs `things` with `subjects` one to one, and returns each thing's
/// subject. `held[t]` is the subject that thing `t`'s chain was paired
/// with at its look before, which it keeps while that subject is on it;
/// see the module docs.
pub(super) fn pair(
    things: &[Thing<'_>],
    subjects: &[(SubjectId, Rect)],
    held: &[Option<SubjectId>],
    rules: &Rules,
) -> Vec<Option<SubjectId>> {
    let on_it = |thing: &Thing<'_>, bbox: &Rect| thing.under(bbox, rules.on_iou, rules);
    let mut paired: Vec<Option<SubjectId>> = vec![None; things.len()];
    let mut free = vec![true; subjects.len()];
    for (t, thing) in things.iter().enumerate() {
        let kept = held.get(t).copied().flatten();
        if let Some(s) = subjects.iter().position(|(id, _)| Some(*id) == kept)
            && free[s]
            && on_it(thing, &subjects[s].1)
        {
            paired[t] = kept;
            free[s] = false;
        }
    }
    // Only what has a pair to make is assigned: a thing nobody is on and
    // a subject on nothing would each take a place in the matrix, and
    // with it a say in which of two equal pairings is found.
    let open =
        |t: usize, s: usize| paired[t].is_none() && free[s] && on_it(&things[t], &subjects[s].1);
    let rows: Vec<usize> = (0..things.len())
        .filter(|&t| (0..subjects.len()).any(|s| open(t, s)))
        .collect();
    let cols: Vec<usize> = (0..subjects.len())
        .filter(|&s| (0..things.len()).any(|t| open(t, s)))
        .collect();
    let cost: Vec<Vec<f64>> = rows
        .iter()
        .map(|&t| {
            cols.iter()
                .map(|&s| {
                    let (thing, bbox) = (&things[t], &subjects[s].1);
                    if on_it(thing, bbox) {
                        1.0 - thing.overlap(bbox)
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

impl<'a> Chains<'a> {
    /// Takes in a look that looked for `queried` and found `things`
    /// while the source's tracking subjects were `subjects`: continues,
    /// ends and begins chains, and counts those that ended into `counts`.
    pub(super) fn look(
        &mut self,
        queried: &BTreeSet<&QueryId>,
        things: &[Thing<'a>],
        subjects: &[(SubjectId, Rect)],
        rules: &Rules,
        counts: &mut Counts,
    ) {
        let continues = continued(&self.active, things, rules);
        let held: Vec<Option<SubjectId>> = continues
            .iter()
            .map(|c| c.and_then(|c| self.active[c].held))
            .collect();
        let paired = pair(things, subjects, &held, rules);
        // A chain that a thing of this look could continue, whether or
        // not the link was the only one, has been spoken for.
        let claimed = |chain: &Chain<'_>| things.iter().any(|t| t.continues(&chain.last, rules));
        let mut before: Vec<(bool, Option<Chain<'a>>)> = std::mem::take(&mut self.active)
            .into_iter()
            .map(|chain| (claimed(&chain), Some(chain)))
            .collect();
        for (t, thing) in things.iter().enumerate() {
            let mut chain = continues[t]
                .and_then(|c| before[c].1.take())
                .unwrap_or_else(|| Chain {
                    last: thing.clone(),
                    looks: 0,
                    queries: BTreeSet::new(),
                    ids: BTreeSet::new(),
                    held: None,
                });
            chain.last = thing.clone();
            chain.looks += 1;
            chain.queries.extend(thing.queries());
            chain.held = paired[t];
            chain.ids.extend(paired[t]);
            self.active.push(chain);
        }
        for (claimed, chain) in before {
            let Some(chain) = chain else {
                continue;
            };
            let asked = chain.last.queries().any(|query| queried.contains(query));
            if asked || claimed {
                chain.close(rules, counts);
            } else {
                self.active.push(chain);
            }
        }
    }

    /// Ends every chain, after the last look, and counts them into
    /// `counts`.
    pub(super) fn finish(&mut self, rules: &Rules, counts: &mut Counts) {
        for chain in self.active.drain(..) {
            chain.close(rules, counts);
        }
    }
}

#[cfg(test)]
mod tests;
