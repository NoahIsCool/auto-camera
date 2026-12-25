//! Where a subject's box was: the boxes it had in the last few seconds.
//!
//! # Theory
//!
//! A detector's answer is about a frame that is a quarter of a second to
//! three seconds old when it arrives, and the subject has moved on since:
//! its fast tracker reported a box on every frame in between. Whether the
//! answer's box is this subject (and whether it agrees with the tracker
//! or shows that the tracker drifted) depends on where the subject was
//! *on that frame*, not on where it is now.
//!
//! The store used to guess that place: the newest box, taken back along
//! the speed of the last third of a second. The guess is right for
//! someone who walks steadily and wrong for whoever stopped, started or
//! turned since the frame, which is what people on a stage do. A speaker
//! who walked two box widths a second and stopped a tenth of a second
//! before an answer one second old arrived was put 0.37 widths from
//! where the detector saw them: an overlap of 0.46, which restarts the
//! tracker for nothing (`reseed_iou`), is no alias (`alias_iou`), and
//! with a faster walk is no match at all. Every such miss is a second
//! subject on the same person waiting to be made.
//!
//! The guess was never needed. The store is handed the tracker's box on
//! that very frame, with the frame's PTS, when the frame goes by. So each
//! subject keeps the boxes it had, and a late answer is compared with the
//! box of its frame: exactly that box when the tracker reported on the
//! frame, and a straight line between the two nearest reports otherwise
//! (a tracker that was restarted on an old frame reports again only once
//! it has caught up).
//!
//! # Silence
//!
//! A tracker reports on every frame, and on some of them it is not sure:
//! it gives a box it does not vouch for, which moves nothing. Between two
//! boxes of a trail there can so be frames on which the tracker had
//! nothing to say, and a late answer about one of them must not be
//! compared with the straight line between the boxes around it: the box
//! after the silence is where the tracker found something again, which
//! need not be the subject, and the line towards it is a place the
//! subject never was. What is known on such a frame is where the subject
//! was last held and how long before ([`Trail::silent_at`]). The caller
//! decides what that is worth ([`crate::associate`], re-identification).
//!
//! A gap without a word is another matter: a tracker restarted on an old
//! frame says nothing until it has caught up, and frames a full mailbox
//! skipped were never looked at. Nobody was unsure on those, and the
//! line between the boxes around them stands.
//!
//! # Taken back
//!
//! A tracker can also find out late. The piece of stage its subject
//! walked away from passes as the subject for a quarter of a second,
//! until the tracker sees that the picture there never changes; then it
//! says so, and since which frame it has been reporting that picture
//! ([`crate::TrackObservation::unsure_since`]). The boxes of those frames
//! were reported in good faith and moved the subject; they are forgotten
//! here ([`Trail::quiet_since`]), and the silence begins with the first
//! of them, as if the tracker had been unsure from then on. A late answer
//! about one of those frames then finds what it would have found had the
//! tracker known at once: the last box it held the subject in, and how
//! long before. (For as long as the subject is tracking, that is:
//! re-identification's limits say what is left of it once it is lost.)
//!
//! What a detection has borne out is not the tracker's to take back: no
//! box of the anchor's frame or before it goes, whatever the tracker
//! names. Nor is the past rewritten beyond the trail: the subject's
//! current box and the time it was last seen stay as they were, so a
//! tracker that takes back a second on a subject that is right there
//! costs that subject nothing.
//!
//! # Invariants
//!
//! * A trail is never empty, and its PTS ascend strictly. A box for the
//!   newest PTS again replaces the one kept; a box for an older PTS is
//!   ignored, because the past is not rewritten.
//! * A silence begins after the newest box and ends with the next one:
//!   each box knows the first frame after it on which the tracker was
//!   unsure, if there was one before the next box. Silence reported for a
//!   frame at or before the newest box is ignored, like a box for one.
//! * Taking boxes back removes boxes from the newest end only, never the
//!   oldest one kept and never one of the frame it is told to keep or of
//!   an earlier frame. The silence it leaves begins no later than one
//!   that already ran.
//! * [`Trail::at`] answers for every PTS up to the newest box and for
//!   none after it: what comes after the newest box is a prediction, and
//!   that is the caller's business ([`crate::record`], "Motion model").
//!   For a PTS before the oldest box kept it gives the oldest box.
//! * The memory is bounded in time ([`SPAN`]) and in number
//!   ([`MAX_BOXES`]), whatever the frame rate. One box at or before the
//!   start of the span is kept, so that every time within the span lies
//!   between two boxes.

use std::collections::VecDeque;
use std::time::Duration;

use ac_core::Rect;

/// How long a box is remembered. The engine applies no answer older than
/// three seconds by default (`discovery.max_result_age_s`), and a second
/// more covers a studio that allows a little longer.
pub(crate) const SPAN: Duration = Duration::from_secs(4);

/// The most boxes one subject keeps: the whole span at 60 frames a
/// second. At a higher rate the oldest part of the span is forgotten
/// early, and an answer about it is compared with the oldest box kept.
pub(crate) const MAX_BOXES: usize = 256;

/// One box of a trail.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Seen {
    /// PTS of the frame the box was observed on.
    pts: Duration,
    /// The box.
    bbox: Rect,
    /// PTS of the first frame after this one on which the tracker was
    /// unsure, when there was one before the next box (module docs,
    /// "Silence").
    quiet_from: Option<Duration>,
}

