//! A sequence that was measured on a recorded stage clip: "guitarist"
//! boxing the drummer on a third of the looks
//! ([`crate::shot_queries`], "What was measured"). How many pauses there
//! were of each length is the clip's; their order is made up, with the
//! six long ones spread out, each followed by hits close together, as
//! the count of what one number did to the sequence says they were.

use super::*;

/// The pauses between the 89 hits, in looks that found the drummer
/// without a "guitarist" box; nought is two hits on looks running.
const PAUSES: [u32; 88] = [
    0, 1, 2, 3, 4, 5, 6, 0, 1, 2, 3, 4, 10, 5, 6, 0, 1, 2, 4, 0, 1, 2, 4, 0, 1, 19, 2, 4, 0, 1, 2,
    4, 0, 1, 2, 4, 0, 1, 8, 2, 0, 1, 2, 0, 1, 2, 0, 1, 2, 0, 1, 15, 2, 0, 1, 2, 0, 1, 2, 0, 1, 2,
    0, 1, 14, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 15, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0,
];

/// What was counted on the clip: how many pauses there were of each
/// length, from none to 19 looks. The pauses of no look are the 37 hits
/// that followed a hit.
const COUNTED: [usize; 20] = [
    37, 17, 15, 2, 7, 2, 2, 0, 1, 0, 1, 0, 0, 0, 1, 2, 0, 0, 0, 1,
];

/// Looks that found the drummer before the first hit.
const LEADING: usize = 1;

/// Looks that found the drummer after the last hit.
const TRAILING: usize = 2;

/// The looks of the sequence: true where "guitarist" boxed the drummer.
fn hits() -> Vec<bool> {
    let mut hits = vec![false; LEADING];
    hits.push(true);
    for pause in PAUSES {
        hits.extend((0..pause).map(|_| false));
        hits.push(true);
    }
    hits.extend([false; TRAILING]);
    hits
}

/// [`PAUSES`] is what was counted: 89 hits in 276 looks, and as many
/// pauses of each length.
#[test]
fn the_sequence_is_the_one_that_was_measured() {
    let hits = hits();
    assert_eq!(hits.len(), 276);
    assert_eq!(hits.iter().filter(|&&hit| hit).count(), 89);
    let mut counted = [0; 20];
    for pause in PAUSES {
        counted[pause as usize] += 1;
    }
    assert_eq!(counted, COUNTED);
}

/// The drummer earns the guitarist's shots with the second hit and keeps
/// them to the end: the list of shot queries changes once. Six of the
/// pauses are as long as the window to earn in, or longer, and each of
/// them took the shots away while that number was also the one to stop
/// at; the longest is far from the number that is.
#[test]
fn a_prompt_that_boxes_a_subject_on_a_third_of_the_looks_earns_its_shots_once() {
    let long = PAUSES.iter().filter(|&&pause| pause >= EARN_WITHIN);
    assert_eq!(long.count(), 6);
    assert_eq!(PAUSES.iter().max(), Some(&19));
    let drummer = det("drummer", home());
    let mut s = store();
    let (mut found, mut changes, mut made) = (0, 0, false);
    for (n, hit) in hits().into_iter().enumerate() {
        let mut dets = vec![drummer.clone()];
        if hit {
            dets.push(guitarist(home()));
            found += 1;
        }
        look(&mut s, n as f64, &dets);
        let want: &[&str] = if found < SHOT_LOOKS {
            &["drummer"]
        } else {
            &["drummer", "guitarist"]
        };
        assert_eq!(shots(&s, ONE), want, "look {n}");
        let makes = shots(&s, ONE).len() > 1;
        changes += usize::from(makes != made);
        made = makes;
    }
    assert_eq!((changes, s.len()), (1, 1));
    // Every look found them, and all but the one that admitted them were
    // counted for their aliases.
    assert_eq!(said(&s, ONE).counted, 275);
}
