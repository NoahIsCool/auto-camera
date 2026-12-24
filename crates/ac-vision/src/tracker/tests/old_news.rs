//! Tests for old news ([`place`](super::super::place)): a place that shows
//! what it showed, or fitted the template as well, while the subject was
//! known to be somewhere else is not the subject. First the judging of a
//! window's peaks on score maps written by hand, then the tracker on scenes
//! with a look-alike: a second square with the subject's texture. The
//! subject that stands where it stood is in [`super::still_there`].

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
pub(super) fn wide() -> TemplateTrackerConfig {
    TemplateTrackerConfig {
        search_fraction: 1.5,
        max_search_radius: 48,
        ..TemplateTrackerConfig::default()
    }
}

/// The subject's square at `cx`.
pub(super) fn subject(cx: f64) -> Square {
    square(cx, 180.0, 48.0)
}

/// The look-alike: the subject's texture, standing still to its right.
pub(super) fn look_alike() -> Square {
    subject(380.0)
}

/// A frame of the noise background with `squares`, the last one in front.
pub(super) fn scene(seq: u64, squares: &[Square]) -> VideoFrame {
    render(seq, Background::Noise, squares)
}

/// A tracker with the [`wide`] window and subject 1 started on frame 0 of
/// `squares`, on the square `on`.
pub(super) fn started_on(squares: &[Square], on: Square) -> TemplateTracker {
    let mut tracker = TemplateTracker::new(wide()).unwrap();
    tracker
        .start(&scene(0, squares), SubjectId(1), on.rect())
        .unwrap();
    tracker
}

/// Whether `o` is a trusted report of a subject at `s`.
pub(super) fn holds(o: &TrackObservation, s: Square) -> bool {
    o.confidence > 0.8 && dist(o.bbox.center(), s.center()) < 0.006
}

#[test]
fn a_look_alike_that_was_there_all_along_is_no_rival() {
    // The subject steps aside on every other frame, so that it is found
    // by its fit there and not by standing where it stood.
    let s = subject(320.0);
    let at = |seq: u64| subject(if seq % 2 == 1 { 330.0 } else { 320.0 });
    let mut tracker = started_on(&[look_alike(), s], s);
    for seq in 1..6 {
        let o = tracker.update(&scene(seq, &[look_alike(), at(seq)]))[0];
        assert!(holds(&o, at(seq)), "frame {seq}: {o:?}");
    }
}

#[test]
fn a_place_is_old_news_while_it_shows_what_it_showed() {
    // The square to the right was off the subject's look on the frame the
    // subject was started on, and is its look-alike now. The subject has
    // stepped aside, so it is not simply still there. A place is old news
    // while it shows the picture it showed then, also where the template
    // fits it better than it did by more than the margin (the middle
    // case). A square that has changed more than that came into view, and
    // is a rival.
    let (s, moved) = (subject(320.0), subject(330.0));
    for (fade, rival) in [(0.15, false), (0.29, false), (0.4, true)] {
        let before = Square {
            fade,
            ..look_alike()
        };
        let mut tracker = started_on(&[before, s], s);
        let o = tracker.update(&scene(1, &[look_alike(), moved]))[0];
        assert_eq!(o.confidence <= 0.3, rival, "{fade}: {o:?}");
        assert_eq!(holds(&o, moved), !rival, "{fade}: {o:?}");
    }
}

#[test]
fn what_fitted_as_well_before_is_old_news_though_it_looks_different() {
    // The look-alike was there on the frame the subject was started on.
    // Now it and the subject both look a little different, alike still:
    // its place no longer shows the same picture, but the template fitted
    // it better then than it does now. The subject, a step aside at its
    // known place, is believed.
    let s = subject(320.0);
    let changed = |q: Square| Square { fade: 0.4, ..q };
    let moved = changed(subject(330.0));
    let mut tracker = started_on(&[look_alike(), s], s);
    let o = tracker.update(&scene(1, &[changed(look_alike()), moved]))[0];
    assert!(o.confidence >= 0.5, "{o:?}");
    assert!(dist(o.bbox.center(), moved.center()) < 0.006, "{o:?}");
}

