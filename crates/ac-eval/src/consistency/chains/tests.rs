//! Chains of detections and the numbers they had, look by look.

use super::*;
use crate::consistency::testkit::{mic, person};

/// One look for a query: its tracking subjects (id and box) and the
/// boxes it found.
type At = (Vec<(u32, Rect)>, Vec<Rect>);

/// A look at which `subjects` were tracking and that found `found`.
fn at(subjects: &[(u32, Rect)], found: &[Rect]) -> At {
    (subjects.to_vec(), found.to_vec())
}

/// The subjects `(id, box)` as [`Chains::look`] takes them.
fn subjects(list: &[(u32, Rect)]) -> Vec<(SubjectId, Rect)> {
    list.iter().map(|(id, b)| (SubjectId(*id), *b)).collect()
}

/// Runs `looks` by `rules`, and returns the chains counted and their new
/// numbers.
fn run_by(looks: &[At], rules: &Rules) -> (u64, u64) {
    let mut tally = Tally::default();
    let mut chains = Chains::default();
    for (list, found) in looks {
        chains.look(found, &subjects(list), rules, &mut tally);
    }
    chains.finish(rules, &mut tally);
    (tally.chains, tally.new_numbers)
}

/// [`run_by`] the default rules.
fn run(looks: &[At]) -> (u64, u64) {
    run_by(looks, &Rules::default())
}

/// The thing most tests follow.
fn thing() -> Rect {
    person(0.30)
}

/// A look that found [`thing`] with subject `id` on it; nobody for 0.
fn held(id: u32) -> At {
    match id {
        0 => at(&[], &[thing()]),
        id => at(&[(id, thing())], &[thing()]),
    }
}

/// One look per id of `ids`, each as [`held`].
fn numbers(ids: &[u32]) -> Vec<At> {
    ids.iter().map(|id| held(*id)).collect()
}

#[test]
fn a_still_thing_with_one_subject_is_one_chain_and_no_new_number() {
    assert_eq!(run(&numbers(&[1, 1, 1, 1])), (1, 0));
    // Three looks are enough, two are not.
    assert_eq!(run(&numbers(&[1, 1, 1])), (1, 0));
    assert_eq!(run(&numbers(&[1, 1])), (0, 0));
    assert_eq!(run(&[]), (0, 0));
}

#[test]
fn each_number_beyond_the_first_is_a_new_number() {
    assert_eq!(run(&numbers(&[1, 1, 2])), (1, 1));
    // Back to the first number: the thing had two numbers.
    assert_eq!(run(&numbers(&[1, 2, 1])), (1, 1));
    assert_eq!(run(&numbers(&[1, 2, 3])), (1, 2));
    // Uncovered for a look in between, and back under another number.
    assert_eq!(run(&numbers(&[1, 0, 2])), (1, 1));
    // Back under the same number.
    assert_eq!(run(&numbers(&[1, 0, 1])), (1, 0));
    // A walk-on: nobody on it at its first look.
    assert_eq!(run(&numbers(&[0, 1, 1])), (1, 0));
    // A thing nobody ever covers has a chain and no numbers at all.
    assert_eq!(run(&numbers(&[0, 0, 0, 0, 0])), (1, 0));
}

#[test]
fn a_look_that_misses_the_thing_ends_its_chain() {
    let missed = |id: u32| at(&[(id, thing())], &[]);
    // Two looks, a miss, then three looks under another number: the
    // first chain is too short to count, and the change of number
    // across the gap is not seen.
    let looks = [held(1), held(1), missed(1), held(2), held(2), held(2)];
    assert_eq!(run(&looks), (1, 0));
    // Three looks on either side: two chains.
    let looks = [
        held(1),
        held(1),
        held(1),
        missed(1),
        held(2),
        held(2),
        held(2),
    ];
    assert_eq!(run(&looks), (2, 0));
}

#[test]
fn a_chain_that_two_detections_claim_ends() {
    // Both of the later looks' boxes overlap the thing's last box by two
    // thirds, and each other by 0.43.
    let two = at(&[(1, thing())], &[person(0.28), person(0.32)]);
    let looks = [
        held(1),
        held(1),
        held(1),
        two.clone(),
        two.clone(),
        two.clone(),
    ];
    // The chain of three looks counts; after it every link is
    // ambiguous, so nothing lasts beyond a look.
    assert_eq!(run(&looks), (1, 0));
    assert_eq!(run(&looks[1..]), (0, 0));
}

