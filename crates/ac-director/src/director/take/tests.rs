//! Scenario tests of a due take that waits for a better shot (*A due take
//! does not go to a shot that is about to be replaced* in the
//! [take rules](super)): when it waits, for how long, and when not.
//!
//! Every scenario runs at 10 Hz with the music profile: a minimum dwell of
//! 2.5 s (25 ticks), a longest dwell of 8 s for a subject shot (80 ticks)
//! and a hold of 0.75 s, so that a lead that starts on one tick has held
//! on the eighth tick after it.

use std::time::Duration;

use ac_core::ShotId;

use super::super::Director;
use super::super::test_support::{Sim, director, id, input, subject, tick_time, wide};
use crate::{
    ContentProfile, DirectorConfig, DirectorDecision, DirectorMode, Dwell, Reason, ShotCandidate,
};

/// The quality of a shot that shows too little of its subject to be as
/// good a picture as a wide, and enough to go on air.
const POOR: f32 = 0.5;

/// A take: its tick, its shot and its reason.
type Take = (u64, &'static str, Reason);

/// `p` at quality `p`, the wide, and `s` at quality `s`, each on a camera
/// of its own.
fn stage(p: f32, s: f32) -> Vec<ShotCandidate> {
    vec![
        subject("p", "cam1", p),
        wide("wide", "cam0"),
        subject("s", "cam2", s),
    ]
}

/// The reason of a suggestion that is kept while `challenger` leads it.
fn holding(challenger: &str) -> Reason {
    Reason::Holding {
        challenger: id(challenger),
    }
}

/// An unattended run (Auto, music) up to tick `last`, with `p` on program
/// from tick 0 and the candidates of each tick from `cands`: every take
/// as (tick, shot, reason), and the decision of every tick.
fn run(
    last: u64,
    cands: impl FnMut(u64) -> Vec<ShotCandidate>,
) -> (Vec<(u64, String, Reason)>, Vec<DirectorDecision>) {
    run_with(
        director(DirectorMode::Auto, ContentProfile::Music),
        last,
        cands,
    )
}

/// [`run`] with a director of one's own.
fn run_with(
    director: Director,
    last: u64,
    mut cands: impl FnMut(u64) -> Vec<ShotCandidate>,
) -> (Vec<(u64, String, Reason)>, Vec<DirectorDecision>) {
    let tick_of = |at: Duration| u64::try_from(at.as_millis() / 100).unwrap();
    let mut sim = Sim::new(director, Some("p"));
    let decisions = sim.run(tick_time(last), |now| cands(tick_of(now)));
    let takes = sim.takes.iter();
    (
        takes
            .map(|(at, shot, why)| (tick_of(*at), shot.0.clone(), why.clone()))
            .collect(),
        decisions.into_iter().map(|(_, d)| d).collect(),
    )
}

/// Asserts that the takes of a run were exactly `expected`.
#[track_caller]
fn assert_takes(takes: &[(u64, String, Reason)], expected: &[Take]) {
    let takes: Vec<(u64, &str, &Reason)> = takes.iter().map(|(k, s, r)| (*k, &**s, r)).collect();
    let expected: Vec<(u64, &str, &Reason)> =
        expected.iter().map(|(k, s, r)| (*k, *s, r)).collect();
    assert_eq!(takes, expected);
}

#[test]
fn a_cut_that_falls_due_waits_for_a_good_shot_that_leads_the_wide() {
    // `s` shows too little of its subject, so the wide is the suggestion,
    // until tick 78: two ticks before the cut from `p` falls due.
    let (takes, decisions) = run(90, |k| stage(1.0, if k < 78 { POOR } else { 1.0 }));
    // Not the wide at tick 80 and `s` a few seconds later: `s`, once it is
    // the suggestion (tick 86) and staged.
    assert_takes(&takes, &[(87, "s", Reason::MaxDwell)]);
    for (k, d) in decisions.iter().enumerate().take(86).skip(78) {
        assert_eq!(d.suggestion, Some(id("wide")), "tick {k}");
        assert_eq!(d.reason, holding("s"), "tick {k}");
    }
    assert_eq!(decisions[86].reason, Reason::AwaitingPreview);
}

#[test]
fn the_cut_goes_to_the_wide_on_the_tick_the_lead_ends() {
    // `s` is good on ticks 78 to 82 only: the take that fell due on tick
    // 80 has nothing to wait for on tick 83.
    let good = |k: u64| (78..83).contains(&k);
    let (takes, decisions) = run(90, |k| stage(1.0, if good(k) { 1.0 } else { POOR }));
    assert_takes(&takes, &[(83, "wide", Reason::MaxDwell)]);
    assert_eq!(decisions[82].reason, holding("s"));
}

#[test]
fn the_wait_is_one_hold_at_most_however_the_leads_come_and_go() {
    // `s` leads the wide from tick 78, and the take due on tick 80 waits.
    // On tick 83 the lead breaks on a tick the take cannot go either: the
    // wide itself is in doubt. From tick 84 `s` leads again and would be
    // the suggestion on tick 92.
    let stage = |k: u64| {
        let mut list = stage(1.0, if k == 83 || k < 78 { POOR } else { 1.0 });
        if k == 83 {
            list[1].quality = 0.0;
        }
        list
    };
    let (takes, decisions) = run(95, stage);
    assert!(matches!(decisions[83].reason, Reason::Doubted { .. }));
    assert_eq!(decisions[87].reason, holding("s"));
    // The take has waited since tick 80: eight ticks on, it goes.
    assert_takes(&takes, &[(88, "wide", Reason::MaxDwell)]);
}

#[test]
fn the_wait_ends_exactly_a_hold_after_it_began() {
    // The test before with a hold of half a second, which falls on a
    // tick: the take waits from tick 80, the lead breaks on tick 81 and
    // `s` leads again from tick 82, which would make it the suggestion on
    // tick 87.
    let mut config = DirectorConfig::new(DirectorMode::Auto, ContentProfile::Music);
    config.hold = Duration::from_millis(500);
    let stage = |k: u64| {
        let mut list = stage(1.0, if k == 81 || k < 78 { POOR } else { 1.0 });
        if k == 81 {
            list[1].quality = 0.0;
        }
        list
    };
    let (takes, decisions) = run_with(Director::new(config).unwrap(), 90, stage);
    assert_eq!(decisions[84].reason, holding("s"));
    // Five ticks on, not six.
    assert_takes(&takes, &[(85, "wide", Reason::MaxDwell)]);
}

#[test]
fn a_take_for_a_better_picture_waits_as_well() {
    // `p` shows little of its subject, and the wide has been the better
    // picture from the start: that take is due at the minimum dwell, on
    // tick 25. `s` is good from tick 23.
    let (takes, decisions) = run(40, |k| stage(0.4, if k < 23 { POOR } else { 1.0 }));
    assert_eq!(decisions[25].reason, holding("s"));
    assert_takes(&takes, &[(32, "s", Reason::Better)]);
}

#[test]
fn a_lead_within_one_tier_is_no_reason_to_wait() {
    // Two good shots of equal claims: `s`, listed first, is the
    // suggestion. From tick 78 `t` has the higher priority and so the
    // larger claim, and leads `s`.
    let stage = |k: u64| {
        let mut list = stage(1.0, 1.0);
        list.push(subject("t", "cam3", 1.0));
        list[3].priority = u8::from(k >= 78);
        list
    };
    let (takes, decisions) = run(85, stage);
    assert_eq!(decisions[79].reason, holding("t"));
    // The cut falls due on tick 80 and goes: to a shot as good as `t`.
    assert_takes(&takes, &[(80, "s", Reason::MaxDwell)]);
}

#[test]
fn a_wait_ends_with_its_take_and_the_next_take_has_one_of_its_own() {
    // As in the test before last, the take for the better picture waits
    // from tick 25 for `s`. On tick 29 `p` shows its subject again and
    // `s` does not: no take is due any more, and nothing leads the wide.
    // From tick 78 the scene of the first test: that take waits its own
    // six ticks for `s`, the four of the earlier one not counted.
    let stage = |k: u64| {
        let s = (23..29).contains(&k) || k >= 78;
        stage(if k < 29 { 0.4 } else { 1.0 }, if s { 1.0 } else { POOR })
    };
    let (takes, decisions) = run(90, stage);
    assert_eq!(decisions[28].reason, holding("s"));
    assert_eq!(decisions[29].reason, Reason::Best);
    assert_takes(&takes, &[(87, "s", Reason::MaxDwell)]);
}

#[test]
fn a_clock_step_backwards_restarts_the_wait() {
    let mut d = director(DirectorMode::Auto, ContentProfile::Music);
    let (p, w) = (id("p"), id("wide"));
    // `p` on program with the wide staged; one tick at `ms` on the clock.
    let mut tick = |ms: u64, on_air_ms: u64, cands: &[ShotCandidate]| {
        let now = Duration::from_millis(ms);
        let on_air = Duration::from_millis(on_air_ms);
        let decision = d.tick(&input(now, Some(&p), Some(&w), on_air, cands));
        (decision.take.map(|take| take.shot), decision.reason)
    };
    let (before, led) = (stage(1.0, POOR), stage(1.0, 1.0));
    assert_eq!(tick(99_000, 7_000, &before), (None, Reason::Best));
    assert_eq!(tick(99_900, 7_900, &led), (None, holding("s")));
    // The cut falls due and waits for `s`.
    assert_eq!(tick(100_000, 8_000, &led), (None, holding("s")));
    // The clock steps back fifty seconds: the lead of `s` starts again,
    // and so does the wait.
    for ms in [50_000, 50_100, 50_200] {
        assert_eq!(tick(ms, 8_100, &led), (None, holding("s")), "at {ms} ms");
    }
    // The lead breaks on a tick the take cannot go on, as in the test of
    // the longest wait, and starts again.
    let mut in_doubt = before.clone();
    in_doubt[1].quality = 0.0;
    let (take, reason) = tick(50_300, 8_100, &in_doubt);
    assert!(take.is_none() && matches!(reason, Reason::Doubted { .. }));
    for ms in [50_400, 50_500, 50_600, 50_700] {
        assert_eq!(tick(ms, 8_100, &led), (None, holding("s")), "at {ms} ms");
    }
    // A hold after the step the take goes; counted from the stamp of
    // before the step, in the future now, the wait would not end.
    assert_eq!(
        tick(50_800, 8_100, &led),
        (Some(w.clone()), Reason::MaxDwell)
    );
}

#[test]
fn a_new_shot_on_program_restarts_the_wait() {
    // Dwell times of zero make a take due on every tick, also on the
    // first of a shot the operator cut to.
    let mut config = DirectorConfig::new(DirectorMode::Auto, ContentProfile::Music);
    config.dwell = Dwell {
        min: Duration::ZERO,
        max_wide: Duration::ZERO,
        max_shot: Duration::ZERO,
    };
    let mut d = Director::new(config).unwrap();
    let w = id("wide");
    // One tick with `program` on air, the wide and `s` beside it, and
    // `staged` on preview.
    let mut tick = |k: u64, program: &str, staged: Option<&str>, wide_q: f32, s: f32| {
        let mut cands = stage(1.0, s);
        cands[0].id = id(program);
        cands[1].quality = wide_q;
        let (program, staged) = (id(program), staged.map(id));
        let on_air = Duration::ZERO;
        let decision = d.tick(&input(
            tick_time(k),
            Some(&program),
            staged.as_ref(),
            on_air,
            &cands,
        ));
        (decision.take.map(|take| take.shot), decision.reason)
    };
    // Nothing staged yet, so the first take cannot go.
    assert_eq!(
        tick(0, "p", None, 1.0, POOR),
        (None, Reason::AwaitingPreview)
    );
    // `s` leads the wide and the take waits for it.
    assert_eq!(tick(1, "p", Some("wide"), 1.0, 1.0), (None, holding("s")));
    // The operator cuts to `q`. The take that is due of `q` waits anew.
    assert_eq!(tick(2, "q", Some("wide"), 1.0, 1.0), (None, holding("s")));
    // The lead breaks on a tick the take cannot go on (the wide is in
    // doubt) and starts again.
    let (take, reason) = tick(3, "q", Some("wide"), 0.0, POOR);
    assert!(take.is_none() && matches!(reason, Reason::Doubted { .. }));
    for k in 4..10 {
        let waiting = tick(k, "q", Some("wide"), 1.0, 1.0);
        assert_eq!(waiting, (None, holding("s")), "tick {k}");
    }
    // Eight ticks after the cut, not after the first wait began.
    let gone = tick(10, "q", Some("wide"), 1.0, 1.0);
    assert_eq!(gone, (Some(w.clone()), Reason::MaxDwell));
}

#[test]
fn a_take_that_waits_for_a_better_shot_says_so_whether_staged_or_not() {
    let mut d = director(DirectorMode::Auto, ContentProfile::Music);
    let p = id("p");
    let mut tick = |k: u64, on_air_ms: u64, staged: Option<&str>, s: f32| {
        let staged = staged.map(id);
        let on_air = Duration::from_millis(on_air_ms);
        let cands = stage(1.0, s);
        let decision = d.tick(&input(
            tick_time(k),
            Some(&p),
            staged.as_ref(),
            on_air,
            &cands,
        ));
        (decision.take.map(|take| take.shot), decision.reason)
    };
    assert_eq!(tick(0, 7_900, Some("wide"), POOR), (None, Reason::Best));
    // The cut falls due with `s` in the lead and something else staged:
    // the take waits for `s` first of all, and its wait is counted from
    // here.
    assert_eq!(tick(1, 8_000, Some("p2"), 1.0), (None, holding("s")));
}

#[test]
fn a_take_that_cannot_wait_does_not() {
    // No wide here. `p` is lost from tick 10, and half a second later the
    // director falls back to `x`, the only other shot it has suggested: a
    // poor picture. `s` turned up on tick 13 and leads `x`, but the
    // picture cannot wait the six ticks more that its lead needs.
    let stage = |k: u64| {
        let mut list = vec![
            subject("p", "cam1", if k < 10 { 1.0 } else { 0.0 }),
            subject("x", "cam2", POOR),
        ];
        if k >= 13 {
            list.push(subject("s", "cam3", 1.0));
        }
        list
    };
    let (takes, decisions) = run(20, stage);
    assert_eq!(decisions[15].suggestion, Some(id("x")));
    assert_takes(&takes, &[(15, "x", Reason::Fallback)]);
}

/// `p` on program, a wide that is on offer on the ticks `wide_on` says,
/// and `x`: a poor picture on a camera that never settles.
fn unsettled(wide_on: impl Fn(u64) -> bool) -> impl FnMut(u64) -> Vec<ShotCandidate> {
    move |k| {
        let mut x = subject("x", "cam2", POOR);
        x.settled = 0.0;
        let mut w = wide("wide", "cam0");
        w.available = wide_on(k);
        vec![subject("p", "cam1", 1.0), w, x]
    }
}

/// The reason of a due take that waits `ms` more for its camera.
fn settling(ms: u64) -> Reason {
    Reason::Settling {
        remaining: Duration::from_millis(ms),
    }
}

#[test]
fn a_take_that_was_settling_waits_a_whole_hold_for_a_better_shot() {
    // The take due on tick 80 waits for the camera of `x`. From tick 83
    // a wide is on offer, leads `x` and stays: the take waits for it from
    // there, although it has waited three ticks already, and takes it
    // when it is the suggestion (tick 91) and staged.
    let (takes, decisions) = run(95, unsettled(|k| k >= 83));
    assert_eq!(decisions[82].reason, settling(300));
    assert_eq!(decisions[90].reason, holding("wide"));
    assert_takes(&takes, &[(92, "wide", Reason::MaxDwell)]);
}

#[test]
fn a_take_that_waited_for_a_better_shot_still_waits_for_its_camera() {
    // A wide leads `x` on ticks 78 to 82, and the take due on tick 80
    // waits for it. Then the wide is gone, and the camera of `x` has its
    // whole half second from there.
    let (takes, decisions) = run(95, unsettled(|k| (78..83).contains(&k)));
    assert_eq!(decisions[82].reason, holding("wide"));
    assert_eq!(decisions[83].reason, settling(500));
    assert_takes(&takes, &[(88, "x", Reason::MaxDwell)]);
}

#[test]
fn the_settling_wait_runs_on_while_a_take_waits_for_a_better_shot() {
    // The only shot beside `p` is `x`, a poor picture on a camera that
    // never settles: the take due on tick 80 waits for it, for half a
    // second at most. On ticks 83 to 86 a wide is on offer and leads `x`,
    // and the take waits for the wide instead.
    let (takes, decisions) = run(95, unsettled(|k| (83..87).contains(&k)));
    assert_eq!(decisions[82].reason, settling(300));
    assert_eq!(decisions[86].reason, holding("wide"));
    // The wide is gone on tick 87 and the half second is long over: `x`
    // goes on air without a second wait of its own.
    assert_takes(&takes, &[(87, "x", Reason::MaxDwell)]);
}

#[test]
fn a_new_shot_on_program_restarts_the_wait_for_a_camera_too() {
    // Dwell times of zero again, so that a take is due on the first tick
    // of a shot the operator cut to. The only shot beside program is `x`,
    // on a camera that never settles.
    let mut config = DirectorConfig::new(DirectorMode::Auto, ContentProfile::Music);
    config.dwell = Dwell {
        min: Duration::ZERO,
        max_wide: Duration::ZERO,
        max_shot: Duration::ZERO,
    };
    let mut d = Director::new(config).unwrap();
    let x = id("x");
    let mut tick = |k: u64, program: &str, staged: bool| {
        let mut cands = unsettled(|_| false)(k);
        cands[0].id = id(program);
        let program = id(program);
        let decision = d.tick(&input(
            tick_time(k),
            Some(&program),
            staged.then_some(&x),
            Duration::ZERO,
            &cands,
        ));
        (decision.take.map(|take| take.shot), decision.reason)
    };
    assert_eq!(tick(0, "p", false), (None, Reason::AwaitingPreview));
    assert_eq!(tick(1, "p", true), (None, settling(500)));
    assert_eq!(tick(2, "p", true), (None, settling(400)));
    // The operator cuts to `q`. The take that is due of `q` gives the
    // camera of `x` a half second of its own.
    for (k, ms) in [(3, 500), (4, 400), (5, 300), (6, 200), (7, 100)] {
        assert_eq!(tick(k, "q", true), (None, settling(ms)), "tick {k}");
    }
    assert_eq!(tick(8, "q", true), (Some(x.clone()), Reason::MaxDwell));
}

/// One tick of `d` in a show with `p` on program for `on_air_ms` and
/// `staged` on preview: the shot taken, if any, and the reason.
fn tick_with(
    d: &mut Director,
    k: u64,
    on_air_ms: u64,
    staged: &str,
    cands: &[ShotCandidate],
) -> (Option<ShotId>, Reason) {
    let (p, staged) = (id("p"), id(staged));
    let on_air = Duration::from_millis(on_air_ms);
    let decision = d.tick(&input(tick_time(k), Some(&p), Some(&staged), on_air, cands));
    (decision.take.map(|take| take.shot), decision.reason)
}

#[test]
fn a_spell_in_another_mode_ends_the_wait_for_a_better_shot() {
    let mut d = director(DirectorMode::Auto, ContentProfile::Music);
    let (before, led) = (stage(1.0, POOR), stage(1.0, 1.0));
    assert_eq!(
        tick_with(&mut d, 0, 7_900, "wide", &before),
        (None, Reason::Best)
    );
    // The cut falls due with `s` in the lead, and waits for it.
    for k in [1, 2] {
        let waiting = tick_with(&mut d, k, 7_900 + 100 * k, "wide", &led);
        assert_eq!(waiting, (None, holding("s")), "tick {k}");
    }
    // The operator has the director only suggest for a tick, on which the
    // lead of `s` ends as well. No take is due there, so the wait is over.
    d.set_mode(DirectorMode::Suggest);
    assert_eq!(
        tick_with(&mut d, 3, 8_200, "wide", &before),
        (None, Reason::Best)
    );
    // Back on auto `s` leads again, and the take waits a whole hold from
    // here: with the wait of tick 1 still running it would go to the wide
    // on tick 9.
    d.set_mode(DirectorMode::Auto);
    for k in 4..12 {
        let waiting = tick_with(&mut d, k, 7_900 + 100 * k, "wide", &led);
        assert_eq!(waiting, (None, holding("s")), "tick {k}");
    }
    assert_eq!(
        tick_with(&mut d, 12, 9_100, "wide", &led),
        (None, Reason::AwaitingPreview)
    );
    assert_eq!(
        tick_with(&mut d, 13, 9_200, "s", &led),
        (Some(id("s")), Reason::MaxDwell)
    );
}

#[test]
fn a_spell_in_another_mode_ends_the_wait_for_a_camera() {
    let mut d = director(DirectorMode::Auto, ContentProfile::Music);
    // The take that is due waits for the camera of `x`, which is staged.
    let cands = unsettled(|_| false)(0);
    for (k, ms) in [(0, 500), (1, 400)] {
        let waiting = tick_with(&mut d, k, 8_000 + 100 * k, "x", &cands);
        assert_eq!(waiting, (None, settling(ms)), "tick {k}");
    }
    // One tick of suggesting only, where no take is due: back on auto the
    // camera has its whole half second again.
    d.set_mode(DirectorMode::Suggest);
    assert_eq!(
        tick_with(&mut d, 2, 8_200, "x", &cands),
        (None, Reason::Best)
    );
    d.set_mode(DirectorMode::Auto);
    for (k, ms) in [(3, 500), (4, 400), (5, 300), (6, 200), (7, 100)] {
        let waiting = tick_with(&mut d, k, 8_000 + 100 * k, "x", &cands);
        assert_eq!(waiting, (None, settling(ms)), "tick {k}");
    }
    assert_eq!(
        tick_with(&mut d, 8, 8_800, "x", &cands),
        (Some(id("x")), Reason::MaxDwell)
    );
}
