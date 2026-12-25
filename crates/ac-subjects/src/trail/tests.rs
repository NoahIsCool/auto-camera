//! Tests for [`Trail`](super::Trail): what is remembered, what a frame
//! between two boxes gives, silences, and boxes taken back.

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

/// Held to 1.0 s, unsure from 1.1 s, a box again at 2.0 s somewhere
/// else, and unsure again from 2.2 s.
fn held_lost_and_found_elsewhere() -> Trail {
    let mut trail = Trail::starting(at(0.9), boxed(0.10));
    trail.push(at(1.0), boxed(0.11));
    trail.quiet(at(1.1));
    trail.quiet(at(1.2));
    trail.push(at(2.0), boxed(0.50));
    trail.push(at(2.1), boxed(0.50));
    trail.quiet(at(2.2));
    trail
}

#[test]
fn a_frame_in_a_silence_knows_the_last_box_before_it_and_when() {
    let trail = held_lost_and_found_elsewhere();
    assert_eq!(trail.silent_at(at(1.1)), Some((at(1.0), boxed(0.11))));
    assert_eq!(trail.silent_at(at(1.9)), Some((at(1.0), boxed(0.11))));
    // The silence that still runs: every frame from its start on.
    assert_eq!(trail.silent_at(at(2.2)), Some((at(2.1), boxed(0.50))));
    assert_eq!(trail.silent_at(at(9.0)), Some((at(2.1), boxed(0.50))));
    assert!(trail.is_quiet());
    // The line between the boxes around the silence is still what
    // `at` gives: the caller chooses.
    let line = trail.at(at(1.5)).unwrap();
    assert!((line.x - 0.305).abs() < 1e-9, "{line:?}");
}

#[test]
fn a_frame_with_a_box_or_before_the_first_unsure_one_is_not_silent() {
    let trail = held_lost_and_found_elsewhere();
    // Frames with a box, before and after the silence.
    for s in [0.9, 1.0, 2.0, 2.1] {
        assert_eq!(trail.silent_at(at(s)), None, "{s}");
    }
    // Between the last box and the first unsure frame nobody was
    // unsure: a frame the mailbox skipped.
    assert_eq!(trail.silent_at(at(1.05)), None);
    assert_eq!(trail.silent_at(at(2.15)), None);
    // Before the oldest box kept nothing is known.
    assert_eq!(trail.silent_at(at(0.5)), None);
    assert_eq!(trail.silent_at(Duration::ZERO), None);
}

#[test]
fn a_gap_without_a_word_is_no_silence() {
    // A tracker restarted on an old frame reports again once it has
    // caught up.
    let mut trail = Trail::starting(at(1.0), boxed(0.1));
    trail.push(at(1.5), boxed(0.2));
    assert_eq!(trail.silent_at(at(1.25)), None);
    assert_eq!(trail.silent_at(at(3.0)), None);
    assert!(!trail.is_quiet());
}

#[test]
fn a_silence_begins_once_and_ends_with_the_next_box() {
    let mut trail = Trail::starting(at(1.0), boxed(0.1));
    // Unsure at or before the newest box: ignored, like a box there.
    trail.quiet(at(1.0));
    trail.quiet(at(0.5));
    assert!(!trail.is_quiet());
    trail.quiet(at(1.2));
    trail.quiet(at(1.1));
    // The first word stands: the silence began at 1.2 s.
    assert_eq!(trail.silent_at(at(1.15)), None);
    assert_eq!(trail.silent_at(at(1.2)), Some((at(1.0), boxed(0.1))));
    trail.push(at(1.5), boxed(0.3));
    assert!(!trail.is_quiet());
    assert_eq!(trail.silent_at(at(1.5)), None);
    assert_eq!(trail.silent_at(at(1.6)), None);
    // The past silence is still known.
    assert_eq!(trail.silent_at(at(1.4)), Some((at(1.0), boxed(0.1))));
    // A box for the newest frame again keeps the silence after it.
    trail.quiet(at(1.6));
    trail.push(at(1.5), boxed(0.4));
    assert_eq!(trail.silent_at(at(1.7)), Some((at(1.5), boxed(0.4))));
}

#[test]
fn a_silence_is_forgotten_with_its_box() {
    let mut trail = Trail::starting(Duration::ZERO, boxed(0.0));
    trail.quiet(at(0.1));
    for n in 10..=100u32 {
        trail.push(at(f64::from(n) / 10.0), boxed(0.0));
    }
    assert_eq!(trail.silent_at(at(0.5)), None);
    assert!(!trail.is_quiet());
}

/// Boxes on every tenth of a second from 1.0 s to 2.0 s, the box of
/// frame `n` tenths at `n` hundredths.
fn reported_to_two_seconds() -> Trail {
    let mut trail = Trail::starting(at(1.0), boxed(0.10));
    for n in 11..=20u32 {
        trail.push(at(f64::from(n) / 10.0), boxed(f64::from(n) / 100.0));
    }
    trail
}

