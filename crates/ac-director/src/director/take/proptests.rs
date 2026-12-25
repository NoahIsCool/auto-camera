//! Property tests of when a due take goes and what it waits for.
//!
//! Each case is a wide and one to three subject shots on cameras of their
//! own, so that no cut is a jump cut and no shot is ever barred. Every
//! subject shot shows its subject for a while and too little of it for a
//! while, over and over, at a pace of its own, and some of the cameras
//! never settle. The margin and the dwell times are random and the run is
//! unattended (Auto mode, takes applied as cuts), so the wide and the
//! poor shots are suggested often, and often a better shot takes the lead
//! just as a take falls due: about two cases in three hold a take that
//! waits for one.
//!
//! The checks go through the record tick by tick and work out the tiers
//! the long way, from what each shot showed on that tick:
//!
//! * From the tick the shot on program has had its longest dwell, every
//!   tick without a take has a reason the rules give, and says so: the
//!   suggestion was not staged yet; or a shot of a better tier led it,
//!   for less than the hold from the first such tick; or its camera had
//!   not settled, for less than the settling wait from the first such
//!   tick.
//! * A take past the longest dwell is of the suggestion that was staged,
//!   and gives the dwell as its reason.
//! * No take, early or late, goes to a suggestion that a shot of a better
//!   tier leads, unless a take of that program shot could have been
//!   waiting for the whole hold.
//! * Takes come at least every longest dwell plus the two waits and the
//!   ticks a new suggestion needs to be staged.

use std::time::Duration;

use proptest::prelude::*;

use super::super::Director;
use super::super::test_support::{Sim, id, subject, wide};
use crate::{
    ContentProfile, DirectorConfig, DirectorDecision, DirectorMode, Dwell, Reason, ShotCandidate,
};

/// The 10 Hz ticks the hold of 0.75 s takes: a lead that starts on one
/// tick has held on the eighth tick after it, and a take that waits for
/// one waits on eight ticks at most.
const HOLD_TICKS: u64 = 8;

/// The ticks of the settling wait of half a second.
const SETTLE_TICKS: u64 = 5;

/// A random stage and configuration.
#[derive(Debug, Clone)]
struct Case {
    /// Each subject shot, `s1` onwards: for how many ticks it shows its
    /// subject and for how many too little of it, by turns; where in that
    /// round it is on tick 0; and whether its camera ever settles.
    shots: Vec<(u64, u64, u64, bool)>,
    /// `DirectorConfig::margin`.
    margin: f32,
    /// Minimum dwell, longest dwell of a wide and of a subject shot, in
    /// tenths of a second.
    dwell: (u64, u64, u64),
}

/// A shot of a [`Case`]: the wide, or subject shot `s{i + 1}`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Shot {
    /// The wide.
    Wide,
    /// Subject shot `s{i + 1}`.
    Subject(usize),
}

impl Case {
    /// True when subject shot `i` shows its subject on tick `k`.
    fn good(&self, i: usize, k: u64) -> bool {
        let (on, off, phase, _) = self.shots[i];
        (k + phase) % (on + off) < on
    }

    /// The candidates of tick `k`: the wide, then the subject shots.
    fn stage(&self, k: u64) -> Vec<ShotCandidate> {
        let mut list = vec![wide("wide", "cam0")];
        for (i, shot) in self.shots.iter().enumerate() {
            let quality = if self.good(i, k) { 1.0 } else { 0.5 };
            let mut c = subject(&format!("s{}", i + 1), &format!("cam{}", i + 1), quality);
            c.settled = if shot.3 { 1.0 } else { 0.0 };
            list.push(c);
        }
        list
    }

    /// The shot called `name` in [`Case::stage`].
    fn shot(name: &str) -> Shot {
        match name.strip_prefix('s') {
            Some(number) => Shot::Subject(number.parse::<usize>().unwrap() - 1),
            None => Shot::Wide,
        }
    }

    /// The tier of `shot` on tick `k` by the documented rule: 0 for a
    /// subject shot that shows its subject, 1 for the wide, 3 for a
    /// subject shot that shows too little.
    fn tier(&self, shot: Shot, k: u64) -> u8 {
        match shot {
            Shot::Wide => 1,
            Shot::Subject(i) if self.good(i, k) => 0,
            Shot::Subject(_) => 3,
        }
    }

