//! Tests for old news ([`super::track`]): a place that fitted the
//! template as well while the subject was known to be somewhere else is
//! not the subject. First the judging of a window's peaks on score maps
//! written by hand, then the tracker on scenes with a look-alike: a second
//! square with the subject's texture.

use std::collections::HashMap;

use super::*;
use crate::ncc::{Peak, ScoreMap};

/// Half the side of the hand-written score maps.
const RADIUS: usize = 8;
/// The ambiguity margin the hand-written maps are judged with.
const MARGIN: f32 = 0.05;

/// A score map with `peaks`, given as offsets and scores, and no other:
/// the rest rises a little towards the right edge, so that no place in
/// it is a local maximum.
fn map_of(peaks: &[((isize, isize), f32)]) -> ScoreMap {
    let side = 2 * RADIUS + 1;
    let mut scores: Vec<f32> = (0..side * side)
        .map(|i| -0.2 + 0.01 * (i % side) as f32)
        .collect();
    for &((dx, dy), score) in peaks {
        let at = |d: isize| (d + RADIUS as isize) as usize;
        scores[at(dy) * side + at(dx)] = score;
    }
    ScoreMap::from_scores(RADIUS, scores)
}

/// Judges `peaks`, each an offset, a score and what its place is, and
/// returns the offset of the subject's peak and whether it is uncertain.
fn judge(peaks: &[((isize, isize), f32, Place)]) -> ((isize, isize), bool) {
    let plain: Vec<_> = peaks.iter().map(|&(at, score, _)| (at, score)).collect();
    let places: HashMap<_, _> = peaks.iter().map(|&(at, _, place)| (at, place)).collect();
    let place = |peak: Peak| places[&(peak.dx, peak.dy)];
    let (peak, uncertain) = contend(&map_of(&plain), 1, MARGIN, place).unwrap();
    ((peak.dx, peak.dy), uncertain)
}

/// Three places of a hand-written map, far apart.
const A: (isize, isize) = (-4, -4);
/// The second place.
const B: (isize, isize) = (4, -4);
/// The third place.
const C: (isize, isize) = (0, 4);

#[test]
fn with_every_place_fresh_the_best_wins_unless_another_is_as_good() {
    use Place::Fresh;
    assert_eq!(judge(&[(A, 0.9, Fresh)]), (A, false));
    assert_eq!(judge(&[(A, 0.9, Fresh), (B, 0.8, Fresh)]), (A, false));
    assert_eq!(judge(&[(A, 0.9, Fresh), (B, 0.86, Fresh)]), (A, true));
    // The margin is exclusive: a peak exactly that much weaker is no
    // rival (in numbers that binary fractions hold exactly).
    let exact = map_of(&[(A, 0.5), (B, 0.25)]);
    let (peak, uncertain) = contend(&exact, 1, 0.25, |_| Fresh).unwrap();
    assert_eq!(((peak.dx, peak.dy), uncertain), (A, false));
    let empty = ScoreMap::from_scores(0, vec![f32::NEG_INFINITY]);
    assert!(contend(&empty, 1, MARGIN, |_| Fresh).is_none());
}

#[test]
fn the_known_place_is_believed_whatever_old_news_scores() {
    use Place::{Known, OldNews};
    // A look-alike that fits better than the subject does by now.
    assert_eq!(judge(&[(A, 0.95, OldNews), (B, 0.56, Known)]), (B, false));
    // And look-alikes that fit as well, above and below.
    let level = [(A, 0.82, OldNews), (B, 0.8, Known), (C, 0.78, OldNews)];
    assert_eq!(judge(&level), (B, false));
}

#[test]
fn a_fresh_fit_beside_the_known_place_makes_it_uncertain() {
    use Place::{Fresh, Known, OldNews};
    assert_eq!(judge(&[(A, 0.8, Known), (B, 0.78, Fresh)]), (A, true));
    // Also past old news that lies between the two.
    let between = [(A, 0.8, Known), (B, 0.79, OldNews), (C, 0.78, Fresh)];
    assert_eq!(judge(&between), (A, true));
    // And when the fresh fit is the better one.
    assert_eq!(judge(&[(A, 0.8, Fresh), (B, 0.78, Known)]), (A, true));
    // Two fits at the known place are two answers too.
    assert_eq!(judge(&[(A, 0.8, Known), (B, 0.78, Known)]), (A, true));
}