#[test]
fn as_well_as_before_is_within_the_margin() {
    // The look-alike has changed its look, and the template fits it
    // better than on the frame the subject was started on. With a margin
    // of 0.1, a fit that was lower then by less than the margin is as
    // good as before, and old news; one that was lower by more is not,
    // and the look-alike is a rival. The second was lower by less than
    // twice the margin.
    let (s, moved) = (subject(320.0), subject(330.0));
    let now = Square {
        fade: -0.3,
        ..look_alike()
    };
    for (before, rival) in [(0.3, false), (0.36, true)] {
        let then = Square {
            fade: before,
            ..look_alike()
        };
        let config = TemplateTrackerConfig {
            ambiguity_margin: 0.1,
            ..wide()
        };
        let mut tracker = TemplateTracker::new(config).unwrap();
        tracker
            .start(&scene(0, &[then, s]), SubjectId(1), s.rect())
            .unwrap();
        let o = tracker.update(&scene(1, &[now, moved]))[0];
        assert_eq!(o.confidence <= 0.3, rival, "{before}: {o:?}");
        assert_eq!(holds(&o, moved), !rival, "{before}: {o:?}");
    }
}

#[test]
fn what_the_start_frame_knows_stays_old_news_though_it_was_hidden() {
    // The look-alike was there when the subject was started. Then
    // something else covers it, for long enough that the remembered frame
    // shows the cover; and it shows again as the subject steps aside. The
    // frame the subject was started on still knows it.
    let (s, moved) = (subject(320.0), subject(330.0));
    let cover = Square {
        seed: 99,
        ..look_alike()
    };
    let config = TemplateTrackerConfig {
        settle_s: 0.2,
        ..wide()
    };
    let mut tracker = TemplateTracker::new(config).unwrap();
    tracker
        .start(&scene(0, &[look_alike(), s]), SubjectId(1), s.rect())
        .unwrap();
    for seq in 1..15 {
        let o = tracker.update(&scene(seq, &[cover, s]))[0];
        assert!(holds(&o, s), "frame {seq}: {o:?}");
    }
    let o = tracker.update(&scene(15, &[look_alike(), moved]))[0];
    assert!(holds(&o, moved), "{o:?}");
}

#[test]
fn a_look_alike_that_arrives_is_a_rival_until_the_subject_is_started_again() {
    let (s, moved) = (subject(320.0), subject(330.0));
    let mut tracker = started_on(&[s], s);
    // The subject steps aside as its look-alike comes into view: no frame
    // it remembers has seen the look-alike.
    for seq in 1..4 {
        let o = tracker.update(&scene(seq, &[look_alike(), moved]))[0];
        assert!(o.confidence <= 0.3, "frame {seq}: {o:?}");
        assert!(
            dist(o.bbox.center(), s.center()) < 0.01,
            "box must not jump"
        );
    }
    // Whoever started the subject starts it again, on a frame that shows
    // both: from there the look-alike is old news, wherever the subject
    // steps.
    let both = [look_alike(), moved];
    tracker
        .start(&scene(4, &both), SubjectId(1), moved.rect())
        .unwrap();
    let o = tracker.update(&scene(5, &[look_alike(), s]))[0];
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
    // From the left of the look-alike, across it in front, and on. On the
    // one frame on which the subject covers its look-alike exactly, the
    // place shows what it showed while the subject was elsewhere, and
    // cannot be told from scenery: that frame is uncertain, and the box
    // goes on at the subject's speed.
    let walker = |seq: u64| subject(300.0 + 4.0 * seq as f64);
    let mut tracker = started_on(&[look_alike(), walker(0)], walker(0));
    for seq in 1..=40 {
        let o = tracker.update(&scene(seq, &[look_alike(), walker(seq)]))[0];
        let off = dist(o.bbox.center(), walker(seq).center());
        assert!(off < 0.006, "frame {seq}: {o:?}, {off} from the subject");
        assert_eq!(o.confidence > 0.8, seq != 20, "frame {seq}: {o:?}");
    }
}

#[test]
fn a_subject_is_known_where_it_was_last_found_and_not_where_the_box_coasted() {
    // The subject runs, is hidden for three frames, and shows again where
    // it was last found. The box has coasted on by more than half its
    // width, and a look-alike that was there all along fits as well: the
    // subject is believed, because the place is its known one.
    let s = |seq: u64| subject(224.0 + 12.0 * seq.min(8) as f64);
    let twin = subject(400.0);
    let mut tracker = started_on(&[twin, s(0)], s(0));
    for seq in 1..=8 {
        let o = tracker.update(&scene(seq, &[twin, s(seq)]))[0];
        assert!(holds(&o, s(seq)), "frame {seq}: {o:?}");
    }
    for seq in 9..=11 {
        let o = tracker.update(&scene(seq, &[twin]))[0];
        assert!(o.confidence <= 0.3, "frame {seq}: {o:?}");
    }
    let coasted = dist(tracker.tracks[&SubjectId(1)].center, s(8).center());
    assert!(coasted > 0.035, "{coasted}");
    let o = tracker.update(&scene(12, &[twin, s(8)]))[0];
    assert!(holds(&o, s(8)), "{o:?}");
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