    /// True when, with `program` on air on tick `k`, a shot of a better
    /// tier than `shot` could be suggested: every shot but the one on
    /// program can be, since none is ever barred or lost.
    fn outranked(&self, shot: Shot, program: Shot, k: u64) -> bool {
        let subjects = (0..self.shots.len()).map(Shot::Subject);
        std::iter::once(Shot::Wide)
            .chain(subjects)
            .filter(|other| *other != program)
            .any(|other| self.tier(other, k) < self.tier(shot, k))
    }

    /// True when the camera of `shot` settles.
    fn settles(&self, shot: Shot) -> bool {
        match shot {
            Shot::Wide => true,
            Shot::Subject(i) => self.shots[i].3,
        }
    }

    /// The longest dwell of `shot` on program, in ticks.
    fn longest_dwell(&self, shot: Shot) -> u64 {
        match shot {
            Shot::Wide => self.dwell.1,
            Shot::Subject(_) => self.dwell.2,
        }
    }
}

prop_compose! {
    /// A [`Case`]: one to three subject shots that are good for half a
    /// second to six seconds and poor for as long, one in four on a
    /// camera that never settles.
    fn arb_case()(
        shots in prop::collection::vec(
            (5u64..=60, 5u64..=60, 0u64..120, prop::bool::weighted(0.75)),
            1..=3,
        ),
        margin in prop::sample::select(vec![0.0f32, 0.1, 0.25]),
        min in prop::sample::select(vec![10u64, 15]),
        max_wide in prop::sample::select(vec![20u64, 40]),
        max_shot in prop::sample::select(vec![20u64, 30, 50]),
    ) -> Case {
        Case { shots, margin, dwell: (min, max_wide, max_shot) }
    }
}

/// The run of a [`Case`], as recorded.
struct Run {
    /// The decision of every tick; tick `k` is at index `k`.
    decisions: Vec<DirectorDecision>,
    /// Every take: its tick, its shot and its reason.
    takes: Vec<(u64, Shot, Reason)>,
}

impl Run {
    /// Runs `case` for `secs` seconds from an empty program.
    fn of(case: &Case, secs: u64) -> Self {
        let mut config = DirectorConfig::new(DirectorMode::Auto, ContentProfile::Music);
        config.margin = case.margin;
        config.dwell = Dwell {
            min: Duration::from_millis(100 * case.dwell.0),
            max_wide: Duration::from_millis(100 * case.dwell.1),
            max_shot: Duration::from_millis(100 * case.dwell.2),
        };
        let tick_of = |at: Duration| u64::try_from(at.as_millis() / 100).unwrap();
        let mut sim = Sim::new(Director::new(config).unwrap(), None);
        let decisions = sim.run(Duration::from_secs(secs), |now| case.stage(tick_of(now)));
        let takes = sim.takes.iter();
        Self {
            decisions: decisions.into_iter().map(|(_, d)| d).collect(),
            takes: takes
                .map(|(at, shot, why)| (tick_of(*at), Case::shot(&shot.0), why.clone()))
                .collect(),
        }
    }

    /// The shot suggested on tick `k`, if any.
    fn suggested(&self, k: u64) -> Option<Shot> {
        let decision = &self.decisions[usize::try_from(k).unwrap()];
        decision.suggestion.as_ref().map(|s| Case::shot(&s.0))
    }

    /// True when the suggestion of tick `k` was the suggestion of the
    /// tick before as well, and so is on preview.
    fn staged(&self, k: u64) -> bool {
        k > 0 && self.suggested(k).is_some() && self.suggested(k) == self.suggested(k - 1)
    }
}

