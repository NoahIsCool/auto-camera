//! Property tests: the director's safety invariants hold for arbitrary input.
//!
//! Each case is a random mode and profile and a random sequence of ticks.
//! Every tick has its own random catalog (sources, kinds, crops, qualities
//! including NaN and out-of-range values, availability, recency), a random
//! program and preview (a listed shot, nothing, or an id that is not listed),
//! a random dwell, a random transition flag and a random clock step, which
//! may go backwards. Candidates are at priority 0, as with one priority
//! everywhere, except in the case that draws a random priority level for
//! each: priority only weighs the turns, so the same invariants must hold.
//! Every candidate has a random settledness, so due takes wait at random:
//! a take held back for it must be one that could have gone (Auto mode,
//! staged, no transition), of a shot less settled than the threshold, with
//! no more than the whole wait left. (That the wait is one for a due take,
//! however the ticks in between turn out, is a scenario in the turn
//! tests; random programs seldom stay for two ticks.) A suggestion below
//! the fallback quality is one whose quality has only just dropped
//! ([`crate::doubt`]): never taken, given doubt as its reason, and with no
//! more than the whole grace left.
//!
//! One more case checks the choice itself against the rule as written: on
//! a fresh director's first tick the suggestion is, of the first tier in
//! the pool, the largest claim, and among equal claims the first listed.
//! Its catalogs draw everything a claim is made of from a few values, so
//! that equal claims are common.

use std::time::Duration;

use ac_core::{Rect, ShotId, SourceId};
use proptest::prelude::*;

use super::{Director, DirectorInput};
use crate::{
    CandidateKind, ContentProfile, DirectorConfig, DirectorDecision, DirectorMode, Reason,
    ShotCandidate, is_jump_cut,
};

/// One random tick.
#[derive(Debug, Clone)]
struct Step {
    /// Candidates, with ids `s0..sN` in order.
    candidates: Vec<ShotCandidate>,
    /// Index of the program shot; past the end means none or unknown.
    program: usize,
    /// Index of the preview shot; past the end means none or unknown.
    preview: usize,
    /// Clock step in milliseconds; negative steps go backwards.
    dt_ms: i64,
    /// How long program has been on air, in milliseconds.
    on_air_ms: u64,
    /// Whether a transition is running.
    in_transition: bool,
}

/// Any quality, including the invalid values the director must tolerate.
fn arb_quality() -> impl Strategy<Value = f32> {
    prop_oneof![
        6 => 0.0f32..=1.0,
        1 => -1.0f32..2.0,
        1 => Just(f32::NAN),
    ]
}

prop_compose! {
    /// A candidate with a placeholder id.
    fn arb_candidate()(
        source in 0u8..3,
        is_wide in any::<bool>(),
        x in -0.1f64..0.9,
        y in -0.1f64..0.9,
        w in -0.05f64..0.8,
        h in -0.05f64..0.8,
        quality in arb_quality(),
        settled in arb_quality(),
        available in prop::bool::weighted(0.8),
        used_ms in prop::option::of(0u64..60_000),
    ) -> ShotCandidate {
        let kind = if is_wide { CandidateKind::Wide } else { CandidateKind::Subject };
        let crop = if is_wide { Rect::FULL } else { Rect::new(x, y, w, h) };
        ShotCandidate {
            id: ShotId(String::new()),
            source: SourceId(format!("cam{source}")),
            kind,
            crop,
            quality,
            settled,
            available,
            recently_used_at: used_ms.map(Duration::from_millis),
            priority: 0,
        }
    }
}

prop_compose! {
    /// A random tick with up to eight candidates.
    fn arb_step()(
        mut candidates in prop::collection::vec(arb_candidate(), 0..8),
        program in 0usize..10,
        preview in 0usize..10,
        dt_ms in prop_oneof![9 => 0i64..800, 1 => -500i64..0],
        on_air_ms in 0u64..30_000,
        in_transition in prop::bool::weighted(0.15),
    ) -> Step {
        for (i, c) in candidates.iter_mut().enumerate() {
            c.id = ShotId(format!("s{i}"));
        }
        Step { candidates, program, preview, dt_ms, on_air_ms, in_transition }
    }
}

prop_compose! {
    /// [`arb_step`] with a random priority level on every candidate, mostly
    /// in the range a studio config gives (0 to 4 levels).
    fn arb_prioritised_step()(
        mut step in arb_step(),
        levels in prop::collection::vec(prop_oneof![8 => 0u8..=4, 1 => any::<u8>()], 8),
    ) -> Step {
        for (c, level) in step.candidates.iter_mut().zip(levels) {
            c.priority = level;
        }
        step
    }
}

/// Any mode.
fn arb_mode() -> impl Strategy<Value = DirectorMode> {
    prop_oneof![
        Just(DirectorMode::Off),
        Just(DirectorMode::Suggest),
        Just(DirectorMode::Auto),
    ]
}

/// Any profile.
fn arb_profile() -> impl Strategy<Value = ContentProfile> {
    prop_oneof![Just(ContentProfile::Talk), Just(ContentProfile::Music)]
}

