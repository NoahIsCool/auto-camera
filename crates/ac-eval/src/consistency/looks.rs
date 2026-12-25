//! The looks on the trace: where each detector pass belongs, and what the
//! subjects of its tick make of its things (uncovered, doubled, on
//! nothing).
//!
//! # Placing
//!
//! A look is placed on the first step of its source whose frame has its
//! PTS (see [`super`], "Looks and ticks"); one whose PTS is no step's
//! frame is unplaced. The placed looks of a source are taken in the order
//! of their steps ([`place`]). A look's boxes that can be compared
//! ([`usable`]) and have a score make its *things*
//! ([`things`](super::things)); the rest are counted as ignored. The
//! *subjects* are the tracking subjects of the look's step, of any
//! prompt: a lost subject only holds a box.
//!
//! # The counts
//!
//! * **uncovered**: things with no subject [`on`] them at
//!   [`Rules::on_iou`], under whichever prompt that subject is listed.
//!   Counted once for the source and in the row of each prompt that boxed
//!   the thing. The denominator is the things.
//! * **without own prompt**: per thing and prompt that boxed it, no
//!   subject listed under *that* prompt is on the thing. This is what a
//!   scorer that took every box for a thing called uncovered. It is kept
//!   as information: a person boxed as "person" and "speaker" with one
//!   subject on them is covered, and counts here under one of the two.
//! * **doubled**: subjects too many. Of the subjects that are plainly on
//!   a thing (at [`Rules::double_iou`], or, for narrow boxes, near it),
//!   those that are left over when subjects and things are paired off one
//!   to one, as many as can be ([`surplus`]): each is a second number on
//!   a thing that has one. Two subjects on one thing count one, three
//!   count two, and two things that overlap, each with its subject, count
//!   none. The ones counted are the highest numbers that can be, each in
//!   the row of its own prompt.
//! * **on nothing**: subjects that stand on nothing at this look, and
//!   stood on nothing at the look before either. A subject *stands on
//!   something* at a look when a box of its own prompt is [`near`] it or
//!   a thing of any prompt is on it. The look before is the last placed
//!   look that looked for the subject's prompt, and is asked twice: where
//!   the subject is now, and where it was then. A subject at the first
//!   such look has only that look to stand on. A subject is judged only
//!   at looks that looked for its prompt, and counted in that prompt's
//!   row per subject and look, as *episodes* (runs of consecutive such
//!   looks on which one subject, by id, is on nothing) and as the longest
//!   episode, in looks.
//!
//! # Why these definitions
//!
//! *Uncovered* asks whether any subject is on the thing, not whether each
//! box has a subject of its own. A one-to-one matching would count the
//! second box a detector puts on one microphone as a thing nobody covers,
//! at every look that has it, whatever the store does; asking for a
//! subject of the box's own prompt would count the person a store follows
//! as "person" as an uncovered "speaker". The price is that one subject
//! between two neighbours that overlaps both by 0.3 covers both.
//!
//! *Doubled* uses the stricter gate so that both subjects are plainly on
//! the thing, and the nearness of narrow boxes because that is where
//! doubles were found on real footage: two subjects on one microphone,
//! six pixels apart, overlap by less than a third. It pairs off rather
//! than count the things with two subjects on them, because people who
//! pass each other have boxes that overlap by half: each thing then has
//! both subjects on it and nothing is wrong (in the demo studio, whose
//! people cross, that is most such things). It takes subjects of every
//! prompt, because a second subject under another prompt's name is as
//! much a second number on the thing as one under the same. What pairing
//! cannot tell is two people whom the detector gave one box: both
//! subjects are on it and one is counted, though each is on its person.
//!
//! *On nothing* forgives one look because a detector misses a real thing
//! now and then, and it asks the look before about the box the subject
//! had then, because a walker's box of a second ago is a stride away from
//! where the walker is now. A subject made from the look before was not
//! there at that look, which is why its box of now is tried too. For the
//! subject's own prompt it asks for nearness, not overlap, so that only a
//! box with nothing of its kind around counts: a subject that lags behind
//! its thing, or has drifted half off it, is near it and not counted
//! here; once it overlaps the thing by less than [`Rules::on_iou`], the
//! thing is uncovered, so the drift does not go unseen. A box of another
//! prompt has to be on the subject: the person the look found only as
//! "speaker" this time is under their "person" subject, and the
//! microphone stand beside an empty box is not.
//!
//! # How they can be lowered, and where they flip
//!
//! * Uncovered falls when more is admitted, anywhere near: a store with
//!   a subject on every box it ever saw is never uncovered. Those
//!   subjects are on nothing a look later, and doubled where two land on
//!   one thing. It flips at the gate: a subject whose overlap with its
//!   thing wanders around 0.3 covers it on one look and not on the next.
//! * Doubled falls when nothing is tracked, which is uncovered. A second
//!   subject that overlaps the thing by less than half is not counted: it
//!   is near the thing, so not on nothing either. It flips where a second
//!   subject's overlap wanders around a half, and where two prompts'
//!   boxes of one thing wander around the overlap that makes them one
//!   thing: as two things they take a subject each.
//! * On nothing falls when subjects are marked lost early, which counts
//!   as lost and leaves the thing uncovered if it is still there. It
//!   reads wrong when the detector misses a real thing twice running:
//!   the subject is on its thing, and counted here. Nearness is a cliff
//!   at one box width or height.
//!
//! # Invariants
//!
//! * A subject counted as doubled is on a thing, and that thing is not
//!   uncovered (`double_iou >= on_iou`): where anything is doubled,
//!   `uncovered < things`. At one look, doubled is less than the tracking
//!   subjects.
//! * `uncovered <= things`; in a row `uncovered <= without_own_prompt <=
//!   things`; `episodes <= on nothing`, and the longest episode is at
//!   most the looks.
//! * A look changes the rows of the queries it looked for, and counts a
//!   doubled subject in the row of that subject's query.

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use ac_core::{QueryId, Rect, SourceId, SubjectId};

