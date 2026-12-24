//! Random calls of every kind on a small store: batches that are late,
//! repeated or out of order, things too narrow for a tracker among wide
//! ones, and every operator command. After each call the store is held to
//! the rules of [`crate::associate`], and the same calls must give the
//! same events.
//!
//! `tests/properties.rs` checks the public invariants on generated input
//! that shrinks. This module sees what that one cannot, the memories of
//! bystanders and of given-up places, and runs the configurations the
//! rules branch on: one slot to five, no re-identification, no score
//! memory.

use std::collections::HashSet;
use std::time::Duration;

use ac_core::{Extent, Point, Rect, SubjectId};

use super::TRACKABLE;
use crate::associate::bystanders::MAX_BYSTANDERS;
use crate::associate::given_up::{GivenUp, MAX_GIVEN_UP, PROOF_LOOKS};
use crate::testkit::*;
use crate::{Detection, RetireReason, StoreConfig, StoreEvent, SubjectStore};

/// Deterministic pseudo-random numbers (xorshift64*), so that every run
/// is the same.
struct Rng(u64);

impl Rng {
    /// A generator for `seed`.
    fn new(seed: u64) -> Self {
        Self(seed.wrapping_add(1).wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1)
    }

    /// The next number in `0.0..1.0`.
    fn unit(&mut self) -> f64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        (self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 11) as f64 / (1u64 << 53) as f64
    }

    /// The next number in `-1.0..1.0`.
    fn sym(&mut self) -> f64 {
        2.0 * self.unit() - 1.0
    }

    /// True with probability `p`.
    fn chance(&mut self, p: f64) -> bool {
        self.unit() < p
    }

    /// The next whole number below `n`.
    fn below(&mut self, n: u32) -> u32 {
        (self.unit() * f64::from(n)) as u32
    }

    /// One of the subject ids a run of this length hands out.
    fn id(&mut self) -> SubjectId {
        SubjectId(1 + self.below(12))
    }
}

/// The prompts of a run.
const PROMPTS: [&str; 4] = ["guitar", "microphone", "person", "singer"];

/// One of the [`PROMPTS`].
fn prompt(rng: &mut Rng) -> &'static str {
    PROMPTS[rng.below(4) as usize]
}

/// A random box: wide, or too narrow for a tracker, on a coarse grid with
/// a little jitter, so that boxes often coincide, overlap or lie within a
/// walk of each other.
fn random_box(rng: &mut Rng) -> Rect {
    let narrow = rng.chance(0.5);
    let (w, h) = if narrow { (0.008, 0.055) } else { (0.1, 0.3) };
    let step = if narrow { 0.03 } else { 0.12 };
    let x = 0.1 + step * f64::from(rng.below(6)) + 0.004 * rng.sym();
    let y = [0.3, 0.7][usize::from(rng.chance(0.5))] + 0.01 * rng.sym();
    Rect::from_center(Point { x, y }, w, h)
}

/// A batch of up to six random detections.
fn random_batch(rng: &mut Rng) -> Vec<Detection> {
    (0..rng.below(7))
        .map(|_| Detection {
            query: q(prompt(rng)),
            bbox: random_box(rng),
            score: (0.1 + 0.8 * rng.unit()) as f32,
            extent: if rng.chance(0.8) {
                Extent::Object
            } else {
                Extent::Person
            },
        })
        .collect()
}

/// The store's rules for run number `seed`.
fn config(seed: u64) -> StoreConfig {
    StoreConfig {
        max_subjects: 1 + (seed % 5) as usize,
        min_score: 0.15,
        reidentify_within: Duration::from_secs_f64([0.0, 1.5, 4.0][(seed % 3) as usize]),
        score_memory: Duration::from_secs_f64([0.0, 10.0][(seed % 2) as usize]),
        ..StoreConfig::default()
    }
}

