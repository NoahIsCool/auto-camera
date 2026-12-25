//! Scenario tests for the turns (step 5 of the director's module docs,
//! theory in [`crate::turn`]): shots of one weight go strictly in turn,
//! a shot of more weight comes round sooner and leaves no one out, a
//! newcomer is credited with one window of waiting, and the wide and the
//! poor pictures stand behind every good subject shot.

use std::time::Duration;

use ac_core::{Rect, ShotId};

use super::Director;
use super::test_support::{Sim, director, id, input, stage, subject, tick_time, wide};
use crate::{ContentProfile, DirectorConfig, DirectorMode, Reason, ShotCandidate};

/// The names of `shots`.
fn names(shots: &[ShotId]) -> Vec<&str> {
    shots.iter().map(|s| s.0.as_str()).collect()
}

/// [`stage`] with `levels[i]` as the priority level of subject `i + 1`.
fn ranked_stage(levels: &[u8]) -> Vec<ShotCandidate> {
    let mut list = stage(levels.len());
    for (shot, level) in list.iter_mut().skip(1).zip(levels) {
        shot.priority = *level;
    }
    list
}

/// How many turns each of `weights`' shots has in `run` seconds of a
/// steady rotation whose turns last `turn` seconds each, worked out the
/// long way from the rule alone (*Shares* in [`crate::turn`]): every shot
/// is taken at one level of claim `A`, so a shot of weight `w` is off
/// program for `A / w` between its turns, and the turns of all fill the
/// time, `Σ turn / (A / wᵢ + turn) = 1`.
fn steady_turns(weights: &[f64], turn: f64, run: f64) -> Vec<f64> {
    let filled = |level: f64| -> f64 { weights.iter().map(|w| turn / (level / w + turn)).sum() };
    // `filled` falls as the level rises: bisect for the level at which the
    // turns fill the time exactly.
    let (mut low, mut high) = (0.0, 1.0e9);
    for _ in 0..200 {
        let mid = 0.5 * (low + high);
        if filled(mid) > 1.0 {
            low = mid;
        } else {
            high = mid;
        }
    }
    weights.iter().map(|w| run / (high / w + turn)).collect()
}

#[test]
fn every_equal_shot_has_its_turn_before_any_has_a_second() {
    // Twelve shots of twenty seconds each make a round of four minutes:
    // four times the window of the recency penalty, so at every choice
    // several shots stand level again.
    let mut sim = Sim::new(director(DirectorMode::Auto, ContentProfile::Talk), None);
    sim.run(Duration::from_secs(800), |_| stage(12));
    let order = sim.subject_takes();
    assert!(order.len() >= 36, "{order:?}");
    // The first round is the listing; every later take repeats the take
    // twelve before it, so each round is every shot once.
    let first: Vec<String> = (1..=12).map(|i| format!("s{i}")).collect();
    assert_eq!(names(&order[..12]), first);
    for (i, shot) in order.iter().enumerate().skip(12) {
        assert_eq!(shot, &order[i - 12], "take {i} of {order:?}");
    }
    // The wide is the establishing shot and nothing else: a full shot was
    // always on offer.
    assert_eq!(
        sim.takes.iter().filter(|(_, s, _)| s.0 == "wide").count(),
        1
    );
}

#[test]
fn turns_are_by_time_off_program_not_by_the_listing() {
    // Six shots, listed backwards once each has had its first turn (the
    // listing orders only shots that have waited equally, as those never on
    // program have). The order of the first round holds from then on: it
    // is who waited longest, not who is listed first.
    let mut sim = Sim::new(director(DirectorMode::Auto, ContentProfile::Talk), None);
    sim.run(Duration::from_secs(500), |now| {
        let mut list = stage(6);
        if now >= Duration::from_secs(150) {
            list.reverse();
        }
        list
    });
    let order = sim.subject_takes();
    assert!(order.len() >= 18, "{order:?}");
    assert_eq!(names(&order[..6]), ["s1", "s2", "s3", "s4", "s5", "s6"]);
    for (i, shot) in order.iter().enumerate().skip(6) {
        assert_eq!(shot, &order[i - 6], "take {i} of {order:?}");
    }
}