/// The id at `index`, or `None` / an unlisted id past the end.
fn pick(candidates: &[ShotCandidate], index: usize) -> Option<ShotId> {
    match index.checked_sub(candidates.len()) {
        None => Some(candidates[index].id.clone()),
        Some(0) => Some(ShotId("unlisted".into())),
        Some(_) => None,
    }
}

/// Checks every documented invariant of one decision.
fn check(
    config: &DirectorConfig,
    step: &Step,
    program: Option<&ShotId>,
    preview: Option<&ShotId>,
    decision: &DirectorDecision,
) -> Result<(), TestCaseError> {
    if config.mode == DirectorMode::Off {
        prop_assert_eq!(decision, &DirectorDecision::off());
        return Ok(());
    }
    let Some(s) = &decision.suggestion else {
        prop_assert!(decision.take.is_none());
        prop_assert_eq!(&decision.reason, &Reason::NoCandidate);
        return Ok(());
    };
    prop_assert!(Some(s) != program, "suggested program shot {:?}", s);
    // The director uses the first entry of an id.
    let entry = step.candidates.iter().find(|c| &c.id == s);
    prop_assert!(entry.is_some(), "suggested unlisted shot {:?}", s);
    let entry = entry.unwrap();
    prop_assert!(entry.available, "suggested unavailable shot {:?}", s);
    prop_assert!(entry.has_valid_crop());
    if let Reason::Doubted { remaining } = &decision.reason {
        prop_assert!(
            entry.quality() < config.fallback_quality,
            "held a suggestion that is not in doubt"
        );
        prop_assert!(decision.take.is_none(), "took a shot in doubt");
        prop_assert!(program.is_some(), "held a doubt with nothing on air");
        prop_assert!(*remaining > Duration::ZERO && *remaining <= config.fallback_after);
    } else {
        prop_assert!(entry.quality() >= config.fallback_quality);
    }
    if let Some(p) = program.and_then(|p| step.candidates.iter().find(|c| &c.id == p)) {
        prop_assert!(
            !is_jump_cut(p, entry, config.jump_cut_iou),
            "jump cut to {:?}",
            s
        );
    }
    if let Some(take) = &decision.take {
        prop_assert_eq!(config.mode, DirectorMode::Auto);
        prop_assert!(!step.in_transition, "took during a transition");
        prop_assert_eq!(&take.shot, s);
        // A take that was due, as opposed to one that cannot wait, is of
        // the shot the operator saw on preview.
        if matches!(decision.reason, Reason::Better | Reason::MaxDwell) {
            prop_assert_eq!(preview, Some(s), "took a shot that was not staged");
        }
    }
    if let Reason::Settling { remaining } = &decision.reason {
        prop_assert_eq!(config.mode, DirectorMode::Auto);
        prop_assert!(decision.take.is_none(), "took while settling");
        prop_assert!(!step.in_transition);
        prop_assert_eq!(preview, Some(s), "settling for a shot that is not staged");
        prop_assert!(
            entry.settled() < config.settled_at,
            "waited for a settled shot"
        );
        prop_assert!(*remaining > Duration::ZERO && *remaining <= config.settle_wait);
    }
    Ok(())
}

/// Runs a director with the defaults of `mode` and `profile` over `steps`,
/// checking every decision.
fn run_checked(
    mode: DirectorMode,
    profile: ContentProfile,
    steps: &[Step],
) -> Result<(), TestCaseError> {
    let config = DirectorConfig::new(mode, profile);
    let mut director = Director::new(config.clone()).unwrap();
    let mut now = Duration::from_secs(100);
    for step in steps {
        now = if step.dt_ms >= 0 {
            now + Duration::from_millis(step.dt_ms.unsigned_abs())
        } else {
            now.saturating_sub(Duration::from_millis(step.dt_ms.unsigned_abs()))
        };
        let program = pick(&step.candidates, step.program);
        let preview = pick(&step.candidates, step.preview);
        let decision = director.tick(&DirectorInput {
            now,
            program: program.as_ref(),
            preview: preview.as_ref(),
            program_on_air: Duration::from_millis(step.on_air_ms),
            in_transition: step.in_transition,
            candidates: &step.candidates,
        });
        check(&config, step, program.as_ref(), preview.as_ref(), &decision)?;
    }
    Ok(())
}

prop_compose! {
    /// A candidate made of a few values of everything a claim is made of,
    /// for a tick at 1,000 s: four qualities (one below the fallback
    /// threshold, one below a wide's weight), two priorities, and a last
    /// time on program that is never or 1,000, 500, 100, 50 or 10 s ago.
    /// Crops come from four slots that do not overlap, so only the same
    /// slot of the same source is a jump cut.
    fn arb_level_candidate()(
        source in 0u8..3,
        is_wide in prop::bool::weighted(0.2),
        slot in 0u8..4,
        quality in prop_oneof![Just(1.0f32), Just(0.9f32), Just(0.5f32), Just(0.2f32)],
        available in prop::bool::weighted(0.9),
        used_s in prop::option::of(prop::sample::select(vec![0u64, 500, 900, 950, 990])),
        priority in 0u8..2,
    ) -> ShotCandidate {
        let kind = if is_wide { CandidateKind::Wide } else { CandidateKind::Subject };
        let crop = if is_wide {
            Rect::FULL
        } else {
            Rect::new(0.05 + 0.25 * f64::from(slot), 0.1, 0.2, 0.2)
        };
        ShotCandidate {
            id: ShotId(String::new()),
            source: SourceId(format!("cam{source}")),
            kind,
            crop,
            quality,
            settled: 1.0,
            available,
            recently_used_at: used_s.map(Duration::from_secs),
            priority,
        }
    }
}