#[test]
fn a_move_has_to_beat_the_old_news() {
    use Place::{Fresh, OldNews};
    // Old news fits better: the fresh fit is the subject's, uncertain.
    assert_eq!(judge(&[(A, 0.9, OldNews), (B, 0.6, Fresh)]), (B, true));
    // Old news fits as well.
    assert_eq!(judge(&[(A, 0.9, Fresh), (B, 0.88, OldNews)]), (A, true));
    // Old news that fits clearly worse says nothing against the move.
    assert_eq!(judge(&[(A, 0.9, Fresh), (B, 0.6, OldNews)]), (A, false));
}

#[test]
fn when_everything_is_old_news_nothing_is_believed() {
    use Place::OldNews;
    assert_eq!(judge(&[(A, 0.9, OldNews)]), (A, true));
    assert_eq!(judge(&[(A, 0.7, OldNews), (B, 0.9, OldNews)]), (B, true));
}

#[test]
fn a_window_full_of_look_alikes_is_given_up() {
    use Place::{Known, OldNews};
    // Eight peaks are judged. Seven look-alikes and the subject: the
    // judging is cut short on the subject, which may have a rival below.
    let spots = [
        (-6, -6),
        (-2, -6),
        (2, -6),
        (6, -6),
        (-6, 0),
        (-2, 0),
        (2, 0),
    ];
    let mut peaks: Vec<_> = spots.iter().map(|&at| (at, 0.9, OldNews)).collect();
    peaks.push(((6, 0), 0.8, Known));
    assert_eq!(judge(&peaks), ((6, 0), true));
    // With one look-alike fewer the subject's peak is judged to the end.
    assert_eq!(judge(&peaks[1..]), ((6, 0), false));
    // Eight look-alikes: the subject's peak is never reached, and the
    // answer is the strongest of them.
    peaks.insert(0, ((-6, 6), 0.95, OldNews));
    assert_eq!(judge(&peaks), ((-6, 6), true));
}

/// A window wide enough to hold a square beside the subject's.
fn wide() -> TemplateTrackerConfig {
    TemplateTrackerConfig {
        search_fraction: 1.5,
        max_search_radius: 48,
        ..TemplateTrackerConfig::default()
    }
}

/// The subject's square at `cx`.
fn subject(cx: f64) -> Square {
    square(cx, 180.0, 48.0)
}

/// The look-alike: the subject's texture, standing still to its right.
fn look_alike() -> Square {
    subject(380.0)
}

/// A frame of the noise background with `squares`, the last one in front.
fn scene(seq: u64, squares: &[Square]) -> VideoFrame {
    render(seq, Background::Noise, squares)
}

/// A tracker with the [`wide`] window and subject 1 started on frame 0 of
/// `squares`, on the square `on`.
fn started_on(squares: &[Square], on: Square) -> TemplateTracker {
    let mut tracker = TemplateTracker::new(wide()).unwrap();
    tracker
        .start(&scene(0, squares), SubjectId(1), on.rect())
        .unwrap();
    tracker
}

/// Whether `o` is a trusted report of a subject at `s`.
fn holds(o: &TrackObservation, s: Square) -> bool {
    o.confidence > 0.8 && dist(o.bbox.center(), s.center()) < 0.006
}

#[test]
fn a_look_alike_that_was_there_all_along_is_no_rival() {
    let s = subject(320.0);
    let mut tracker = started_on(&[look_alike(), s], s);
    for seq in 1..6 {
        let o = tracker.update(&scene(seq, &[look_alike(), s]))[0];
        assert!(holds(&o, s), "frame {seq}: {o:?}");
    }
}

