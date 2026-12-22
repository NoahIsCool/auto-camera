//! A stage with more of a prompt's things than the store has slots, as a
//! detector sees it: found on every pass, with scores that move a little
//! from pass to pass, and with a hand-held microphone that is somewhere
//! else every time. Nothing on it but the microphone moves, so no subject
//! but the microphone's may change.
//!
//! The numbers are those of a real stage (a sermon: a speaker with a
//! hand-held microphone, eight microphones on stands, four guitars on
//! stands, an audience), on which the store replaced a subject about once
//! a second before it was held to these tests.

use std::collections::BTreeSet;

use ac_core::{Point, Rect, SubjectId};

use super::scored;
use crate::testkit::*;
use crate::{Detection, RetireReason, StoreConfig, StoreEvent, SubjectStore};

/// Pseudo-random numbers for the score noise and the hand's path: a fixed
/// sequence, so a scenario is the same on every run (xorshift64*).
struct Noise(u64);

impl Noise {
    /// A fixed seed.
    fn new() -> Self {
        Self(0x9E37_79B9_7F4A_7C15)
    }

    /// The next number in `-1.0..1.0`.
    fn next(&mut self) -> f64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        let bits = self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11;
        bits as f64 / (1u64 << 52) as f64 - 1.0
    }
}

/// One thing on the stage: where it stands and what its prompt scores it
/// on average.
#[derive(Clone)]
struct Thing {
    /// Its prompt.
    query: &'static str,
    /// Its box, which never moves.
    bbox: Rect,
    /// Its mean score.
    mean: f64,
}

/// Things of `query` in a row at height `y`, one per mean score, each
/// `w` wide and `h` high.
fn row(query: &'static str, y: f64, (w, h): (f64, f64), means: &[f64]) -> Vec<Thing> {
    means
        .iter()
        .enumerate()
        .map(|(i, &mean)| Thing {
            query,
            bbox: Rect::new(0.03 + 0.11 * i as f64, y, w, h),
            mean,
        })
        .collect()
}

/// The stage that was measured: four guitars and eight microphones on
/// stands, eight people in the audience, of whom the detector calls six a
/// speaker too (at another place, so they are things of their own here).
fn stage() -> Vec<Thing> {
    let mut things = row("guitar", 0.30, (0.06, 0.2), &[0.79, 0.75, 0.70, 0.53]);
    let stands = [0.62, 0.60, 0.56, 0.52, 0.44, 0.36, 0.33, 0.33];
    things.extend(row("microphone", 0.10, MIC, &stands));
    let people = [0.26, 0.24, 0.22, 0.20, 0.19, 0.18, 0.17, 0.16];
    things.extend(row("person", 0.60, (0.05, 0.15), &people));
    let speakers = [0.28, 0.25, 0.22, 0.21, 0.20, 0.19];
    things.extend(row("speaker", 0.80, (0.05, 0.15), &speakers));
    things
}

/// The size of a microphone's box: about 10 x 40 px of a 1280 x 720
/// picture, too narrow for the fast tracker.
const MIC: (f64, f64) = (0.008, 0.055);

/// The narrowest box the fast tracker starts on: 4 px at its working
/// width of 384.
const TRACKABLE: f64 = 4.0 / 384.0;

/// The pass at one moment: every thing, scored at its mean plus noise of
/// at most `spread`.
fn pass(things: &[Thing], noise: &mut Noise, spread: f64) -> Vec<Detection> {
    things
        .iter()
        .map(|th| {
            let score = (th.mean + spread * noise.next()).clamp(0.0, 1.0);
            scored(th.query, th.bbox, score as f32)
        })
        .collect()
}

/// A studio's store: twelve slots and the floor of people-first OWLv2.
fn studio() -> StoreConfig {
    StoreConfig {
        min_score: 0.15,
        ..StoreConfig::default()
    }
}

/// What a run reported, pass by pass.
#[derive(Debug, Default)]
struct Log {
    /// Subjects admitted in each pass and the second after it.
    created: Vec<Vec<SubjectId>>,
    /// The corner of the box each subject was admitted at, in thousandths
    /// of the frame: which thing on the stage it is.
    places: Vec<(i64, i64)>,
    /// Subjects retired in each pass and the second after it, and why.
    retired: Vec<Vec<(SubjectId, RetireReason)>>,
}