#[test]
fn a_newcomer_goes_behind_the_shots_that_waited_longer_than_a_window() {
    // Six shots of twenty seconds make a round of two minutes. A seventh
    // subject walks on at 200 s, listed last, and is credited with the
    // window of 60 s: s5 (off program for 96 s by then) and s6 (76 s) have
    // waited longer and go first, s1 (56 s) and the rest have waited less
    // and go after. From then on it waits a whole round, now of seven,
    // like everyone else.
    let appears = Duration::from_secs(200);
    let mut sim = Sim::new(director(DirectorMode::Auto, ContentProfile::Talk), None);
    sim.run(Duration::from_secs(400), |now| {
        let mut list = stage(6);
        if now >= appears {
            list.push(subject("new", "cam9", 1.0));
        }
        list
    });
    let after: Vec<&str> = sim
        .takes
        .iter()
        .filter(|(at, _, _)| *at >= appears)
        .map(|(_, s, _)| s.0.as_str())
        .collect();
    assert_eq!(
        after,
        ["s5", "s6", "new", "s1", "s2", "s3", "s4", "s5", "s6", "new"]
    );
}

#[test]
fn a_newcomer_in_a_short_round_is_next() {
    // Three shots of twenty seconds: no shot is ever off program for a
    // whole window, so a subject that walks on has waited longest of all
    // by its credit. It displaces the shot that was staged (it leads it by
    // more than the margin, for the hold) and is the next take.
    let appears = Duration::from_secs(150);
    let mut sim = Sim::new(director(DirectorMode::Auto, ContentProfile::Talk), None);
    let decisions = sim.run(Duration::from_secs(260), |now| {
        let mut list = stage(3);
        if now >= appears {
            list.push(subject("new", "cam9", 1.0));
        }
        list
    });
    let staged_before = decisions
        .iter()
        .rev()
        .find(|(at, _)| *at < appears)
        .and_then(|(_, d)| d.suggestion.clone())
        .unwrap();
    assert_ne!(staged_before, id("new"));
    let after: Vec<&str> = sim
        .takes
        .iter()
        .filter(|(at, _, _)| *at >= appears)
        .map(|(_, s, _)| s.0.as_str())
        .collect();
    assert_eq!(after[0], "new", "{after:?}");
    // Then it is one of four, each every fourth take.
    assert_eq!(after[4], "new", "{after:?}");
    assert!(after[1..4].iter().all(|s| *s != "new"), "{after:?}");
}

#[test]
fn in_a_long_round_a_subject_that_comes_back_under_new_numbers_does_not_jump_the_queue() {
    // Six steady shots, and a thing the detector finds for forty seconds
    // of every minute, as a new subject each time: a new shot that was
    // never on program. Each has the newcomer's credit and no more. In a
    // round of two minutes that puts it behind the shots that have waited
    // longer than a window, so it has no more turns than a steady shot
    // has, and the steady shots keep their strict turns. (Were newcomers
    // put first, it would be on air every time it came: twice as often as
    // anything that stays. In a round shorter than the window that is
    // what the credit comes to, as the test above shows for one newcomer.)
    let mut sim = Sim::new(director(DirectorMode::Auto, ContentProfile::Talk), None);
    sim.run(Duration::from_secs(1800), |now| {
        let mut list = stage(6);
        let (round, at) = (now.as_secs() / 60, now.as_secs() % 60);
        if at < 40 {
            list.push(subject(&format!("mic{round}"), "cam9", 1.0));
        }
        list
    });
    let comes_and_goes = sim
        .takes
        .iter()
        .filter(|(_, s, _)| s.0.starts_with("mic"))
        .count();
    let steady: Vec<usize> = (1..=6)
        .map(|i| sim.turns(&format!("s{i}"), Duration::ZERO))
        .collect();
    let (least, most) = (steady.iter().min().unwrap(), steady.iter().max().unwrap());
    assert!(comes_and_goes <= *least, "{comes_and_goes}, {steady:?}");
    assert!(*least >= 14 && most - least <= 1, "{steady:?}");
}