#[test]
fn a_look_alike_that_comes_into_view_slowly_is_no_rival() {
    // The square to the right turns into the subject's look-alike over
    // forty frames. Its fit rises by less than the margin from one frame
    // to the next, and each frame the subject is believed on is the
    // frame it is known on: by the time the look-alike fits as well as
    // the subject, it did so a frame ago.
    let s = subject(320.0);
    let turning = |seq: u64| Square {
        fade: (1.0 - 0.025 * seq as f64).max(0.0),
        ..look_alike()
    };
    let mut tracker = started_on(&[turning(0), s], s);
    for seq in 1..=45 {
        let o = tracker.update(&scene(seq, &[turning(seq), s]))[0];
        assert!(holds(&o, s), "frame {seq}: {o:?}");
    }
}

#[test]
fn a_look_alike_that_fits_better_than_it_did_is_fresh() {
    let s = subject(320.0);
    // Old news is a fit that was as good before, within the margin. The
    // square to the right was a little off the subject's look when the
    // subject was last known, and is its look-alike now.
    for (fade, rival) in [(0.15, false), (0.29, true)] {
        let before = Square {
            fade,
            ..look_alike()
        };
        let mut tracker = started_on(&[before, s], s);
        let o = tracker.update(&scene(1, &[look_alike(), s]))[0];
        assert_eq!(o.confidence <= 0.3, rival, "{fade}: {o:?}");
        assert_eq!(holds(&o, s), !rival, "{fade}: {o:?}");
    }
}

#[test]
fn a_look_alike_that_arrives_is_a_rival_until_the_subject_is_started_again() {
    let s = subject(320.0);
    let mut tracker = started_on(&[s], s);
    for seq in 1..4 {
        let o = tracker.update(&scene(seq, &[look_alike(), s]))[0];
        assert!(o.confidence <= 0.3, "frame {seq}: {o:?}");
        assert!(
            dist(o.bbox.center(), s.center()) < 0.01,
            "box must not jump"
        );
    }
    // Whoever started the subject starts it again, on a frame that shows
    // both: from there the look-alike is old news.
    let both = [look_alike(), s];
    tracker
        .start(&scene(4, &both), SubjectId(1), s.rect())
        .unwrap();
    let o = tracker.update(&scene(5, &both))[0];
    assert!(holds(&o, s), "{o:?}");
}

#[test]
fn a_subject_that_no_longer_looks_itself_is_not_left_for_its_look_alike() {
    let s = subject(320.0);
    let mut tracker = started_on(&[look_alike(), s], s);
    let faded = Square { fade: 0.5, ..s };
    for seq in 1..8 {
        let o = tracker.update(&scene(seq, &[look_alike(), faded]))[0];
        // A fit the tracker accepts and does not learn from, far below
        // the look-alike's.
        assert!(
            o.confidence >= 0.5 && o.confidence < 0.8,
            "frame {seq}: {o:?}"
        );
        assert!(
            dist(o.bbox.center(), s.center()) < 0.006,
            "frame {seq}: {o:?}"
        );
    }
}

#[test]
fn a_subject_that_leaves_is_not_found_at_its_look_alike() {
    let s = subject(320.0);
    let mut tracker = started_on(&[look_alike(), s], s);
    tracker.update(&scene(1, &[look_alike(), s]));
    for seq in 2..8 {
        let o = tracker.update(&scene(seq, &[look_alike()]))[0];
        assert!(o.confidence < 0.5, "frame {seq}: {o:?}");
        assert!(
            dist(o.bbox.center(), s.center()) < 0.01,
            "frame {seq}: {o:?}"
        );
    }
}

#[test]
fn a_subject_that_walks_past_its_look_alike_is_followed() {
    // From the left of the look-alike, across it in front, and on.
    let walker = |seq: u64| subject(300.0 + 2.0 * seq as f64);
    let mut tracker = started_on(&[look_alike(), walker(0)], walker(0));
    for seq in 1..=80 {
        let o = tracker.update(&scene(seq, &[look_alike(), walker(seq)]))[0];
        assert!(holds(&o, walker(seq)), "frame {seq}: {o:?}");
    }
}