impl Log {
    /// Every subject admitted from pass `from` on.
    fn created_from(&self, from: usize) -> Vec<SubjectId> {
        self.created[from..].iter().flatten().copied().collect()
    }

    /// Every subject retired from pass `from` on, and why.
    fn retired_from(&self, from: usize) -> Vec<(SubjectId, RetireReason)> {
        self.retired[from..].iter().flatten().copied().collect()
    }
}

/// One second of a show around the detector pass `dets` at second `p`:
/// the batch, the engine's part after it (the fast tracker cannot start on
/// a box narrower than [`TRACKABLE`], and holds every other subject where
/// it is), and ten frames of ticks.
fn second(s: &mut SubjectStore, p: usize, dets: &[Detection], log: &mut Log) {
    let now = p as f64;
    let mut events = s.ingest_detections(t(now), dets);
    for e in &events {
        if let StoreEvent::NeedsTrackerStart { id, bbox, .. } = e
            && bbox.w < TRACKABLE
        {
            s.tracker_failed(*id);
        }
    }
    for step in 1..10 {
        let at = t(now + 0.1 * f64::from(step));
        let tracks: Vec<_> = s
            .records()
            .filter(|r| r.tracker_running)
            .map(|r| track(r.id(), r.subject.bbox))
            .collect();
        s.ingest_tracks(at, &tracks);
        events.extend(s.tick(at));
    }
    log.created.push(created(&events));
    log.places.extend(events.iter().filter_map(|e| match e {
        StoreEvent::Created { bbox, .. } => {
            let thousandths = |v: f64| (v * 1000.0).round() as i64;
            Some((thousandths(bbox.x), thousandths(bbox.y)))
        }
        _ => None,
    }));
    log.retired.push(
        events
            .iter()
            .filter_map(|e| match e {
                StoreEvent::Retired { id, reason } => Some((*id, *reason)),
                _ => None,
            })
            .collect(),
    );
}

/// Runs `passes` seconds over `things` with score noise of `spread`.
fn run(config: StoreConfig, things: &[Thing], passes: usize, spread: f64) -> (SubjectStore, Log) {
    let mut s = store_with(config);
    let (mut noise, mut log) = (Noise::new(), Log::default());
    for p in 0..passes {
        second(&mut s, p, &pass(things, &mut noise, spread), &mut log);
    }
    (s, log)
}

#[test]
fn things_of_equal_standing_do_not_take_turns() {
    // Scores that move by up to 0.08 from one pass to the next, more than
    // twice what the detector's did on that stage nine passes in ten.
    for spread in [0.0, 0.02, 0.05, 0.08] {
        let (s, log) = run(studio(), &stage(), 65, spread);
        assert_eq!(s.len(), 12, "spread {spread}");
        // A first pass with noise does not admit the best three of every
        // prompt, so a better thing may still replace a worse one later.
        // But nothing is replaced for a lucky look: no thing gets a slot
        // twice, and the replacements are few.
        let mut places = log.places.clone();
        places.sort_unstable();
        places.dedup();
        assert_eq!(places.len(), log.places.len(), "spread {spread}: {log:?}");
        let later = log.created_from(1).len();
        assert!(later <= 2, "spread {spread}: {later} replaced");
        assert_eq!(log.created_from(30), vec![], "spread {spread}");
    }
    // Steady scores, as on that stage, replace nobody at all.
    let (_, log) = run(studio(), &stage(), 65, 0.02);
    assert_eq!(log.created_from(1), vec![]);
    assert_eq!(log.retired_from(0), vec![]);
}

#[test]
fn held_against_the_newest_score_alone_they_would() {
    // The same stage without the score memory: the rule the store had.
    let config = StoreConfig {
        score_memory: std::time::Duration::ZERO,
        ..studio()
    };
    let (_, log) = run(config, &stage(), 65, 0.08);
    let displaced = log
        .retired_from(5)
        .iter()
        .filter(|(_, why)| *why == RetireReason::Displaced)
        .count();
    assert!(displaced > 20, "{displaced} displaced in a minute");
}