#[test]
fn people_side_by_side_with_two_framings_each_share_the_air() {
    // Three people in a row on one camera. Each one's medium (half the
    // picture) overlaps the mediums beside it too much to cut between
    // them; a close (a quarter) overlaps no other shot that much, its own
    // person's medium included. So every shot can be reached from some
    // other, and the six have their turns evenly, with no wide between
    // them. (With the mediums alone the one in the middle is never cut
    // to: *Jump cuts* in `crate::turn`.)
    for profile in [ContentProfile::Talk, ContentProfile::Music] {
        let mut sim = Sim::new(director(DirectorMode::Auto, profile), None);
        sim.run(Duration::from_secs(1800), |_| {
            let mut list = vec![wide("wide", "cam")];
            for i in 0..3 {
                let centre = 0.3 + 0.125 * f64::from(i);
                let mut medium = subject(&format!("p{}-medium", i + 1), "cam", 1.0);
                medium.crop = Rect::new(centre - 0.25, 0.3, 0.5, 0.5);
                let mut close = subject(&format!("p{}-close", i + 1), "cam", 1.0);
                close.crop = Rect::new(centre - 0.125, 0.35, 0.25, 0.25);
                list.extend([medium, close]);
            }
            list
        });
        let from = Duration::from_secs(120);
        let turns: Vec<usize> = (1..=3)
            .flat_map(|i| ["medium", "close"].map(|size| format!("p{i}-{size}")))
            .map(|name| sim.turns(&name, from))
            .collect();
        let (least, most) = (turns.iter().min().unwrap(), turns.iter().max().unwrap());
        assert!(*least >= 10 && most - least <= 2, "{profile:?}: {turns:?}");
        assert_eq!(sim.turns("wide", from), 0, "{profile:?}");
    }
}

#[test]
fn at_the_start_the_heaviest_shots_go_first() {
    // Every shot is a newcomer with the same wait, so the first round goes
    // by weight and, among equal weights, by the listing: s2 and s4 (two
    // levels up), then s3 (one), then s1.
    let mut sim = Sim::new(director(DirectorMode::Auto, ContentProfile::Talk), None);
    sim.run(Duration::from_secs(100), |_| ranked_stage(&[0, 2, 1, 2]));
    let order = sim.subject_takes();
    assert_eq!(names(&order[..4]), ["s2", "s4", "s3", "s1"], "{order:?}");
}

#[test]
fn a_higher_priority_shot_comes_round_sooner_and_starves_no_one() {
    // One subject two levels up among eight: its weight is 2.25 times the
    // others', so it is off program less than half as long between its
    // turns. The other seven still take turns among themselves, each as
    // often as the others.
    let from = Duration::from_secs(300);
    let mut sim = Sim::new(director(DirectorMode::Auto, ContentProfile::Talk), None);
    sim.run(Duration::from_secs(3900), |_| {
        ranked_stage(&[0, 0, 2, 0, 0, 0, 0, 0])
    });
    let lead = sim.turns("s3", from);
    let others: Vec<usize> = [1, 2, 4, 5, 6, 7, 8]
        .iter()
        .map(|i| sim.turns(&format!("s{i}"), from))
        .collect();
    let (least, most) = (others.iter().min().unwrap(), others.iter().max().unwrap());
    // The rule's own arithmetic for a steady rotation gives it 39.6 turns
    // an hour against 20.1 for each of the others. Turns are whole, which
    // makes it every fifth take: after three turns of others its claim
    // (2.25 x 60 s) is still behind theirs (140 s and more), after four
    // (2.25 x 80 s) it is ahead.
    let steady = steady_turns(&[1.0, 1.0, 2.25, 1.0, 1.0, 1.0, 1.0, 1.0], 20.0, 3600.0);
    assert!((steady[2] - 39.6).abs() < 0.1, "{steady:?}");
    assert!((steady[0] - 20.1).abs() < 0.1, "{steady:?}");
    assert!((35..=37).contains(&lead), "{lead} against {others:?}");
    assert!(*least >= 20 && most - least <= 1, "{others:?}");
    // And it never follows itself.
    let order = sim.subject_takes();
    assert!(order.windows(2).all(|w| w[0] != w[1]), "{order:?}");
}