use super::boxes::{near, on, usable};
use super::chains::Chains;
use super::report::{Counts, Tally};
use super::things::{Thing, surplus, things};
use super::timeline::Step;
use super::{Look, Rules, ScoreError};
use crate::trace::SubjectTrace;

/// The looks of each source, in the order given. Refuses two looks of one
/// frame of a source, naming them by their numbers from 1 in `looks`.
pub(super) fn by_source(looks: &[Look]) -> Result<BTreeMap<&SourceId, Vec<&Look>>, ScoreError> {
    let mut by_source: BTreeMap<&SourceId, Vec<&Look>> = BTreeMap::new();
    let mut seen: BTreeMap<(&SourceId, Duration), usize> = BTreeMap::new();
    for (i, look) in looks.iter().enumerate() {
        if let Some(first) = seen.insert((&look.source, look.pts), i + 1) {
            return Err(ScoreError::LookTwice {
                first,
                second: i + 1,
                id: look.source.0.clone(),
                pts_ns: look.pts.as_nanos(),
            });
        }
        by_source.entry(&look.source).or_default().push(look);
    }
    Ok(by_source)
}

/// A look placed on a step: what it looked for and what it found there.
#[derive(Debug)]
pub(super) struct Seen<'a> {
    /// The index, in the source's steps, of the step it is placed on.
    pub(super) step: usize,
    /// The queries it looked for.
    pub(super) queried: BTreeSet<&'a QueryId>,
    /// Its boxes that can be compared, with their prompts, in its order.
    boxes: Vec<(&'a QueryId, Rect)>,
    /// Its things.
    pub(super) things: Vec<Thing<'a>>,
}

impl Seen<'_> {
    /// Whether a thing of the look is on `bbox`, at [`Rules::on_iou`].
    pub(super) fn holds(&self, bbox: &Rect, rules: &Rules) -> bool {
        let mut boxes = self.boxes.iter();
        boxes.any(|(_, found)| on(found, bbox, rules.on_iou, rules))
    }

    /// Whether a subject of `query` with the box `bbox` stands on
    /// something at the look: a box of its own prompt is near it, or a
    /// thing of any prompt is on it; see the module docs.
    fn stands(&self, query: &QueryId, bbox: &Rect, rules: &Rules) -> bool {
        self.boxes.iter().any(|(prompt, found)| {
            (*prompt == query && near(found, bbox)) || on(found, bbox, rules.on_iou, rules)
        })
    }
}

/// Places `looks`, one source's, on its `steps`, and returns those that
/// have a step, in the order of their steps; see the module docs. Counts
/// the looks, placed or not, the things and the boxes left out into
/// `counts`.
pub(super) fn place<'a>(
    steps: &[Step<'_>],
    looks: &[&'a Look],
    rules: &Rules,
    counts: &mut Counts,
) -> Vec<Seen<'a>> {
    let mut first: BTreeMap<Duration, usize> = BTreeMap::new();
    for (i, step) in steps.iter().enumerate() {
        if let Some(pts) = step.frame {
            first.entry(pts).or_insert(i);
        }
    }
    let mut placed = Vec::new();
    for look in looks {
        let queried = look.queried();
        let Some(&step) = first.get(&look.pts) else {
            counts.whole().looks_unplaced += 1;
            for query in queried {
                counts.row(query).looks_unplaced += 1;
            }
            continue;
        };
        let boxes: Vec<(&QueryId, Rect)> = look
            .found
            .iter()
            .filter(|f| usable(&f.bbox) && f.score.is_finite())
            .map(|f| (&f.query, f.bbox))
            .collect();
        for query in &queried {
            let all = look.found.iter().filter(|f| &f.query == *query).count();
            let good = boxes.iter().filter(|(prompt, _)| prompt == query).count();
            let row = counts.row(query);
            row.looks += 1;
            row.things += good as u64;
            row.boxes_ignored += (all - good) as u64;
        }
        let things = things(&boxes, rules);
        counts.whole().looks += 1;
        counts.whole().things += things.len() as u64;
        placed.push(Seen {
            step,
            queried,
            boxes,
            things,
        });
    }
    // Two looks of one source have different PTS, so different steps.
    placed.sort_by_key(|seen| seen.step);
    placed
}

