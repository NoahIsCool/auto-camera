//! Doubt about a shot that waits (step 6 of the director's module docs):
//! a blink costs it neither the choice, nor its lead, nor an early take,
//! and only a doubt that has lasted takes it out of the pool.
//!
//! Most tests here run one scene twice, with and without doubt, in
//! Suggest mode with a fixed program. Nothing feeds back there, so a doubt
//! that changes nothing must leave every tick's suggestion as it was.

use proptest::prelude::*;

use super::*;

/// The second on the media clock at which the scenes here start.
const START: u64 = 100;

/// A subject shot called `name` on a source of its own, `level` priority
/// levels up, last on program `used` seconds into the show.
fn waiting(name: &str, level: u8, used: u64) -> ShotCandidate {
    ShotCandidate {
        priority: level,
        recently_used_at: Some(Duration::from_secs(used)),
        ..subject(name, &format!("cam-{name}"), 1.0)
    }
}

/// Every tick's suggestion and reason over `ticks` ticks from [`START`]
/// in Suggest mode, with `x` on program throughout and `scene(k)` on
/// offer beside it on tick `k`.
fn suggestions(
    ticks: u64,
    scene: impl Fn(u64) -> Vec<ShotCandidate>,
) -> Vec<(Option<String>, Reason)> {
    let mut d = director(DirectorMode::Suggest, ContentProfile::Talk);
    let on_air = id("x");
    (0..ticks)
        .map(|k| {
            let mut cands = vec![subject("x", "cam-x", 1.0)];
            cands.extend(scene(k));
            let now = Duration::from_secs(START) + tick_time(k);
            let decision = d.tick(&input(now, Some(&on_air), None, tick_time(k), &cands));
            (decision.suggestion.map(|s| s.0), decision.reason)
        })
        .collect()
}

/// `shot` with the quality of a subject in doubt when `in_doubt`.
fn doubting(shot: ShotCandidate, in_doubt: bool) -> ShotCandidate {
    ShotCandidate {
        quality: if in_doubt { 0.0 } else { shot.quality },
        ..shot
    }
}

/// The scene of the lead tests: `a` has waited 100 s and `b`, one level
/// up, 70 s; `b` cannot be shown on tick 0, so `a` is the suggestion it
/// has to displace. `b`'s claim passes `a`'s by the margin after 12.5 s,
/// so without doubt `a` is suggested through tick 125, `b` leads and is
/// held off from tick 126, and `b` is suggested from tick 134 (the same
/// scene as in `priority_tests`). `b` is in doubt on the ticks `doubt`
/// names.
fn lead(doubt: impl Fn(u64) -> bool) -> Vec<(Option<String>, Reason)> {
    suggestions(170, |k| {
        let b = ShotCandidate {
            available: k > 0,
            ..doubting(waiting("b", 1, 30), doubt(k))
        };
        vec![waiting("a", 0, 0), b]
    })
}

/// The tick from which `shot` is the suggestion to the end of `run`.
fn suggested_from(run: &[(Option<String>, Reason)], shot: &str) -> usize {
    let last_other = run.iter().rposition(|(s, _)| s.as_deref() != Some(shot));
    last_other.map_or(0, |k| k + 1)
}

#[test]
fn a_shot_in_doubt_on_the_tick_of_the_choice_is_chosen_all_the_same() {
    // Off program since 0, 10 and 15 s: the turn is s's, then b's, then
    // c's, and b is ahead of c by less than the margin. On tick 1 the
    // suggestion s can no longer be shown and b is in doubt for that one
    // tick.
    let scene = |blink: bool| {
        suggestions(40, move |k| {
            let s = ShotCandidate {
                available: k == 0,
                ..waiting("s", 0, 0)
            };
            let b = doubting(waiting("b", 0, 10), blink && k == 1);
            vec![s, b, waiting("c", 0, 15)]
        })
    };
    let (clean, blinked) = (scene(false), scene(true));
    assert_eq!(clean[0], (Some("s".into()), Reason::Best));
    assert!(
        clean[1..]
            .iter()
            .all(|d| d == &(Some("b".into()), Reason::Best))
    );
    // The choice is b with the blink as without it; the tick says why
    // nothing would be taken on it. (Chosen from the shots good on that
    // tick, the suggestion was c, and b, not a margin ahead, never had
    // the place back.)
    assert_eq!(blinked[1], (Some("b".into()), doubted(500)));
    assert_eq!(blinked[2..], clean[2..]);
}