#[test]
fn few_shots_share_more_evenly_than_their_weights() {
    // Turns are whole and the shot on program is never its own successor.
    // Two shots alternate whatever their weights.
    let mut sim = Sim::new(director(DirectorMode::Auto, ContentProfile::Talk), None);
    sim.run(Duration::from_secs(400), |_| ranked_stage(&[4, 0]));
    let order = sim.subject_takes();
    assert!(order.len() >= 18, "{order:?}");
    assert!(order.windows(2).all(|w| w[0] != w[1]), "{order:?}");
    // Of three, the heaviest (five times the weight of each other) has
    // every other turn, and the two light ones share the rest in turn.
    let mut sim = Sim::new(director(DirectorMode::Auto, ContentProfile::Talk), None);
    sim.run(Duration::from_secs(800), |_| ranked_stage(&[0, 4, 0]));
    let order = sim.subject_takes();
    let steady = &names(&order)[4..];
    assert!(steady.len() >= 30, "{order:?}");
    for four in steady.windows(4) {
        let heavy = four.iter().filter(|s| **s == "s2").count();
        let light: Vec<&&str> = four.iter().filter(|s| **s != "s2").collect();
        assert_eq!(heavy, 2, "{order:?}");
        assert!(four[0] != four[1] && light[0] != light[1], "{order:?}");
    }
    // One level is too little to tell among three: the heavier shot would
    // have to follow one of the others at once every time, and its claim
    // off one turn (one and a half times one dwell) never leads the claim
    // of a shot off two. The three go strictly in turn, in both profiles.
    for profile in [ContentProfile::Talk, ContentProfile::Music] {
        let mut sim = Sim::new(director(DirectorMode::Auto, profile), None);
        sim.run(Duration::from_secs(800), |_| ranked_stage(&[1, 0, 0]));
        let order = sim.subject_takes();
        let steady = &names(&order)[3..];
        assert!(steady.len() >= 30, "{profile:?}: {order:?}");
        for (i, shot) in steady.iter().enumerate().skip(3) {
            assert_eq!(shot, &steady[i - 3], "{profile:?}: {order:?}");
        }
        assert!(steady[0] != steady[1] && steady[1] != steady[2] && steady[0] != steady[2]);
    }
}

#[test]
fn among_five_a_shot_two_levels_up_has_every_third_turn_or_every_fourth() {
    // The arithmetic of a steady rotation gives the shot 31.7 % of the
    // turns: between every third (33.3 %) and every fourth (25 %). Turns
    // are whole, and the rotation settles on one of the two for good:
    // which, depends on how the claims stand when each choice is made, a
    // turn ahead of the take.
    let steady = steady_turns(&[2.25, 1.0, 1.0, 1.0, 1.0], 8.0, 1000.0);
    assert!((steady[0] / steady.iter().sum::<f64>() - 0.317).abs() < 0.001);
    for (profile, every) in [(ContentProfile::Music, 4), (ContentProfile::Talk, 3)] {
        let mut sim = Sim::new(director(DirectorMode::Auto, profile), None);
        sim.run(Duration::from_secs(3600), |_| {
            ranked_stage(&[2, 0, 0, 0, 0])
        });
        let order = sim.subject_takes();
        let steady = &names(&order)[10..];
        assert!(steady.len() >= 150, "{profile:?}: {}", steady.len());
        let lead: Vec<usize> = (0..steady.len()).filter(|i| steady[*i] == "s1").collect();
        let gaps: Vec<usize> = lead.windows(2).map(|pair| pair[1] - pair[0]).collect();
        assert!(
            gaps.iter().all(|gap| *gap == every),
            "{profile:?}: {gaps:?}"
        );
        // The four others share the rest in strict turn.
        let others: Vec<&&str> = steady.iter().filter(|s| **s != "s1").collect();
        for (i, shot) in others.iter().enumerate().skip(4) {
            assert_eq!(shot, &others[i - 4], "{profile:?}: {order:?}");
        }
    }
}

