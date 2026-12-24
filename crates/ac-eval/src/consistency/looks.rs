//! The looks on the trace: where each detector pass belongs, and what the
//! subjects of its tick make of its boxes (uncovered, doubled, on
//! nothing).
//!
//! # Placing
//!
//! A look is placed on the first step of its source whose frame has its
//! PTS (see [`super`], "Looks and ticks"); one whose PTS is no step's
//! frame is unplaced. The placed looks of a source are taken in the order
//! of their steps. For each query a look looked for, its *detections* are
//! the boxes it found for that query that can be compared
//! ([`usable`]) and have a score; the rest are counted as ignored. The
//! *subjects* are the tracking subjects of that query on the look's step:
//! a lost subject only holds a box.
//!
//! # The counts
//!
//! * **uncovered**: detections with no subject [`on`] them at
//!   [`Rules::on_iou`]. The denominator is the detections.
//!   **uncovered under another prompt** counts those of them that a
//!   tracking subject of another query is on.
//! * **doubled**: subjects too many. Of the subjects that are plainly on
//!   a detection (at [`Rules::double_iou`], or, for narrow boxes, near
//!   it), those that are left over when subjects and detections are
//!   paired off one to one, as many as can be: each is a second number on
//!   a thing that has one. Two subjects on one thing count one, three
//!   count two, and two things that overlap, each with its subject, count
//!   none.
//! * **on nothing**: subjects with no detection of their query [`near`]
//!   them at this look, and none at the look before either: neither near
//!   where the subject is now nor near where it was at that look. The
//!   look before is the last placed look that looked for the query; a
//!   subject at the first one has only that look to stand on. Counted per
//!   subject and look, as *episodes* (runs of consecutive looks for the
//!   query on which one subject, by id, is on nothing) and as the longest
//!   episode, in looks.
//!
//! # Why these definitions
//!
//! *Uncovered* asks whether any subject is on the detection, not whether
//! each detection has a subject of its own. A one-to-one matching would
//! count the second box a detector puts on one microphone as a thing
//! nobody covers, at every look that has it, whatever the store does.
//! The price is that one box between two neighbours that overlaps both
//! by 0.3 covers both.
//!
//! *Doubled* uses the stricter gate so that both subjects are plainly on
//! the thing, and the nearness of narrow boxes because that is where
//! doubles were found on real footage: two subjects on one microphone,
//! six pixels apart, overlap by less than a third. It pairs off rather
//! than count the detections with two subjects on them, because people
//! who pass each other have boxes that overlap by half: each detection
//! then has both subjects on it and nothing is wrong (in the demo
//! studio, whose people cross, that is most such detections).
//! The number left over does not depend on which pairing is taken: it is
//! the subjects on a detection less the size of the largest pairing
//! (`crate::scorers::assign`, with every allowed pair at no cost). What
//! pairing cannot tell is two people whom the detector gave one box: both
//! subjects are on it and one is counted, though each is on its person.
//!
//! *On nothing* forgives one look because a detector misses a real thing
//! now and then, and it compares the look before with the box the
//! subject had then, because a walker's box of a second ago is a stride
//! away from where the walker is now. A subject made from the look
//! before was not there at that look, which is why its box of now is
//! tried too. It asks for nearness, not overlap, so that only a box with
//! nothing around it counts. A subject that lags behind its thing, or
//! has drifted half off it, is near it and not counted here; once it
//! overlaps the thing by less than [`Rules::on_iou`], the thing is
//! uncovered, so the drift does not go unseen.
//!
//! # How they can be lowered, and where they flip
//!
//! * Uncovered falls when more is admitted, anywhere near: a store with
//!   a subject on every box it ever saw is never uncovered. Those
//!   subjects are on nothing a look later, and doubled where two land on
//!   one thing. It flips at the gate: a subject whose overlap with its
//!   thing wanders around 0.3 covers it on one look and not on the next.
//! * Doubled falls when nothing is tracked, which is uncovered; and when
//!   the second subject is given another prompt's name, which this count
//!   cannot see (a subject's other prompts are not in the trace). A
//!   second subject that overlaps the thing by less than half is not
//!   counted: it is near the thing, so not on nothing either. It flips
//!   where a second subject's overlap wanders around a half.
//! * On nothing falls when subjects are marked lost early, which counts
//!   as lost and leaves the thing uncovered if it is still there. It
//!   reads wrong when the detector misses a real thing twice running:
//!   the subject is on its thing, and counted here. Nearness is a cliff
//!   at one box width or height.
//!
//! # Invariants
//!
//! * A subject counted as doubled is on a detection, and that detection
//!   is not uncovered (`double_iou >= on_iou`): where anything is
//!   doubled, `uncovered < detections`. At one look, doubled is less than
//!   the query's tracking subjects.
//! * `uncovered <= detections`, `uncovered_under_other <= uncovered`,
//!   `episodes <= on nothing`, and the longest episode is at most the
//!   looks.
//! * A look changes only the rows of the queries it looked for.

use std::collections::BTreeMap;
use std::time::Duration;

use ac_core::{QueryId, Rect, SourceId, SubjectId};

use super::boxes::{near, on, usable};
use super::chains::Chains;
use super::report::Placed;
use super::timeline::{Step, row};
use super::{Look, Rules, ScoreError, Tally};
use crate::scorers::assign::{FORBIDDEN, minimize};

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

/// What one query's last look left for the next: its detections, and the
/// subjects of its tick.
#[derive(Debug)]
struct Before {
    /// The detections of the query at that look.
    found: Vec<Rect>,
    /// The query's tracking subjects on that look's step.
    subjects: Vec<(SubjectId, Rect)>,
}

