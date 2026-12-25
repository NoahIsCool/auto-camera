//! Boxes that jump and where they land, and trackers that doubt, on
//! traces of a few ticks.

use super::*;
use crate::consistency::Tally;
use crate::consistency::testkit::*;
use crate::trace::TraceRecord;

/// A box 0.125 wide and 0.5 tall with its left edge at `x`: sizes that
/// are exact in binary, for tests at a threshold.
fn exact(x: f64) -> Rect {
    Rect::new(x, 0.25, 0.125, 0.5)
}

/// The counts of [`PERSON`] in `trace`, which has no looks.
fn people(trace: &[TraceRecord]) -> Tally {
    counts(trace, &[])
}

/// Ticks 1 to `ticks`, each with subject 1 of [`PERSON`] tracking with a
/// person's box at `x(tick)`.
fn walk(ticks: u64, x: impl Fn(u64) -> f64) -> Vec<TraceRecord> {
    (1..=ticks)
        .map(|n| tick(n, vec![subject(1, person(x(n)))]))
        .collect()
}

/// The jumps of `tally`: all, the corrections and the wrong ones.
fn jumps(tally: &Tally) -> (u64, u64, u64) {
    (tally.jumps, tally.corrections, tally.wrong_jumps)
}

#[test]
fn a_box_jumps_when_its_centre_moves_by_more_than_half_of_it() {
    // Exactly half a width (0.0625 of 0.125) is no jump; more is.
    let trace = [
        tick(1, vec![subject(1, exact(0.25))]),
        tick(2, vec![subject(1, exact(0.3125))]),
        tick(3, vec![subject(1, exact(0.3125))]),
        tick(4, vec![subject(1, exact(0.376))]),
    ];
    assert_eq!(people(&trace[..3]).jumps, 0);
    assert_eq!(people(&trace).jumps, 1);
    // Vertically it is half the height: 0.25 of 0.5 is none, 0.26 one.
    let down = |y: f64| Rect::new(0.25, y, 0.125, 0.5);
    let trace = [
        tick(1, vec![subject(1, down(0.0))]),
        tick(2, vec![subject(1, down(0.25))]),
        tick(3, vec![subject(1, down(0.51))]),
    ];
    assert_eq!(people(&trace[..2]).jumps, 0);
    assert_eq!(people(&trace).jumps, 1);
    // Each tick's move is judged by itself: a slow walk never jumps.
    let walk = walk(20, |n| 0.1 + 0.03 * n as f64);
    assert_eq!(people(&walk).jumps, 0);
}

#[test]
fn a_jump_is_judged_by_the_larger_of_the_two_boxes() {
    // The centre moves 0.04: two widths of the box before, less than
    // half a width of the box after.
    let trace = [
        tick(1, vec![subject(1, Rect::new(0.30, 0.3, 0.02, 0.4))]),
        tick(2, vec![subject(1, Rect::new(0.30, 0.3, 0.10, 0.4))]),
        tick(3, vec![subject(1, Rect::new(0.30, 0.3, 0.02, 0.4))]),
    ];
    assert_eq!(people(&trace).jumps, 0);
}

#[test]
fn a_narrow_box_is_measured_in_the_floor_width() {
    // A microphone 0.008 wide whose box trembles by 0.006: three
    // quarters of its own width, and no jump, since it is measured in
    // the 0.02 below which a thing is carried.
    let trembling = [
        tick(1, vec![subject(1, mic(0.500))]),
        tick(2, vec![subject(1, mic(0.506))]),
        tick(3, vec![subject(1, mic(0.500))]),
    ];
    assert_eq!(people(&trembling).jumps, 0);
    // By its own width each of the two moves is a jump.
    let own = Rules {
        narrow_width: 0.0,
        ..Rules::default()
    };
    let none = crate::trace::Confidences::new();
    let scored = crate::consistency::score(&trembling, &none, &[], &own).unwrap();
    assert_eq!(scored.total.jumps, 2);
    // More than half the floor width is a jump.
    let carried = [
        tick(1, vec![subject(1, mic(0.500))]),
        tick(2, vec![subject(1, mic(0.512))]),
    ];
    assert_eq!(people(&carried).jumps, 1);
    // At the threshold, with sizes that are exact: a box a hundred and
    // twenty-eighth wide and a floor of a thirty-second. Half the floor
    // is no jump, a little more is one.
    let floor = Rules {
        narrow_width: 0.03125,
        ..Rules::default()
    };
    let thin = |x: f64| Rect::new(x, 0.25, 0.0078125, 0.5);
    for (to, expected) in [(0.515625, 0), (0.5166015625, 1)] {
        let trace = [
            tick(1, vec![subject(1, thin(0.5))]),
            tick(2, vec![subject(1, thin(to))]),
        ];
        let scored = crate::consistency::score(&trace, &none, &[], &floor).unwrap();
        assert_eq!(scored.total.jumps, expected, "{to}");
    }
    // The floor is a width: a narrow box that moves up or down by more
    // than half its height has jumped.
    let lifted = [
        tick(1, vec![subject(1, mic(0.500))]),
        tick(2, vec![subject(1, Rect::new(0.500, 0.44, 0.008, 0.06))]),
    ];
    assert_eq!(people(&lifted).jumps, 1);
}