/// The boxes a subject had lately, each with the PTS of the frame it was
/// observed on; see the module docs.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Trail {
    /// In strictly ascending PTS order; never empty.
    boxes: VecDeque<Seen>,
}

/// The box a fraction `f` of the way from `a` to `b`.
fn between(a: &Rect, b: &Rect, f: f64) -> Rect {
    let mix = |p: f64, q: f64| p + (q - p) * f;
    Rect {
        x: mix(a.x, b.x),
        y: mix(a.y, b.y),
        w: mix(a.w, b.w),
        h: mix(a.h, b.h),
    }
}

impl Trail {
    /// A trail that begins with `bbox` on the frame at `pts`: nothing is
    /// known of the subject before.
    pub(crate) fn starting(pts: Duration, bbox: Rect) -> Self {
        let first = Seen {
            pts,
            bbox,
            quiet_from: None,
        };
        Self {
            boxes: VecDeque::from([first]),
        }
    }

    /// Remembers that the box was `bbox` on the frame at `pts`, and
    /// forgets what is older than the span or more than the bound.
    pub(crate) fn push(&mut self, pts: Duration, bbox: Rect) {
        match self.boxes.back_mut() {
            Some(newest) if pts < newest.pts => return,
            Some(newest) if pts == newest.pts => newest.bbox = bbox,
            _ => self.boxes.push_back(Seen {
                pts,
                bbox,
                quiet_from: None,
            }),
        }
        let start = pts.saturating_sub(SPAN);
        while self.boxes.len() > 1 && self.boxes[1].pts <= start {
            self.boxes.pop_front();
        }
        while self.boxes.len() > MAX_BOXES {
            self.boxes.pop_front();
        }
    }

    /// Remembers that the tracker was unsure of the subject on the frame
    /// at `pts`: a silence begins there, unless one already runs. A frame
    /// at or before the newest box is ignored.
    pub(crate) fn quiet(&mut self, pts: Duration) {
        if let Some(newest) = self.boxes.back_mut()
            && pts > newest.pts
            && newest.quiet_from.is_none()
        {
            newest.quiet_from = Some(pts);
        }
    }

    /// Takes back what the tracker reported from the frame at `since` on,
    /// on its own word, given on the frame at `pts` (module docs, "Taken
    /// back"): the boxes of those frames are forgotten, and a silence
    /// begins with the first of them, unless one already runs from an
    /// earlier frame. Boxes of the frame at `kept` and before stay
    /// whatever `since` says, and so does the oldest box: a trail is
    /// never empty. With nothing to take back this is [`Self::quiet`].
    pub(crate) fn quiet_since(&mut self, since: Duration, kept: Duration, pts: Duration) {
        let taken = |b: &Seen| b.pts >= since && b.pts > kept;
        let mut from = pts;
        while self.boxes.len() > 1 && self.boxes.back().is_some_and(taken) {
            if let Some(gone) = self.boxes.pop_back() {
                from = gone.pts;
            }
        }
        let Some(newest) = self.boxes.back_mut() else {
            return;
        };
        // The tracker's own word for where the silence begins, where the
        // box before it is still there to say what was held.
        if since > newest.pts {
            from = from.min(since);
        }
        if from > newest.pts {
            newest.quiet_from = Some(newest.quiet_from.map_or(from, |was| was.min(from)));
        }
    }

    /// True when the tracker has been unsure of the subject since its
    /// newest box.
    pub(crate) fn is_quiet(&self) -> bool {
        self.boxes.back().is_some_and(|b| b.quiet_from.is_some())
    }

    /// Where the box was on the frame at `pts`, or `None` when that is
    /// after the newest box kept.
    pub(crate) fn at(&self, pts: Duration) -> Option<Rect> {
        let after = self.boxes.partition_point(|b| b.pts < pts);
        let b1 = self.boxes.get(after)?;
        let before = after.checked_sub(1).and_then(|i| self.boxes.get(i));
        let Some(b0) = before.filter(|_| b1.pts > pts) else {
            // The tracker reported on this very frame, or nothing older
            // is kept.
            return Some(b1.bbox);
        };
        let f = (pts - b0.pts).as_secs_f64() / (b1.pts - b0.pts).as_secs_f64();
        Some(between(&b0.bbox, &b1.bbox, f))
    }

    /// When the tracker was unsure of the subject on the frame at `pts`:
    /// the PTS and the box of the last frame before on which it held the
    /// subject (module docs, "Silence"). `None` when the frame has a box,
    /// when nobody was unsure on it, and for a frame before the oldest box
    /// kept.
    pub(crate) fn silent_at(&self, pts: Duration) -> Option<(Duration, Rect)> {
        let after = self.boxes.partition_point(|b| b.pts <= pts);
        let held = self.boxes.get(after.checked_sub(1)?)?;
        let quiet = held.quiet_from.is_some_and(|from| from <= pts);
        quiet.then_some((held.pts, held.bbox))
    }

    /// How many boxes are kept.
    #[cfg(test)]
    fn len(&self) -> usize {
        self.boxes.len()
    }
}

#[cfg(test)]
mod tests;
