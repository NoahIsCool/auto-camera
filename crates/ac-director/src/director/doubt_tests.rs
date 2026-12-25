//! Scenario tests for doubt (step 6 of the director's module docs): a
//! suggestion whose subject is doubted for a moment keeps its place, is
//! not taken meanwhile, and gives its turn up only when the doubt lasts.
//! What a doubt does to a shot that waits is in [`waiting`].

use std::time::Duration;

use super::test_support::{Sim, director, id, input, stage, subject, tick_time, wide};
use super::{Director, DirectorDecision};
use crate::{ContentProfile, DirectorMode, Reason, ShotCandidate};

mod waiting;

/// Program `a`, and `b` and `c` to choose from, each on a source of its
/// own; `b` shows its subject this well (0 when the tracker doubts it).
fn trio(b_quality: f32) -> Vec<ShotCandidate> {
    vec![
        subject("a", "cam1", 1.0),
        subject("b", "cam2", b_quality),
        subject("c", "cam3", 1.0),
    ]
}

/// One tick of `d` at tick `k` with `a` on program for `on_air` and
/// `preview` staged.
fn tick(
    d: &mut Director,
    k: u64,
    preview: Option<&str>,
    on_air: Duration,
    cands: &[ShotCandidate],
) -> DirectorDecision {
    let (a, preview) = (id("a"), preview.map(id));
    d.tick(&input(
        tick_time(k),
        Some(&a),
        preview.as_ref(),
        on_air,
        cands,
    ))
}

/// The reason for a suggestion that keeps its place `ms` more.
fn doubted(ms: u64) -> Reason {
    Reason::Doubted {
        remaining: Duration::from_millis(ms),
    }
}

/// A second on air: long before any take is due.
const EARLY: Duration = Duration::from_secs(1);
/// A second past the longest dwell of the talk profile: a take is due.
const DUE: Duration = Duration::from_secs(21);

#[test]
fn a_blink_of_doubt_does_not_cost_the_suggestion_its_place() {
    let mut d = director(DirectorMode::Suggest, ContentProfile::Talk);
    // b and c have waited equally; b is listed first and is suggested.
    let first = tick(&mut d, 0, None, EARLY, &trio(1.0));
    assert_eq!(
        (first.suggestion, first.reason),
        (Some(id("b")), Reason::Best)
    );
    // One tick of doubt: c is the only shot in the pool, and b stays.
    let blink = tick(&mut d, 1, Some("b"), EARLY, &trio(0.0));
    assert_eq!(
        (blink.suggestion, blink.reason, blink.take),
        (Some(id("b")), doubted(500), None)
    );
    // Believed again: nothing has changed. (c is level with b, so had b
    // lost its place it could not have won it back.)
    for k in 2..40 {
        let after = tick(&mut d, k, Some("b"), EARLY, &trio(1.0));
        assert_eq!(
            (after.suggestion, after.reason),
            (Some(id("b")), Reason::Best)
        );
    }
}

#[test]
fn a_doubt_just_under_the_fallback_quality_counts_and_one_at_it_does_not() {
    let mut d = director(DirectorMode::Suggest, ContentProfile::Talk);
    tick(&mut d, 0, None, EARLY, &trio(1.0));
    assert_eq!(
        tick(&mut d, 1, None, EARLY, &trio(0.29)).reason,
        doubted(500)
    );
    // At the fallback quality b is eligible: a poor picture, which gives
    // way to c by its tier after the hold like any other.
    let mut d = director(DirectorMode::Suggest, ContentProfile::Talk);
    tick(&mut d, 0, None, EARLY, &trio(1.0));
    let poor = tick(&mut d, 1, None, EARLY, &trio(0.3));
    assert_eq!(
        (poor.suggestion, poor.reason),
        (
            Some(id("b")),
            Reason::Holding {
                challenger: id("c")
            }
        )
    );
}