/// Runs an hour and five minutes of `levels` (one shot each) with turns of
/// `turn` seconds in `profile`, and checks the turns of the last hour: no
/// shot is left out, a shot never has fewer turns than one of a lower
/// level (give or take one), and every shot's turns are within a sixth and
/// one of the rule's own arithmetic for a steady rotation.
fn check_shares(profile: ContentProfile, turn: f64, levels: &[u8]) {
    let from = Duration::from_secs(300);
    let mut sim = Sim::new(director(DirectorMode::Auto, profile), None);
    sim.run(Duration::from_secs(3900), |_| ranked_stage(levels));
    let turns: Vec<usize> = (1..=levels.len())
        .map(|i| sim.turns(&format!("s{i}"), from))
        .collect();
    let weights: Vec<f64> = levels.iter().map(|l| 1.5_f64.powi(i32::from(*l))).collect();
    let steady = steady_turns(&weights, turn, 3600.0);
    let context = format!("{profile:?} {levels:?}: {turns:?} against {steady:.1?}");
    for (i, (&got, &expected)) in turns.iter().zip(&steady).enumerate() {
        assert!(got >= 3, "s{} is left out. {context}", i + 1);
        let off = (got as f64 - expected).abs();
        assert!(off <= expected / 6.0 + 1.0, "s{}. {context}", i + 1);
        for (j, &other) in turns.iter().enumerate() {
            if levels[i] > levels[j] {
                assert!(got + 1 >= other, "s{} against s{}. {context}", i + 1, j + 1);
            }
        }
    }
    // Every turn was a subject's: the wide stands behind them all.
    assert_eq!(
        sim.takes.iter().filter(|(_, s, _)| s.0 == "wide").count(),
        1,
        "{context}"
    );
}

#[test]
fn in_a_large_pool_no_prompt_is_left_out_and_turns_follow_the_weights() {
    // A band as a stage replay showed it: seven people, two guitarists, a
    // drummer and two guitars, the prompts ranked in that order. With a
    // bonus added per level the seven people filled every minute and the
    // drummer never had a turn.
    let band = [3, 3, 3, 3, 3, 3, 3, 2, 2, 1, 0, 0];
    // A sermon: three people, six things the prompt "speaker" found, two
    // guitars and two microphones. There the guitars and microphones were
    // left out.
    let sermon = [3, 3, 3, 2, 2, 2, 2, 2, 2, 1, 1, 0, 0];
    for (profile, turn) in [(ContentProfile::Music, 8.0), (ContentProfile::Talk, 20.0)] {
        check_shares(profile, turn, &band);
        check_shares(profile, turn, &sermon);
        check_shares(profile, turn, &[0; 9]);
        check_shares(
            profile,
            turn,
            &[4, 3, 3, 2, 2, 2, 1, 1, 1, 1, 0, 0, 0, 0, 0],
        );
    }
}

#[test]
fn a_shot_shown_a_little_less_well_is_not_left_out() {
    // A shot at 0.85 among shots at 0.9 weighs a little less and waits a
    // little longer; it has its turns all the same, with the recency
    // penalty or without. (With a bonus added per level it had none
    // without the penalty: it never stood level with the others.)
    let uneven = |_| {
        let mut list = stage(3);
        list[1].quality = 0.9;
        list[2].quality = 0.9;
        list[3].quality = 0.85;
        list
    };
    let mut config = DirectorConfig::new(DirectorMode::Auto, ContentProfile::Music);
    config.scoring.variety_penalty = 0.0;
    for mut sim in [
        Sim::new(Director::new(config).unwrap(), None),
        Sim::new(director(DirectorMode::Auto, ContentProfile::Music), None),
    ] {
        sim.run(Duration::from_secs(120), uneven);
        let order = sim.subject_takes();
        assert!(order.len() >= 14, "{order:?}");
        for name in ["s1", "s2", "s3"] {
            assert!(sim.turns(name, Duration::ZERO) >= 4, "{order:?}");
        }
    }
}

