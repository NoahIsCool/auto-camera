//! Record tests: what a batch misses, the proofs a subject collects, and
//! the motion model (where a box was, and where it probably is).

use super::*;

/// A record of "person" (subject 1) that begins at `bbox` at time zero.
fn record(bbox: Rect) -> SubjectRecord {
    SubjectRecord::new(
        SubjectId(1),
        SourceId("cam".into()),
        QueryId("person".into()),
        bbox,
        Extent::Object,
        0.9,
        Duration::ZERO,
    )
}

/// Media time `s` seconds into the stream.
fn at(s: f64) -> Duration {
    Duration::from_secs_f64(s)
}

/// A box 0.1 wide and 0.2 high whose left edge is at `x`.
fn wide(x: f64) -> Rect {
    Rect::new(x, 0.4, 0.1, 0.2)
}

#[test]
fn a_batch_misses_only_a_subject_nothing_else_observes() {
    let mut r = record(Rect::new(0.1, 0.4, 0.1, 0.2));
    // Its tracker runs: no batch misses it. One about a frame later
    // than its anchor has not found it, though; one about that frame
    // or an older one says nothing.
    assert!(!r.is_untracked() && !r.missed_at(at(1.0)));
    assert!(r.unfound_at(at(1.0)) && !r.unfound_at(Duration::ZERO));
    r.motion.anchor_pts = at(2.0);
    assert!(!r.unfound_at(at(1.0)) && !r.unfound_at(at(2.0)) && r.unfound_at(at(2.5)));
    r.motion.anchor_pts = Duration::ZERO;
    r.tracker_running = false;
    assert!(r.is_untracked() && !r.unfound_at(at(1.0)));
    // Without one, a batch later than its last look does; one about
    // that frame or an older one does not.
    assert!(r.missed_at(at(1.0)) && !r.missed_at(Duration::ZERO));
    r.last_seen = at(2.0);
    assert!(!r.missed_at(at(1.0)) && !r.missed_at(at(2.0)));
    assert!(r.missed_at(at(2.5)));
    // A lost subject is not observed by anything any more: there is
    // nothing to miss.
    r.subject.state = TrackState::Lost;
    assert!(!r.is_untracked() && !r.missed_at(at(9.0)));
    r.tracker_running = true;
    assert!(!r.unfound_at(at(9.0)));
}

#[test]
fn a_subject_has_stayed_found_after_the_proof_and_keeps_it() {
    let mut r = record(Rect::new(0.1, 0.4, 0.1, 0.2));
    // No look has found it yet: a late result admitted it.
    assert_eq!((r.found_look, r.found_running), (0, 0));
    // Looks 7 to 10 find it, the first of them twice: four running.
    for look in [7, 7, 8, 9, 10] {
        r.found_by(look);
    }
    assert_eq!((r.found_look, r.found_running), (10, 4));
    assert!(!r.stayed_found());
    // Look 11 missed it: the count starts again with look 12.
    r.found_by(12);
    assert_eq!((r.found_look, r.found_running), (12, 1));
    for look in 13..12 + u64::from(PROOF_LOOKS) {
        assert!(!r.stayed_found(), "{look}");
        r.found_by(look);
    }
    assert!(r.stayed_found());
    // Once it has stayed found, a miss takes nothing away.
    let found = r.found_look;
    r.found_by(found + 3);
    assert!(r.stayed_found());
    assert_eq!((r.found_look, r.found_running), (found + 3, PROOF_LOOKS));
}

#[test]
fn velocity_converges_to_constant_motion() {
    let mut r = record(Rect::new(0.1, 0.4, 0.1, 0.2));
    for i in 1..=30 {
        let t = i as f64 / 30.0;
        r.move_to(Rect::new(0.1 + 0.2 * t, 0.4, 0.1, 0.2), at(t));
    }
    assert!((r.velocity().x - 0.2).abs() < 0.01, "{:?}", r.velocity());
    assert!(r.velocity().y.abs() < 1e-9);
    let p = r.box_at(at(1.5));
    assert!((p.x - (0.3 + 0.2 * 0.5)).abs() < 0.01);
}

#[test]
fn prediction_is_capped_and_runs_forwards_only() {
    let mut r = record(wide(0.1));
    r.motion.velocity = Point { x: 0.1, y: 0.0 };
    // After the newest box: along the velocity, for a second at most.
    assert!((r.box_at(at(0.5)).x - 0.15).abs() < 1e-12);
    let far = r.box_at(at(10.0));
    assert!((far.x - (0.1 + 0.1 * MAX_PREDICTION)).abs() < 1e-12);
    // Before the first box nothing is known of the subject, and nothing
    // is guessed: the velocity is not run backwards.
    r.reseed(wide(0.3), at(2.0));
    r.motion.velocity = Point { x: 0.1, y: 0.0 };
    assert_eq!(r.box_at(at(1.5)), wide(0.3));
    assert_eq!(r.box_at(at(2.0)), wide(0.3));
}

