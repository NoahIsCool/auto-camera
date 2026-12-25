//! Property tests of the rotation as a whole.
//!
//! Each case is a random pool of subject shots that stay on offer, every
//! one with a random priority level and a quality good enough for the
//! first tier, beside a wide and a shot that shows too little of its
//! subject; a random priority ratio and margin; and short random dwell
//! times, so that a run of a few simulated minutes holds hundreds of
//! takes. The run is unattended (Auto mode, takes applied as cuts). Some
//! of the shots have trackers that blink: their subjects are in doubt for
//! a few ticks at a time, at regular intervals, never for as long as the
//! half second after which a doubt is believed ([`crate::doubt`]).
//!
//! The checks replay the run from its record alone (who was suggested on
//! each tick, who was taken when) and work every wait and claim out the
//! long way, from the formula in [`crate::turn`]:
//!
//! * Takes come at least every longest dwell, give or take the ticks on
//!   which a due take cannot go (its shot not staged yet, or in doubt:
//!   [`Case::longest_gap`]), no shot follows itself or is taken on a tick
//!   it is in doubt, and after the establishing shot no take is of the
//!   wide or of the poor shot: they stand behind every good shot.
//! * A shot that became the suggestion had, on that tick, the largest
//!   claim of all the good shots off program, and among equal claims was
//!   the first listed.
//! * No take is of a suggestion that another shot led by the margin for
//!   the whole hold before it. A claim is linear in time, so the ratio of
//!   two claims moves one way only, and a lead at both ends of the hold is
//!   a lead throughout.
//! * Weight never costs a turn: between two turns of one shot, every shot
//!   of at least its weight has a turn.
//! * No shot is left out: a shot that `n` takes in a row have passed over
//!   has waited no longer than the bound proved in [`crate::turn`] (*No
//!   shot is left out*). The bound follows from the three checks above, so
//!   this one also checks the proof.
//!
//! The claims are worked out from each shot's quality as it is when its
//! subject is believed. That every check holds with the blinks in is the
//! point of them: a doubt shorter than the grace changes whose turn it is
//! on no tick.

use std::time::Duration;

use proptest::prelude::*;

use super::Director;
use super::test_support::{Sim, id, stage, subject, tick_time};
use crate::{ContentProfile, DirectorConfig, DirectorDecision, DirectorMode, Dwell, Reason};

/// The 10 Hz ticks the hold of 0.75 s takes: a lead that starts on one
/// tick has held on the eighth tick after it.
const HOLD_TICKS: u64 = 8;

/// A random pool and configuration.
#[derive(Debug, Clone)]
struct Case {
    /// Priority level and quality of each good shot, `s1` onwards.
    shots: Vec<(u8, f32)>,
    /// `ScoreWeights::priority_ratio`.
    ratio: f32,
    /// `DirectorConfig::margin`.
    margin: f32,
    /// Minimum dwell, longest dwell of a wide and of a subject shot, in
    /// tenths of a second.
    dwell: (u64, u64, u64),
    /// The blink of each good shot's tracker, `s1` onwards: in doubt for
    /// `run` ticks in every `period`, shifted by `offset` ticks. A period
    /// of 0, or no entry, is a tracker that never blinks.
    blinks: Vec<(u64, u64, u64)>,
}

impl Case {
    /// True when good shot `x` is in doubt on tick `k`. Every shot is
    /// believed on tick 0, and at least one tick in every period.
    fn in_doubt(&self, x: usize, k: u64) -> bool {
        let Some((period, run, offset)) = self.blinks.get(x).copied() else {
            return false;
        };
        period != 0 && k >= 1 && (k + offset) % period < run.min(period - 1)
    }

    /// The most ticks from one take to the next: the longest dwell, and
    /// the ticks on which a take that is due cannot go.
    ///
    /// A due take is a tick late when its suggestion changed on the tick it
    /// fell due (the new one is staged first), and late for as long as its
    /// shot is in doubt. The two can follow each other, once: a suggestion
    /// in doubt when the take falls due is replaced before it is believed
    /// again (a challenger's lead has lasted its hold), the new one is
    /// staged for a tick, and may then be in doubt for a blink of its own.
    /// A third suggestion would need a hold of its own, which is longer
    /// than a staging and a blink.
    fn longest_gap(&self) -> u64 {
        self.dwell.1.max(self.dwell.2) + 1 + 2 * self.longest_blink()
    }

    /// The longest blink of any shot, in ticks.
    fn longest_blink(&self) -> u64 {
        let blink = |(period, run, _): &(u64, u64, u64)| match period {
            0 => 0,
            period => (*run).min(period - 1),
        };
        self.blinks
            .iter()
            .take(self.shots.len())
            .map(blink)
            .max()
            .unwrap_or(0)
    }
}