#[test]
fn boxes_taken_back_are_forgotten_and_the_silence_begins_with_them() {
    let mut trail = reported_to_two_seconds();
    // On the frame at 2.1 s the tracker takes back what it said from
    // 1.5 s on.
    trail.quiet_since(at(1.5), Duration::ZERO, at(2.1));
    assert_eq!(trail.len(), 5);
    assert!(trail.is_quiet());
    // A frame it took back knows the last box before, and when.
    for s in [1.5, 1.7, 2.0, 2.1, 3.0] {
        assert_eq!(trail.silent_at(at(s)), Some((at(1.4), boxed(0.14))), "{s}");
    }
    // What it stands by is as it was.
    assert_eq!(trail.silent_at(at(1.4)), None);
    assert_eq!(trail.at(at(1.3)), Some(boxed(0.13)));
    // And after the newest box kept nothing is known any more.
    assert_eq!(trail.at(at(1.5)), None);
    // The tracker's word for the frame holds between two boxes too.
    let mut trail = reported_to_two_seconds();
    trail.quiet_since(at(1.45), Duration::ZERO, at(2.1));
    assert_eq!(trail.silent_at(at(1.44)), None);
    assert_eq!(trail.silent_at(at(1.45)), Some((at(1.4), boxed(0.14))));
}

#[test]
fn what_was_borne_out_and_the_oldest_box_are_not_taken_back() {
    // A detection bore out the box of 1.6 s: the tracker names 1.2 s,
    // and only what came after 1.6 s goes. The silence begins with
    // the first frame taken back.
    let mut trail = reported_to_two_seconds();
    trail.quiet_since(at(1.2), at(1.6), at(2.1));
    assert_eq!(trail.len(), 7);
    assert_eq!(trail.silent_at(at(1.6)), None);
    assert_eq!(trail.silent_at(at(1.65)), None);
    assert_eq!(trail.silent_at(at(1.7)), Some((at(1.6), boxed(0.16))));
    // Everything is named: the oldest box stays, whatever is kept.
    let mut trail = reported_to_two_seconds();
    trail.quiet_since(Duration::ZERO, Duration::ZERO, at(2.1));
    assert_eq!(trail.len(), 1);
    assert_eq!(trail.silent_at(at(1.05)), None);
    assert_eq!(trail.silent_at(at(1.1)), Some((at(1.0), boxed(0.10))));
    // A trail of one box has nothing to give: the silence begins
    // with the frame the word came on.
    let mut trail = Trail::starting(at(1.0), boxed(0.1));
    trail.quiet_since(at(0.5), Duration::ZERO, at(1.3));
    assert_eq!(trail.len(), 1);
    assert_eq!(trail.silent_at(at(1.2)), None);
    assert_eq!(trail.silent_at(at(1.3)), Some((at(1.0), boxed(0.1))));
}

#[test]
fn a_silence_that_already_ran_keeps_its_beginning() {
    // Held to 1.0 s, unsure from 1.1 s, sure of another place from
    // 2.0 s, and at 2.2 s the tracker takes that place back.
    let mut trail = held_lost_and_found_elsewhere();
    trail.quiet_since(at(2.0), at(0.9), at(2.2));
    assert_eq!(trail.len(), 2);
    // One silence, from its first beginning.
    assert_eq!(trail.silent_at(at(1.05)), None);
    assert_eq!(trail.silent_at(at(1.1)), Some((at(1.0), boxed(0.11))));
    assert_eq!(trail.silent_at(at(2.5)), Some((at(1.0), boxed(0.11))));
    // Taking back less than the silence covers changes nothing.
    let again = trail.clone();
    trail.quiet_since(at(2.1), at(0.9), at(2.3));
    assert_eq!(trail, again);
}

#[test]
fn with_nothing_to_take_back_the_silence_begins_where_the_tracker_says() {
    // The frame it names is after the newest box: no box goes.
    let mut trail = Trail::starting(at(1.0), boxed(0.1));
    trail.push(at(1.1), boxed(0.2));
    trail.quiet_since(at(1.3), Duration::ZERO, at(1.5));
    assert_eq!(trail.len(), 2);
    assert_eq!(trail.silent_at(at(1.2)), None);
    assert_eq!(trail.silent_at(at(1.3)), Some((at(1.1), boxed(0.2))));
    // A frame that has not come yet is the frame of the word.
    let mut trail = Trail::starting(at(1.0), boxed(0.1));
    trail.quiet_since(at(9.0), Duration::ZERO, at(1.5));
    assert_eq!(trail.silent_at(at(1.4)), None);
    assert_eq!(trail.silent_at(at(1.5)), Some((at(1.0), boxed(0.1))));
    // A word that comes on the newest box's own frame, with nothing
    // to take back, is ignored like any silence there.
    let mut trail = Trail::starting(at(1.0), boxed(0.1));
    trail.quiet_since(at(0.5), Duration::ZERO, at(1.0));
    assert!(!trail.is_quiet());
}

#[test]
fn a_box_after_a_take_back_ends_the_silence() {
    let mut trail = reported_to_two_seconds();
    trail.quiet_since(at(1.5), Duration::ZERO, at(2.1));
    trail.push(at(2.2), boxed(0.5));
    assert!(!trail.is_quiet());
    assert_eq!(trail.silent_at(at(2.2)), None);
    // The frames in between are a past silence, and the line between
    // the boxes around it is what `at` gives, as for any other.
    assert_eq!(trail.silent_at(at(1.8)), Some((at(1.4), boxed(0.14))));
    let line = trail.at(at(1.8)).unwrap();
    assert!((line.x - 0.32).abs() < 1e-9, "{line:?}");
}

#[test]
fn a_trail_of_one_box_answers_with_it_up_to_its_frame() {
    let trail = Trail::starting(at(1.0), boxed(0.1));
    assert_eq!(trail.at(at(1.0)), Some(boxed(0.1)));
    assert_eq!(trail.at(at(0.2)), Some(boxed(0.1)));
    assert_eq!(trail.at(at(1.5)), None);
}