#[test]
fn only_two_tracking_ticks_running_are_compared() {
    let near = || subject(1, person(0.1));
    let far = || subject(1, person(0.6));
    // Lost in between: recovered somewhere else, which is no jump.
    let trace = [
        tick(1, vec![near()]),
        tick(2, vec![lost(near())]),
        tick(3, vec![far()]),
    ];
    let t = people(&trace);
    assert_eq!((t.jumps, t.recovered), (0, 1));
    // A tick missing from the trace: nobody knows how it got there.
    assert_eq!(
        people(&[tick(1, vec![near()]), tick(3, vec![far()])]).jumps,
        0
    );
    // Ticks the clock skipped: the same.
    let mut skipped = tick(2, vec![far()]);
    skipped.skipped = 2;
    assert_eq!(people(&[tick(1, vec![near()]), skipped]).jumps, 0);
    // Tick after tick, it is one.
    assert_eq!(
        people(&[tick(1, vec![near()]), tick(2, vec![far()])]).jumps,
        1
    );
    // The largest tick numbers there are do not overflow.
    let mut last = [tick(1, vec![near()]), tick(2, vec![far()])];
    (last[0].tick, last[1].tick) = (u64::MAX - 1, u64::MAX);
    assert_eq!(people(&last).jumps, 1);
    // A record that leaves the source out is no step of it: the steps
    // on either side are two ticks apart.
    let trace = [
        tick(1, vec![near()]),
        record(2, vec![source("side", Some(at(2)), vec![])]),
        tick(3, vec![far()]),
    ];
    assert_eq!(people(&trace).jumps, 0);
    // Of two subjects with one id the first is taken, and it stood
    // still.
    let trace = [
        tick(1, vec![near(), far()]),
        tick(2, vec![subject(1, person(0.1))]),
    ];
    assert_eq!(people(&trace).jumps, 0);
}

#[test]
fn a_box_that_is_no_box_never_jumps() {
    for bad in [
        Rect::new(f64::NAN, 0.3, 0.1, 0.4),
        Rect::new(0.1, 0.3, 0.0, 0.4),
        Rect::new(0.1, f64::INFINITY, 0.1, 0.4),
        Rect::new(0.1, 0.3, 0.1, -1.0),
    ] {
        let trace = [
            tick(1, vec![subject(1, person(0.1))]),
            tick(2, vec![subject(1, bad)]),
            tick(3, vec![subject(1, person(0.6))]),
        ];
        let t = people(&trace);
        assert_eq!((t.jumps, t.created, t.retired), (0, 1, 0), "{bad:?}");
    }
}

#[test]
fn a_jump_onto_a_thing_of_the_look_before_is_a_correction() {
    // The subject has drifted to 0.60. A look on tick 3 finds its person
    // at 0.30, and on tick 6 the subject is put back there.
    let trace = walk(8, |n| if n < 6 { 0.60 } else { 0.30 });
    let looks = [look(3, &[person(0.30)])];
    let t = counts(&trace, &looks);
    assert_eq!(jumps(&t), (1, 1, 0));
    // The look itself saw the fault that the jump mended.
    assert_eq!((t.uncovered, t.on_nothing), (1, 1));
    // Put back a little beside the person (0.04 aside overlaps by 0.43)
    // it still landed on them; beside them by 0.08 it did not.
    let beside = |to: f64| walk(8, move |n| if n < 6 { 0.60 } else { to });
    assert_eq!(jumps(&counts(&beside(0.34), &looks)), (1, 1, 0));
    assert_eq!(jumps(&counts(&beside(0.38), &looks)), (1, 0, 1));
}