prop_compose! {
    /// A [`Case`]: two to eight good shots over five priority levels.
    fn arb_case()(
        shots in prop::collection::vec(
            (0u8..=4, prop::sample::select(vec![1.0f32, 1.0, 0.95, 0.9, 0.8])),
            2..=8,
        ),
        ratio in prop::sample::select(vec![1.0f32, 1.5, 2.0]),
        margin in prop::sample::select(vec![0.0f32, 0.1, 0.25]),
        min in prop::sample::select(vec![10u64, 15]),
        max_wide in prop::sample::select(vec![20u64, 40]),
        max_shot in prop::sample::select(vec![20u64, 30, 50]),
        // Half the trackers never blink; the others are in doubt for one
        // to four ticks (0.3 s from first to last at most, under the
        // grace of half a second) in every two to thirty-one.
        blinks in prop::collection::vec(
            (prop::sample::select(vec![0u64, 0, 0, 0, 2, 3, 7, 31]), 1u64..=4, 0u64..31),
            8,
        ),
    ) -> Case {
        Case { shots, ratio, margin, dwell: (min, max_wide, max_shot), blinks }
    }
}

/// The run of a [`Case`], as recorded.
struct Run {
    /// The decision of every tick; tick `k` is at index `k`.
    decisions: Vec<DirectorDecision>,
    /// Every take: tick and the index of its shot among the good shots
    /// (`None` for the wide and the poor shot).
    takes: Vec<(u64, Option<usize>)>,
    /// The weight of each good shot, by the documented formula.
    weights: Vec<f64>,
    /// The window a shot never on program is credited with.
    window: Duration,
    /// The margin a lead must clear.
    margin: f64,
}

impl Run {
    /// Runs `case` for `secs` seconds.
    fn of(case: &Case, secs: u64) -> Self {
        let mut config = DirectorConfig::new(DirectorMode::Auto, ContentProfile::Music);
        config.scoring.priority_ratio = case.ratio;
        config.margin = case.margin;
        config.dwell = Dwell {
            min: Duration::from_millis(100 * case.dwell.0),
            max_wide: Duration::from_millis(100 * case.dwell.1),
            max_shot: Duration::from_millis(100 * case.dwell.2),
        };
        let window = config.scoring.variety_window;
        let mut sim = Sim::new(Director::new(config).unwrap(), None);
        let shots = case.shots.clone();
        let decisions = sim.run(Duration::from_secs(secs), |now| {
            let k = u64::try_from(now.as_millis() / 100).unwrap();
            let mut list = stage(shots.len());
            for (x, (c, (level, quality))) in list.iter_mut().skip(1).zip(&shots).enumerate() {
                c.priority = *level;
                c.quality = if case.in_doubt(x, k) { 0.0 } else { *quality };
            }
            list.push(subject("poor", "cam-poor", 0.5));
            list
        });
        let index = |name: &str| name.strip_prefix('s').and_then(|i| i.parse::<usize>().ok());
        Self {
            decisions: decisions.into_iter().map(|(_, d)| d).collect(),
            takes: sim
                .takes
                .iter()
                .map(|(at, shot, _)| {
                    let tick = u64::try_from(at.as_millis() / 100).unwrap();
                    (tick, index(&shot.0).map(|i| i - 1))
                })
                .collect(),
            weights: case
                .shots
                .iter()
                .map(|(level, quality)| {
                    f64::from(*quality) * f64::from(case.ratio).powi(i32::from(*level))
                })
                .collect(),
            window,
            margin: f64::from(case.margin),
        }
    }

    /// The good shot on program during tick `k`: the one taken last before
    /// it (a take changes program after its own tick).
    fn program(&self, k: u64) -> Option<usize> {
        let before = self.takes.iter().rev().find(|(at, _)| *at < k)?;
        before.1
    }

    /// How long good shot `x` has waited at tick `k`, as the director is
    /// told it: since it last left program before that tick, or, never
    /// having been on, since tick 0 plus the window.
    fn waited(&self, x: usize, k: u64) -> Duration {
        let left = self
            .takes
            .windows(2)
            .filter(|pair| pair[0].1 == Some(x) && pair[1].0 < k)
            .map(|pair| pair[1].0)
            .next_back();
        match left {
            Some(left) => tick_time(k) - tick_time(left),
            None => tick_time(k) + self.window,
        }
    }

    /// The claim of good shot `x` at tick `k`.
    fn claim(&self, x: usize, k: u64) -> f64 {
        self.weights[x] * self.waited(x, k).as_secs_f64()
    }

    /// True when `x`'s claim leads `s`'s by the margin at tick `k`.
    fn leads(&self, x: usize, s: usize, k: u64) -> bool {
        self.claim(x, k) > self.claim(s, k) * (1.0 + self.margin)
    }

