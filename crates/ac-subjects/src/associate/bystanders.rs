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
//! was admitted and found by every look lately: the guitar that lost its
//! slot is not the guitarist who walks off a second later, and need not
//! wait three looks for its prompt's share. One displaced as a box on
//! nothing ([`super::admit`]) does not: a bystander where nothing is
//! would keep its own entity from being followed back to that spot.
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
//! The memory also says which of the detector's latest looks found a
//! thing that has no subject. A *look* is a batch about a frame newer
//! than any before. A further result about that frame is part of the
//! same look, and a result about an older frame is none: it may show a
//! thing and where it was, but adds no look and takes none away.
//!
//! A candidate is *known* when a look before this one, or a result about
//! an earlier frame, had already left it over. Only a known candidate
//! takes a slot that is somebody's, and the subject admitted for it has
//! been seen twice ([`super::admit`], "One look takes nobody's slot";
//! [`crate::record`], "Confirmed"). It is *steady* when at least
//! [`STEADY_LOOKS`] of the latest [`STEADY_WINDOW`] looks found it, this
//! one included, and only a steady candidate takes the slot of another
//! prompt's subject ([`super::admit`], "Fair share").
//!
//! Three of four and not three in a row, because a detector misses a
//! real thing now and then. When one missed look started the count
//! again, someone who walked on and was found by nine looks in ten
//! waited longer than two seconds one time in five. Two of four are not
//! enough: a faint box that every other look finds has as many.
//!
//! A thing that stands is found at its place every time. One that walks
//! is not: someone coming on from the wings is a new box some widths
//! further on with every look, and, counted by place alone, would not be
//! steady before they stood still. That is the one newcomer a full store
//! must not keep waiting. So a detection that continues no bystander at
//! its place, but lies within a walk of one that this look did not find
//! and one of the two before it did (the level, width and walk gates of
//! [`super::reidentify`]), carries that one's looks on, and is known.
//! Only its looks. Since when something has been at a place is a fact
//! about the place, and stays with the entry there until that is
//! forgotten: if the pair was wrong, and the thing at the old place was
//! merely missed, it is still known there when the next look finds it
//! again.
//!
//! What each detection of a batch continues is worked out once
//! ([`SubjectStore::recall`]), before admission, which asks for it, and
//! the memory is brought up to date from the same answer after it
//! ([`SubjectStore::remember`]). The pairs are one to one: of two boxes
//! near a stand that is still there, neither inherits its looks.
//!
//! # Memory
//!
//! A result about an older frame may push back the time a bystander was
//! first seen, never move its box. A bystander that got a subject (one
//! was admitted for it, or a subject adrift was re-identified by its
//! detection) is forgotten: it stands by no longer, and would otherwise
//! bar its own subject from that spot later.
//!
//! How long a bystander that is not found is remembered depends on what
//! is known of it. One that looks at two different frames found at its
//! place *stands* there, and is remembered for `retire_after`, as long as
//! a lost subject is kept: a detector misses a small thing for many
//! looks running, and the thing has not gone anywhere. When every
//! bystander was forgotten after a few seconds, a second microphone
//! stand that one look in five found was new each time, and the look
//! that found it and happened to miss the stand beside it moved that
//! stand's subject onto it; a guitar at the back that waited for a slot
//! was taken for the guitar a walker had just hidden, and was given its
//! slot or its subject. One that a single look found may have been a
//! fluke, or a thing on its way. It is remembered for
//! `lost_after_untracked`, the time anything observed by the detector
//! alone may go unseen ([`crate::store`], "Two clocks").
//!
//! A subject's own trail is forgotten sooner. A thing too small to
//! follow that turns up out of reach is left over there, and so
//! remembered. The next look finds it half way back and the subject
//! follows; then it returns to the first spot, where the entry made of
//! it is by now older than the subject's last detection. It had "stood
//! by while the subject was found", and was barred from its own subject
//! for as long as it stayed there. So when a batch finds a subject that
//! no tracker held, the bystanders first left over since that subject's
//! look before, of a prompt it answers and of its size, are forgotten
//! unless this batch found them too ([`SubjectStore::trail`]): the
//! subject was not where the store had it, and that is where it may
//! have been.
//!
//! At most [`MAX_BYSTANDERS`] are kept, so a crowd of hundreds cannot
//! grow the memory. The ones seen longest ago go first, and of those one
//! batch found, the ones first left over last: the newcomers of a crowd,
//! not the stand that has stood by for minutes. A thing forgotten that
//! way is simply new again. The memory is tidied once per batch, after
//! the batch has continued what it found: tidied earlier, a slow
//! detector's batch would forget the things it is about to find again.
//!
//! # Limits
//!
//! * A thing that one look found and none since for
//!   `lost_after_untracked` is new when it is found again, with all that
//!   follows from being new: beside a subject that the same look misses,
//!   it is taken for that subject, moved.
//! * The looks of a walker go to whatever continues the walk. Someone
//!   who walks past a place where the detector finds something now and
//!   then can hand their looks to that thing, and be new again with
//!   their next step.
//! * A walk is sideways, at one level, at most three widths a second.
//!   Someone coming down stairs or towards the camera is a new thing
//!   with every look until they stand still, and so is a microphone in
//!   the hand of someone walking: it moves many of its own widths
//!   between two looks.
//!
//! # Invariants
//!
//! * Bystanders never become subjects by themselves and hold no slot;
//!   they bar a re-identification and a takeover, and vouch for a
//!   candidate that has been there.
//! * The memory holds at most [`MAX_BYSTANDERS`] entries. After a batch
//!   none that a single look found has gone unseen for longer than
//!   `lost_after_untracked`, and none at all for longer than
//!   `retire_after` or that time, whichever is longer.
//! * A query's bystanders are forgotten with the query.
//! * A thing's looks are carried on by at most one detection per batch,
//!   and only from one of the two looks before it. A result about an
//!   older frame neither adds a look nor takes one away.
//! * A steady candidate is known.
//! * Deterministic: pairs by closeness, ties in the detector's order and
//!   then in the order the bystanders were first left over.