#[test]
fn a_jump_onto_nothing_is_a_wrong_jump() {
    // The subject is on its person, whom both looks find at 0.30. On
    // tick 6 its box leaps to 0.60 and stays.
    let trace = walk(9, |n| if n < 6 { 0.30 } else { 0.60 });
    let looks = [look(3, &[person(0.30)]), look(9, &[person(0.30)])];
    let t = counts(&trace, &looks);
    assert_eq!(jumps(&t), (1, 0, 1));
    assert_eq!(t.jumps_unjudged(), 0);
    // With the look before alone it is wrong as well, and with the look
    // after alone.
    assert_eq!(jumps(&counts(&trace, &looks[..1])), (1, 0, 1));
    assert_eq!(jumps(&counts(&trace, &looks[1..])), (1, 0, 1));
    // A leap onto another thing lands on a thing: it is no wrong jump,
    // and shows as the thing it left uncovered at the next look.
    let onto = [
        look(3, &[person(0.30), person(0.60)]),
        look(9, &[person(0.30), person(0.60)]),
    ];
    let t = counts(&trace, &onto);
    assert_eq!(jumps(&t), (1, 1, 0));
    assert_eq!(t.uncovered, 2, "0.60 at the first look, 0.30 at the second");
    // A box that jumps by just over half of itself still overlaps the
    // place it left by 0.3, and so lands on the thing it was on.
    let short = walk(9, |n| if n < 6 { 0.30 } else { 0.352 });
    assert_eq!(jumps(&counts(&short, &looks)), (1, 1, 0));
}

#[test]
fn a_jump_is_also_judged_by_the_first_look_after_it() {
    // The look before saw the person at 0.10. They have walked on since;
    // the subject, adrift at 0.80, is put on them at 0.50 on tick 6 and
    // follows them to where the next look finds them.
    let follow = |n: u64| match n {
        1..=5 => 0.80,
        n => 0.50 + 0.01 * (n - 6) as f64,
    };
    let trace = walk(9, follow);
    let looks = [look(2, &[person(0.10)]), look(9, &[person(0.53)])];
    assert_eq!(jumps(&counts(&trace, &looks)), (1, 1, 0));
    // Without the look after, nothing says that anything was there.
    assert_eq!(jumps(&counts(&trace, &looks[..1])), (1, 0, 1));
    // A subject put on a walker goes on with them, and is judged by the
    // box it has at the look after, not by the one it landed with: by
    // tick 11 it is a box and a half from where it landed, and on them.
    let along = walk(11, |n| match n {
        1..=5 => 0.80,
        n => 0.50 - 0.03 * (n - 6) as f64,
    });
    let found = [look(2, &[person(0.10)]), look(11, &[person(0.35)])];
    assert_eq!(jumps(&counts(&along, &found)), (1, 1, 0));
    // Had the look after found them where the subject landed, it would
    // not be on them any more: the box it has there is what counts.
    let behind = [look(2, &[person(0.10)]), look(11, &[person(0.50)])];
    assert_eq!(jumps(&counts(&along, &behind)), (1, 0, 1));
    // A subject that jumps again before the look after is judged by the
    // box it landed with: the first jump landed where the person is
    // found, the second went off to 0.90 and stayed.
    let twice = walk(9, |n| match n {
        1..=5 => 0.80,
        6 => 0.50,
        _ => 0.90,
    });
    assert_eq!(jumps(&counts(&twice, &looks)), (2, 1, 1));
    // So is one that is lost before the look after.
    let mut dropped = walk(9, |n| if n < 6 { 0.80 } else { 0.50 });
    for record in &mut dropped[6..] {
        record.sources[0].subjects[0].state = ac_core::TrackState::Lost;
    }
    assert_eq!(jumps(&counts(&dropped, &looks)), (1, 1, 0));
}

#[test]
fn a_look_on_the_step_of_a_jump_sees_where_it_landed() {
    let trace = walk(6, |n| if n < 5 { 0.30 } else { 0.60 });
    // The look of the very frame the jump landed on finds a person
    // there: a correction, with no look before it.
    assert_eq!(
        jumps(&counts(&trace, &[look(5, &[person(0.60)])])),
        (1, 1, 0)
    );
    // It finds the person where the subject was: a wrong jump.
    assert_eq!(
        jumps(&counts(&trace, &[look(5, &[person(0.30)])])),
        (1, 0, 1)
    );
    // A look placed a tick earlier is the look before.
    assert_eq!(
        jumps(&counts(&trace, &[look(4, &[person(0.60)])])),
        (1, 1, 0)
    );
    // A thing of any prompt is a thing to land on.
    let speaker = look_on(CAM, at(5), &[SPEAKER], &[(SPEAKER, person(0.61))]);
    assert_eq!(jumps(&counts(&trace, &[speaker])), (1, 1, 0));
}