/// One tick of a fresh Suggest-mode director with subject `x` on program
/// and `others` to choose from; the suggestion.
fn suggested(others: &[ShotCandidate]) -> Option<ShotId> {
    let mut d = director(DirectorMode::Suggest, ContentProfile::Talk);
    let x = id("x");
    let mut cands = vec![subject("x", "cam9", 1.0)];
    cands.extend_from_slice(others);
    d.tick(&input(
        Duration::from_secs(600),
        Some(&x),
        None,
        Duration::ZERO,
        &cands,
    ))
    .suggestion
}

#[test]
fn the_wide_has_its_turn_only_when_no_good_subject_shot_can() {
    // A good subject shot fresh off program goes before a wide that was
    // never on: the wide is the safety shot and waits for no turn.
    let fresh = |quality| ShotCandidate {
        recently_used_at: Some(Duration::from_secs(599)),
        ..subject("b", "cam2", quality)
    };
    let w = wide("wide", "cam0");
    assert_eq!(suggested(&[w.clone(), fresh(1.0)]), Some(id("b")));
    // As good a picture as a wide is good enough, to the last digit.
    assert_eq!(suggested(&[w.clone(), fresh(0.75)]), Some(id("b")));
    // Below that the wide goes first, however long the shot has waited.
    let long_waiting = subject("b", "cam2", 0.74);
    assert_eq!(
        suggested(&[w.clone(), long_waiting.clone()]),
        Some(id("wide"))
    );
    // A poor picture is still better than none: with no wide it has the
    // turn, down to the fallback quality and not below.
    assert_eq!(suggested(&[long_waiting]), Some(id("b")));
    assert_eq!(suggested(&[subject("b", "cam2", 0.3)]), Some(id("b")));
    assert_eq!(suggested(&[subject("b", "cam2", 0.29)]), None);
    // Among wides the turns go by waiting, like among subject shots.
    let used = ShotCandidate {
        recently_used_at: Some(Duration::from_secs(590)),
        ..wide("wide-a", "cam0")
    };
    let never = wide("wide-b", "cam1");
    let poor = subject("b", "cam2", 0.5);
    assert_eq!(suggested(&[used, never, poor]), Some(id("wide-b")));
}

#[test]
fn a_change_of_tier_is_held_like_any_other_lead() {
    // The wide is suggested while the only subject shot shows too little
    // of its subject. When the shot is good again it leads by its tier,
    // and takes the suggestion after the hold of 0.75 s, not before.
    let mut d = director(DirectorMode::Suggest, ContentProfile::Talk);
    let x = id("x");
    let mut tick = |k: u64, b_quality: f32| {
        let cands = [
            subject("x", "cam9", 1.0),
            wide("wide", "cam0"),
            subject("b", "cam2", b_quality),
        ];
        d.tick(&input(tick_time(k), Some(&x), None, tick_time(k), &cands))
    };
    assert_eq!(tick(0, 0.5).suggestion, Some(id("wide")));
    for k in 1..=8 {
        let decision = tick(k, 1.0);
        assert_eq!(decision.suggestion, Some(id("wide")), "tick {k}");
        assert_eq!(
            decision.reason,
            Reason::Holding {
                challenger: id("b")
            }
        );
    }
    assert_eq!(tick(9, 1.0).suggestion, Some(id("b")));
    // And back: a suggestion that turns poor gives way to the wide after
    // the hold, and a dip shorter than the hold changes nothing.
    assert_eq!(tick(10, 0.5).suggestion, Some(id("b")));
    assert_eq!(tick(13, 1.0).reason, Reason::Best);
    for k in 14..=21 {
        assert_eq!(tick(k, 0.5).suggestion, Some(id("b")), "tick {k}");
    }
    assert_eq!(tick(22, 0.5).suggestion, Some(id("wide")));
}