#[test]
fn a_challenger_whose_tracker_blinks_takes_the_lead_all_the_same() {
    let clean = lead(|_| false);
    assert_eq!(suggested_from(&clean, "b"), 134);
    assert_eq!(
        clean[126].1,
        Reason::Holding {
            challenger: id("b")
        }
    );
    // In doubt on every other tick, all the way. Until b is the
    // suggestion nothing differs at all, reasons included: the lead that
    // began on tick 126 is held to tick 134 through four ticks of doubt.
    // (Out of the pool on each of them, b never led for a hold, and a was
    // suggested for good.)
    let blinking = lead(|k| k % 2 == 1);
    assert_eq!(blinking[..134], clean[..134]);
    // From then on b is the suggestion, in doubt or not, and the reason
    // says so on the ticks it is.
    for (k, (suggestion, reason)) in blinking.iter().enumerate().skip(134) {
        assert_eq!(suggestion.as_deref(), Some("b"), "tick {k}");
        let expected = if k % 2 == 1 {
            doubted(500)
        } else {
            Reason::Best
        };
        assert_eq!(reason, &expected, "tick {k}");
    }
    // The lead can be won on a tick of doubt, too: the shot is suggested
    // from that tick and taken on none before it is believed.
    let on_the_tick = lead(|k| k == 134);
    assert_eq!(suggested_from(&on_the_tick, "b"), 134);
    assert_eq!(on_the_tick[134].1, doubted(500));
}

#[test]
fn a_doubt_that_has_lasted_costs_a_waiting_shot_its_lead() {
    let clean = lead(|_| false);
    // Five ticks of doubt in the middle of the hold, 0.4 s from the first
    // to the last: nothing changes on any tick.
    assert_eq!(lead(|k| (128..133).contains(&k)), clean);
    // A sixth: on it the doubt has lasted half a second, b is out of the
    // pool and a is unchallenged. Back on tick 134, b leads afresh and is
    // suggested eight ticks later.
    let lasted = lead(|k| (128..134).contains(&k));
    assert_eq!(lasted[..133], clean[..133]);
    assert_eq!(lasted[133], (Some("a".into()), Reason::Best));
    let holding = Reason::Holding {
        challenger: id("b"),
    };
    for (k, decision) in lasted.iter().enumerate().take(142).skip(134) {
        assert_eq!(decision, &(Some("a".into()), holding.clone()), "tick {k}");
    }
    assert_eq!(suggested_from(&lasted, "b"), 142);
    // A long doubt: b is out from its sixth tick for as long as it lasts.
    let long = lead(|k| (100..150).contains(&k));
    assert!(
        long[105..150]
            .iter()
            .all(|d| d == &(Some("a".into()), Reason::Best))
    );
    assert_eq!(suggested_from(&long, "b"), 158);
}

#[test]
fn a_shot_that_was_never_believed_is_not_held() {
    // b appears in doubt: there is nothing to go by, and it is not on
    // offer until it has been believed once. From then on a blink is a
    // blink.
    let run = suggestions(30, |k| {
        let b = doubting(waiting("b", 2, 0), k < 10 || k == 20);
        vec![waiting("a", 0, 50), b]
    });
    assert!(
        run[..10]
            .iter()
            .all(|d| d == &(Some("a".into()), Reason::Best))
    );
    // Believed on tick 10 with by far the larger claim: held off for the
    // hold, then suggested, through the blink on tick 20.
    assert_eq!(suggested_from(&run, "b"), 18);
    assert_eq!(run[20], (Some("b".into()), doubted(500)));
}

#[test]
fn a_shot_dropped_from_the_list_and_back_in_doubt_is_not_held() {
    // The engine lists a subject's shots while it has the subject. Lost
    // and found again, a shot that comes back in doubt was not believed
    // in this run of listings.
    let run = suggestions(30, |k| {
        let mut scene = vec![waiting("a", 0, 50)];
        if !(5..10).contains(&k) {
            scene.push(doubting(waiting("b", 2, 0), (10..14).contains(&k)));
        }
        scene
    });
    assert!(run[..5].iter().all(|d| d.0.as_deref() == Some("b")));
    // Off the list on ticks 5 to 9, back in doubt on ticks 10 to 13: a
    // stands unchallenged until b is believed, on tick 14.
    assert!(
        run[5..14]
            .iter()
            .all(|d| d == &(Some("a".into()), Reason::Best))
    );
    assert_eq!(suggested_from(&run, "b"), 22);
}