#[test]
fn a_jump_with_no_look_in_reach_is_counted_and_not_judged() {
    // A jump on tick 40, four seconds into the trace.
    let trace = walk(40, |n| if n < 40 { 0.30 } else { 0.60 });
    let t = people(&trace);
    assert_eq!((jumps(&t), t.jumps_unjudged()), ((1, 0, 0), 1));
    // A look three seconds before it is in reach, one a tick earlier is
    // not: nothing is said about the jump.
    let there = |n: u64| [look(n, &[person(0.60)])];
    assert_eq!(jumps(&counts(&trace, &there(10))), (1, 1, 0));
    let t = counts(&trace, &there(9));
    assert_eq!((jumps(&t), t.jumps_unjudged()), ((1, 0, 0), 1));
    // The same for the look after.
    let early = walk(40, |n| if n < 2 { 0.30 } else { 0.60 });
    assert_eq!(jumps(&counts(&early, &there(32))), (1, 1, 0));
    assert_eq!(jumps(&counts(&early, &there(33))), (1, 0, 0));
    // With a shorter reach neither look is asked.
    let short = Rules {
        look_reach_ns: 2_900_000_000,
        ..Rules::default()
    };
    let none = crate::trace::Confidences::new();
    let scored = crate::consistency::score(&trace, &none, &there(10), &short).unwrap();
    assert_eq!(jumps(&scored.total), (1, 0, 0));
}

#[test]
fn a_jump_is_counted_in_the_row_of_the_subjects_prompt() {
    let trace: Vec<TraceRecord> = (1..=4)
        .map(|n| {
            let x = if n < 3 { 0.30 } else { 0.60 };
            let speaker = subject_of(SPEAKER, 2, person(x));
            tick(n, vec![subject(1, person(0.10)), speaker])
        })
        .collect();
    let looks = [look(1, &[person(0.10), person(0.30)])];
    let scored = report(&trace, &looks);
    assert_eq!(jumps(&row(&scored, PERSON)), (0, 0, 0));
    assert_eq!(jumps(&row(&scored, SPEAKER)), (1, 0, 1));
    assert_eq!(jumps(&scored.total), (1, 0, 1));
}

#[test]
fn a_tracker_below_a_half_is_unsure() {
    let mut trace = walk(6, |_| 0.30);
    trace[5].sources[0].subjects[0].state = ac_core::TrackState::Lost;
    // Sure, exactly a half, just under it, nothing at all; no confidence
    // on tick 5, and one on tick 6 when the subject is lost.
    let sure = confidences(&[
        (1, 1, 0.9),
        (2, 1, 0.5),
        (3, 1, 0.49),
        (4, 1, 0.0),
        (6, 1, 0.3),
    ]);
    let scored = report_with(&trace, &sure, &[]);
    let t = row(&scored, PERSON);
    assert_eq!((t.tracked, t.unsure, t.unsure_on_a_thing), (4, 2, 0));
    assert!(scored.certain());
    // The rule is the rules': below 0.95 the first tick is unsure too.
    let strict = Rules {
        unsure_below: 0.95,
        ..Rules::default()
    };
    let scored = crate::consistency::score(&trace, &sure, &[], &strict).unwrap();
    assert_eq!((scored.total.tracked, scored.total.unsure), (4, 4));
    // A trace that carries no confidence counts nobody, sure or not.
    let scored = report(&trace, &[]);
    assert_eq!((scored.total.tracked, scored.total.unsure), (0, 0));
    assert!(!scored.certain());
}

