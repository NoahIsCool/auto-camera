//! The settle rules where a director is at work, through the core. A
//! suggestion the operator accepts is the operator's take: it waits for
//! its camera as Auto does, by the operator's rule ([`super`]), and holds
//! preview meanwhile. The director's own take of a shot whose camera still
//! travels waits by the director's own rule ([`ac_director::director`],
//! step 7), which the last test shows working with the operator's rule
//! off: the two rules never time the same take.
//!
//! The [`walking`] rig has two people, one of whom moves when a test says.

use ac_director::Reason;

use super::*;

/// Where [`walking`]'s first person stands when they stand. The box is as
/// wide as it is high, so that it can move a tenth of the picture between
/// two looks and still be the same subject to the store (which goes by
/// overlap).
const STAND: Rect = Rect::new(0.2, 0.35, 0.3, 0.3);

/// A rig on an empty stage, `settle` being the `[switcher.settle]` table,
/// the director in `mode` and the cameras panning at most `pan` of a
/// crop's width a second, whose detector (five passes a second) sees two
/// object-framed people: the first, whose medium shot is the first in the
/// list, at `first(seq)` on frame `seq` ([`STAND`] to begin with); the
/// second stands at the left edge. It has run for 31 ticks: both people
/// have their shots.
fn walking(
    mode: DirectorMode,
    settle: SettleSettings,
    pan: f64,
    first: impl Fn(u64) -> Rect + Send + 'static,
) -> Rig {
    let mut c = config(0);
    c.discovery.rate_hz = 5.0;
    c.switcher.settle = settle;
    c.director.mode = mode;
    c.framing.max_pan_speed = pan;
    let detector = ScriptedDetector::from_fn("walking", move |frame, _| {
        let seen = |bbox: Rect| Detection {
            query: QueryId("person".into()),
            bbox,
            score: 0.9,
            extent: Extent::Object,
        };
        Ok(vec![
            seen(first(frame.seq)),
            seen(Rect::new(0.02, 0.35, 0.1, 0.3)),
        ])
    });
    let mut rig = Rig::new(c).with_detector(detector);
    rig.run(31);
    rig
}

#[test]
fn accepting_a_suggestion_waits_like_auto_and_a_second_accept_forces_it() {
    // The wide on air and the director suggesting the medium shot of a
    // person who, from frame 90, walks to the right at half the picture's
    // width a second: faster than their shots can pan, so both travel
    // behind them and lose them, the close one first.
    let walk = |seq: u64| {
        let walked = (seq.saturating_sub(90) as f64 / FPS).min(1.0) * 0.5;
        Rect::new(STAND.x + walked, STAND.y, STAND.w, STAND.h)
    };
    let suggest = || {
        let pan = FramerConfig::default().max_pan_speed;
        let mut rig = walking(DirectorMode::Suggest, on(), pan, walk);
        preview_and_cut(&mut rig, "cam/wide");
        rig.step();
        assert_eq!(rig.core.decision().suggestion, Some(medium()));
        rig
    };
    // How many ticks until the director gives the walker up: their medium
    // shot shows too little of them, and it suggests the other person's.
    let gives_up = {
        let mut rig = suggest();
        let mut ticks = 0;
        while rig.core.decision().suggestion == Some(medium()) {
            rig.step();
            ticks += 1;
            assert!(ticks < 300, "the director never gave the walker up");
        }
        assert_eq!(rig.core.decision().suggestion, Some(shot("cam/2/medium")));
        ticks
    };
    // Eight ticks before that, the medium is suggested, staged and well
    // short of settled.
    let suggesting = || {
        let mut rig = suggest();
        rig.run(gives_up - 8);
        let snap = rig.snapshot();
        assert_eq!(snap.director.suggestion, Some(medium()));
        assert_eq!(snap.switcher.preview, Some(medium()));
        assert!(settled(&rig, &medium()) < 0.5);
        assert_eq!(snap.director.held_back, 0);
        rig
    };
    let s = medium();
    let mut rig = suggesting();
    assert_eq!(
        rig.apply(EngineCommand::AcceptSuggestion { shot: s.clone() }),
        Ok(CommandReply::Done)
    );
    assert_eq!(
        waiting(&rig),
        Some(WaitingTake::new(TakeKind::Auto, s.clone()))
    );
    assert!(!rig.core.switcher().in_transition());
    // Accept again: the mix starts at once.
    rig.apply(EngineCommand::AcceptSuggestion { shot: s.clone() })
        .unwrap();
    assert!(rig.core.switcher().in_transition());
    assert_eq!(rig.preview(), Some(s.clone()), "coming in");
    assert_eq!(waiting(&rig), None);
    // Left alone, the mix starts within half a second, as Enter's does.
    let mut rig = suggesting();
    rig.apply(EngineCommand::AcceptSuggestion { shot: s.clone() })
        .unwrap();
    let mut n = 0;
    while !rig.core.switcher().in_transition() {
        let snap = rig.snapshot();
        assert!(snap.switcher.settle.waiting().is_some(), "tick {n}");
        // The accepted shot holds preview while it waits, as a shot the
        // operator staged does, so the director's next suggestion cannot
        // stage over it and drop the take.
        assert_eq!(snap.director.preview_held, Some(s.clone()), "tick {n}");
        n += 1;
        assert!(n <= 15, "past the wait");
        rig.step();
    }
    assert_eq!(n, 15, "the camera never caught up: the wait ran out");
    assert_eq!(rig.preview(), Some(s.clone()));
    let snap = rig.snapshot();
    assert_eq!(snap.switcher.settle.dropped(), 0);
    // The director moved on meanwhile, to the person who stands still, and
    // was held back.
    assert_eq!(snap.director.suggestion, Some(shot("cam/2/medium")));
    assert_eq!(snap.director.held_back, 1);
    assert_eq!(snap.director.last_held_back, Some(shot("cam/2/medium")));
    rig.run_secs(1.0);
    assert_eq!(rig.core.switcher().program(), Some(&s));
}

