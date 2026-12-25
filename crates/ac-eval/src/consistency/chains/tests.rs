//! Chains of things and the numbers they had, look by look.

use super::*;
use crate::consistency::Tally;
use crate::consistency::testkit::{PERSON, SPEAKER, mic, person};
use crate::consistency::things::things;

/// One look: the prompts it looked for, the source's tracking subjects
/// (id and box) and the boxes it found, each with its prompt.
#[derive(Debug, Clone)]
struct At {
    /// The prompts looked for.
    queried: Vec<&'static str>,
    /// The tracking subjects.
    subjects: Vec<(u32, Rect)>,
    /// The boxes found.
    found: Vec<(&'static str, Rect)>,
}

/// A look for `queried` at which `subjects` were tracking and that found
/// `found`.
fn at_of(queried: &[&'static str], subjects: &[(u32, Rect)], found: &[(&'static str, Rect)]) -> At {
    At {
        queried: queried.to_vec(),
        subjects: subjects.to_vec(),
        found: found.to_vec(),
    }
}

/// A look for [`PERSON`] at which `subjects` were tracking and that
/// found `found`.
fn at(subjects: &[(u32, Rect)], found: &[Rect]) -> At {
    let found: Vec<(&str, Rect)> = found.iter().map(|b| (PERSON, *b)).collect();
    at_of(&[PERSON], subjects, &found)
}

/// The subjects `(id, box)` as [`Chains::look`] takes them.
fn subjects(list: &[(u32, Rect)]) -> Vec<(SubjectId, Rect)> {
    list.iter().map(|(id, b)| (SubjectId(*id), *b)).collect()
}

/// The prompts the tests use, to borrow from.
fn prompts() -> Vec<QueryId> {
    ["mic", PERSON, SPEAKER].map(|q| QueryId(q.into())).to_vec()
}

/// `name` among `prompts`.
fn prompt<'a>(prompts: &'a [QueryId], name: &str) -> &'a QueryId {
    let found = prompts.iter().find(|q| q.0 == name);
    found.expect("a prompt of the tests")
}

/// Runs `looks` by `rules` and returns what was counted.
fn counted(looks: &[At], rules: &Rules) -> Counts {
    let prompts = prompts();
    let mut counts = Counts::default();
    let mut chains = Chains::default();
    for look in looks {
        let queried: BTreeSet<&QueryId> = look
            .queried
            .iter()
            .chain(look.found.iter().map(|(name, _)| name))
            .map(|name| prompt(&prompts, name))
            .collect();
        let found: Vec<(&QueryId, Rect)> = look
            .found
            .iter()
            .map(|(name, bbox)| (prompt(&prompts, name), *bbox))
            .collect();
        let all = things(&found, rules);
        chains.look(
            &queried,
            &all,
            &subjects(&look.subjects),
            rules,
            &mut counts,
        );
    }
    chains.finish(rules, &mut counts);
    counts
}

/// The chains and new numbers that `counts` holds for the source.
fn whole(mut counts: Counts) -> (u64, u64) {
    let whole = counts.whole();
    (whole.chains, whole.new_numbers)
}

/// The chains and new numbers that `counts` holds in the row of `name`.
fn row(counts: &Counts, name: &str) -> (u64, u64) {
    let row = counts.clone().row(&QueryId(name.into())).to_owned();
    (row.chains, row.new_numbers)
}