/// Checks one run against every promise in the module docs.
fn check(case: &Case, run: &Run) -> Result<(), TestCaseError> {
    prop_assert_eq!(
        run.takes.first(),
        Some(&(0, Shot::Wide, Reason::NothingOnAir)),
        "the wide establishes"
    );
    let reason = |k: u64| &run.decisions[usize::try_from(k).unwrap()].reason;
    for pair in run.takes.windows(2) {
        let ((before, program, _), (at, to, why)) = (&pair[0], &pair[1]);
        let (before, at, program, to) = (*before, *at, *program, *to);
        let due = before + case.longest_dwell(program);
        let longest = case.longest_dwell(program) + HOLD_TICKS + SETTLE_TICKS + 3;
        prop_assert!(at - before <= longest, "takes at {before} and {at}");
        prop_assert!(at - before >= case.dwell.0, "takes at {before} and {at}");
        prop_assert_ne!(program, to, "a shot follows itself at tick {}", at);
        prop_assert_eq!(run.suggested(at), Some(to), "the take at tick {}", at);
        // Every tick a due take did not go on has its reason.
        let (mut yielding_since, mut settling_since) = (None, None);
        for k in due..at {
            let suggested = run.suggested(k).expect("a suggestion on every tick");
            let within = |since: &mut Option<u64>, ticks| k - *since.get_or_insert(k) < ticks;
            let explained = match reason(k) {
                Reason::AwaitingPreview => !run.staged(k),
                Reason::Holding { challenger } => {
                    let leader = Case::shot(&challenger.0);
                    case.tier(leader, k) < case.tier(suggested, k)
                        && case.outranked(suggested, program, k)
                        && within(&mut yielding_since, HOLD_TICKS)
                }
                Reason::Settling { .. } => {
                    run.staged(k)
                        && !case.settles(suggested)
                        && within(&mut settling_since, SETTLE_TICKS)
                }
                _ => false,
            };
            prop_assert!(
                explained,
                "the take due at tick {due} did not go at tick {k}: {:?} (taken at {at})",
                reason(k)
            );
        }
        if at >= due {
            prop_assert_eq!(why, &Reason::MaxDwell, "the take at tick {}", at);
            prop_assert!(run.staged(at), "the take at tick {at} was not staged");
        } else {
            prop_assert_eq!(why, &Reason::Better, "the take at tick {}", at);
        }
        // A take that goes although a better shot leads has waited.
        if case.outranked(to, program, at) {
            let first_chance = before + case.dwell.0;
            let waited = (first_chance..=at.saturating_sub(HOLD_TICKS)).any(|k| {
                run.suggested(k)
                    .is_some_and(|shot| case.outranked(shot, program, k))
            });
            prop_assert!(
                waited,
                "{to:?} was taken at tick {at} under a better shot's lead without a wait"
            );
        }
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(96))]

    #[test]
    fn a_due_take_goes_unless_it_waits_for_a_reason_the_rules_give(case in arb_case()) {
        let run = Run::of(&case, 180);
        check(&case, &run)?;
    }
}

/// The scene of the scenario tests with the wide establishing: `s1` shows
/// its subject throughout and `s2` from tick 103, two ticks before the
/// cut from `s1` falls due (taken on tick 25, with a longest dwell of
/// eight seconds).
fn one_late_riser() -> Case {
    Case {
        shots: vec![(1000, 5, 0, true), (897, 103, 897, true)],
        margin: 0.1,
        dwell: (25, 100, 80),
    }
}

#[test]
fn the_checks_pass_a_take_that_waits_for_a_better_shot() {
    // The random cases need not all hold such a take. This one does, so
    // the checks are known to pass a run that has one.
    let case = one_late_riser();
    let run = Run::of(&case, 30);
    check(&case, &run).unwrap();
    let (s1, s2) = (Shot::Subject(0), Shot::Subject(1));
    assert_eq!(
        run.takes[..3],
        [
            (0, Shot::Wide, Reason::NothingOnAir),
            (25, s1, Reason::Better),
            (112, s2, Reason::MaxDwell)
        ]
    );
    let holding = Reason::Holding {
        challenger: id("s2"),
    };
    for k in 105..111 {
        assert_eq!(run.decisions[k].suggestion, Some(id("wide")), "tick {k}");
        assert_eq!(run.decisions[k].reason, holding, "tick {k}");
    }
}

#[test]
fn the_checks_see_a_take_that_did_not_wait() {
    // The same run as a director without the rule would have left it: the
    // wide taken on tick 105, when the cut from `s1` fell due, with `s2`
    // two ticks into its lead.
    let case = one_late_riser();
    let mut run = Run::of(&case, 30);
    run.takes.truncate(2);
    run.takes.push((105, Shot::Wide, Reason::MaxDwell));
    let failure = check(&case, &run).unwrap_err().to_string();
    assert!(failure.contains("without a wait"), "{failure}");
}

#[test]
fn the_checks_see_a_take_that_waits_without_a_reason() {
    // And as a director would have left it that held the cut back although
    // nothing led the wide: `s2` never shows its subject here, and the
    // take of the wide comes a tick after it fell due.
    let mut case = one_late_riser();
    case.shots[1] = (5, 1000, 5, true);
    let mut run = Run::of(&case, 30);
    check(&case, &run).unwrap();
    assert_eq!(run.takes[2], (105, Shot::Wide, Reason::MaxDwell));
    run.takes.truncate(2);
    run.takes.push((106, Shot::Wide, Reason::MaxDwell));
    run.decisions[105].reason = Reason::Best;
    run.decisions[106].suggestion = Some(id("wide"));
    let failure = check(&case, &run).unwrap_err().to_string();
    assert!(failure.contains("did not go at tick 105"), "{failure}");
}
