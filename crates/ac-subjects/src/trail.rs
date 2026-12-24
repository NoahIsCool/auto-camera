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
//! # Invariants
//!
//! * A trail is never empty, and its PTS ascend strictly. A box for the
//!   newest PTS again replaces the one kept; a box for an older PTS is
//!   ignored, because the past is not rewritten.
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

/// The boxes a subject had lately, each with the PTS of the frame it was
/// observed on; see the module docs.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Trail {
    /// `(pts, box)` in strictly ascending PTS order; never empty.
    boxes: VecDeque<(Duration, Rect)>,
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
        Self {
            boxes: VecDeque::from([(pts, bbox)]),
        }
    }

    /// Remembers that the box was `bbox` on the frame at `pts`, and
    /// forgets what is older than the span or more than the bound.
    pub(crate) fn push(&mut self, pts: Duration, bbox: Rect) {
        match self.boxes.back_mut() {
            Some(newest) if pts < newest.0 => return,
            Some(newest) if pts == newest.0 => newest.1 = bbox,
            _ => self.boxes.push_back((pts, bbox)),
        }
        let start = pts.saturating_sub(SPAN);
        while self.boxes.len() > 1 && self.boxes[1].0 <= start {
            self.boxes.pop_front();
        }
        while self.boxes.len() > MAX_BOXES {
            self.boxes.pop_front();
        }
    }

    /// Where the box was on the frame at `pts`, or `None` when that is
    /// after the newest box kept.
    pub(crate) fn at(&self, pts: Duration) -> Option<Rect> {
        let after = self.boxes.partition_point(|&(at, _)| at < pts);
        let &(t1, b1) = self.boxes.get(after)?;
        let before = after.checked_sub(1).and_then(|i| self.boxes.get(i));
        let Some(&(t0, b0)) = before.filter(|_| t1 > pts) else {
            // The tracker reported on this very frame, or nothing older
            // is kept.
            return Some(b1);
        };
        let f = (pts - t0).as_secs_f64() / (t1 - t0).as_secs_f64();
        Some(between(&b0, &b1, f))
    }

    /// How many boxes are kept.
    #[cfg(test)]
    fn len(&self) -> usize {
        self.boxes.len()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `s` seconds of media time.
    fn at(s: f64) -> Duration {
        Duration::from_secs_f64(s)
    }

    /// A box 0.1 wide and 0.2 high whose left edge is at `x`.
    fn boxed(x: f64) -> Rect {
        Rect::new(x, 0.4, 0.1, 0.2)
    }

    /// Someone who walks right at 0.1 a second for a second, a frame every
    /// tenth of it, and then stands.
    fn walked_and_stood() -> Trail {
        let mut trail = Trail::starting(Duration::ZERO, boxed(0.1));
        for n in 1..=20u32 {
            let s = f64::from(n) / 10.0;
            trail.push(at(s), boxed(0.1 + 0.1 * s.min(1.0)));
        }
        trail
    }

    #[test]
    fn a_frame_the_tracker_reported_on_gives_its_box() {
        let trail = walked_and_stood();
        assert_eq!(trail.at(at(0.5)), Some(boxed(0.1 + 0.1 * 0.5)));
        assert_eq!(trail.at(at(2.0)), Some(boxed(0.2)));
        assert_eq!(trail.at(Duration::ZERO), Some(boxed(0.1)));
    }

    #[test]
    fn a_frame_between_two_reports_lies_on_the_line_between_them() {
        let mut trail = Trail::starting(at(1.0), Rect::new(0.1, 0.4, 0.1, 0.2));
        trail.push(at(2.0), Rect::new(0.3, 0.5, 0.2, 0.4));
        let mid = trail.at(at(1.25)).unwrap();
        for (got, want) in [(mid.x, 0.15), (mid.y, 0.425), (mid.w, 0.125), (mid.h, 0.25)] {
            assert!((got - want).abs() < 1e-9, "{mid:?}");
        }
    }

    /// The case the guess got wrong: they stopped, and the answer is about
    /// a frame on which they still walked.
    #[test]
    fn whoever_stopped_since_the_frame_is_where_they_were_on_it() {
        let trail = walked_and_stood();
        let was = trail.at(at(0.75)).unwrap();
        assert!((was.x - 0.175).abs() < 1e-9, "{was:?}");
    }

    #[test]
    fn nothing_is_known_after_the_newest_box_and_the_oldest_stands_for_before() {
        let mut trail = Trail::starting(at(1.0), boxed(0.1));
        trail.push(at(2.0), boxed(0.3));
        assert_eq!(trail.at(at(2.001)), None);
        assert_eq!(trail.at(at(0.5)), Some(boxed(0.1)));
        assert_eq!(trail.at(Duration::ZERO), Some(boxed(0.1)));
    }

    #[test]
    fn the_newest_frame_again_replaces_its_box_and_an_older_one_is_ignored() {
        let mut trail = Trail::starting(at(1.0), boxed(0.1));
        trail.push(at(2.0), boxed(0.3));
        trail.push(at(2.0), boxed(0.5));
        assert_eq!((trail.len(), trail.at(at(2.0))), (2, Some(boxed(0.5))));
        trail.push(at(1.5), boxed(0.9));
        assert_eq!(trail.len(), 2);
        let mid = trail.at(at(1.5)).unwrap();
        assert!((mid.x - 0.3).abs() < 1e-9, "{mid:?}");
    }

    #[test]
    fn boxes_older_than_the_span_are_forgotten_but_for_one() {
        let mut trail = Trail::starting(Duration::ZERO, boxed(0.0));
        for n in 1..=100u32 {
            trail.push(at(f64::from(n) / 10.0), boxed(f64::from(n) / 1000.0));
        }
        // Ten seconds went by at ten frames a second: the span from 6.0 s
        // on is kept whole, 41 boxes with the one at its start.
        assert_eq!(trail.len(), 41);
        assert_eq!(trail.at(at(6.0)), Some(boxed(0.06)));
        // Before the span the oldest box kept stands for all that was.
        assert_eq!(trail.at(at(3.0)), Some(boxed(0.06)));
        let inside = trail.at(at(6.05)).unwrap();
        assert!((inside.x - 0.0605).abs() < 1e-9, "{inside:?}");
        // A span that starts between two boxes keeps the one before its
        // start: the time in between still lies between two boxes.
        trail.push(at(10.05), boxed(0.1));
        assert_eq!(trail.len(), 42);
        let inside = trail.at(at(6.05)).unwrap();
        assert!((inside.x - 0.0605).abs() < 1e-9, "{inside:?}");
    }

    #[test]
    fn the_number_of_boxes_is_bounded_at_any_frame_rate() {
        let mut trail = Trail::starting(Duration::ZERO, boxed(0.0));
        for n in 1..=2000u64 {
            trail.push(Duration::from_millis(n), boxed(0.0));
        }
        assert_eq!(trail.len(), MAX_BOXES);
        assert_eq!(trail.at(Duration::from_millis(2000)), Some(boxed(0.0)));
        assert_eq!(trail.at(Duration::from_millis(2001)), None);
    }

    #[test]
    fn a_trail_of_one_box_answers_with_it_up_to_its_frame() {
        let trail = Trail::starting(at(1.0), boxed(0.1));
        assert_eq!(trail.at(at(1.0)), Some(boxed(0.1)));
        assert_eq!(trail.at(at(0.2)), Some(boxed(0.1)));
        assert_eq!(trail.at(at(1.5)), None);
    }
}
