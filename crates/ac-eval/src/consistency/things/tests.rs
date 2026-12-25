//! Things made of a look's boxes, what is on them, what continues them,
//! and the subjects too many for them.

use super::*;
use crate::consistency::testkit::{mic, person};

/// The prompts of these tests, in sorted order: "mic", "person" and
/// "speaker".
fn prompts() -> [QueryId; 3] {
    ["mic", "person", "speaker"].map(|name| QueryId(name.into()))
}

/// The default rules.
fn rules() -> Rules {
    Rules::default()
}

/// The prompts of each thing, in the things' order.
fn shape<'a>(things: &[Thing<'a>]) -> Vec<Vec<&'a str>> {
    let names = |thing: &Thing<'a>| thing.queries().map(|q| q.0.as_str()).collect();
    things.iter().map(names).collect()
}

#[test]
fn boxes_of_two_prompts_that_coincide_are_one_thing() {
    let [_, p, s] = prompts();
    // The same box under two prompts.
    let one = things(&[(&p, person(0.30)), (&s, person(0.30))], &rules());
    assert_eq!(shape(&one), [["person", "speaker"]]);
    // 0.03 aside: 0.07 / 0.13, just over a half.
    let one = things(&[(&s, person(0.33)), (&p, person(0.30))], &rules());
    assert_eq!(shape(&one), [["person", "speaker"]], "sorted by prompt");
    // 0.04 aside: 0.06 / 0.14 is under a half. Two things.
    let two = things(&[(&p, person(0.30)), (&s, person(0.34))], &rules());
    assert_eq!(shape(&two), [["person"], ["speaker"]]);
    // Exactly at the gate counts: three eighths wide and an eighth aside
    // is an IoU of exactly a half.
    let (a, b) = (
        Rect::new(0.125, 0.125, 0.375, 0.5),
        Rect::new(0.25, 0.125, 0.375, 0.5),
    );
    assert_eq!(things(&[(&p, a), (&s, b)], &rules()).len(), 1);
    let stricter = Rules {
        thing_iou: 0.5001,
        ..rules()
    };
    assert_eq!(things(&[(&p, a), (&s, b)], &stricter).len(), 2);
    // Nothing found, no things.
    assert!(things(&[], &rules()).is_empty());
}

#[test]
fn boxes_of_one_prompt_are_never_one_thing() {
    let [_, p, s] = prompts();
    // The detector's word is taken: two boxes of a prompt, two things,
    // however much they overlap.
    let two = things(&[(&p, person(0.30)), (&p, person(0.30))], &rules());
    assert_eq!(shape(&two), [["person"], ["person"]]);
    // A box of another prompt over both goes with the one it overlaps
    // more: 0.315 shares 0.085 of 0.115 with the first and 0.095 of
    // 0.105 with the second.
    let found = [(&p, person(0.30)), (&p, person(0.32)), (&s, person(0.315))];
    let joined = things(&found, &rules());
    assert_eq!(shape(&joined), [vec!["person"], vec!["person", "speaker"]]);
    // Overlapping both alike, it goes with the earlier one. (Sixteenths,
    // so that "alike" is exact.)
    let wide = |x: f64| Rect::new(x, 0.25, 0.25, 0.5);
    let found = [(&p, wide(0.25)), (&p, wide(0.375)), (&s, wide(0.3125))];
    let joined = things(&found, &rules());
    assert_eq!(shape(&joined), [vec!["person", "speaker"], vec!["person"]]);
    // Two people, each boxed by both prompts: two things of two boxes.
    let found = [
        (&p, person(0.10)),
        (&p, person(0.60)),
        (&s, person(0.61)),
        (&s, person(0.11)),
    ];
    let pairs = things(&found, &rules());
    assert_eq!(
        shape(&pairs),
        [["person", "speaker"], ["person", "speaker"]]
    );
    assert!(pairs[0].under(&person(0.10), 0.9, &rules()));
    assert!(pairs[1].under(&person(0.60), 0.9, &rules()));
}

#[test]
fn boxes_join_through_a_prompt_between_them() {
    let [m, p, s] = prompts();
    // Each 0.03 from the next: the first and the third overlap by a
    // quarter, and each coincides with the one between them.
    let found = [(&m, person(0.30)), (&s, person(0.36)), (&p, person(0.33))];
    let one = things(&found, &rules());
    assert_eq!(shape(&one), [["mic", "person", "speaker"]]);
    // Without the one between them they are two things.
    assert_eq!(things(&found[..2], &rules()).len(), 2);
}

