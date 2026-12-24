//! Property tests: the switcher's health guard and tally hold for any
//! sequence of presses.
//!
//! Each case is a random sequence of operator presses and clock ticks over
//! five shots (`s0..s4`), with a random set of shots that are never
//! available (dead) and, per step, a random set of further shots that are
//! unavailable at that step only, so a shot can fail between the press that
//! queued a take of it and the end of the transition, when the take fires,
//! and between the start of a transition and a Cut that cuts it short.
//!
//! "Program shows a shot" means the shot is on air or on its way: it is the
//! program shot, or the incoming shot of a running transition. After every
//! step:
//!
//! * a shot only starts being shown when it is available at that step, so
//!   no dead shot is ever shown and no dead shot is ever lit;
//! * no step raises the exposure of a shot that is unavailable at that
//!   step, except a tick or a lever move carrying on the transition that
//!   was already running, whose shots were checked when it started
//!   ([`carried`]). Bus membership alone cannot see a press that lands a
//!   shot already on its way, such as a Cut under the first half of a dip,
//!   where the incoming shot goes from no exposure to the whole picture;
//! * tally equals exposure: a shot is lit red exactly when its exposure is
//!   above zero, and green exactly when it is on preview and not red;
//! * exposure, worked out from the buses, equals each shot's share of the
//!   picture [`Switcher::output`] describes (the base, less the overlay's
//!   opacity, and the overlay);
//! * a refused press changes nothing; nothing is queued outside a
//!   transition; a dropped take was dropped for its own shot, which is
//!   unavailable at that step and stays on preview;
//! * numbers that are none are never taken up: a T-bar position that is not
//!   finite is refused, a time step that is not a positive finite number of
//!   seconds changes nothing, and a mix or a dip with such a duration is
//!   refused. Among them or not, every exposure and every opacity of the
//!   picture stays a number in `0.0..=1.0`.

use std::collections::HashSet;

use ac_core::ShotId;
use proptest::prelude::*;

use super::{Output, SwitchError, Switcher, Transition, TransitionKind};

/// Shots in play.
const SHOTS: usize = 5;

/// One press or tick.
#[derive(Debug, Clone)]
enum Op {
    /// Stage shot `i`.
    Stage(usize),
    /// Cut.
    Cut,
    /// Cut now to shot `i`.
    CutTo(usize),
    /// Auto.
    Auto,
    /// Move the T-bar to a position, possibly out of range or no number.
    TBar(f64),
    /// Advance the clock by `dt` seconds, possibly zero or no time at all.
    Tick(f64),
    /// Select a transition kind and duration, possibly no duration at all.
    Select(TransitionKind, f64),
}

/// One step: a press and which further shots are unavailable meanwhile.
#[derive(Debug, Clone)]
struct Step {
    /// The press.
    op: Op,
    /// Bit `i` set: shot `i` is unavailable at this step.
    failing: u8,
}

/// The id of shot `i`.
fn shot(i: usize) -> ShotId {
    ShotId(format!("s{i}"))
}

/// Any transition kind.
fn arb_kind() -> impl Strategy<Value = TransitionKind> {
    prop_oneof![
        Just(TransitionKind::Cut),
        Just(TransitionKind::Mix),
        Just(TransitionKind::Dip),
    ]
}

/// A number that is neither a position nor a length of time.
fn arb_no_number() -> impl Strategy<Value = f64> {
    prop_oneof![Just(f64::NAN), Just(f64::INFINITY), Just(f64::NEG_INFINITY),]
}

/// Any T-bar position: mostly in or just out of range, sometimes no number.
fn arb_position() -> impl Strategy<Value = f64> {
    prop_oneof![6 => -0.2f64..1.2, 1 => arb_no_number()]
}

/// Any time step or duration: `usual` mostly, sometimes zero, negative or
/// no number.
fn arb_seconds(usual: std::ops::Range<f64>) -> impl Strategy<Value = f64> {
    prop_oneof![
        8 => usual,
        1 => Just(0.0),
        1 => prop_oneof![Just(-1.0), arb_no_number()],
    ]
}