#[test]
fn a_detection_that_could_continue_two_chains_continues_neither() {
    // Two things whose boxes overlap by 0.11, then one box between
    // them that overlaps each by 0.43.
    let apart = at(&[], &[person(0.26), person(0.34)]);
    let between = at(&[], &[person(0.30)]);
    let looks = [
        apart.clone(),
        apart.clone(),
        apart.clone(),
        between.clone(),
        between.clone(),
        between.clone(),
    ];
    // Both chains end at the fourth look, and the box between them is a
    // third thing from there on.
    assert_eq!(run(&looks), (3, 0));
    assert_eq!(run(&looks[..4]), (2, 0));
}

#[test]
fn a_neighbour_that_leans_over_is_paired_with_its_own_thing() {
    let (x, y) = (person(0.26), person(0.34));
    let both = at(&[(1, x), (2, y)], &[x, y]);
    // Subject 1 is lost for a look, and subject 2's box leans towards
    // its neighbour: it overlaps x by a third, and y by more.
    let leaning = [(2, person(0.31))];
    let looks = [both.clone(), at(&leaning, &[x, y]), both];
    assert_eq!(run(&looks), (2, 0));
    // The pairing itself: the neighbour's own thing takes it, as the
    // chains held their subjects and with nobody held.
    let rules = Rules::default();
    let id = |n: u32| Some(SubjectId(n));
    let lean = subjects(&leaning);
    assert_eq!(pair(&[x, y], &lean, &[id(1), id(2)], &rules), [None, id(2)]);
    assert_eq!(pair(&[x, y], &lean, &[None, None], &rules), [None, id(2)]);
    // Had x's chain held subject 2, it would keep it: it is still on x.
    assert_eq!(pair(&[x, y], &lean, &[id(2), None], &rules), [id(2), None]);
}

#[test]
fn a_chain_keeps_its_subject_while_that_subject_is_on_it() {
    // Two subjects on one thing. On every other look the second one
    // overlaps it better; the chain's own subject is still on it.
    let first = at(&[(1, thing()), (2, person(0.32))], &[thing()]);
    let second = at(&[(1, person(0.33)), (2, thing())], &[thing()]);
    let looks = [first.clone(), second.clone(), first.clone(), second];
    assert_eq!(run(&looks), (1, 0));
    // Once its subject is off it, the chain takes the other.
    let gone = at(&[(1, person(0.60)), (2, thing())], &[thing()]);
    assert_eq!(run(&[first, gone.clone(), gone]), (1, 1));
}

#[test]
fn pairs_are_as_many_as_can_be_and_then_the_closest() {
    let rules = Rules::default();
    let id = |n: u32| Some(SubjectId(n));
    let (a, b) = (person(0.30), person(0.37));
    // Subject 1 is on both boxes and closer to a; subject 2 is on a
    // only. Taking the closest pair first would leave b alone.
    let list = subjects(&[(1, person(0.32)), (2, person(0.27))]);
    assert_eq!(pair(&[a, b], &list, &[None, None], &rules), [id(2), id(1)]);
    // More detections than subjects, and the other way round.
    let one = subjects(&[(7, person(0.36))]);
    assert_eq!(pair(&[a, b], &one, &[None, None], &rules), [None, id(7)]);
    let three = subjects(&[(1, person(0.9)), (2, a), (3, person(0.31))]);
    assert_eq!(pair(&[a], &three, &[None], &rules), [id(2)]);
    // A held subject is kept though another is closer, not when it is
    // off the box, and not when it is gone.
    assert_eq!(pair(&[a], &three, &[id(3)], &rules), [id(3)]);
    assert_eq!(pair(&[a], &three, &[id(1)], &rules), [id(2)]);
    assert_eq!(pair(&[a], &three, &[id(9)], &rules), [id(2)]);
    // A list of held subjects shorter than the detections holds nobody
    // for the rest.
    assert_eq!(pair(&[a], &three, &[], &rules), [id(2)]);
    // Nobody on it, nobody at all, nothing found.
    let far = subjects(&[(1, person(0.6))]);
    assert_eq!(pair(&[a], &far, &[None], &rules), [None]);
    assert_eq!(pair(&[a], &[], &[None], &rules), [None]);
    assert!(pair(&[], &three, &[], &rules).is_empty());
    // A subject whose box is no box pairs with nothing.
    let bad = subjects(&[(1, Rect::new(f64::NAN, 0.3, 0.1, 0.4))]);
    assert_eq!(pair(&[a], &bad, &[id(1)], &rules), [None]);
}