use std::cmp::Reverse;
use std::time::Duration;

use ac_core::{Extent, QueryId, Rect, SubjectId};

use super::reidentify::{BEARER_WIDTH, LEVEL_IOU, comparable, span_iou, walked};
use super::{Batch, Clean};
use crate::record::SubjectRecord;
use crate::store::SubjectStore;

/// The most bystanders one store remembers.
pub const MAX_BYSTANDERS: usize = 128;

/// Looks, of the latest [`STEADY_WINDOW`], that must have found a thing
/// before it may take the slot of another prompt's subject: as many as a
/// subject may be missed by before it counts as gone. Two may be a
/// fluke; the third is believed.
pub const STEADY_LOOKS: u32 = 3;

/// The latest looks among which [`STEADY_LOOKS`] must have found a thing:
/// one more than that, so that one look that misses it does not start the
/// count again.
pub const STEADY_WINDOW: u32 = 4;

/// Looks of the window that may miss a steady thing.
const MISSES: u64 = (STEADY_WINDOW - STEADY_LOOKS) as u64;

/// The looks of a thing that every one of the latest [`STEADY_LOOKS`]
/// found.
const EVERY_LOOK: u8 = (1 << STEADY_LOOKS) - 1;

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
    /// The number of the newest look that found it
    /// ([`SubjectStore::look`]); for one that only results about older
    /// frames have found, of the newest look when it was first left over.
    pub(crate) look: u64,
    /// Which looks found its thing: bit 0 stands for the look numbered
    /// `look`, bit n for the one n before it. A result about an older
    /// frame is no look and sets none.
    pub(crate) found: u8,
}

impl Bystander {
    /// True when looks at two different frames found it at its place: it
    /// stands there, and is remembered longer (module docs, "Memory").
    fn stands(&self) -> bool {
        self.seen > self.since
    }
}

/// What the memory says of one detection of a batch (module docs,
/// "Steady").
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Past {
    /// The bystander it continues at its place, by index into the memory
    /// as it was before admission.
    here: Option<usize>,
    /// Which looks found its thing: bit 0 stands for this one, bit n for
    /// the look n before it.
    found: u8,
    /// A look before this one, or a result about an earlier frame, had
    /// already left its thing over.
    pub(super) known: bool,
}

impl Past {
    /// Of something no batch has left over before.
    const NEW: Self = Self {
        here: None,
        found: 1,
        known: false,
    };

    /// True when at least [`STEADY_LOOKS`] of the latest
    /// [`STEADY_WINDOW`] looks, this one included, found the thing.
    pub(super) fn steady(&self) -> bool {
        let window = (1 << STEADY_WINDOW) - 1;
        (self.found & window).count_ones() >= STEADY_LOOKS
    }
}