/// Holds the store `s` to the rules after a detection batch about the
/// frame at `pts` that reported `ev`; `before` is the store as it was.
fn check_batch(s: &SubjectStore, before: &SubjectStore, pts: Duration, ev: &[StoreEvent]) {
    let config = s.config();
    // The memory is bounded, in size and in time.
    assert!(s.bystanders.len() <= MAX_BYSTANDERS);
    let once = config.lost_after_untracked;
    for b in &s.bystanders {
        let stands = b.seen > b.since;
        let memory = if stands { config.retire_after } else { once };
        assert!(
            b.seen + memory.max(once) >= pts,
            "unseen for too long: {b:?}"
        );
    }
    // So is the memory of given-up places, which holds no place twice,
    // gains one only when a lost subject is evicted, and has one owe
    // only when a subject is given up where one was before.
    assert!(s.given_up.len() <= MAX_GIVEN_UP);
    let evicted = ev.iter().filter(|e| {
        let reason = RetireReason::Evicted;
        matches!(e, StoreEvent::Retired { reason: r, .. } if *r == reason)
    });
    let evicted = evicted.count();
    for (n, g) in s.given_up.iter().enumerate() {
        assert!(g.at + config.retire_after >= pts, "no news of {g:?}");
        let same = |o: &GivenUp| o.holds(&g.query, &g.bbox, g.extent, config.match_iou);
        assert!(!s.given_up[..n].iter().any(same), "twice: {g:?}");
        let known = before
            .given_up
            .iter()
            .any(|o| (&o.query, o.bbox) == (&g.query, g.bbox));
        assert!(known || evicted > 0, "given up without an eviction: {g:?}");
        let again = before.given_up.iter().any(same) || evicted > 1;
        assert!(!g.owes || again, "owes at the first time: {g:?}");
        // The looks it counts are looks the store has had.
        assert!(g.look <= s.look, "{g:?}");
        assert_eq!(g.look == 0, g.running == 0, "{g:?}");
    }
    // A subject that has stayed found keeps that, and no subject is
    // given up twice over.
    for r in s.records() {
        assert!(r.found_look <= s.look && r.found_running <= PROOF_LOOKS);
        let had = before.record(r.id()).is_some_and(|was| was.stayed_found());
        assert!(
            !had || r.stayed_found(),
            "{:?} no longer stayed found",
            r.id()
        );
    }
    let allowed = config.max_subjects.max(before.slots_used());
    assert!(s.slots_used() <= allowed, "{} slots", s.slots_used());
    let made: Vec<_> = created(ev).iter().map(|&id| s.record(id)).collect();
    let made: Vec<_> = made.into_iter().flatten().collect();
    let mut taken = 0;
    for e in ev {
        let StoreEvent::Retired { id, reason } = e else {
            continue;
        };
        let was = before.record(*id).expect("was live");
        assert!(
            !was.is_retained() || *reason == RetireReason::HiddenOverflow,
            "retained {id:?} retired by a batch: {reason:?}"
        );
        let expected = |since: Duration| pts.saturating_sub(since) < config.reidentify_within;
        match reason {
            RetireReason::Evicted if was.confirmed && was.lost_since.is_some_and(expected) => {
                // Its slot was kept: for nobody if it was followed, and
                // else only for what may be its own thing, so at least
                // of a prompt it answers and of its kind.
                assert!(!was.followed, "kept slot of followed {id:?} given away");
                let own = |r: &&crate::SubjectRecord| {
                    was.answers(&r.subject.query) && r.subject.extent == was.subject.extent
                };
                assert!(made.iter().any(own), "kept slot of {id:?} given away");
                taken += 1;
            }
            RetireReason::Displaced => {
                // Tracking, or found again by this very batch.
                let there = was.is_tracking() || recovered(ev).contains(id);
                assert!(there, "{id:?} displaced while lost");
                taken += 1;
            }
            // Time alone retires for these, never a batch.
            RetireReason::Unconfirmed | RetireReason::Expired => {
                panic!("{id:?} retired by a batch: {reason:?}")
            }
            _ => {}
        }
    }
    // One look takes nobody's slot.
    let seen_before = made.iter().filter(|r| r.confirmed).count();
    assert!(taken <= seen_before, "a slot taken by one look: {ev:?}");
}