#[test]
fn narrow_boxes_of_two_prompts_join_by_overlap_alone() {
    let [m, _, s] = prompts();
    // Six thousandths aside two narrow boxes are near, and overlap by a
    // seventh: a microphone and whatever is beside it.
    let two = things(&[(&m, mic(0.500)), (&s, mic(0.506))], &rules());
    assert_eq!(shape(&two), [["mic"], ["speaker"]]);
    // A thousandth aside they coincide.
    let one = things(&[(&m, mic(0.500)), (&s, mic(0.501))], &rules());
    assert_eq!(shape(&one), [["mic", "speaker"]]);
}

#[test]
fn every_box_is_in_one_thing_in_the_order_of_the_first_boxes() {
    let [m, p, s] = prompts();
    let found = [
        (&p, person(0.70)),
        (&m, mic(0.500)),
        (&p, person(0.10)),
        (&s, person(0.11)),
        (&s, person(0.71)),
        (&m, mic(0.900)),
    ];
    let all = things(&found, &rules());
    assert_eq!(
        shape(&all),
        [
            vec!["person", "speaker"],
            vec!["mic"],
            vec!["person", "speaker"],
            vec!["mic"]
        ]
    );
    let boxes: usize = all.iter().map(|thing| thing.queries().count()).sum();
    assert_eq!(boxes, found.len());
    // The first thing is the one whose first box comes first.
    assert!(all[0].under(&person(0.70), 0.9, &rules()));
    assert!(all[2].under(&person(0.10), 0.9, &rules()));
    // The same boxes in the same order give the same things.
    assert_eq!(things(&found, &rules()), all);
}

#[test]
fn a_box_is_on_a_thing_when_it_is_on_any_of_its_boxes() {
    let [_, p, s] = prompts();
    let found = [(&p, person(0.30)), (&s, person(0.33))];
    let all = things(&found, &rules());
    let thing = &all[0];
    // 0.36 is a quarter over the person's box and over a half over the
    // speaker's.
    let subject = person(0.36);
    assert!(thing.under(&subject, 0.3, &rules()));
    assert!(thing.under(&subject, 0.5, &rules()));
    assert!(!thing.under(&subject, 0.6, &rules()));
    assert!((thing.overlap(&subject) - 0.07 / 0.13).abs() < 1e-9);
    // Off both.
    assert!(!thing.under(&person(0.45), 0.3, &rules()));
    assert_eq!(thing.overlap(&person(0.60)), 0.0);
    // A box that is no box is on nothing.
    let bad = Rect::new(f64::NAN, 0.3, 0.1, 0.4);
    assert!(!thing.under(&bad, 0.3, &rules()));
    assert_eq!(thing.overlap(&bad), 0.0);
    // A narrow thing has a narrow subject on it when they are near.
    let [m, ..] = prompts();
    let narrow = things(&[(&m, mic(0.500))], &rules());
    assert!(narrow[0].under(&mic(0.506), 0.5, &rules()));
    assert!(!narrow[0].under(&mic(0.515), 0.3, &rules()));
}

#[test]
fn a_thing_continues_an_earlier_one_by_a_box_of_its_prompt_or_one_that_coincides() {
    let [m, p, s] = prompts();
    let single = |query, bbox| things(&[(query, bbox)], &rules()).remove(0);
    let then = single(&p, person(0.30));
    // The same prompt, at the overlap a subject is on a box: 0.05 aside
    // is a third, 0.06 a quarter.
    assert!(single(&p, person(0.35)).continues(&then, &rules()));
    assert!(!single(&p, person(0.36)).continues(&then, &rules()));
    // Another prompt has to coincide: 0.03 aside does, 0.05 does not.
    assert!(single(&s, person(0.33)).continues(&then, &rules()));
    assert!(!single(&s, person(0.35)).continues(&then, &rules()));
    // One box of several is enough, either way round.
    let both = things(&[(&p, person(0.60)), (&s, person(0.61))], &rules()).remove(0);
    assert!(single(&s, person(0.65)).continues(&both, &rules()));
    assert!(both.continues(&single(&s, person(0.65)), &rules()));
    assert!(!both.continues(&then, &rules()));
    // A narrow box continues one of its prompt that is near, and not one
    // of another prompt.
    let stand = single(&m, mic(0.500));
    assert!(single(&m, mic(0.506)).continues(&stand, &rules()));
    assert!(!single(&s, mic(0.506)).continues(&stand, &rules()));
    assert!(!single(&m, mic(0.515)).continues(&stand, &rules()));
}

/// The ids of the subjects of `list` too many for the things made of
/// `found`, each a box of "person".
fn extra(found: &[Rect], list: &[(u32, Rect)]) -> Vec<u32> {
    let [_, p, _] = prompts();
    let found: Vec<(&QueryId, Rect)> = found.iter().map(|b| (&p, *b)).collect();
    let all = things(&found, &rules());
    let indexes = surplus(&all, list, &rules());
    indexes.into_iter().map(|i| list[i].0).collect()
}