    /// The tick from which good shot `s` has been the suggestion without a
    /// break up to tick `k`.
    fn suggested_since(&self, s: usize, k: u64) -> u64 {
        let name = Some(id(&format!("s{}", s + 1)));
        let mut since = k;
        while since > 0 && self.decisions[usize::try_from(since - 1).unwrap()].suggestion == name {
            since -= 1;
        }
        since
    }
}

/// The bound of *No shot is left out* in [`crate::turn`]: the longest a
/// shot of weight `w` can have waited at the last of `n` takes in a row
/// that passed it over, with `n` shots in the rotation, takes at least
/// every `longest` seconds and `heaviest` the largest weight.
fn longest_wait(n: usize, longest: f64, heaviest: f64, w: f64, margin: f64) -> f64 {
    let hold = 0.1 * HOLD_TICKS as f64;
    (n - 2) as f64 * longest * ((1.0 + margin) * heaviest / w + 1.0) + hold
}

/// Checks one run against every promise in the module docs.
fn check(case: &Case, run: &Run) -> Result<(), TestCaseError> {
    let n = case.shots.len();
    let longest_ticks = case.longest_gap();
    prop_assert_eq!(run.takes.first(), Some(&(0, None)), "the wide establishes");
    for pair in run.takes.windows(2) {
        let ((before, from), (at, to)) = (pair[0], pair[1]);
        prop_assert!(at - before <= longest_ticks, "takes at {before} and {at}");
        prop_assert!(to.is_some(), "the wide or the poor shot taken at tick {at}");
        prop_assert_ne!(from, to, "a shot follows itself at tick {}", at);
        let s = to.unwrap();
        prop_assert!(
            !case.in_doubt(s, at),
            "s{} taken in doubt at tick {at}",
            s + 1
        );
        // The shot was best when it became the suggestion.
        let since = run.suggested_since(s, at);
        let on_air = run.program(since);
        for x in (0..n).filter(|x| *x != s && Some(*x) != on_air) {
            let (mine, theirs) = (run.claim(s, since), run.claim(x, since));
            prop_assert!(
                mine > theirs || (mine == theirs && s < x),
                "s{} became the suggestion at tick {since} with claim {mine}, s{} had {theirs}",
                s + 1,
                x + 1
            );
        }
        // And nothing led it for the whole hold before the take.
        let Some(earlier) = at.checked_sub(HOLD_TICKS).filter(|e| *e >= since) else {
            continue;
        };
        prop_assert_eq!(
            run.program(earlier),
            from,
            "program changed within the hold"
        );
        for x in (0..n).filter(|x| *x != s && Some(*x) != from) {
            prop_assert!(
                !(run.leads(x, s, earlier) && run.leads(x, s, at)),
                "s{} was taken at tick {at} though s{} led it for the hold",
                s + 1,
                x + 1
            );
        }
    }
    // Weight never costs a turn: between two turns of one shot, every
    // shot of at least its weight has had a turn of its own. (At the tick
    // a shot becomes the suggestion no claim is larger than its own, so a
    // shot of at least its weight has waited no longer than it has: that
    // shot left program after it did.)
    let turns: Vec<(usize, usize)> = run
        .takes
        .iter()
        .enumerate()
        .filter_map(|(i, (_, shot))| shot.map(|s| (i, s)))
        .collect();
    for q in 0..n {
        let mine: Vec<usize> = turns.iter().filter(|(_, s)| *s == q).map(|t| t.0).collect();
        for pair in mine.windows(2) {
            for p in (0..n).filter(|p| *p != q && run.weights[*p] >= run.weights[q]) {
                let between = turns
                    .iter()
                    .any(|(i, s)| *s == p && (pair[0]..pair[1]).contains(i));
                prop_assert!(
                    between,
                    "s{} had takes {} and {} with no turn of s{} between them",
                    q + 1,
                    pair[0],
                    pair[1],
                    p + 1
                );
            }
        }
    }
    // No shot is left out.
    let heaviest = run.weights.iter().copied().fold(0.0, f64::max);
    let longest = 0.1 * longest_ticks as f64;
    for x in 0..n {
        let bound = longest_wait(n, longest, heaviest, run.weights[x], run.margin);
        let mut passed_over = 0;
        for (at, shot) in &run.takes[1..] {
            if *shot == Some(x) {
                passed_over = 0;
                continue;
            }
            passed_over += 1;
            let waited = run.waited(x, *at).as_secs_f64();
            prop_assert!(
                passed_over < n || waited <= bound + 1e-9,
                "s{} had waited {waited} s at tick {at}, passed over {passed_over} times; \
                 the bound is {bound} s",
                x + 1
            );
        }
    }
    Ok(())
}