/// Holds the store `s` to the rules after a tick at `now`: no lost
/// subject is kept waiting for longer than its time.
fn check_tick(s: &SubjectStore, now: Duration) {
    let config = s.config();
    for r in s.records() {
        let wait = if r.confirmed {
            config.retire_after
        } else {
            config.reidentify_within.min(config.retire_after)
        };
        let overdue = r.lost_since.is_some_and(|since| now >= since + wait);
        let spared = r.protected || r.subject.pinned || r.orphaned;
        assert!(spared || !overdue, "{:?} is kept waiting for", r.id());
    }
}

/// Holds the store `s` to the bookkeeping of "known apart"
/// ([`crate::associate::one_thing`]) after any call: a subject is apart
/// from live subjects only, never from itself, and the other knows it
/// too. Returns how many subjects are apart from someone.
fn check_apart(s: &SubjectStore) -> usize {
    for r in s.records() {
        for other in &r.apart {
            assert_ne!(*other, r.id(), "apart from itself");
            let back = s.record(*other).map(|o| o.apart.contains(&r.id()));
            assert_eq!(back, Some(true), "{:?} apart from {other:?}", r.id());
        }
    }
    s.records().filter(|r| !r.apart.is_empty()).count()
}

/// Run number `seed`: 120 random calls, each checked. Returns what every
/// call reported, and how often a call left subjects known apart.
fn run(seed: u64) -> (Vec<Vec<StoreEvent>>, usize) {
    let mut rng = Rng::new(seed);
    let mut s = store_with(config(seed));
    let mut now = 0.0f64;
    let mut log = Vec::new();
    let mut apart = 0;
    for _ in 0..120 {
        let before = s.clone();
        let ev = match rng.below(20) {
            0..8 => {
                now += rng.unit();
                // On time, late, or the newest frame again.
                let pts = match rng.below(6) {
                    0 => (now - 2.0 * rng.unit()).max(0.0),
                    1 => s.newest_batch.map_or(now, |p| p.as_secs_f64()),
                    _ => now,
                };
                let ev = s.ingest_detections(t(pts), &random_batch(&mut rng));
                for e in &ev {
                    if let StoreEvent::NeedsTrackerStart { id, bbox, .. } = e
                        && bbox.w < TRACKABLE
                    {
                        s.tracker_failed(*id);
                    }
                }
                check_batch(&s, &before, t(pts), &ev);
                ev
            }
            8..12 => {
                now += 0.1;
                let obs: Vec<_> = s
                    .records()
                    .filter(|r| r.tracker_running && rng.chance(0.8))
                    .map(|r| track(r.id(), r.subject.bbox))
                    .collect();
                s.ingest_tracks(t(now), &obs)
            }
            12..15 => {
                now += [0.1, 1.0, 5.0, 40.0][rng.below(4) as usize];
                let ev = s.tick(t(now));
                check_tick(&s, t(now));
                ev
            }
            15 => {
                let _ = s.set_pinned(rng.id(), rng.chance(0.5));
                Vec::new()
            }
            16 => {
                let _ = s.set_hidden(rng.id(), rng.chance(0.5));
                Vec::new()
            }
            17 => {
                let on_air: HashSet<_> = (0..rng.below(3)).map(|_| rng.id()).collect();
                s.set_protected(&on_air);
                Vec::new()
            }
            18 => s.remove_query(&q(prompt(&mut rng))),
            _ => s
                .reacquire(rng.id(), random_box(&mut rng), t(now))
                .unwrap_or_default(),
        };
        apart += check_apart(&s);
        log.push(ev);
    }
    (log, apart)
}

#[test]
fn random_sequences_keep_the_rules() {
    let mut apart = 0;
    for seed in 0..600 {
        let first = std::panic::catch_unwind(|| run(seed));
        let first = first.unwrap_or_else(|_| panic!("seed {seed} broke a rule"));
        assert_eq!(first, run(seed), "seed {seed}: not deterministic");
        apart += first.1;
    }
    // The runs do tell subjects apart, or that check checked nothing.
    assert!(apart > 1000, "{apart}");
}