/// What is carried from look to look for one query of one source.
#[derive(Debug, Default)]
struct QueryState {
    /// The last look that looked for the query.
    before: Option<Before>,
    /// The subjects on nothing at that look, with the looks their episode
    /// has lasted.
    episodes: BTreeMap<SubjectId, u64>,
    /// The chains its detections continue.
    chains: Chains,
}

/// Counts the detections in `found` that no subject of `own` is on, and
/// those of them under a subject of `other`; see the module docs.
fn cover(
    found: &[Rect],
    own: &[(SubjectId, Rect)],
    other: &[Rect],
    rules: &Rules,
    tally: &mut Tally,
) {
    for d in found {
        let covering = own.iter().any(|(_, s)| on(d, s, rules.on_iou, rules));
        if !covering {
            tally.uncovered += 1;
            let under_other = other.iter().any(|s| on(d, s, rules.on_iou, rules));
            tally.uncovered_under_other += u64::from(under_other);
        }
    }
}

/// The subjects of `own` too many for `found`: those plainly on a
/// detection, less the most of them that can be paired off with
/// detections one to one; see the module docs.
fn surplus(found: &[Rect], own: &[(SubjectId, Rect)], rules: &Rules) -> u64 {
    let plainly = |d: &Rect, s: &Rect| on(d, s, rules.double_iou, rules);
    // A pair that may be made costs nothing and one that may not costs
    // more than all of those together, so the least total has the fewest
    // of the latter: the largest pairing.
    let cost: Vec<Vec<f64>> = own
        .iter()
        .map(|(_, s)| {
            let allowed = found.iter().map(|d| plainly(d, s));
            allowed
                .map(|yes| if yes { 0.0 } else { FORBIDDEN })
                .collect()
        })
        .collect();
    let allowed = |s: usize, d: usize| cost[s][d] < FORBIDDEN;
    let on_one = (0..own.len())
        .filter(|&s| (0..found.len()).any(|d| allowed(s, d)))
        .count();
    let paired = minimize(&cost)
        .into_iter()
        .filter(|&(s, d)| allowed(s, d))
        .count();
    on_one.saturating_sub(paired) as u64
}

impl QueryState {
    /// Counts the subjects of `own` that are on nothing at a look that
    /// found `found`, and keeps their episodes; see the module docs.
    fn on_nothing(&mut self, found: &[Rect], own: &[(SubjectId, Rect)], tally: &mut Tally) {
        let mut episodes = BTreeMap::new();
        for (id, bbox) in own {
            let now = found.iter().any(|d| near(d, bbox));
            let before = self.before.as_ref().is_some_and(|b| {
                let then = b.subjects.iter().find(|(s, _)| s == id).map(|(_, r)| r);
                b.found
                    .iter()
                    .any(|d| near(d, bbox) || then.is_some_and(|r| near(d, r)))
            });
            if now || before {
                continue;
            }
            let looks = self.episodes.get(id).copied().unwrap_or(0) + 1;
            episodes.insert(*id, looks);
            tally.on_nothing += 1;
            tally.on_nothing_episodes += u64::from(looks == 1);
            tally.on_nothing_longest = tally.on_nothing_longest.max(looks);
        }
        self.episodes = episodes;
    }
}

/// Places `looks`, one source's, on its `steps` and counts what each
/// placed look shows into `rows`, one row per query looked for; see the
/// module docs. Returns how many looks were placed and how many were not.
pub(super) fn score(
    steps: &[Step<'_>],
    looks: &[&Look],
    rules: &Rules,
    rows: &mut BTreeMap<QueryId, Tally>,
) -> Placed {
    let mut first: BTreeMap<Duration, usize> = BTreeMap::new();
    for (i, step) in steps.iter().enumerate() {
        if let Some(pts) = step.frame {
            first.entry(pts).or_insert(i);
        }
    }
    let mut placed: Vec<(usize, &Look)> = Vec::new();
    let mut counts = Placed::default();
    for look in looks {
        match first.get(&look.pts) {
            Some(&step) => placed.push((step, look)),
            None => {
                counts.unplaced += 1;
                for query in look.queried() {
                    row(rows, query).looks_unplaced += 1;
                }
            }
        }
    }
    // Two looks of one source have different PTS, so different steps.
    placed.sort_by_key(|(step, _)| *step);
    counts.placed = placed.len() as u64;
    let mut states: BTreeMap<&QueryId, QueryState> = BTreeMap::new();
    for (step, look) in placed {
        let step = &steps[step];
        for query in look.queried() {
            let tally = row(rows, query);
            let state = states.entry(query).or_default();
            let mine = look.found.iter().filter(|f| &f.query == query);
            let found: Vec<Rect> = mine
                .clone()
                .filter(|f| usable(&f.bbox) && f.score.is_finite())
                .map(|f| f.bbox)
                .collect();
            tally.looks += 1;
            tally.detections += found.len() as u64;
            tally.detections_ignored += (mine.count() - found.len()) as u64;
            let own: Vec<(SubjectId, Rect)> = step
                .tracking()
                .filter(|s| &s.query == query)
                .map(|s| (s.id, s.bbox))
                .collect();
            let other: Vec<Rect> = step
                .tracking()
                .filter(|s| &s.query != query)
                .map(|s| s.bbox)
                .collect();
            cover(&found, &own, &other, rules, tally);
            tally.doubled += surplus(&found, &own, rules);
            state.on_nothing(&found, &own, tally);
            state.chains.look(&found, &own, rules, tally);
            state.before = Some(Before {
                found,
                subjects: own,
            });
        }
    }
    for (query, mut state) in states {
        state.chains.finish(rules, row(rows, query));
    }
    counts
}

#[cfg(test)]
mod tests;