/// True when `seconds` is a positive finite length of time.
fn is_time(seconds: f64) -> bool {
    seconds.is_finite() && seconds > 0.0
}

/// Any press, ticks most often so transitions run to their ends.
fn arb_op() -> impl Strategy<Value = Op> {
    prop_oneof![
        3 => (0..SHOTS).prop_map(Op::Stage),
        1 => Just(Op::Cut),
        1 => (0..SHOTS).prop_map(Op::CutTo),
        2 => Just(Op::Auto),
        1 => arb_position().prop_map(Op::TBar),
        6 => arb_seconds(0.0..0.5).prop_map(Op::Tick),
        1 => (arb_kind(), arb_seconds(0.05..2.0)).prop_map(|(k, d)| Op::Select(k, d)),
    ]
}

prop_compose! {
    /// A step that fails each shot with probability about 1/4.
    fn arb_step()(op in arb_op(), a in any::<u8>(), b in any::<u8>()) -> Step {
        Step { op, failing: a & b }
    }
}

/// The shots program shows: the program shot and a running transition's
/// incoming one.
fn shown(s: &Switcher) -> HashSet<ShotId> {
    let mut shots: HashSet<ShotId> = s.program().cloned().into_iter().collect();
    if s.in_transition() {
        shots.extend(s.preview().cloned());
    }
    shots
}

/// The shots whose exposure step `op` may raise from `before` while they
/// are unavailable: a tick carries on a running transition's incoming shot,
/// and a lever move either shot of the transition it holds. Any other press
/// that raises a shot must have checked it.
fn carried(before: &Switcher, op: &Op) -> Vec<ShotId> {
    if !before.in_transition() {
        return Vec::new();
    }
    match op {
        Op::Tick(_) => before.preview().cloned().into_iter().collect(),
        Op::TBar(_) => [before.program(), before.preview()]
            .into_iter()
            .flatten()
            .cloned()
            .collect(),
        _ => Vec::new(),
    }
}

/// The share of the picture `out` gives `shot`, before the dip to black.
fn picture_share(out: &Output, shot: &ShotId) -> f64 {
    let alpha = out.overlay.as_ref().map_or(0.0, |(_, a)| *a);
    let base = if out.base.as_ref() == Some(shot) {
        1.0 - alpha
    } else {
        0.0
    };
    let overlay = match &out.overlay {
        Some((s, a)) if s == shot => *a,
        _ => 0.0,
    };
    base + overlay
}

/// Applies `op`; the result of a press, `Ok` for a tick.
fn apply(
    s: &mut Switcher,
    op: &Op,
    available: &dyn Fn(&ShotId) -> bool,
) -> Result<(), SwitchError> {
    match op {
        Op::Stage(i) => {
            s.set_preview(shot(*i));
            Ok(())
        }
        Op::Cut => s.cut(available),
        Op::CutTo(i) => s.cut_to(shot(*i), available),
        Op::Auto => s.auto(available),
        Op::TBar(p) => s.set_tbar(*p, available),
        Op::Tick(dt) => {
            s.tick(*dt, available);
            Ok(())
        }
        Op::Select(kind, duration) => s.set_transition(Transition {
            kind: *kind,
            duration: *duration,
        }),
    }
}

/// True when `a` and `b` are in the same state. Unlike `==`, this holds for
/// a switcher with a cut selected whose duration is NaN, which no number
/// equals.
fn same(a: &Switcher, b: &Switcher) -> bool {
    format!("{a:?}") == format!("{b:?}")
}