/// A speaker walks two box widths a second for a second and a half and
/// stops, a tenth of a second before the detector answers about a frame
/// one second old.
#[test]
fn the_box_of_an_older_frame_is_remembered_not_guessed() {
    let mut r = record(wide(0.1));
    for frame in 1..=48 {
        let time = f64::from(frame) / 30.0;
        r.move_to(wide(0.1 + 0.2 * time.min(1.5)), at(time));
    }
    let seen = wide(0.1 + 0.2 * 0.6);
    // On a frame the tracker reported, its box, to the bit.
    assert_eq!(r.box_at(at(0.6)), seen);
    assert_eq!(r.box_at(at(1.6)), r.subject.bbox);
    // Run backwards along the speed it has by now, the box would lie a
    // third of a width from where the speaker was: an overlap that
    // restarts a tracker which had followed them all the way.
    let guess = wide(r.subject.bbox.x - r.velocity().x * 1.0);
    assert!(guess.iou(&seen) < 0.5, "{}", guess.iou(&seen));
    // Between two reports: a straight line.
    let between = r.box_at(at(0.6 + 1.0 / 60.0));
    assert!((between.x - (0.1 + 0.2 * (0.6 + 1.0 / 60.0))).abs() < 1e-9);
    assert_eq!((between.y, between.w, between.h), (0.4, 0.1, 0.2));
}

#[test]
fn a_jump_forgets_where_the_box_was_before() {
    let mut r = record(wide(0.1));
    r.move_to(wide(0.2), at(1.0));
    assert!((r.box_at(at(0.5)).x - 0.15).abs() < 1e-12);
    // The detector found it somewhere else on the frame at 0.8 s, and
    // its tracker is started again there.
    r.reseed(wide(0.6), at(0.8));
    assert_eq!(r.box_at(at(0.5)), wide(0.6));
    assert_eq!(r.velocity(), Point::default());
    // The tracker reports again once it has caught up, at 1.2 s.
    r.move_to(wide(0.64), at(1.2));
    assert!((r.box_at(at(1.0)).x - 0.62).abs() < 1e-9);
    assert_eq!(r.box_at(at(0.8)), wide(0.6));
    // What the anchor is does not change where the box was.
    r.reanchor(wide(0.66), at(1.4));
    assert!((r.box_at(at(1.3)).x - 0.65).abs() < 1e-9);
    assert_eq!(r.motion.anchor, wide(0.66));
}

#[test]
fn lost_subjects_do_not_move() {
    let mut r = record(Rect::new(0.1, 0.4, 0.1, 0.2));
    r.motion.velocity = Point { x: 0.5, y: 0.5 };
    r.subject.state = TrackState::Lost;
    assert_eq!(r.box_at(at(0.5)), r.subject.bbox);
}

#[test]
fn long_gaps_and_outliers_do_not_produce_wild_velocities() {
    let mut r = record(Rect::new(0.1, 0.4, 0.1, 0.2));
    r.move_to(Rect::new(0.8, 0.4, 0.1, 0.2), at(1.0 / 30.0));
    assert!(r.velocity().x <= MAX_SPEED);
    r.move_to(Rect::new(0.2, 0.4, 0.1, 0.2), at(10.0));
    assert_eq!(r.velocity(), Point::default());
    // Same-PTS updates leave the estimate alone.
    r.move_to(Rect::new(0.3, 0.4, 0.1, 0.2), at(10.0));
    assert_eq!(r.velocity(), Point::default());
}

#[test]
fn evidence_compares_with_prediction_and_anchor() {
    let mut r = record(Rect::new(0.1, 0.4, 0.1, 0.2));
    // The tracker drifted far away; the anchor still sits at the start.
    r.move_to(Rect::new(0.6, 0.4, 0.1, 0.2), at(0.5));
    r.motion.velocity = Point::default();
    let (p, a) = r.evidence(&Rect::new(0.1, 0.4, 0.1, 0.2), at(0.6));
    assert!(p == 0.0 && a > 0.99);
    let (p, a) = r.evidence(&Rect::new(0.6, 0.4, 0.1, 0.2), at(0.6));
    assert!(p > 0.99 && a == 0.0);
    let (p, a) = r.evidence(&Rect::new(0.35, 0.4, 0.1, 0.2), at(0.6));
    assert!(p == 0.0 && a == 0.0);
    // Re-anchoring moves both references.
    r.reanchor(Rect::new(0.35, 0.4, 0.1, 0.2), at(0.7));
    let (p, a) = r.evidence(&Rect::new(0.35, 0.4, 0.1, 0.2), at(0.7));
    assert!(p > 0.99 && a > 0.99);
}

#[test]
fn queries_list_primary_then_sorted_aliases() {
    let mut r = record(Rect::FULL);
    r.aliases.insert(QueryId("speaker".into()));
    r.aliases.insert(QueryId("guitarist".into()));
    let q: Vec<&str> = r.queries().map(|q| q.0.as_str()).collect();
    assert_eq!(q, ["person", "guitarist", "speaker"]);
    assert!(r.answers(&QueryId("speaker".into())));
    assert!(!r.answers(&QueryId("drum".into())));
}
