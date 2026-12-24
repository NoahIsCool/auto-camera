//! The tracker's short memory of recent frames.
//!
//! # Why a tracker needs a memory
//!
//! The detector is slow. A box it returns describes the frame it looked at,
//! and when the answer arrives that frame is old: a quarter of a second for
//! one look of a small model on a GPU, most of a second for a tiled pass or
//! a larger model, and up to the engine's `discovery.max_result_age_s`
//! (three seconds) before the answer is dropped as stale. A subject is started
//! on that old frame, because that is the frame its box is true on, and
//! then has to be found on the newest one.
//!
//! Matching the two frames in one step asks a single search to bridge the
//! whole delay. Someone walking covers most of their own height in a
//! second; the search window is at most 24 pixels at the matching level,
//! where a body is 16 to 32 pixels tall. So one step finds a person who
//! stood still and loses one who walked on: the box stays where the person
//! was, with a confidence too low to count, the subject goes lost, and the
//! next pass starts it again on another frame that is old by the time it
//! arrives. A person crossing the stage is never followed until they stop.
//!
//! With the frames in between at hand, the same subject is walked forward
//! through them: each step is a fraction of the delay, inside the window,
//! and builds the velocity the next step predicts with. That is the
//! catch-up, see [`History::steps`] and the tracker's `update`.
//!
//! # What is kept
//!
//! Only level 0 of each frame, at the tracker's working resolution, one
//! byte a sample: 83 kB a frame at 384 x 216, 6 MB for 2.5 s at 30 frames a
//! second and never more than 11 MB. A pyramid is rebuilt from it when a
//! catch-up needs one, which
//! costs about `3 · w · h` operations and no conversion of the source
//! frame. The bytes round each sample to 1/255, the precision of the source
//! pixels; the error is far below what the match thresholds can see.
//!
//! # Invariants
//!
//! * Every kept frame is of one source, one connection epoch and one size,
//!   and sequence numbers and presentation times both rise strictly from
//!   the oldest to the newest. A frame of another source, epoch or size,
//!   or a newer frame whose time does not rise (a file that looped), starts
//!   the memory over, so the frames of a catch-up are one unbroken stretch
//!   of one picture.
//! * The oldest kept frame is at most the span older than the newest, and
//!   there are at most [`MAX_FRAMES`] frames. Frames that follow the newest
//!   by less than `span / MAX_FRAMES` are left out, so a faster source is
//!   remembered for the whole span at a lower rate instead of for a shorter
//!   time.
//! * The memory is independent of the subjects: it is filled while nothing
//!   is tracked, so the first subject on an empty stage has frames to catch
//!   up through.

use std::collections::VecDeque;
use std::time::Duration;

use ac_core::SourceId;

use crate::image::GrayImage;

/// Most frames kept, whatever the span and the frame rate.
pub(super) const MAX_FRAMES: usize = 128;

/// One remembered frame.
#[derive(Debug, Clone)]
struct Kept {
    /// The frame's sequence number.
    seq: u64,
    /// The frame's presentation time.
    pts: Duration,
    /// Level 0 luma, one byte a sample (`0` is black, `255` white), row-major.
    luma: Vec<u8>,
}

/// What places a frame in its source's stream: the connection epoch, the
/// sequence number and the presentation time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) struct FrameKey {
    /// Connection epoch of the source the frame was captured in.
    pub epoch: u64,
    /// The frame's sequence number.
    pub seq: u64,
    /// The frame's presentation time.
    pub pts: Duration,
}

/// One remembered frame of a catch-up.
#[derive(Debug, Clone, Copy)]
pub(super) struct Step<'a> {
    /// The frame's sequence number.
    pub seq: u64,
    /// The frame's presentation time.
    pub pts: Duration,
    /// Width of the frame, in working pixels.
    width: usize,
    /// Height of the frame, in working pixels.
    height: usize,
    /// The frame's luma bytes.
    luma: &'a [u8],
}

impl Step<'_> {
    /// The frame at the working resolution. Decoding is left to the caller
    /// so the frames of a catch-up can be decoded in parallel.
    pub fn image(&self) -> GrayImage {
        decode(self.width, self.height, self.luma)
    }
}

/// Recent frames of one source at the working resolution; see the
/// [module docs](self).
#[derive(Debug, Clone, Default)]
pub(super) struct History {
    /// Source the kept frames came from.
    source: Option<SourceId>,
    /// Connection epoch of the kept frames.
    epoch: u64,
    /// Width of every kept frame, in working pixels.
    width: usize,
    /// Height of every kept frame, in working pixels.
    height: usize,
    /// The frames, oldest first.
    frames: VecDeque<Kept>,
}