#[test]
fn no_subject_is_paired_twice_at_a_look() {
    let rules = Rules::default();
    let id = |n: u32| Some(SubjectId(n));
    // One subject on two boxes, both of whose chains held it.
    let (a, b) = (person(0.28), person(0.32));
    let one = subjects(&[(1, person(0.30))]);
    let paired = pair(&[a, b], &one, &[id(1), id(1)], &rules);
    assert_eq!(paired, [id(1), None]);
    // Unheld, it goes to one of them, never to both.
    let paired = pair(&[a, b], &one, &[None, None], &rules);
    assert_eq!(paired.iter().flatten().count(), 1);
}

/// One look per box of `boxes`, each found with a subject of its own
/// number on it.
fn renumbered(boxes: &[Rect]) -> Vec<At> {
    boxes
        .iter()
        .zip(1..)
        .map(|(b, id)| at(&[(id, *b)], &[*b]))
        .collect()
}

#[test]
fn a_thing_that_moves_fast_breaks_its_chain_at_every_look() {
    // 0.08 a look: consecutive boxes overlap by 0.11.
    let fast: Vec<Rect> = (0..6).map(|n| person(0.1 + 0.08 * f64::from(n))).collect();
    // A new number at every look, and none of it counted here.
    assert_eq!(run(&renumbered(&fast)), (0, 0));
    // With chains of one look counted, each is a chain of one number.
    let short = Rules {
        chain_looks: 1,
        ..Rules::default()
    };
    assert_eq!(run_by(&renumbered(&fast), &short), (6, 0));
    // 0.04 a look overlaps by 0.43: one chain, five new numbers.
    let slow: Vec<Rect> = (0..6).map(|n| person(0.1 + 0.04 * f64::from(n))).collect();
    assert_eq!(run(&renumbered(&slow)), (1, 5));
}

#[test]
fn a_narrow_thing_is_followed_by_nearness() {
    // A microphone found six thousandths aside on every other look: an
    // overlap of a seventh.
    let here = |id: u32, x: f64| at(&[(id, mic(x))], &[mic(0.500)]);
    let aside = |id: u32, x: f64| at(&[(id, mic(x))], &[mic(0.506)]);
    let looks = [
        here(1, 0.500),
        aside(1, 0.500),
        here(2, 0.503),
        aside(2, 0.503),
    ];
    assert_eq!(run(&looks), (1, 1));
    // By overlap alone every look begins a new chain.
    let wide = Rules {
        narrow_width: 0.0,
        ..Rules::default()
    };
    assert_eq!(run_by(&looks, &wide), (0, 0));
}

#[test]
fn chains_are_counted_when_they_end_and_at_the_finish() {
    let rules = Rules::default();
    let mut tally = Tally::default();
    let mut chains = Chains::default();
    for _ in 0..3 {
        chains.look(&[thing()], &subjects(&[(1, thing())]), &rules, &mut tally);
    }
    // Still going: not counted yet.
    assert_eq!(tally.chains, 0);
    // A look that finds it elsewhere ends it and begins another.
    chains.look(&[person(0.7)], &[], &rules, &mut tally);
    assert_eq!(tally.chains, 1);
    chains.finish(&rules, &mut tally);
    assert_eq!(tally.chains, 1, "the second chain lasted one look");
    // Finishing twice counts nothing twice.
    chains.finish(&rules, &mut tally);
    assert_eq!((tally.chains, tally.new_numbers), (1, 0));
    // Only the chain counts are touched.
    assert_eq!(
        tally,
        Tally {
            chains: 1,
            ..Tally::default()
        }
    );
}
