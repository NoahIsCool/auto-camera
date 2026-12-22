//! Bystanders: the things a detector finds that have no subject, remembered
//! so that none of them is taken for a subject that moved, and so that a
//! thing must be there for a while before it costs another its slot.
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
//! A thing that the detector already found there, without a subject, *by
//! the time it last found the subject where it was* cannot be that
//! subject's entity. So the store remembers what each batch left over,
//! with the time it was first left over, and a detection that continues
//! such a bystander is not the entity of a subject last detected at or
//! after that time ([`SubjectStore::stood_by`]). A detection of something
//! new, or of something first left over only after the subject was last
//! detected (the subject's own entity, which turned up elsewhere while
//! the store was full), may be.
//!
//! Both times are the detector's. The fast tracker says where a subject's
//! box is, not that the detector still finds something in it, and a
//! tracker that stayed behind on the backdrop while its singer walked on
//! reports for as long as it is believed. Measured by the tracker's last
//! word, the singer, left over a step away the whole time, had "stood by
//! while the subject was seen" and was barred from their own subject for
//! good.
//!
//! The bystander may have been found by another prompt than the
//! detection: by any query the subject answers. Had that thing been the
//! subject's, the query would have matched it to the subject; it left it
//! over instead. So a choir member whom "a person" has found beside the
//! singer all along is not the singer on the pass that misses the singer
//! and on which "a singer" first finds the choir member too.
//!
//! A subject that is displaced while something vouches for it (its
//! tracker, or the batch that displaces it) leaves its entity behind, so
//! it becomes a bystander on the spot, standing there since the subject
//! was admitted: the guitar that lost its slot is not the guitarist who
//! walks off a second later. One displaced as a box on nothing
//! ([`super::admit`]) does not: a bystander where nothing is would keep
//! its own entity from being followed back to that spot.
//!
//! # The same place
//!
//! A bystander is continued by a detection of its query at the same place
//! ([`same_place`]): one that overlaps its box by `match_iou` or more,
//! like a subject. Overlap says nothing about a box a few pixels wide,
//! though. A microphone on a stand is ten pixels wide in a picture of
//! 1280; when the detector puts its box six pixels to the side on one
//! pass, the two boxes share a fifth of their area, and by overlap alone
//! the stand that had stood by for minutes was new on that pass, free to
//! be taken for the subject next to it. So two boxes both narrower than
//! the narrowest bearer ([`BEARER_WIDTH`]) are also at one place when
//! their centres are within half that width sideways and they are at one
//! level. The pairs are made best first, so two things side by side keep
//! their own histories whatever order the detector names them in.
//!
//! # Steady
//!
//! The memory also says for how many looks running a thing without a
//! subject has been found. A candidate is *steady* when this look is at
//! least the [`STEADY_LOOKS`]th in a row to find it, and only a steady
//! candidate may take the slot of another prompt's subject
//! ([`super::admit`], "Fair share"). It is *known* when an earlier batch
//! left it over: a subject admitted for it has been seen twice already
//! ([`crate::record`], "Confirmed").
//!
//! A thing that stands is found at its place every time. One that walks
//! is not: someone coming on from the wings is a new box some widths
//! further on with every look, and, counted by place alone, would not be
//! steady before they stood still. That is the one newcomer a full store
//! must not keep waiting. So a detection that continues no bystander at
//! its place, but lies within a walk of one that the batch before found
//! and this one did not (the level, width and walk gates of
//! [`super::reidentify`]), carries that one's count on. Only its count.
//! Since when something has been at a place is a fact about the place,
//! and stays with the entry there until that is forgotten: if the pair
//! was wrong, and the thing at the old place was merely missed, it is
//! still known there when the next look finds it again.
//!
//! What each detection of a batch continues is worked out once
//! ([`SubjectStore::recall`]), before admission, which asks for it, and
//! the memory is brought up to date from the same answer after it
//! ([`SubjectStore::remember`]). The pairs are one to one: of two boxes
//! near a stand that is still there, neither inherits its count.
//!
//! # Memory
//!
//! A result about an older frame may push back the time a bystander was
//! first seen, never move its box. A bystander that got a subject (one
//! was admitted for it, or a subject adrift was re-identified by its
//! detection) is forgotten: it stands by no longer, and would otherwise
//! bar its own subject from that spot later. One that no pass has found
//! for `lost_after_untracked` is forgotten too: that is how long
//! anything observed by the detector alone may go unseen before it counts
//! as gone ([`crate::store`], "Two clocks"). At most [`MAX_BYSTANDERS`]
//! are kept, the ones seen longest ago going first, so a crowd of
//! hundreds cannot grow the memory; a thing forgotten that way is simply
//! new again. The memory is tidied once per batch, after the batch has
//! continued what it found: tidied earlier, a slow detector's batch would
//! forget the things it is about to find again.
//!
//! # Invariants
//!
//! * Bystanders never become subjects by themselves and hold no slot;
//!   they bar a re-identification and a takeover, and vouch for a
//!   candidate that has been there.
//! * The memory holds at most [`MAX_BYSTANDERS`] entries, none unseen for
//!   longer than `lost_after_untracked` after a batch.
//! * A query's bystanders are forgotten with the query.
//! * A count of looks is carried on by at most one detection per batch,
//!   and only from the batch before it.
//! * Deterministic: pairs by closeness, ties in the detector's order and
//!   then in the order the bystanders were first left over.