#[test]
fn a_doubt_is_a_fault_when_a_thing_is_on_the_subjects_box() {
    let trace = walk(4, |_| 0.30);
    let sure = confidences(&[(1, 1, 0.9), (2, 1, 0.9), (3, 1, 0.2), (4, 1, 0.2)]);
    let unsure = |looks: &[crate::consistency::Look]| {
        let t = row(&report_with(&trace, &sure, looks), PERSON);
        (t.tracked, t.unsure, t.unsure_on_a_thing)
    };
    // The look of tick 3 finds the person under the box: the tracker
    // doubts a subject that is there, on both ticks.
    assert_eq!(unsure(&[look(3, &[person(0.31)])]), (4, 2, 2));
    // It finds them elsewhere, or nobody: the doubt is right.
    assert_eq!(unsure(&[look(3, &[person(0.60)])]), (4, 2, 0));
    assert_eq!(unsure(&[look(3, &[])]), (4, 2, 0));
    // A thing of another prompt on the box is a thing.
    let speaker = look_on(CAM, at(3), &[SPEAKER], &[(SPEAKER, person(0.31))]);
    assert_eq!(unsure(&[speaker]), (4, 2, 2));
    // No look, nothing to say.
    assert_eq!(unsure(&[]), (4, 2, 0));
}

#[test]
fn a_doubt_is_judged_by_the_nearest_look_and_the_earlier_of_two_as_near() {
    let trace = walk(6, |_| 0.30);
    let sure = confidences(&[(3, 1, 0.1), (4, 1, 0.1), (5, 1, 0.1)]);
    // The look of tick 2 finds the person, the look of tick 6 nobody.
    let looks = [look(2, &[person(0.30)]), look(6, &[])];
    let t = row(&report_with(&trace, &sure, &looks), PERSON);
    // Tick 3 is nearer the first look, tick 4 as near to both, tick 5
    // nearer the second.
    assert_eq!((t.tracked, t.unsure, t.unsure_on_a_thing), (3, 3, 2));
    // The other way round it is tick 5 alone.
    let looks = [look(2, &[]), look(6, &[person(0.30)])];
    let t = row(&report_with(&trace, &sure, &looks), PERSON);
    assert_eq!((t.unsure, t.unsure_on_a_thing), (3, 1));
}

#[test]
fn a_doubt_with_no_look_in_reach_is_on_no_thing() {
    let trace = walk(40, |_| 0.30);
    let sure = confidences(&[(40, 1, 0.1)]);
    let on_a_thing = |n: u64| {
        let looks = [look(n, &[person(0.30)])];
        row(&report_with(&trace, &sure, &looks), PERSON).unsure_on_a_thing
    };
    // Three seconds away is in reach, a tick more is not.
    assert_eq!((on_a_thing(10), on_a_thing(9)), (1, 0));
}

#[test]
fn a_doubt_is_counted_in_the_row_of_the_subjects_prompt() {
    let trace: Vec<TraceRecord> = (1..=3)
        .map(|n| {
            let speaker = subject_of(SPEAKER, 2, person(0.60));
            tick(n, vec![subject(1, person(0.10)), speaker])
        })
        .collect();
    let sure = confidences(&[(1, 1, 0.9), (1, 2, 0.9), (2, 1, 0.9), (2, 2, 0.4)]);
    let looks = [look(2, &[person(0.10), person(0.60)])];
    let scored = report_with(&trace, &sure, &looks);
    let (people, speakers) = (row(&scored, PERSON), row(&scored, SPEAKER));
    assert_eq!((people.tracked, people.unsure), (2, 0));
    assert_eq!(
        (
            speakers.tracked,
            speakers.unsure,
            speakers.unsure_on_a_thing
        ),
        (2, 1, 1)
    );
    let total = scored.total;
    assert_eq!(
        (total.tracked, total.unsure, total.unsure_on_a_thing),
        (4, 1, 1)
    );
}

#[test]
fn a_jump_on_a_looks_own_step_is_judged_by_the_look_before_it() {
    // Adrift at 0.60, put back to 0.30 on tick 6. The look on tick 3 found
    // the person at 0.30; the looks on tick 6 (the jump's own step) and on
    // tick 9 find nobody there.
    let trace = walk(9, |n| if n < 6 { 0.60 } else { 0.30 });
    let looks = [
        look(3, &[person(0.30)]),
        look(6, &[person(0.90)]),
        look(9, &[person(0.90)]),
    ];
    assert_eq!(jumps(&counts(&trace, &looks)), (1, 1, 0));
}

#[test]
fn a_jump_is_judged_by_the_taller_of_the_two_boxes() {
    // The centre goes down 0.15: three halves of the height after, less
    // than half the height before.
    let trace = [
        tick(1, vec![subject(1, Rect::new(0.30, 0.30, 0.10, 0.40))]),
        tick(2, vec![subject(1, Rect::new(0.30, 0.60, 0.10, 0.10))]),
    ];
    assert_eq!(people(&trace).jumps, 0);
}