#[test]
fn of_two_subjects_plainly_on_one_thing_the_later_is_too_many() {
    let thing = [person(0.30)];
    // 0.02 aside: two thirds.
    assert_eq!(extra(&thing, &[(1, person(0.30)), (2, person(0.32))]), [2]);
    assert_eq!(extra(&thing, &[(1, person(0.32)), (2, person(0.30))]), [2]);
    // 0.04 aside is under a half: on it, and not plainly.
    assert!(extra(&thing, &[(1, person(0.30)), (2, person(0.34))]).is_empty());
    // Three on one thing are two too many.
    let three = [(1, person(0.31)), (4, person(0.30)), (9, person(0.29))];
    assert_eq!(extra(&thing, &three), [4, 9]);
    // One subject, no thing, nobody: nobody too many.
    assert!(extra(&thing, &[(1, person(0.30))]).is_empty());
    assert!(extra(&[], &three).is_empty());
    assert!(extra(&thing, &[]).is_empty());
    // A subject on no thing is not too many for one, and a box that is
    // no box is on nothing.
    let bad = Rect::new(0.30, 0.3, 0.0, 0.4);
    assert_eq!(
        extra(&thing, &[(1, person(0.70)), (2, person(0.30)), (3, bad)]),
        [] as [u32; 0]
    );
}

#[test]
fn subjects_are_paired_off_with_things_as_many_as_can_be() {
    // Two things 0.04 apart. Subject 1 is plainly on both, subject 2 on
    // the first only: subject 1 gives the first thing up for the second.
    let two = [person(0.30), person(0.34)];
    assert!(extra(&two, &[(1, person(0.32)), (2, person(0.29))]).is_empty());
    // People who pass each other: each thing has both subjects on it.
    let crossing = [person(0.30), person(0.32)];
    assert!(extra(&crossing, &[(1, person(0.30)), (2, person(0.32))]).is_empty());
    // A third subject on them is one too many, and it is the newest.
    let three = [(1, person(0.30)), (2, person(0.32)), (3, person(0.31))];
    assert_eq!(extra(&crossing, &three), [3]);
    // The first subject is on the first thing only, the third on the
    // second only, and the one between them on both: whoever is paired,
    // one is left, and it is the last that can be.
    let row = [(1, person(0.27)), (2, person(0.32)), (3, person(0.37))];
    assert_eq!(extra(&[person(0.30), person(0.34)], &row), [3]);
    // The one too many is not always the highest number: subject 3 has a
    // thing of its own, and subject 2 shares subject 1's.
    let own = [(1, person(0.30)), (2, person(0.31)), (3, person(0.70))];
    assert_eq!(extra(&[person(0.30), person(0.70)], &own), [2]);
}

#[test]
fn a_pairing_keeps_the_pairs_of_earlier_items() {
    // Item 0 may take either, item 1 only the first, item 2 only the
    // first: the first two are paired, the last is left.
    let allowed = vec![vec![0, 1], vec![0], vec![0]];
    assert_eq!(pairing(&allowed, 2), [Some(1), Some(0), None]);
    // A chain of three: each gives way to the next.
    let allowed = vec![vec![0, 1], vec![0, 2], vec![0]];
    assert_eq!(pairing(&allowed, 3), [Some(1), Some(2), Some(0)]);
    // Nothing allowed, nothing to take, and a number that is no item.
    assert_eq!(pairing(&[vec![], vec![0]], 1), [None, Some(0)]);
    assert_eq!(pairing(&[vec![0], vec![0]], 0), [None, None]);
    assert_eq!(pairing(&[vec![7], vec![0, 0]], 1), [None, Some(0)]);
    assert!(pairing(&[], 3).is_empty());
}

#[test]
fn two_prompts_on_one_thing_make_a_second_subject_one_too_many() {
    let [_, p, s] = prompts();
    let found = [(&p, person(0.30)), (&s, person(0.31))];
    let one = things(&found, &rules());
    assert_eq!(one.len(), 1);
    // A subject on each box of the one thing: one of them is a second
    // number, whichever prompts they are listed under.
    let list = [(3, person(0.30)), (7, person(0.31))];
    assert_eq!(surplus(&one, &list, &rules()), [1]);
    // As two things (the boxes 0.04 apart) each takes a subject.
    let found = [(&p, person(0.30)), (&s, person(0.34))];
    let two = things(&found, &rules());
    let list = [(3, person(0.30)), (7, person(0.34))];
    assert!(surplus(&two, &list, &rules()).is_empty());
}