#[test]
fn nothing_is_taken_while_the_suggestion_is_in_doubt() {
    // A take is due and b is staged, but b's subject may be gone: the take
    // waits for the doubt to end one way or the other.
    let mut d = director(DirectorMode::Auto, ContentProfile::Talk);
    assert_eq!(
        tick(&mut d, 0, None, DUE, &trio(1.0)).reason,
        Reason::AwaitingPreview
    );
    for (k, left) in [(1, 500), (2, 400), (3, 300)] {
        let held = tick(&mut d, k, Some("b"), DUE, &trio(0.0));
        assert_eq!(
            (held.suggestion, held.reason, held.take),
            (Some(id("b")), doubted(left), None),
            "tick {k}"
        );
    }
    let taken = tick(&mut d, 4, Some("b"), DUE, &trio(1.0));
    assert_eq!(taken.reason, Reason::MaxDwell);
    assert_eq!(taken.take.unwrap().shot, id("b"));
}

#[test]
fn a_doubt_that_lasts_gives_the_turn_to_the_next_shot() {
    // The grace is `fallback_after`, half a second: what a shot on program
    // is given before the director falls back from it.
    let mut d = director(DirectorMode::Auto, ContentProfile::Talk);
    tick(&mut d, 0, None, DUE, &trio(1.0));
    for (k, left) in [(1, 500), (2, 400), (3, 300), (4, 200), (5, 100)] {
        let held = tick(&mut d, k, Some("b"), DUE, &trio(0.0));
        assert_eq!((held.reason, held.take), (doubted(left), None), "tick {k}");
    }
    // Then the next shot is suggested, staged first, and taken.
    let next = tick(&mut d, 6, Some("b"), DUE, &trio(0.0));
    assert_eq!(
        (next.suggestion, next.reason, next.take),
        (Some(id("c")), Reason::AwaitingPreview, None)
    );
    let taken = tick(&mut d, 7, Some("c"), DUE, &trio(0.0));
    assert_eq!(taken.reason, Reason::MaxDwell);
    assert_eq!(taken.take.unwrap().shot, id("c"));
}

#[test]
fn doubt_that_comes_and_goes_is_counted_afresh_each_time() {
    // A tracker in doubt on every other tick, as the template tracker is
    // for seconds at a time on a subject that turns: the doubt never
    // lasts, so the suggestion stays, and a due take goes on the first
    // tick the subject is believed.
    let mut d = director(DirectorMode::Suggest, ContentProfile::Talk);
    tick(&mut d, 0, None, EARLY, &trio(1.0));
    for k in 1..100 {
        let quality = if k % 2 == 1 { 0.0 } else { 1.0 };
        let decision = tick(&mut d, k, Some("b"), EARLY, &trio(quality));
        let expected = if k % 2 == 1 {
            doubted(500)
        } else {
            Reason::Best
        };
        assert_eq!(
            (decision.suggestion, decision.reason),
            (Some(id("b")), expected),
            "tick {k}"
        );
    }
    let mut d = director(DirectorMode::Auto, ContentProfile::Talk);
    tick(&mut d, 0, None, DUE, &trio(1.0));
    assert_eq!(tick(&mut d, 1, Some("b"), DUE, &trio(0.0)).take, None);
    let taken = tick(&mut d, 2, Some("b"), DUE, &trio(1.0));
    assert_eq!(taken.take.unwrap().shot, id("b"));
}

#[test]
fn two_shots_in_doubt_by_turns_do_not_hold_a_due_take() {
    // b is believed on even ticks and c on odd ones. Without the grace
    // each tick suggested the other shot while last tick's was staged, and
    // the take that was due never went.
    let mut d = director(DirectorMode::Auto, ContentProfile::Talk);
    let mut preview: Option<String> = None;
    let mut taken = None;
    for k in 0..20 {
        let (b, c) = if k % 2 == 0 { (1.0, 0.0) } else { (0.0, 1.0) };
        let cands = vec![
            subject("a", "cam1", 1.0),
            subject("b", "cam2", b),
            subject("c", "cam3", c),
        ];
        let decision = tick(&mut d, k, preview.as_deref(), DUE, &cands);
        if let Some(take) = decision.take {
            taken = Some((k, take.shot));
            break;
        }
        preview = decision.suggestion.map(|s| s.0);
    }
    assert_eq!(taken, Some((2, id("b"))));
}