/// The looks `found` of a thing as they stand at a look `later` looks
/// after their newest, which finds the thing again.
fn found_again(found: u8, later: u64) -> u8 {
    let aged = u32::try_from(later).ok().and_then(|n| found.checked_shl(n));
    aged.unwrap_or(0) | 1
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
    /// `look` is the batch's number as a look, or `None` for a result
    /// about an older frame than the newest, which is no look.
    ///
    /// `fresh` are the detections that continue no subject, and `settled`
    /// those that re-identified one. First each of them is paired with
    /// the bystander of its query at its place, whatever that covered,
    /// the closest pairs first. Then each fresh detection still unpaired
    /// is paired with a bystander still unpaired that one of the two
    /// looks before this one found, of its query and extent and within a
    /// walk of it, the nearest first, and carries that bystander's looks
    /// on.
    pub(super) fn recall(
        &self,
        pts: Duration,
        look: Option<u64>,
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
            // The same frame again is the same look, and sets no new bit.
            let found = look.map_or(1, |look| found_again(b.found, look.saturating_sub(b.look)));
            past[i] = Past {
                here: Some(at),
                found,
                // Left over before this frame: here or, when the entry
                // was made on this very frame, on its way here.
                known: b.since < pts || found > 1,
            };
        }
        let Some(look) = look else {
            return past;
        };
        let mut pairs = Vec::new();
        for &i in fresh.iter().filter(|&&i| past[i].here.is_none()) {
            let det = &clean[i];
            for (at, b) in self.bystanders.iter().enumerate() {
                // Found by a look before this one, with no more looks in
                // between than may miss a steady thing.
                let ago = look.saturating_sub(b.look);
                let before = (1..=1 + MISSES).contains(&ago);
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
            let b = &self.bystanders[at];
            past[i] = Past {
                here: None,
                found: found_again(b.found, look.saturating_sub(b.look)),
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

    /// The subject `id`, about to be retired by the batch at `pts` (the
    /// look numbered `look`, if it is one) while its entity is still
    /// there, becomes a bystander as of its admission. Having been a
    /// subject, it has been there long enough to be steady.
    pub(super) fn stand_by(&mut self, id: SubjectId, pts: Duration, look: Option<u64>) {
        let Some(rec) = self.subjects.get(&id) else {
            return;
        };
        self.bystanders.push(Bystander {
            query: rec.subject.query.clone(),
            bbox: rec.subject.bbox,
            extent: rec.subject.extent,
            since: rec.created_at.min(pts),
            seen: pts,
            look: look.unwrap_or(self.look),
            found: EVERY_LOOK,
        });
    }

    /// Phase 9: brings the memory up to date with the batch at `pts`,
    /// from what [`Self::recall`] said of its detections.
    ///
    /// `left` are the detections the batch left without a subject. One
    /// that continues a bystander at its place is that bystander, found
    /// again; any other becomes a new bystander, with the looks it
    /// carries on. A bystander whose detection gave its thing a subject
    /// (`batch.settled`) stands by no longer and is forgotten, and so is
    /// the trail of a subject that the batch found again
    /// ([`Self::trail`]). Then bystanders not found for too long are
    /// forgotten.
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
                    // A result about an older frame is no look.
                    look: batch.look.unwrap_or(self.look),
                    found: if batch.look.is_some() { past.found } else { 0 },
                });
                continue;
            };
            let b = &mut self.bystanders[at];
            // Nor does such a result change the looks that found it.
            if let Some(look) = batch.look {
                (b.look, b.found) = (look, past.found);
            }
            if pts >= b.seen {
                (b.bbox, b.extent) = (det.bbox, det.extent);
            }
            b.since = b.since.min(pts);
            b.seen = b.seen.max(pts);
        }
        for (at, b) in self.bystanders.iter().enumerate() {
            gone[at] |= self.trail(b, pts, batch);
        }
        let mut at = 0;
        self.bystanders.retain(|_| {
            at += 1;
            !gone[at - 1]
        });
        self.bystanders.extend(new);
        self.trim_bystanders(pts);
    }

    /// True when the bystander `b` may be a subject's own trail (module
    /// docs, "Memory"): the batch at `pts` did not find `b`, and found a
    /// subject that no tracker held (`batch.back`), which answers the
    /// prompt that found `b`, is of its size, and whose look before was
    /// earlier than the batch that first left `b` over.
    fn trail(&self, b: &Bystander, pts: Duration, batch: &Batch) -> bool {
        b.seen < pts
            && batch.back.iter().any(|&(id, before)| {
                self.subjects.get(&id).is_some_and(|rec| {
                    b.since > before && rec.answers(&b.query) && comparable(rec, &b.bbox, b.extent)
                })
            })
    }

    /// Forgets the bystanders not found for too long before `pts`
    /// (`lost_after_untracked` for one that a single look found, and for
    /// one that stands `retire_after`, if that is longer), then, beyond
    /// [`MAX_BYSTANDERS`], the ones seen longest ago, and of those the
    /// ones first left over last.
    fn trim_bystanders(&mut self, pts: Duration) {
        let once = self.config.lost_after_untracked;
        let standing = self.config.retire_after.max(once);
        self.bystanders.retain(|b| {
            let memory = if b.stands() { standing } else { once };
            b.seen.saturating_add(memory) >= pts
        });
        while self.bystanders.len() > MAX_BYSTANDERS {
            let oldest = self
                .bystanders
                .iter()
                .enumerate()
                .min_by_key(|&(at, b)| (b.seen, Reverse(b.since), at))
                .map(|(at, _)| at)
                .expect("the memory is not empty");
            self.bystanders.remove(oldest);
        }
    }
}