impl History {
    /// Number of frames kept.
    #[cfg(test)]
    pub fn len(&self) -> usize {
        self.frames.len()
    }

    /// Forgets every frame.
    pub fn clear(&mut self) {
        self.source = None;
        self.frames.clear();
    }

    /// True when [`History::record`] would keep the frame `at` of `source`
    /// under `span`: it is the first of its source, epoch or timeline, or
    /// follows the newest kept frame by at least `span / MAX_FRAMES`. Lets
    /// the caller skip converting a frame that would be left out.
    pub fn wants(&self, source: &SourceId, at: FrameKey, span: Duration) -> bool {
        if span.is_zero() {
            return false;
        }
        match self.frames.back() {
            Some(newest) if self.source.as_ref() == Some(source) && self.epoch == at.epoch => {
                at.seq > newest.seq
                    && (at.pts <= newest.pts || at.pts - newest.pts >= min_gap(span))
            }
            _ => true,
        }
    }

    /// Remembers `image` as the frame `at` of `source`, keeping at most
    /// `span` of frames. A zero span forgets everything; a frame not newer
    /// than the newest kept one, or too close after it, is left out; a
    /// frame that does not continue the kept ones (another source, epoch
    /// or size, or a time that does not rise) starts the memory over.
    pub fn record(&mut self, source: &SourceId, at: FrameKey, image: &GrayImage, span: Duration) {
        if span.is_zero() {
            self.clear();
            return;
        }
        let FrameKey { epoch, seq, pts } = at;
        let same = self.source.as_ref() == Some(source)
            && self.epoch == epoch
            && self.width == image.width
            && self.height == image.height;
        match self.frames.back() {
            Some(newest) if same => {
                if seq <= newest.seq {
                    return;
                }
                if pts <= newest.pts {
                    self.frames.clear();
                } else if pts - newest.pts < min_gap(span) {
                    return;
                }
            }
            _ => self.frames.clear(),
        }
        self.source = Some(source.clone());
        self.epoch = epoch;
        (self.width, self.height) = (image.width, image.height);
        let luma = image
            .data
            .iter()
            .map(|v| (v.clamp(0.0, 1.0) * 255.0).round() as u8)
            .collect();
        self.frames.push_back(Kept { seq, pts, luma });
        while self.frames.len() > MAX_FRAMES
            || self
                .frames
                .front()
                .is_some_and(|oldest| pts.saturating_sub(oldest.pts) > span)
        {
            self.frames.pop_front();
        }
    }

    /// The kept frame `seq` of `source`, if it is remembered with this time.
    pub fn image(&self, source: &SourceId, seq: u64, pts: Duration) -> Option<GrayImage> {
        if self.source.as_ref() != Some(source) {
            return None;
        }
        let i = self.frames.binary_search_by_key(&seq, |k| k.seq).ok()?;
        let kept = &self.frames[i];
        (kept.pts == pts).then(|| decode(self.width, self.height, &kept.luma))
    }

    /// Sequence number of the newest kept frame of `source` older than
    /// frame `before`, if there is one.
    pub fn newest_before(&self, source: &SourceId, before: u64) -> Option<u64> {
        if self.source.as_ref() != Some(source) {
            return None;
        }
        let end = self.frames.partition_point(|k| k.seq < before);
        end.checked_sub(1).map(|i| self.frames[i].seq)
    }

    /// The frames to walk a subject through from frame `after` at
    /// `after_pts` to frame `before`, both excluded: at most `most` of the
    /// kept frames between them, evenly spread and ending on the newest, so
    /// the last step onto `before` is a short one. Empty when `source` is
    /// not the remembered one, when nothing lies between, or when the kept
    /// frames are of an older timeline than `after_pts`.
    pub fn steps(
        &self,
        source: &SourceId,
        (after, after_pts): (u64, Duration),
        before: u64,
        most: usize,
    ) -> Vec<Step<'_>> {
        if self.source.as_ref() != Some(source) || most == 0 {
            return Vec::new();
        }
        let start = self.frames.partition_point(|k| k.seq <= after);
        let end = self.frames.partition_point(|k| k.seq < before);
        if end <= start || self.frames[start].pts <= after_pts {
            return Vec::new();
        }
        let between = end - start;
        let count = between.min(most);
        (1..=count)
            .map(|i| {
                let kept = &self.frames[start + i * between / count - 1];
                Step {
                    seq: kept.seq,
                    pts: kept.pts,
                    width: self.width,
                    height: self.height,
                    luma: &kept.luma,
                }
            })
            .collect()
    }
}