/// What step 5 of the director's module docs says the first suggestion of
/// a fresh director is, worked out the long way: `None` when no candidate
/// is eligible. On a first tick every shot is first seen now, so one that
/// was never on program has waited exactly the window it is credited with.
fn expected_first_suggestion(
    config: &DirectorConfig,
    candidates: &[ShotCandidate],
    program: Option<&ShotId>,
    now: Duration,
) -> Option<ShotId> {
    let on_air = program.and_then(|p| candidates.iter().find(|c| &c.id == p));
    let eligible: Vec<(usize, &ShotCandidate)> = candidates
        .iter()
        .enumerate()
        .filter(|(_, c)| {
            c.available
                && c.quality() >= config.fallback_quality
                && Some(&c.id) != program
                && !on_air.is_some_and(|p| is_jump_cut(p, c, config.jump_cut_iou))
        })
        .collect();
    // Nothing on program: the wides, when there is one.
    let wides: Vec<(usize, &ShotCandidate)> = eligible
        .iter()
        .copied()
        .filter(|(_, c)| c.kind == CandidateKind::Wide)
        .collect();
    let pool = if program.is_none() && !wides.is_empty() {
        wides
    } else {
        eligible
    };
    let w = &config.scoring;
    let claim = |c: &ShotCandidate| {
        let level = f64::from(w.priority_ratio).powi(i32::from(c.priority));
        let waited = match c.recently_used_at {
            Some(used) => now - used,
            None => w.variety_window,
        };
        f64::from(c.quality()) * level * waited.as_secs_f64()
    };
    // Subject shots that show their subject at least as well as a wide
    // counts for come before wides, and those before the rest.
    let tier = |c: &ShotCandidate| match c.kind {
        CandidateKind::Subject if c.quality() >= w.wide_weight => 0,
        CandidateKind::Wide => 1,
        CandidateKind::Subject => 2,
    };
    pool.iter()
        .find(|(i, c)| {
            pool.iter().all(|(j, o)| {
                tier(c) < tier(o)
                    || (tier(c) == tier(o)
                        && (claim(c) > claim(o) || (claim(c) == claim(o) && i <= j)))
            })
        })
        .map(|(_, c)| c.id.clone())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(256))]

    #[test]
    fn never_suggests_program_or_unavailable_shots(
        mode in arb_mode(),
        profile in arb_profile(),
        steps in prop::collection::vec(arb_step(), 1..40),
    ) {
        run_checked(mode, profile, &steps)?;
    }

    #[test]
    fn priorities_never_break_the_safety_rules(
        mode in arb_mode(),
        profile in arb_profile(),
        steps in prop::collection::vec(arb_prioritised_step(), 1..40),
    ) {
        run_checked(mode, profile, &steps)?;
    }

    #[test]
    fn the_first_suggestion_is_the_largest_claim_and_among_equals_the_first_listed(
        mode in prop_oneof![Just(DirectorMode::Suggest), Just(DirectorMode::Auto)],
        profile in arb_profile(),
        mut candidates in prop::collection::vec(arb_level_candidate(), 0..10),
        program in 0usize..12,
    ) {
        for (i, c) in candidates.iter_mut().enumerate() {
            c.id = ShotId(format!("s{i}"));
        }
        let config = DirectorConfig::new(mode, profile);
        let mut director = Director::new(config.clone()).unwrap();
        let now = Duration::from_secs(1000);
        let program = pick(&candidates, program);
        let decision = director.tick(&DirectorInput {
            now,
            program: program.as_ref(),
            preview: None,
            program_on_air: Duration::ZERO,
            in_transition: false,
            candidates: &candidates,
        });
        let expected = expected_first_suggestion(&config, &candidates, program.as_ref(), now);
        prop_assert_eq!(decision.suggestion, expected);
    }

    #[test]
    fn same_inputs_give_same_decisions(
        mode in arb_mode(),
        steps in prop::collection::vec(arb_step(), 1..20),
    ) {
        let config = DirectorConfig::new(mode, ContentProfile::Music);
        let mut a = Director::new(config.clone()).unwrap();
        let mut b = Director::new(config).unwrap();
        let mut now = Duration::ZERO;
        for step in &steps {
            now += Duration::from_millis(step.dt_ms.unsigned_abs());
            let program = pick(&step.candidates, step.program);
            let input = DirectorInput {
                now,
                program: program.as_ref(),
                preview: None,
                program_on_air: Duration::from_millis(step.on_air_ms),
                in_transition: step.in_transition,
                candidates: &step.candidates,
            };
            prop_assert_eq!(a.tick(&input), b.tick(&input));
        }
    }
}