/// How long to run `case` so that the longest wait the bound allows fits
/// in twice over, within two to fifteen minutes.
fn run_secs(case: &Case) -> u64 {
    let weights: Vec<f64> = case
        .shots
        .iter()
        .map(|(level, quality)| f64::from(*quality) * f64::from(case.ratio).powi(i32::from(*level)))
        .collect();
    let heaviest = weights.iter().copied().fold(0.0, f64::max);
    let lightest = weights.iter().copied().fold(f64::INFINITY, f64::min);
    let longest = 0.1 * case.longest_gap() as f64;
    let bound = longest_wait(
        case.shots.len(),
        longest,
        heaviest,
        lightest,
        f64::from(case.margin),
    );
    (2.0 * bound).clamp(120.0, 900.0) as u64
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(48))]

    #[test]
    fn every_take_is_the_shot_whose_turn_it_is_and_no_shot_is_left_out(case in arb_case()) {
        let run = Run::of(&case, run_secs(&case));
        check(&case, &run)?;
    }
}

#[test]
fn trackers_that_blink_all_the_time_change_no_turn() {
    // Six equal shots, five of them with a tracker that blinks in a
    // rhythm of its own, two on every other tick. The rotation is the one
    // of the same shots without a blink, take for take: the same shots in
    // the same order, each take a tick or two later now and then for a
    // shot that was in doubt on the tick it fell due.
    let mut case = Case {
        shots: vec![(0, 1.0); 6],
        ratio: 1.5,
        margin: 0.1,
        dwell: (10, 20, 30),
        blinks: vec![(2, 1, 0), (3, 2, 1), (2, 1, 1), (7, 4, 3), (31, 4, 9)],
    };
    let blinking = Run::of(&case, 600);
    check(&case, &blinking).unwrap();
    let doubted = |d: &DirectorDecision| matches!(d.reason, Reason::Doubted { .. });
    assert!(blinking.decisions.iter().filter(|d| doubted(d)).count() > 500);
    case.blinks.clear();
    let clean = Run::of(&case, 600);
    check(&case, &clean).unwrap();
    let order = |run: &Run| run.takes.iter().map(|(_, shot)| *shot).collect::<Vec<_>>();
    let (with, without) = (order(&blinking), order(&clean));
    let common = with.len().min(without.len());
    assert!(common > 190 && without.len() - with.len() <= 8, "{common}");
    assert_eq!(with[..common], without[..common]);
    let (last, _) = blinking.takes[common - 1];
    let (unhindered, _) = clean.takes[common - 1];
    assert!(last > unhindered && last - unhindered < 2 * common as u64);
}

#[test]
fn shots_of_unequal_weight_keep_every_promise_while_their_trackers_blink() {
    // Five shots over three levels, every tracker blinking. Which shot
    // follows which can differ from the run without blinks, since a take
    // that is a tick late can turn the order of two claims that are
    // nearly level; every take is still the shot whose turn it was, and
    // every shot has its turns.
    let case = Case {
        shots: vec![(2, 1.0), (1, 0.9), (0, 1.0), (0, 0.8), (1, 1.0)],
        ratio: 1.5,
        margin: 0.1,
        dwell: (10, 20, 30),
        blinks: vec![(2, 1, 0), (3, 2, 1), (2, 1, 1), (7, 4, 3), (31, 4, 9)],
    };
    let run = Run::of(&case, 600);
    check(&case, &run).unwrap();
    for x in 0..5 {
        let turns = run.takes.iter().filter(|(_, shot)| *shot == Some(x));
        assert!(turns.count() >= 30, "s{}", x + 1);
    }
}

#[test]
fn the_checks_see_a_shot_that_is_left_out() {
    // The record of a rotation that passes one shot over for good, as the
    // director with a bonus added per level did to the lowest prompts:
    // three shots of which only two ever go on. The checks must refuse it.
    let case = Case {
        shots: vec![(0, 1.0), (0, 1.0), (0, 1.0)],
        ratio: 1.5,
        margin: 0.1,
        dwell: (10, 20, 20),
        blinks: Vec::new(),
    };
    let honest = Run::of(&case, 120);
    assert!(check(&case, &honest).is_ok());
    let mut rigged = Run::of(&case, 120);
    for (_, shot) in &mut rigged.takes {
        if *shot == Some(2) {
            *shot = None;
        }
    }
    // Leaving the third shot's takes out makes them takes of "the wide".
    assert!(check(&case, &rigged).is_err());
    let mut swapped = Run::of(&case, 120);
    let mut flip = false;
    for (_, shot) in &mut swapped.takes[1..] {
        *shot = Some(usize::from(flip));
        flip = !flip;
    }
    // Two shots alternating while the third waits: its claim passes
    // theirs, and it has been passed over ever longer.
    let refused = check(&case, &swapped).unwrap_err().to_string();
    assert!(
        refused.contains("had") || refused.contains("led"),
        "{refused}"
    );
    assert!(matches!(honest.decisions[0].reason, Reason::NothingOnAir));
}