#[test]
fn there_is_no_grace_when_the_picture_cannot_wait() {
    // Nothing on program: the suggestion is replaced at once.
    let mut d = director(DirectorMode::Suggest, ContentProfile::Talk);
    let pair = |b_quality| vec![subject("b", "cam2", b_quality), subject("c", "cam3", 1.0)];
    let empty = |d: &mut Director, k, cands: &[ShotCandidate]| {
        d.tick(&input(tick_time(k), None, None, Duration::ZERO, cands))
    };
    assert_eq!(empty(&mut d, 0, &pair(1.0)).suggestion, Some(id("b")));
    let replaced = empty(&mut d, 1, &pair(0.0));
    assert_eq!(
        (replaced.suggestion, replaced.reason),
        (Some(id("c")), Reason::NothingOnAir)
    );
    // Program lost for half a second, and the suggestion in doubt on the
    // tick the director falls back: the fallback goes to the next shot,
    // with a cut, on that tick.
    let mut d = director(DirectorMode::Auto, ContentProfile::Talk);
    let lost = |b_quality| {
        vec![
            subject("a", "cam1", 0.0),
            subject("b", "cam2", b_quality),
            subject("c", "cam3", 1.0),
        ]
    };
    for k in 0..5 {
        let decision = tick(&mut d, k, Some("b"), EARLY, &lost(1.0));
        assert_eq!((decision.suggestion, decision.take), (Some(id("b")), None));
    }
    let fallen = tick(&mut d, 5, Some("b"), EARLY, &lost(0.0));
    assert_eq!(fallen.reason, Reason::Fallback);
    assert_eq!(fallen.take.unwrap().shot, id("c"));
}

#[test]
fn a_suggestion_that_cannot_be_shown_at_all_is_replaced_at_once() {
    // Doubt is about the subject. A shot that is unavailable, has no crop
    // to render, was skipped by the operator or has become a jump cut is
    // out for a reason that waiting does not mend.
    let broken: [fn(&mut ShotCandidate); 2] = [|b| b.available = false, |b| b.crop.w = 0.0];
    for change in broken {
        let mut d = director(DirectorMode::Suggest, ContentProfile::Talk);
        tick(&mut d, 0, None, EARLY, &trio(1.0));
        let mut cands = trio(1.0);
        change(&mut cands[1]);
        let replaced = tick(&mut d, 1, Some("b"), EARLY, &cands);
        assert_eq!(
            (replaced.suggestion, replaced.reason),
            (Some(id("c")), Reason::Best)
        );
    }
    // Skipped, and in doubt as well: still no grace.
    let mut d = director(DirectorMode::Suggest, ContentProfile::Talk);
    tick(&mut d, 0, None, EARLY, &trio(1.0));
    d.skip(id("b"), tick_time(0));
    let replaced = tick(&mut d, 1, Some("b"), EARLY, &trio(0.0));
    assert_eq!(replaced.suggestion, Some(id("c")));
    // A jump cut from what is now on program.
    let mut d = director(DirectorMode::Suggest, ContentProfile::Talk);
    tick(&mut d, 0, None, EARLY, &trio(1.0));
    let mut cands = trio(0.0);
    cands[0].source = cands[1].source.clone();
    let replaced = tick(&mut d, 1, Some("b"), EARLY, &cands);
    assert_eq!(replaced.suggestion, Some(id("c")));
}