/// Where the speaker holds the microphone at second `p`: a new place on
/// every pass, never further from the last than a hand moves in a second.
fn hand(noise: &mut Noise, last: Point) -> Point {
    Point {
        x: (last.x + 0.05 * noise.next()).clamp(0.3, 0.7),
        y: (last.y + 0.04 * noise.next()).clamp(0.4, 0.6),
    }
}

/// A detection of the hand-held microphone at `at`: the best-scoring
/// microphone on the stage.
fn hand_held(at: Point, noise: &mut Noise) -> Detection {
    let score = 0.64 + 0.04 * noise.next();
    scored(
        "microphone",
        Rect::from_center(at, MIC.0, MIC.1),
        score as f32,
    )
}

#[test]
fn a_hand_held_microphone_keeps_one_subject_and_costs_nobody_theirs() {
    let things = stage();
    let mut s = store_with(studio());
    let (mut noise, mut log) = (Noise::new(), Log::default());
    let mut at = Point { x: 0.5, y: 0.5 };
    let mut held: Option<SubjectId> = None;
    for p in 0..60 {
        at = hand(&mut noise, at);
        let mut dets = pass(&things, &mut noise, 0.03);
        dets.push(hand_held(at, &mut noise));
        second(&mut s, p, &dets, &mut log);
        // One subject is on the microphone, wherever it is now, and it is
        // the same one all along.
        let on_it: Vec<SubjectId> = s
            .records()
            .filter(|r| r.subject.bbox.center() == at)
            .map(|r| r.id())
            .collect();
        assert_eq!(on_it.len(), 1, "second {p}: {on_it:?}");
        assert_eq!(*held.get_or_insert(on_it[0]), on_it[0], "second {p}");
    }
    assert_eq!(s.len(), 12);
    // Twelve subjects were admitted by the first pass and none since.
    assert_eq!(log.created_from(1), vec![]);
    assert_eq!(log.retired_from(0), vec![]);
    // Three slots a prompt, as the round-robin shares them.
    for query in ["guitar", "microphone", "person", "speaker"] {
        let n = s.subjects().filter(|x| x.query == q(query)).count();
        assert_eq!(n, 3, "{query}");
    }
}

#[test]
fn a_microphone_carried_out_of_reach_costs_only_its_own_subject() {
    let things = stage();
    let mut s = store_with(studio());
    let (mut noise, mut log) = (Noise::new(), Log::default());
    let mut at = Point { x: 0.2, y: 0.5 };
    // The subjects on the microphone, one after another.
    let mut held = BTreeSet::new();
    for p in 0..60 {
        // Every fifth second the speaker crosses the stage between two
        // looks: further than anything is followed.
        at = if p % 5 == 4 {
            Point {
                x: 1.0 - at.x,
                y: at.y,
            }
        } else {
            hand(&mut noise, at)
        };
        let mut dets = pass(&things, &mut noise, 0.03);
        dets.push(hand_held(at, &mut noise));
        second(&mut s, p, &dets, &mut log);
        held.extend(
            s.records()
                .filter(|r| r.subject.bbox.center() == at)
                .map(|r| r.id()),
        );
    }
    // Whoever was retired was a subject of the microphone that got away;
    // no guitar, stand or person lost a subject over it.
    let retired: BTreeSet<SubjectId> = log.retired_from(0).iter().map(|&(id, _)| id).collect();
    assert!(!retired.is_empty(), "the crossings are out of reach");
    assert!(retired.is_subset(&held), "{retired:?} of {held:?}");
    let created: BTreeSet<SubjectId> = log.created_from(1).into_iter().collect();
    assert!(created.is_subset(&held), "{created:?} of {held:?}");
    assert_eq!(s.len(), 12);
}

#[test]
fn identical_runs_replay_identically() {
    let once = || run(studio(), &stage(), 30, 0.08).1;
    let (a, b) = (once(), once());
    assert_eq!((a.created, a.retired), (b.created, b.retired));
}