/// Checks that step `op` from `before` to `after` took up no number that is
/// none; see the module docs.
fn check_numbers(
    before: &Switcher,
    after: &Switcher,
    op: &Op,
    result: &Result<(), SwitchError>,
) -> Result<(), TestCaseError> {
    match op {
        Op::TBar(position) if !position.is_finite() => {
            let refused = matches!(result, Err(SwitchError::InvalidPosition(_)));
            prop_assert!(refused, "T-bar at {}: {:?}", position, result);
        }
        Op::Tick(dt) if !is_time(*dt) => {
            prop_assert!(same(before, after), "a tick of {} s moved it", dt);
        }
        Op::Select(kind, duration) if !is_time(*duration) => {
            let refused = matches!(result, Err(SwitchError::InvalidDuration(_)));
            let cut = *kind == TransitionKind::Cut;
            prop_assert_eq!(refused, !cut, "{:?} of {} s", kind, duration);
        }
        _ => {}
    }
    let out = after.output();
    let alpha = out.overlay.as_ref().map_or(0.0, |(_, a)| *a);
    prop_assert!((0.0..=1.0).contains(&alpha), "overlay opacity {}", alpha);
    prop_assert!((0.0..=1.0).contains(&out.dip), "dip opacity {}", out.dip);
    Ok(())
}

/// Checks every invariant of the module docs after step `op` from `before`
/// to `after`, where `available` held.
fn check(
    before: &Switcher,
    after: &Switcher,
    op: &Op,
    result: &Result<(), SwitchError>,
    available: &dyn Fn(&ShotId) -> bool,
    dead: u8,
) -> Result<(), TestCaseError> {
    if result.is_err() {
        prop_assert!(same(before, after), "a refused press changed the switcher");
    }
    check_numbers(before, after, op, result)?;
    let was = shown(before);
    for s in shown(after).difference(&was) {
        prop_assert!(available(s), "{:?} went on air while unavailable", s);
    }
    let out = after.output();
    let carried = carried(before, op);
    for i in 0..SHOTS {
        let id = shot(i);
        let exposure = after.exposure(&id);
        let tally = after.tally(&id);
        prop_assert!((0.0..=1.0).contains(&exposure), "exposure {}", exposure);
        if exposure > before.exposure(&id) && !available(&id) {
            prop_assert!(
                carried.contains(&id),
                "{:?} raised {:?} from {} to {} while unavailable",
                op,
                &id,
                before.exposure(&id),
                exposure
            );
        }
        prop_assert!(
            (exposure - picture_share(&out, &id)).abs() < 1e-12,
            "{:?}: exposure {} but picture {:?}",
            id,
            exposure,
            out
        );
        prop_assert_eq!(tally.program, exposure > 0.0, "{:?} red lamp", &id);
        prop_assert_eq!(
            tally.preview,
            !tally.program && after.preview() == Some(&id),
            "{:?} green lamp",
            &id
        );
        if dead & (1 << i) != 0 {
            prop_assert!(!tally.program, "dead {:?} is lit", &id);
            prop_assert!(!shown(after).contains(&id), "dead {:?} is shown", &id);
        }
    }
    if let Some(q) = after.queued() {
        prop_assert!(after.in_transition(), "queued {:?} while idle", q);
        prop_assert!(after.preview() != Some(&q.shot), "queued the incoming shot");
    }
    let dropped = after.dropped_takes() - before.dropped_takes();
    prop_assert!(dropped <= 1);
    if dropped == 1 {
        let Some(SwitchError::Unavailable(s)) = after.last_dropped() else {
            return Err(TestCaseError::fail("a drop without its reason"));
        };
        prop_assert!(!available(s), "dropped {:?}, which is available", s);
        prop_assert_eq!(after.preview(), Some(s), "a dropped shot stays staged");
        prop_assert_eq!(before.queued().map(|q| (&q.shot, q.take)), Some((s, true)));
    }
    Ok(())
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(512))]

    #[test]
    fn program_never_shows_an_unavailable_shot_and_tally_equals_exposure(
        dead in any::<u8>().prop_map(|m| m & 0b1_1000),
        steps in prop::collection::vec(arb_step(), 1..80),
    ) {
        let mut s = Switcher::new();
        for step in &steps {
            let unavailable = dead | step.failing;
            let available = |id: &ShotId| {
                (0..SHOTS).any(|i| shot(i) == *id && unavailable & (1 << i) == 0)
            };
            let before = s.clone();
            let result = apply(&mut s, &step.op, &available);
            check(&before, &s, &step.op, &result, &available, dead)?;
        }
    }
}