#[test]
fn the_grace_is_counted_from_the_tick_after_a_clock_step_back() {
    let mut d = director(DirectorMode::Suggest, ContentProfile::Talk);
    tick(&mut d, 10, None, EARLY, &trio(1.0));
    assert_eq!(
        tick(&mut d, 11, None, EARLY, &trio(0.0)).reason,
        doubted(500)
    );
    assert_eq!(
        tick(&mut d, 13, None, EARLY, &trio(0.0)).reason,
        doubted(300)
    );
    // The clock steps back to tick 2: a whole grace again, counted from
    // there, and not from a time that is now in the future.
    assert_eq!(
        tick(&mut d, 2, None, EARLY, &trio(0.0)).reason,
        doubted(500)
    );
    assert_eq!(
        tick(&mut d, 5, None, EARLY, &trio(0.0)).reason,
        doubted(200)
    );
    let over = tick(&mut d, 7, None, EARLY, &trio(0.0));
    assert_eq!(
        (over.suggestion, over.reason),
        (Some(id("c")), Reason::Best)
    );
}

#[test]
fn a_doubt_in_the_middle_of_a_settling_wait_does_not_restart_it() {
    // One person on stage and the wide on air past its longest dwell. The
    // person's shot is staged, its camera still following them, and their
    // tracker is in doubt on every other tick. The take is half a second
    // late, as for any travelling camera, and goes on the first tick after
    // that on which the subject is believed. (It used to wait for as long
    // as the doubt came and went: four and a half seconds here.)
    let mut d = director(DirectorMode::Auto, ContentProfile::Talk);
    let (w, b) = (id("wide"), id("b"));
    let mut reasons = Vec::new();
    let mut taken_at = None;
    for k in 0..60 {
        let in_doubt = k < 40 && k % 2 == 1;
        let cands = [
            wide("wide", "cam0"),
            ShotCandidate {
                settled: 0.3,
                ..subject("b", "cam0", if in_doubt { 0.0 } else { 1.0 })
            },
        ];
        let on_air = Duration::from_secs(11);
        let decision = d.tick(&input(tick_time(k), Some(&w), Some(&b), on_air, &cands));
        if decision.take.is_some() {
            taken_at = Some(k);
            break;
        }
        reasons.push(decision.reason);
    }
    let settling = |ms| Reason::Settling {
        remaining: Duration::from_millis(ms),
    };
    assert_eq!(
        reasons,
        [
            settling(500),
            doubted(500),
            settling(300),
            doubted(500),
            settling(100),
            doubted(500)
        ]
    );
    assert_eq!(taken_at, Some(6));
}

/// The turns of each of `n` equal shots over `secs` seconds in `profile`,
/// when `s1` is in doubt on the ticks `doubt` names.
fn turns_with_doubt(
    profile: ContentProfile,
    n: usize,
    secs: u64,
    doubt: impl Fn(u64) -> bool,
) -> Vec<usize> {
    let mut sim = Sim::new(director(DirectorMode::Auto, profile), None);
    let mut k = 0;
    sim.run(Duration::from_secs(secs), |_| {
        let mut list = stage(n);
        if doubt(k) {
            list[1].quality = 0.0;
        }
        k += 1;
        list
    });
    (1..=n)
        .map(|i| sim.turns(&format!("s{i}"), Duration::ZERO))
        .collect()
}

/// A fixed sequence of ticks that looks random: true on about `per_mille`
/// ticks in a thousand.
fn now_and_then(k: u64, per_mille: u64) -> bool {
    let mut x = k
        .wrapping_mul(0x9E37_79B9_7F4A_7C15)
        .wrapping_add(0x1234_5678);
    x ^= x >> 29;
    x = x.wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x ^= x >> 32;
    x % 1000 < per_mille
}