/// Runs `looks` by `rules`, and returns the source's chains and their
/// new numbers.
fn run_by(looks: &[At], rules: &Rules) -> (u64, u64) {
    whole(counted(looks, rules))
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

/// The things of one look that found `found`, each a box of [`PERSON`],
/// paired with `list` while their chains held `held`.
fn paired(found: &[Rect], list: &[(u32, Rect)], held: &[Option<SubjectId>]) -> Vec<Option<u32>> {
    let prompts = prompts();
    let rules = Rules::default();
    let found: Vec<(&QueryId, Rect)> = found
        .iter()
        .map(|bbox| (prompt(&prompts, PERSON), *bbox))
        .collect();
    let pairs = pair(&things(&found, &rules), &subjects(list), held, &rules);
    pairs.into_iter().map(|id| id.map(|id| id.0)).collect()
}

#[test]
fn a_still_thing_with_one_subject_is_one_chain_and_no_new_number() {
    assert_eq!(run(&numbers(&[1, 1, 1, 1])), (1, 0));
    // Three looks are enough, two are not.
    assert_eq!(run(&numbers(&[1, 1, 1])), (1, 0));
    assert_eq!(run(&numbers(&[1, 1])), (0, 0));
    assert_eq!(run(&[]), (0, 0));
    // The chain is in the row of the prompt that boxed it, and in no
    // other.
    let counts = counted(&numbers(&[1, 1, 1]), &Rules::default());
    assert_eq!(
        (row(&counts, PERSON), row(&counts, SPEAKER)),
        ((1, 0), (0, 0))
    );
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
fn a_chain_that_two_things_claim_ends() {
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
fn a_thing_that_could_continue_two_chains_continues_neither() {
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
    let id = |n: u32| Some(SubjectId(n));
    assert_eq!(paired(&[x, y], &leaning, &[id(1), id(2)]), [None, Some(2)]);
    assert_eq!(paired(&[x, y], &leaning, &[None, None]), [None, Some(2)]);
    // Had x's chain held subject 2, it would keep it: it is still on x.
    assert_eq!(paired(&[x, y], &leaning, &[id(2), None]), [Some(2), None]);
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
    let id = |n: u32| Some(SubjectId(n));
    let (a, b) = (person(0.30), person(0.37));
    // Subject 1 is on both boxes and closer to a; subject 2 is on a
    // only. Taking the closest pair first would leave b alone.
    let list = [(1, person(0.32)), (2, person(0.27))];
    assert_eq!(paired(&[a, b], &list, &[None, None]), [Some(2), Some(1)]);
    // More things than subjects, and the other way round.
    let one = [(7, person(0.36))];
    assert_eq!(paired(&[a, b], &one, &[None, None]), [None, Some(7)]);
    let three = [(1, person(0.9)), (2, a), (3, person(0.31))];
    assert_eq!(paired(&[a], &three, &[None]), [Some(2)]);
    // A held subject is kept though another is closer, not when it is
    // off the box, and not when it is gone.
    assert_eq!(paired(&[a], &three, &[id(3)]), [Some(3)]);
    assert_eq!(paired(&[a], &three, &[id(1)]), [Some(2)]);
    assert_eq!(paired(&[a], &three, &[id(9)]), [Some(2)]);
    // A list of held subjects shorter than the things holds nobody for
    // the rest.
    assert_eq!(paired(&[a], &three, &[]), [Some(2)]);
    // Nobody on it, nobody at all, nothing found.
    assert_eq!(paired(&[a], &[(1, person(0.6))], &[None]), [None]);
    assert_eq!(paired(&[a], &[], &[None]), [None]);
    assert!(paired(&[], &three, &[]).is_empty());
    // A subject whose box is no box pairs with nothing.
    let bad = [(1, Rect::new(f64::NAN, 0.3, 0.1, 0.4))];
    assert_eq!(paired(&[a], &bad, &[id(1)]), [None]);
}

#[test]
fn no_subject_is_paired_twice_at_a_look() {
    let id = |n: u32| Some(SubjectId(n));
    // One subject on two boxes, both of whose chains held it.
    let (a, b) = (person(0.28), person(0.32));
    let one = [(1, person(0.30))];
    assert_eq!(paired(&[a, b], &one, &[id(1), id(1)]), [Some(1), None]);
    // Unheld, it goes to one of them, never to both.
    let pairs = paired(&[a, b], &one, &[None, None]);
    assert_eq!(pairs.iter().flatten().count(), 1);
}

#[test]
fn a_box_nobody_is_on_has_no_say_in_another_things_subject() {
    // Two subjects with one box on one thing, and something else found
    // far from both. Wherever the detector lists that, the thing's
    // number is the lower id.
    let twins = [(1, thing()), (2, thing())];
    let far = person(0.80);
    assert_eq!(paired(&[thing()], &twins, &[None]), [Some(1)]);
    assert_eq!(
        paired(&[thing(), far], &twins, &[None, None]),
        [Some(1), None]
    );
    assert_eq!(
        paired(&[far, thing()], &twins, &[None, None]),
        [None, Some(1)]
    );
    // Nor has a subject that is on nothing, whatever its id.
    let with_stray = [(1, person(0.55)), (2, thing()), (3, thing())];
    assert_eq!(
        paired(&[far, thing()], &with_stray, &[None, None]),
        [None, Some(2)]
    );
    assert_eq!(
        paired(&[thing(), far], &with_stray, &[None, None]),
        [Some(2), None]
    );
    // A thing that needs the lower id gets it: the most pairs come
    // first.
    let (a, b) = (person(0.30), person(0.37));
    let list = [(1, person(0.34)), (2, person(0.27))];
    assert_eq!(paired(&[a, b], &list, &[None, None]), [Some(2), Some(1)]);
    assert_eq!(paired(&[b, a], &list, &[None, None]), [Some(1), Some(2)]);
}

#[test]
fn a_twins_end_is_no_new_number_wherever_the_detector_lists_another_box() {
    // The thing has subjects 1 and 2 on it with one box, and the store
    // retires the younger one after two looks. The thing never changed
    // its number, whether the look lists the other box before the thing
    // or after it.
    let far = person(0.80);
    for far_first in [false, true] {
        let found = if far_first {
            [far, thing()]
        } else {
            [thing(), far]
        };
        let both = at(&[(1, thing()), (2, thing())], &found);
        let one = at(&[(1, thing())], &found);
        let looks = [both.clone(), both, one.clone(), one];
        // Two chains (the thing and the other box), no new number.
        assert_eq!(run(&looks), (2, 0), "the other box first: {far_first}");
    }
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
    let prompts = prompts();
    let person_prompt = prompt(&prompts, PERSON);
    let queried = BTreeSet::from([person_prompt]);
    let mut counts = Counts::default();
    let mut chains = Chains::default();
    let found = things(&[(person_prompt, thing())], &rules);
    for _ in 0..3 {
        let on_it = subjects(&[(1, thing())]);
        chains.look(&queried, &found, &on_it, &rules, &mut counts);
    }
    // Still going: not counted yet.
    assert_eq!(counts.whole().chains, 0);
    // A look that finds it elsewhere ends it and begins another.
    let elsewhere = things(&[(person_prompt, person(0.7))], &rules);
    chains.look(&queried, &elsewhere, &[], &rules, &mut counts);
    assert_eq!(counts.whole().chains, 1);
    chains.finish(&rules, &mut counts);
    assert_eq!(counts.whole().chains, 1, "the second chain lasted one look");
    // Finishing twice counts nothing twice.
    chains.finish(&rules, &mut counts);
    assert_eq!(whole(counts.clone()), (1, 0));
    // Only the chain counts are touched, for the source and in the row.
    let one = Tally {
        chains: 1,
        ..Tally::default()
    };
    assert_eq!(*counts.whole(), one);
    assert_eq!(*counts.row(person_prompt), one);
}

/// A look for both prompts that found one person under each of the
/// prompts of `under`, with subject `id` on them; nobody for 0.
fn both(under: &[&'static str], id: u32) -> At {
    let found: Vec<(&str, Rect)> = under.iter().map(|name| (*name, thing())).collect();
    let on_it: Vec<(u32, Rect)> = (id > 0).then_some((id, thing())).into_iter().collect();
    at_of(&[PERSON, SPEAKER], &on_it, &found)
}

#[test]
fn a_thing_two_prompts_box_is_one_chain_in_both_their_rows() {
    let two = [PERSON, SPEAKER];
    let looks = [both(&two, 1), both(&two, 1), both(&two, 1)];
    let counts = counted(&looks, &Rules::default());
    // One chain for the source, and in the row of each prompt.
    assert_eq!(
        (row(&counts, PERSON), row(&counts, SPEAKER)),
        ((1, 0), (1, 0))
    );
    assert_eq!(whole(counts), (1, 0));
}

#[test]
fn a_change_of_number_is_counted_once_however_many_prompts_box_the_thing() {
    let two = [PERSON, SPEAKER];
    // The person's subject is retired and another one made in its place,
    // whichever prompts the two are listed under.
    let looks = [
        both(&two, 1),
        both(&two, 1),
        both(&two, 1),
        both(&two, 2),
        both(&two, 2),
        both(&two, 2),
    ];
    let counts = counted(&looks, &Rules::default());
    assert_eq!(
        (row(&counts, PERSON), row(&counts, SPEAKER)),
        ((1, 1), (1, 1))
    );
    assert_eq!(whole(counts), (1, 1), "once for the source");
    // Kept under one number, the thing has none new.
    let kept: Vec<At> = (0..6).map(|_| both(&two, 1)).collect();
    assert_eq!(run(&kept), (1, 0));
}

#[test]
fn a_thing_found_under_another_prompt_at_the_next_look_is_the_same_chain() {
    // Found as a person, then as a speaker only, then as a person again:
    // the boxes coincide, so it is one thing all along.
    let looks = [both(&[PERSON], 1), both(&[SPEAKER], 1), both(&[PERSON], 2)];
    let counts = counted(&looks, &Rules::default());
    assert_eq!(
        (row(&counts, PERSON), row(&counts, SPEAKER)),
        ((1, 1), (1, 1))
    );
    assert_eq!(whole(counts), (1, 1));
    // A speaker's box that does not coincide with the person's (0.05
    // aside is a third) is another thing: three chains of one look.
    let aside = at_of(&[PERSON, SPEAKER], &[], &[(SPEAKER, person(0.35))]);
    assert_eq!(
        run(&[both(&[PERSON], 0), aside, both(&[PERSON], 0)]),
        (0, 0)
    );
}

#[test]
fn a_chain_waits_at_a_look_that_looked_for_none_of_its_prompts() {
    // Every other look is for microphones only and says nothing about
    // the person: their chain goes on over it, and that look is not one
    // of its looks.
    let other = at_of(&["mic"], &[(1, thing())], &[]);
    let looks = [held(1), other.clone(), held(1), other.clone(), held(2)];
    assert_eq!(run(&looks), (1, 1));
    assert_eq!(run(&looks[..4]), (0, 0), "two looks of its own");
    // A look for its prompt that finds nothing ends it.
    let missed = at(&[(1, thing())], &[]);
    let looks = [held(1), other.clone(), held(1), missed, held(1)];
    assert_eq!(run(&looks), (0, 0));
    // The number it held is kept over the wait: subject 1 is still on
    // the thing, so the second subject beside it does not take it.
    let beside = at(&[(1, person(0.33)), (2, thing())], &[thing()]);
    assert_eq!(run(&[held(1), other, beside.clone(), beside]), (1, 0));
}

#[test]
fn a_waiting_chain_that_two_things_claim_ends() {
    // A look for speakers only finds two boxes on the person's last
    // box: it did not look for the person, and still nobody can say
    // which of the two they are.
    let two = [(SPEAKER, person(0.30)), (SPEAKER, person(0.31))];
    let claimed = at_of(&[SPEAKER], &[], &two);
    let looks = [held(1), held(1), held(1), claimed, held(2), held(2)];
    let counts = counted(&looks, &Rules::default());
    // The person's chain of three looks ended there with one number;
    // nothing after it lasts three looks.
    assert_eq!(row(&counts, PERSON), (1, 0));
    assert_eq!(whole(counts), (1, 0));
}

#[test]
fn a_thing_is_paired_with_a_subject_on_any_of_its_boxes() {
    let prompts = prompts();
    let rules = Rules::default();
    // The speaker's box is 0.03 beside the person's; the subject is on
    // the speaker's box and a quarter over the person's.
    let found = [
        (prompt(&prompts, PERSON), person(0.30)),
        (prompt(&prompts, SPEAKER), person(0.33)),
    ];
    let one = things(&found, &rules);
    assert_eq!(one.len(), 1);
    let list = subjects(&[(5, person(0.36))]);
    assert_eq!(pair(&one, &list, &[None], &rules), [Some(SubjectId(5))]);
}