/// What one tick of [`directed`] showed.
#[derive(Debug, Clone, PartialEq)]
struct Directed {
    /// The director's reason.
    reason: Reason,
    /// The shot the director took, if it took one.
    take: Option<ShotId>,
    /// The shot on program after the tick.
    program: Option<ShotId>,
    /// Settledness of the first person's medium shot.
    settled: f64,
}

/// 200 ticks of an unattended director (Auto mode, the talk profile, the
/// operator's settle rule off) over [`walking`]'s two people, the first
/// being where `first` says, with slow cameras: 0.15 of a crop's width a
/// second.
fn directed(first: impl Fn(u64) -> Rect + Send + 'static) -> Vec<Directed> {
    let off = SettleSettings::default();
    let mut rig = walking(DirectorMode::Auto, off, 0.15, first);
    (0..200)
        .map(|_| {
            rig.step();
            assert_eq!(waiting(&rig), None, "the operator's rule is off");
            let decision = rig.core.decision();
            Directed {
                reason: decision.reason.clone(),
                take: decision.take.as_ref().map(|t| t.shot.clone()),
                program: rig.core.switcher().program().cloned(),
                settled: settled(&rig, &medium()),
            }
        })
        .collect()
}

/// The tick of `run` on which the director took the first person's medium
/// shot.
fn took_the_medium(run: &[Directed]) -> usize {
    run.iter()
        .position(|t| t.take == Some(medium()))
        .expect("the director took the medium shot")
}

#[test]
fn the_director_s_own_take_waits_for_a_camera_that_travels() {
    // Nobody moves: the wide's minimum dwell ends and the director takes
    // the first person's medium shot on that tick.
    let still = directed(|_| STAND);
    let due = took_the_medium(&still);
    assert!(still[..due].iter().all(|t| t.take.is_none()));
    assert!(
        still
            .iter()
            .all(|t| !matches!(t.reason, Reason::Settling { .. }))
    );
    // The first person takes one step to the right, an eighth of the
    // picture, on every other of the 45 frames before that tick in turn.
    // They stay inside the medium shot, so the take is due on the same
    // tick as ever; the camera needs about a second to pan to them, and
    // what the director does with the take depends on where it is by
    // then.
    let moved = Rect::new(STAND.x + 0.12, STAND.y, STAND.w, STAND.h);
    let (mut on_time, mut arrived, mut waited_out) = (0, 0, 0);
    for before in (1..=45u64).step_by(2) {
        let from = 31 + due as u64 - before;
        let run = directed(move |seq| if seq >= from { moved } else { STAND });
        let took = took_the_medium(&run);
        let case = format!("the step {before} frames before");
        // Until the take was due, the director did what it did in the
        // still run: a camera that travels changes no choice.
        for (tick, (a, b)) in run[..due].iter().zip(&still[..due]).enumerate() {
            assert_eq!(
                (&a.reason, &a.take, &a.program),
                (&b.reason, &b.take, &b.program),
                "{case}, tick {tick}"
            );
        }
        // While it waits the wide stays on air, the director says why and
        // for how much longer at most, and the camera is short of settled.
        for (waited, t) in run[due..took].iter().enumerate() {
            let Reason::Settling { remaining } = t.reason else {
                panic!("{case}, tick {}: {:?}", due + waited, t.reason);
            };
            let left = Duration::from_secs_f64((15 - waited) as f64 / FPS);
            assert!(
                remaining.abs_diff(left) < Duration::from_millis(1),
                "{case}: {remaining:?}"
            );
            assert_eq!((&t.take, &t.program), (&None, &Some(shot("cam/wide"))));
            assert!(t.settled < 0.6, "{case}: {}", t.settled);
        }
        assert!(took <= due + 15, "{case}: {took}");
        // The take is a mix: a second later the medium is on air.
        assert_eq!(run[took + 30].program, Some(medium()), "{case}");
        if run[took].settled < 0.6 {
            // The camera did not arrive in half a second: the director
            // waited that out and took the shot as it was.
            assert_eq!(took, due + 15, "{case}");
            waited_out += 1;
        } else if took > due {
            // It arrived during the wait: taken on that tick.
            arrived += 1;
        } else {
            // The look that saw the move came after the take, or the
            // camera had arrived by the time the take was due.
            on_time += 1;
        }
    }
    // Every ending happened, more than once.
    assert_eq!(on_time + arrived + waited_out, 23);
    assert!(on_time >= 3, "{on_time} {arrived} {waited_out}");
    assert!(arrived >= 3, "{on_time} {arrived} {waited_out}");
    assert!(waited_out >= 3, "{on_time} {arrived} {waited_out}");
}