/// One run of the early-take scene: the wide on program for 5 s and one
/// subject shot, staged, that is in doubt on the ticks `doubt` names.
/// Returns the tick and reason of the take.
fn early_take(doubt: impl Fn(u64) -> bool) -> (u64, Reason) {
    let mut d = director(DirectorMode::Auto, ContentProfile::Talk);
    let (w, b) = (id("wide"), id("b"));
    for k in 0..40 {
        let cands = [
            wide("wide", "cam0"),
            doubting(subject("b", "cam1", 1.0), doubt(k)),
        ];
        let on_air = Duration::from_secs(5) + tick_time(k);
        let decision = d.tick(&input(tick_time(k), Some(&w), Some(&b), on_air, &cands));
        if let Some(take) = decision.take {
            assert_eq!(take.shot, b);
            return (k, decision.reason);
        }
    }
    panic!("no take");
}

#[test]
fn an_early_take_is_not_put_off_by_a_blink() {
    // A subject shot is a better picture than the wide: once it has been
    // that for the hold, the director does not wait for the wide's
    // longest dwell.
    assert_eq!(early_take(|_| false), (8, Reason::Better));
    // A blink while the hold runs changes nothing. (It used to start the
    // hold again: the take came on tick 13.)
    assert_eq!(early_take(|k| k == 4), (8, Reason::Better));
    assert_eq!(early_take(|k| k % 2 == 1), (8, Reason::Better));
    // A blink on the tick the take would go puts it off to the next tick
    // the subject is believed.
    assert_eq!(early_take(|k| k == 8), (9, Reason::Better));
    assert_eq!(early_take(|k| (7..11).contains(&k)), (11, Reason::Better));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(64))]

    /// Any pool, any doubts that each end within the grace: the
    /// suggestion of every tick is what it is without them, and so is the
    /// reason on every tick the suggestion is not itself in doubt.
    #[test]
    fn doubts_shorter_than_the_grace_change_no_suggestion(
        shots in prop::collection::vec(
            (
                0u8..=3,
                0u64..=95,
                prop::sample::select(vec![1.0f32, 0.9, 0.8, 0.5, 0.3]),
                // A doubt of `run` ticks every `period` ticks, from tick
                // `from` on; period 0 is no doubt.
                prop::sample::select(vec![0u64, 2, 3, 6, 7, 13]),
                1u64..=5,
                1u64..=12,
            ),
            1..=6,
        ),
    ) {
        let in_doubt = |i: usize, k: u64| {
            let (_, _, _, period, run, from) = shots[i];
            // Five ticks are 0.4 s from first to last: under the grace.
            period != 0 && k >= from && (k - from) % period < run.min(period - 1)
        };
        let scene = |blinks: bool| {
            let shots = &shots;
            suggestions(120, move |k| {
                shots
                    .iter()
                    .enumerate()
                    .map(|(i, (level, used, quality, ..))| {
                        let shot = ShotCandidate {
                            quality: *quality,
                            ..waiting(&format!("s{i}"), *level, *used)
                        };
                        doubting(shot, blinks && in_doubt(i, k))
                    })
                    .collect()
            })
        };
        let (clean, blinked) = (scene(false), scene(true));
        for (k, (with, without)) in blinked.iter().zip(&clean).enumerate() {
            prop_assert_eq!(&with.0, &without.0, "tick {}", k);
            let suggested: Option<usize> = with
                .0
                .as_deref()
                .and_then(|name| name.strip_prefix('s'))
                .and_then(|i| i.parse().ok());
            if suggested.is_some_and(|i| in_doubt(i, k as u64)) {
                prop_assert!(
                    matches!(with.1, Reason::Doubted { .. }),
                    "tick {}: {:?}",
                    k,
                    with.1
                );
            } else {
                prop_assert_eq!(&with.1, &without.1, "tick {}", k);
            }
        }
    }
}