#[test]
fn a_subject_hidden_by_its_look_alike_is_not_reported_from_it() {
    // The same walk behind the look-alike: while the subject is hidden
    // nothing in the window may be the subject, and a trusted report is
    // one from where the subject is.
    let walker = |seq: u64| subject(300.0 + 2.0 * seq as f64);
    let mut tracker = started_on(&[walker(0), look_alike()], walker(0));
    let mut trusted = 0;
    for seq in 1..=80 {
        let o = tracker.update(&scene(seq, &[walker(seq), look_alike()]))[0];
        if o.confidence >= 0.5 {
            let off = dist(o.bbox.center(), walker(seq).center());
            assert!(off < 0.02, "frame {seq}: {o:?}, {off} from the subject");
            trusted += 1;
        }
    }
    assert!(trusted >= 20, "followed up to the look-alike: {trusted}");
}

#[test]
fn the_known_place_reaches_as_far_as_one_peak_does() {
    // Two fits closer than half the box's side are one peak, and a fit
    // that close to where the subject was is the subject: it is believed
    // beside its look-alike. A fit further off is a move.
    let s = subject(320.0);
    for (shift, known) in [(16.0, true), (30.0, false)] {
        let moved = subject(320.0 - shift);
        let mut tracker = started_on(&[look_alike(), s], s);
        let o = tracker.update(&scene(1, &[look_alike(), moved]))[0];
        assert_eq!(holds(&o, moved), known, "{shift}: {o:?}");
        assert_eq!(o.confidence <= 0.3, !known, "{shift}: {o:?}");
    }
}

#[test]
fn a_frame_of_another_size_says_nothing() {
    // The picture gets narrower between the frame the subject is known
    // on and the next: the same pixels, cut off on the right. Placements
    // of the two frames are not the same places then, and the frame
    // before is not asked: the look-alike is a rival, as it is without a
    // memory.
    let at = |cx: f64| square(cx, 90.0, 29.0);
    let (s, twin) = (at(100.0), at(136.0));
    let frame = |seq: u64, width: u32| {
        let source = SourceId("cam".into());
        render_sized(source, seq, (width, 180), Background::Noise, &[twin, s])
    };
    let on = |width: f64| Rect::new(85.5 / width, 75.5 / 180.0, 29.0 / width, 29.0 / 180.0);
    for (narrower, rival) in [(340, false), (320, true)] {
        let mut tracker = TemplateTracker::new(wide()).unwrap();
        tracker
            .start(&frame(0, 340), SubjectId(1), on(340.0))
            .unwrap();
        let o = tracker.update(&frame(1, narrower))[0];
        assert_eq!(o.confidence <= 0.3, rival, "{narrower}: {o:?}");
        assert_eq!(o.confidence > 0.8, !rival, "{narrower}: {o:?}");
    }
}

#[test]
fn a_move_across_skipped_frames_is_judged_as_before() {
    let s = subject(320.0);
    let moved = subject(280.0);
    // With the look-alike in view the move is one of two answers.
    let mut tracker = started_on(&[look_alike(), s], s);
    let o = tracker.update(&scene(1, &[look_alike(), moved]))[0];
    assert!(o.confidence <= 0.3, "{o:?}");
    assert!(
        dist(o.bbox.center(), s.center()) < 0.01,
        "box must not jump"
    );
    // Without it the move is followed.
    let mut tracker = started_on(&[s], s);
    let o = tracker.update(&scene(1, &[moved]))[0];
    assert!(holds(&o, moved), "{o:?}");
}

#[test]
fn a_catch_up_is_not_stopped_by_a_look_alike() {
    let s = subject(320.0);
    let both = [look_alike(), s];
    let mut tracker = TemplateTracker::new(wide()).unwrap();
    for seq in 0..=30 {
        assert!(tracker.update(&scene(seq, &both)).is_empty());
    }
    // The detector's answer about frame 0 arrives a second later.
    tracker
        .start(&scene(0, &both), SubjectId(1), s.rect())
        .unwrap();
    let o = tracker.update(&scene(31, &both))[0];
    assert!(holds(&o, s), "{o:?}");
    assert!(tracker.catch_up_steps() > 0);
}
