//! Bystanders: the things a detector keeps finding that have no subject,
//! remembered so that none of them is taken for a subject that moved.
//!
//! # Theory
//!
//! Re-identification ([`super::reidentify`]) gives a subject that is no
//! longer where it was to an unmatched detection near by, on the
//! reasoning that its entity moved there. On a stage with more of a
//! prompt's things than the store has slots, that reasoning has a hole:
//! most unmatched detections are not something that just arrived. They are
//! the eighth microphone stand and the fourth guitar, found on every pass
//! and left without a subject every time. When the detector then misses a
//! microphone that has a subject, the stand next to it is an unmatched
//! detection of the same prompt, of the same size, a step away, and the
//! subject, with its number and its shots, would hop onto it.
//!
//! What tells the two apart is not where the detection is but since when.
//! A thing that already stood there, without a subject, *while the subject
//! was still being seen where it was* cannot be that subject's entity.
//! So the store remembers what each batch left over, with the time it was
//! first left over, and a detection that continues such a bystander may
//! not re-identify a subject last seen at or after that time
//! ([`SubjectStore::stood_by`]). A detection of something new, or of
//! something first left over only after the subject was last seen (the
//! subject's own entity, which turned up elsewhere while the store was
//! full), is free to.
//!
//! A subject that is displaced while something vouches for it (its
//! tracker, or the batch that displaces it) leaves its entity behind, so
//! it becomes a bystander on the spot, standing there since the subject
//! was admitted: the guitar that lost its slot is not the guitarist who
//! walks off a second later. One displaced as a box on nothing
//! ([`super::admit`]) does not: a bystander where nothing is would keep
//! its own entity from being followed back to that spot.
//!
//! # Memory
//!
//! A bystander is continued by the detection of its query that overlaps
//! its box the most, at `match_iou` or more, like a subject; the pairs
//! are made best overlap first, so two things side by side keep their own
//! histories whatever order the detector names them in. A result about an
//! older frame may push back the time a bystander was first seen, never
//! move its box. One that no
//! pass has found for `lost_after_untracked` is forgotten: that is how
//! long anything observed by the detector alone may go unseen before it
//! counts as gone ([`crate::store`], "Two clocks"). At most
//! [`MAX_BYSTANDERS`] are kept, the ones seen longest ago going first, so
//! a crowd of hundreds cannot grow the memory; a thing forgotten that way
//! is simply new again.
//!
//! # Invariants
//!
//! * Bystanders never become subjects by themselves and hold no slot;
//!   they only bar a re-identification.
//! * The memory holds at most [`MAX_BYSTANDERS`] entries, none unseen for
//!   longer than `lost_after_untracked` after a batch.
//! * A query's bystanders are forgotten with the query.
//! * Deterministic: pairs by overlap, ties in the detector's order and
//!   then in the order the bystanders were first left over.

use std::time::Duration;

use ac_core::{QueryId, Rect, SubjectId};

use super::Clean;
use crate::record::SubjectRecord;
use crate::store::SubjectStore;

/// The most bystanders one store remembers.
pub const MAX_BYSTANDERS: usize = 128;

/// Something the detector found that got no subject; see the module docs.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Bystander {
    /// The query that found it.
    pub(crate) query: QueryId,
    /// Where it was last found.
    pub(crate) bbox: Rect,
    /// PTS of the first batch that left it over, or, for a displaced
    /// subject, of its admission.
    pub(crate) since: Duration,
    /// PTS of the newest batch that found it.
    pub(crate) seen: Duration,
}

impl SubjectStore {
    /// True when `det` is something that already stood there, without a
    /// subject, when `rec` was last seen: it cannot be `rec`'s entity
    /// (module docs).
    pub(super) fn stood_by(&self, det: &Clean<'_>, rec: &SubjectRecord) -> bool {
        let gate = self.config.match_iou;
        self.bystanders.iter().any(|b| {
            b.query == *det.query && b.since <= rec.last_seen && b.bbox.iou(&det.bbox) >= gate
        })
    }

    /// The subject `id`, about to be retired while its entity is still
    /// there, becomes a bystander as of its admission.
    pub(super) fn stand_by(&mut self, id: SubjectId, pts: Duration) {
        let Some(rec) = self.subjects.get(&id) else {
            return;
        };
        self.bystanders.push(Bystander {
            query: rec.subject.query.clone(),
            bbox: rec.subject.bbox,
            since: rec.created_at.min(pts),
            seen: pts,
        });
        self.trim_bystanders(pts);
    }

    /// Phase 9: remembers the detections `left` without a subject by the
    /// batch at `pts`, and forgets bystanders not found for
    /// `lost_after_untracked`. A bystander is continued by the detection
    /// of its query that overlaps it the most, and a detection continues
    /// at most one; every other detection becomes a new bystander.
    pub(super) fn remember(&mut self, pts: Duration, clean: &[Clean<'_>], left: &[usize]) {
        let gate = self.config.match_iou;
        // Every detection with every bystander it may continue.
        let mut pairs: Vec<(f64, usize, usize)> = Vec::new();
        for (row, &i) in left.iter().enumerate() {
            let det = &clean[i];
            for (at, b) in self.bystanders.iter().enumerate() {
                let iou = b.bbox.iou(&det.bbox);
                if b.query == *det.query && iou >= gate {
                    pairs.push((iou, row, at));
                }
            }
        }
        // The best overlap first; ties to the detector's order, then to
        // the bystander first left over.
        pairs.sort_by(|a, b| b.0.total_cmp(&a.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
        let mut continues = vec![false; left.len()];
        let mut continued = vec![false; self.bystanders.len()];
        for (_, row, at) in pairs {
            if continues[row] || continued[at] {
                continue;
            }
            (continues[row], continued[at]) = (true, true);
            let b = &mut self.bystanders[at];
            if pts >= b.seen {
                b.bbox = clean[left[row]].bbox;
            }
            b.since = b.since.min(pts);
            b.seen = b.seen.max(pts);
        }
        for (row, &i) in left.iter().enumerate() {
            if !continues[row] {
                let det = &clean[i];
                self.bystanders.push(Bystander {
                    query: det.query.clone(),
                    bbox: det.bbox,
                    since: pts,
                    seen: pts,
                });
            }
        }
        self.trim_bystanders(pts);
    }

    /// Forgets bystanders not found for `lost_after_untracked` before
    /// `pts`, then the ones seen longest ago beyond [`MAX_BYSTANDERS`].
    fn trim_bystanders(&mut self, pts: Duration) {
        let memory = self.config.lost_after_untracked;
        self.bystanders
            .retain(|b| b.seen.saturating_add(memory) >= pts);
        while self.bystanders.len() > MAX_BYSTANDERS {
            let oldest = self
                .bystanders
                .iter()
                .enumerate()
                .min_by_key(|&(at, b)| (b.seen, at))
                .map(|(at, _)| at)
                .expect("the memory is not empty");
            self.bystanders.remove(oldest);
        }
    }
}