/// Counts the things of `look` that none of `subjects` is on, and, per
/// prompt, those that no subject of that prompt is on; see the module
/// docs.
fn cover(look: &Seen<'_>, subjects: &[&SubjectTrace], rules: &Rules, counts: &mut Counts) {
    for thing in &look.things {
        let covering: BTreeSet<&QueryId> = subjects
            .iter()
            .filter(|s| thing.under(&s.bbox, rules.on_iou, rules))
            .map(|s| &s.query)
            .collect();
        counts.whole().uncovered += u64::from(covering.is_empty());
        for query in thing.queries() {
            let row = counts.row(query);
            row.uncovered += u64::from(covering.is_empty());
            row.without_own_prompt += u64::from(!covering.contains(query));
        }
    }
}

/// What is carried from look to look for one query of one source.
#[derive(Debug, Default)]
struct QueryState {
    /// The last placed look that looked for the query, by its index.
    before: Option<usize>,
    /// The subjects on nothing at that look, with the looks their episode
    /// has lasted.
    episodes: BTreeMap<SubjectId, u64>,
}

impl QueryState {
    /// Counts the subjects of `query` among `subjects`, the tracking
    /// subjects of the step of `now`, that are on nothing, and keeps
    /// their episodes; `before` is the last look that looked for the
    /// query, with its step. See the module docs.
    fn on_nothing(
        &mut self,
        query: &QueryId,
        subjects: &[&SubjectTrace],
        now: &Seen<'_>,
        before: Option<(&Seen<'_>, &Step<'_>)>,
        rules: &Rules,
        tally: &mut Tally,
    ) {
        let mut episodes = BTreeMap::new();
        for subject in subjects.iter().filter(|s| &s.query == query) {
            let stood = before.is_some_and(|(look, step)| {
                let then = step.tracked(subject.id).map(|s| s.bbox);
                look.stands(query, &subject.bbox, rules)
                    || then.is_some_and(|bbox| look.stands(query, &bbox, rules))
            });
            if stood || now.stands(query, &subject.bbox, rules) {
                continue;
            }
            let looks = self.episodes.get(&subject.id).copied().unwrap_or(0) + 1;
            episodes.insert(subject.id, looks);
            tally.on_nothing += 1;
            tally.on_nothing_episodes += u64::from(looks == 1);
            tally.on_nothing_longest = tally.on_nothing_longest.max(looks);
        }
        self.episodes = episodes;
    }
}

/// Counts what each look of `seen`, one source's placed looks in order,
/// shows of the subjects of its step into `counts`: uncovered things,
/// subjects too many, subjects on nothing, and the chains with their
/// numbers; see the module docs and [`chains`](super::chains).
pub(super) fn score(steps: &[Step<'_>], seen: &[Seen<'_>], rules: &Rules, counts: &mut Counts) {
    let mut states: BTreeMap<&QueryId, QueryState> = BTreeMap::new();
    let mut chains = Chains::default();
    for (index, look) in seen.iter().enumerate() {
        let subjects: Vec<&SubjectTrace> = steps[look.step].tracking().collect();
        let boxes: Vec<(SubjectId, Rect)> = subjects.iter().map(|s| (s.id, s.bbox)).collect();
        cover(look, &subjects, rules, counts);
        for extra in surplus(&look.things, &boxes, rules) {
            counts.row(&subjects[extra].query).doubled += 1;
        }
        for query in &look.queried {
            let state = states.entry(query).or_default();
            let before = state.before.map(|i| (&seen[i], &steps[seen[i].step]));
            state.on_nothing(query, &subjects, look, before, rules, counts.row(query));
            state.before = Some(index);
        }
        chains.look(&look.queried, &look.things, &boxes, rules, counts);
    }
    chains.finish(rules, counts);
}

#[cfg(test)]
mod tests;