#[test]
fn a_shot_whose_tracker_blinks_keeps_its_turns() {
    // Seven shots of twenty seconds; s1's tracker is in doubt for one tick
    // in every fifteen seconds. It has its turns like the rest. (Dropped
    // on its first tick of doubt, it had one turn in 1,400 s against
    // eleven or twelve for each of the others.)
    let talk = turns_with_doubt(ContentProfile::Talk, 7, 1400, |k| k % 150 == 77);
    let (least, most) = (talk.iter().min().unwrap(), talk.iter().max().unwrap());
    assert!(*least >= 9 && most - least <= 1, "{talk:?}");
    // Eleven shots of eight seconds, a tick of doubt every six seconds.
    let music = turns_with_doubt(ContentProfile::Music, 11, 1400, |k| k % 60 == 31);
    let (least, most) = (music.iter().min().unwrap(), music.iter().max().unwrap());
    assert!(*least >= 14 && most - least <= 1, "{music:?}");
    // Doubt at random, on one tick in fifty, from a fixed sequence.
    let random = turns_with_doubt(ContentProfile::Talk, 7, 6000, |k| now_and_then(k, 20));
    let (least, most) = (random.iter().min().unwrap(), random.iter().max().unwrap());
    assert!(*least >= 40 && most - least <= 2, "{random:?}");
}

#[test]
fn a_shot_whose_tracker_blinks_all_the_time_has_the_turns_it_would_have_without() {
    // A tracker in doubt on every other tick, or on three or four ticks in
    // every ten: no doubt lasts half a second, so the shot is as good as
    // any, and has exactly the turns of a run without doubt. (While only
    // the suggestion had its grace, s1 had no turn at all in a hundred
    // minutes of the talk profile under any of the three: in doubt on the
    // tick after each take, when the next shot was chosen, and never
    // eight ticks in a row without doubt to take the lead back.)
    for (profile, n) in [
        (ContentProfile::Talk, 3),
        (ContentProfile::Talk, 7),
        (ContentProfile::Music, 3),
        (ContentProfile::Music, 11),
    ] {
        let clean = turns_with_doubt(profile, n, 1200, |_| false);
        let patterns: [fn(u64) -> bool; 3] = [|k| k % 2 == 1, |k| k % 10 < 3, |k| k % 10 < 4];
        for (i, pattern) in patterns.into_iter().enumerate() {
            let blinking = turns_with_doubt(profile, n, 1200, pattern);
            assert_eq!(blinking, clean, "{profile:?}, {n} shots, pattern {i}");
        }
    }
    // In doubt on one tick in five at random: a run of five such ticks,
    // which would be a doubt that has lasted, comes once an hour or so.
    // The shot has its turns to within one of the others'.
    let random = turns_with_doubt(ContentProfile::Talk, 7, 6000, |k| now_and_then(k, 200));
    let (least, most) = (random.iter().min().unwrap(), random.iter().max().unwrap());
    assert!(random[0] >= 42 && most - least <= 1, "{random:?}");
}

#[test]
fn in_suggest_mode_a_blinking_suggestion_is_not_restaged() {
    // Nobody takes anything: the wide stays on air and whatever is
    // suggested is in doubt for one tick every five seconds. Preview keeps
    // the one shot for the whole minute. (It used to move on at every
    // blink: thirteen different shots staged.)
    let mut d = director(DirectorMode::Suggest, ContentProfile::Talk);
    let w = id("wide");
    let mut staged = Vec::new();
    for k in 0..600 {
        let mut list = stage(4);
        if k % 50 == 49
            && let Some(suggested) = d.suggestion().cloned()
        {
            for c in &mut list {
                if c.id == suggested {
                    c.quality = 0.0;
                }
            }
        }
        let on_air = Duration::from_secs(1);
        let decision = d.tick(&input(tick_time(k), Some(&w), None, on_air, &list));
        if staged.last() != decision.suggestion.as_ref() {
            staged.push(decision.suggestion.unwrap());
        }
    }
    assert_eq!(staged, [id("s1")]);
}