use std::time::Duration;

use ac_core::{Extent, QueryId, Rect, SubjectId};

use super::reidentify::{BEARER_WIDTH, LEVEL_IOU, span_iou, walked};
use super::{Batch, Clean};
use crate::record::SubjectRecord;
use crate::store::SubjectStore;

/// The most bystanders one store remembers.
pub const MAX_BYSTANDERS: usize = 128;

/// Looks in a row that must find a thing before it may take the slot of
/// another prompt's subject: as many as a subject may be missed by before
/// it counts as gone. Two may be a fluke; the third is believed.
pub const STEADY_LOOKS: u32 = 3;

/// Something the detector found that got no subject; see the module docs.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Bystander {
    /// The query that found it.
    pub(crate) query: QueryId,
    /// Where it was last found.
    pub(crate) bbox: Rect,
    /// What its box covers.
    pub(crate) extent: Extent,
    /// PTS of the first batch that left it over at this place, or, for a
    /// displaced subject, of its admission.
    pub(crate) since: Duration,
    /// PTS of the newest batch that found it.
    pub(crate) seen: Duration,
    /// Batches in a row that found its thing, up to and including the one
    /// at `seen`.
    pub(crate) looks: u32,
}

/// What the memory says of one detection of a batch (module docs,
/// "Steady").
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Past {
    /// The bystander it continues at its place, by index into the memory
    /// as it was before admission.
    here: Option<usize>,
    /// Looks in a row that found its thing, this one included.
    looks: u32,
    /// An earlier batch had already left its thing over.
    pub(super) known: bool,
}

impl Past {
    /// Of something no batch has left over before.
    const NEW: Self = Self {
        here: None,
        looks: 1,
        known: false,
    };

    /// True when its look is at least the [`STEADY_LOOKS`]th in a row to
    /// find the thing.
    pub(super) fn steady(&self) -> bool {
        self.looks >= STEADY_LOOKS
    }
}

/// How well the boxes `a` and `b`, of one query, mark one place: their
/// IoU when that reaches `gate`; for two boxes both narrower than
/// [`BEARER_WIDTH`], whose overlap means little, a lower value that falls
/// with the sideways distance of their centres, up to half that width, as
/// long as they are at one level ([`LEVEL_IOU`]); `None` when they mark
/// different places. See the module docs, "The same place".
pub(super) fn same_place(a: &Rect, b: &Rect, gate: f64) -> Option<f64> {
    let iou = a.iou(b);
    if iou >= gate {
        return Some(iou);
    }
    let reach = BEARER_WIDTH / 2.0;
    let aside = (a.center().x - b.center().x).abs();
    let level = span_iou((a.y, a.bottom()), (b.y, b.bottom()));
    // Written so that a NaN marks no place.
    let near = a.w.max(b.w) < BEARER_WIDTH && aside <= reach && level >= LEVEL_IOU;
    near.then(|| gate * (1.0 - aside / reach))
}

/// Takes pairs of a detection and a bystander best first, each detection
/// and each bystander at most once: `pairs` are `(rank, detection,
/// bystander)`, a lower rank being better, ties going to the detector's
/// order and then to the bystander first left over. `taken` marks the
/// bystanders already spoken for, and is updated.
fn one_to_one(
    mut pairs: Vec<(f64, usize, usize)>,
    dets: usize,
    taken: &mut [bool],
) -> Vec<(usize, usize)> {
    pairs.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
    let mut paired = vec![false; dets];
    let mut chosen = Vec::new();
    for (_, i, at) in pairs {
        if !paired[i] && !taken[at] {
            (paired[i], taken[at]) = (true, true);
            chosen.push((i, at));
        }
    }
    chosen
}