/// The image of `width x height` luma bytes.
fn decode(width: usize, height: usize, luma: &[u8]) -> GrayImage {
    GrayImage::new(
        width,
        height,
        luma.iter().map(|&b| f32::from(b) / 255.0).collect(),
    )
}

/// Shortest time between two kept frames under `span`.
fn min_gap(span: Duration) -> Duration {
    span / MAX_FRAMES as u32
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The test source.
    fn cam() -> SourceId {
        SourceId("cam".into())
    }

    /// A 4 x 2 image whose samples are all `value`.
    fn image(value: f32) -> GrayImage {
        GrayImage::new(4, 2, vec![value; 8])
    }

    /// Time of frame `seq` at 30 frames a second.
    fn at(seq: u64) -> Duration {
        Duration::from_micros(33_333 * seq)
    }

    /// Frame `seq` at `pts` of the first connection.
    fn key(seq: u64, pts: Duration) -> FrameKey {
        FrameKey { epoch: 0, seq, pts }
    }

    /// A history of frames `0..count` at 30 frames a second under `span`.
    fn filled(count: u64, span: Duration) -> History {
        let mut h = History::default();
        for seq in 0..count {
            h.record(&cam(), key(seq, at(seq)), &image(seq as f32 / 255.0), span);
        }
        h
    }

    /// Sequence numbers of the frames of a catch-up from `after` to `before`.
    fn seqs(h: &History, after: u64, before: u64, most: usize) -> Vec<u64> {
        h.steps(&cam(), (after, at(after)), before, most)
            .iter()
            .map(|s| s.seq)
            .collect()
    }

    const SPAN: Duration = Duration::from_millis(2500);

    #[test]
    fn frames_come_back_as_they_went_in_to_one_grey_level() {
        let mut h = History::default();
        let img = GrayImage::new(2, 2, vec![0.0, 0.2, 0.7004, 1.0]);
        h.record(&cam(), key(5, at(5)), &img, SPAN);
        let back = h.image(&cam(), 5, at(5)).unwrap();
        assert_eq!((back.width, back.height), (2, 2));
        for (a, b) in back.data.iter().zip(&img.data) {
            assert!((a - b).abs() <= 0.5 / 255.0 + 1e-6, "{a} vs {b}");
        }
        // Another number, time or source is not that frame.
        assert!(h.image(&cam(), 4, at(4)).is_none());
        assert!(h.image(&cam(), 5, at(6)).is_none());
        assert!(h.image(&SourceId("other".into()), 5, at(5)).is_none());
    }

    #[test]
    fn samples_outside_the_unit_range_are_clamped() {
        let mut h = History::default();
        let img = GrayImage::new(2, 1, vec![-0.5, 1.5]);
        h.record(&cam(), key(0, at(0)), &img, SPAN);
        assert_eq!(h.image(&cam(), 0, at(0)).unwrap().data, vec![0.0, 1.0]);
    }

    #[test]
    fn only_the_span_is_kept() {
        let h = filled(200, SPAN);
        // 2.5 s at 30 frames a second is 75 intervals: 76 frames.
        assert_eq!(h.len(), 76);
        assert!(h.image(&cam(), 199, at(199)).is_some());
        assert!(h.image(&cam(), 124, at(124)).is_some());
        assert!(h.image(&cam(), 123, at(123)).is_none());
    }

    #[test]
    fn a_fast_source_is_thinned_not_shortened() {
        let mut h = History::default();
        // 240 frames a second for three seconds.
        for seq in 0..720u64 {
            let pts = Duration::from_micros(4_167 * seq);
            h.record(&cam(), key(seq, pts), &image(0.5), SPAN);
        }
        assert!(h.len() <= MAX_FRAMES);
        let newest = Duration::from_micros(4_167 * 719);
        let oldest = h.frames.front().unwrap().pts;
        assert!(newest - oldest > SPAN - Duration::from_millis(100));
        // The caller is told which frames would be left out.
        let kept = h.frames.back().unwrap().pts;
        let soon = key(720, kept + Duration::from_millis(10));
        assert!(!h.wants(&cam(), soon, SPAN));
        let later = key(726, kept + Duration::from_millis(30));
        assert!(h.wants(&cam(), later, SPAN));
    }

    #[test]
    fn old_and_repeated_frames_are_left_out() {
        let mut h = filled(10, SPAN);
        h.record(&cam(), key(9, at(9)), &image(1.0), SPAN);
        h.record(&cam(), key(3, at(3)), &image(1.0), SPAN);
        assert_eq!(h.len(), 10);
        assert!(!h.wants(&cam(), key(9, at(9)), SPAN));
        assert!(!h.wants(&cam(), key(3, at(30)), SPAN));
        // The kept frame 9 is still the first one.
        let nine = h.image(&cam(), 9, at(9)).unwrap();
        assert!((nine.data[0] - 9.0 / 255.0).abs() < 1e-6);
    }

    #[test]
    fn another_source_size_or_timeline_starts_over() {
        let mut h = filled(10, SPAN);
        h.record(
            &SourceId("other".into()),
            key(10, at(10)),
            &image(0.5),
            SPAN,
        );
        assert_eq!(h.len(), 1);
        assert!(h.image(&cam(), 9, at(9)).is_none());

        let mut h = filled(10, SPAN);
        let small = GrayImage::new(2, 2, vec![0.5; 4]);
        h.record(&cam(), key(10, at(10)), &small, SPAN);
        assert_eq!(h.len(), 1);
        assert_eq!(h.image(&cam(), 10, at(10)).unwrap().width, 2);

        // The camera was plugged in again: the next frame is of a new
        // connection, though its number and time go on.
        let mut h = filled(10, SPAN);
        let reconnected = FrameKey {
            epoch: 1,
            ..key(10, at(10))
        };
        assert!(h.wants(&cam(), reconnected, SPAN));
        h.record(&cam(), reconnected, &image(0.5), SPAN);
        assert_eq!(h.len(), 1);
        assert!(seqs(&h, 5, 11, 12) == [10]);

        // A newer frame whose time went back: the file looped.
        let mut h = filled(10, SPAN);
        assert!(h.wants(&cam(), key(10, at(1)), SPAN));
        h.record(&cam(), key(10, at(1)), &image(0.5), SPAN);
        assert_eq!(h.len(), 1);
        assert_eq!(seqs(&h, 2, 11, 12), Vec::<u64>::new());
    }

    #[test]
    fn a_zero_span_keeps_nothing() {
        let mut h = filled(10, SPAN);
        assert!(!h.wants(&cam(), key(10, at(10)), Duration::ZERO));
        h.record(&cam(), key(10, at(10)), &image(0.5), Duration::ZERO);
        assert_eq!(h.len(), 0);
        assert!(seqs(&h, 0, 10, 12).is_empty());
    }

    #[test]
    fn steps_are_evenly_spread_and_end_on_the_newest_frame_between() {
        let h = filled(40, SPAN);
        // Every frame between when there are few.
        assert_eq!(seqs(&h, 30, 35, 12), [31, 32, 33, 34]);
        // Thirty frames between 0 and 31, twelve steps.
        let steps = seqs(&h, 0, 31, 12);
        assert_eq!(steps.len(), 12);
        assert_eq!(steps.last(), Some(&30));
        assert!(steps.windows(2).all(|w| w[1] > w[0] && w[1] - w[0] <= 3));
        assert!(steps[0] <= 3);
        // The images are the frames named.
        let step = &h.steps(&cam(), (0, at(0)), 31, 12)[11];
        assert_eq!(step.pts, at(30));
        assert!((step.image().data[0] - 30.0 / 255.0).abs() < 1e-6);
    }

    #[test]
    fn nothing_between_means_no_steps() {
        let h = filled(40, SPAN);
        assert!(seqs(&h, 39, 40, 12).is_empty());
        assert!(seqs(&h, 39, 39, 12).is_empty());
        assert!(seqs(&h, 50, 60, 12).is_empty());
        assert!(seqs(&h, 0, 31, 0).is_empty());
        let other = SourceId("other".into());
        assert!(h.steps(&other, (0, at(0)), 31, 12).is_empty());
        assert_eq!(h.newest_before(&cam(), 40), Some(39));
        assert_eq!(h.newest_before(&cam(), 39), Some(38));
        assert_eq!(h.newest_before(&cam(), 0), None);
        assert_eq!(h.newest_before(&other, 40), None);
    }

    #[test]
    fn a_start_older_than_the_memory_steps_through_all_of_it() {
        let h = filled(200, SPAN);
        // Frame 100 was forgotten; the frames kept after it still help.
        let steps = seqs(&h, 100, 200, 12);
        assert_eq!(steps.len(), 12);
        assert!(steps[0] >= 124);
        assert_eq!(steps.last(), Some(&199));
    }

    #[test]
    fn a_start_on_a_newer_timeline_than_the_memory_takes_no_steps() {
        let h = filled(40, SPAN);
        // A subject started at a time later than the kept frames after its
        // number: those frames are not its past.
        assert!(h.steps(&cam(), (10, at(100)), 40, 12).is_empty());
    }
}