impl SubjectStore {
    /// What the memory says of each detection of the batch at `pts`, by
    /// index into `clean`, before admission (module docs, "Steady").
    ///
    /// `fresh` are the detections that continue no subject, and `settled`
    /// those that re-identified one. First each of them is paired with
    /// the bystander of its query at its place, the closest pairs first.
    /// Then each fresh detection still unpaired is paired with a
    /// bystander still unpaired that the batch before this one found, of
    /// its query and extent and within a walk of it, the nearest first,
    /// and carries that bystander's count of looks on.
    pub(super) fn recall(
        &self,
        pts: Duration,
        clean: &[Clean<'_>],
        fresh: &[usize],
        settled: &[usize],
    ) -> Vec<Past> {
        let gate = self.config.match_iou;
        let mut past = vec![Past::NEW; clean.len()];
        let mut taken = vec![false; self.bystanders.len()];
        let mut pairs = Vec::new();
        for &i in fresh.iter().chain(settled) {
            let det = &clean[i];
            for (at, b) in self.bystanders.iter().enumerate() {
                if b.query == *det.query
                    && let Some(close) = same_place(&b.bbox, &det.bbox, gate)
                {
                    pairs.push((-close, i, at));
                }
            }
        }
        for (i, at) in one_to_one(pairs, clean.len(), &mut taken) {
            let b = &self.bystanders[at];
            let looks = if pts == b.seen {
                // The same frame again: counted already.
                b.looks
            } else if pts > b.seen && self.newest_batch == Some(b.seen) {
                b.looks.saturating_add(1)
            } else {
                // A batch in between missed it, or this one is late.
                1
            };
            past[i] = Past {
                here: Some(at),
                looks,
                known: b.since < pts,
            };
        }
        let mut pairs = Vec::new();
        for &i in fresh.iter().filter(|&&i| past[i].here.is_none()) {
            let det = &clean[i];
            for (at, b) in self.bystanders.iter().enumerate() {
                let before = Some(b.seen) == self.newest_batch && b.seen < pts;
                if taken[at] || !before || b.query != *det.query || b.extent != det.extent {
                    continue;
                }
                let elapsed = pts.saturating_sub(b.seen).as_secs_f64();
                if let Some(widths) = walked(&b.bbox, &det.bbox, elapsed) {
                    pairs.push((widths, i, at));
                }
            }
        }
        for (i, at) in one_to_one(pairs, clean.len(), &mut taken) {
            past[i] = Past {
                here: None,
                looks: self.bystanders[at].looks.saturating_add(1),
                known: true,
            };
        }
        past
    }

    /// True when `det` is something the detector had already found there,
    /// without a subject, by the time it last found `rec` where that was:
    /// it cannot be `rec`'s entity (module docs).
    pub(super) fn stood_by(&self, det: &Clean<'_>, rec: &SubjectRecord) -> bool {
        let gate = self.config.match_iou;
        self.bystanders.iter().any(|b| {
            (b.query == *det.query || rec.answers(&b.query))
                && b.since <= rec.last_detected
                && same_place(&b.bbox, &det.bbox, gate).is_some()
        })
    }

    /// The subject `id`, about to be retired at `pts` while its entity is
    /// still there, becomes a bystander as of its admission. Having been
    /// a subject, it has been there long enough to be steady.
    pub(super) fn stand_by(&mut self, id: SubjectId, pts: Duration) {
        let Some(rec) = self.subjects.get(&id) else {
            return;
        };
        self.bystanders.push(Bystander {
            query: rec.subject.query.clone(),
            bbox: rec.subject.bbox,
            extent: rec.subject.extent,
            since: rec.created_at.min(pts),
            seen: pts,
            looks: STEADY_LOOKS,
        });
    }

    /// Phase 9: brings the memory up to date with the batch at `pts`,
    /// from what [`Self::recall`] said of its detections.
    ///
    /// `left` are the detections the batch left without a subject. One
    /// that continues a bystander at its place is that bystander, found
    /// again; any other becomes a new bystander, with the looks it
    /// carries on. A bystander whose detection gave its thing a subject
    /// (`batch.settled`) stands by no longer and is forgotten. Then
    /// bystanders not found for `lost_after_untracked` are forgotten.
    pub(super) fn remember(
        &mut self,
        pts: Duration,
        clean: &[Clean<'_>],
        left: &[usize],
        batch: &Batch,
    ) {
        // Admission may have added bystanders since the recall; what the
        // recall names comes before them.
        let mut gone = vec![false; self.bystanders.len()];
        for &i in &batch.settled {
            if let Some(at) = batch.past[i].here {
                gone[at] = true;
            }
        }
        let mut new = Vec::new();
        for &i in left {
            let (det, past) = (&clean[i], batch.past[i]);
            let Some(at) = past.here else {
                new.push(Bystander {
                    query: det.query.clone(),
                    bbox: det.bbox,
                    extent: det.extent,
                    since: pts,
                    seen: pts,
                    looks: past.looks,
                });
                continue;
            };
            let b = &mut self.bystanders[at];
            if pts > b.seen {
                b.looks = past.looks;
            }
            if pts >= b.seen {
                (b.bbox, b.extent) = (det.bbox, det.extent);
            }
            b.since = b.since.min(pts);
            b.seen = b.seen.max(pts);
        }
        let mut at = 0;
        self.bystanders.retain(|_| {
            at += 1;
            !gone[at - 1]
        });
        self.bystanders.extend(new);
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
