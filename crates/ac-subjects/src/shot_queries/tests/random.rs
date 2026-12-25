//! Random calls of every kind on a small store: looks that are late,
//! repeated or about one frame twice, prompts that box one thing and its
//! neighbours, tracker reports, ticks and every operator command. After
//! each call every record is held to the invariants of
//! [`crate::shot_queries`], every alias to the rule for what a sighting
//! and a look without do to it, and the same calls must give the same
//! lists.
//!
//! Prompts that box at random are never silent for 120 looks, so the
//! long runs silence one for a stretch: its aliases go stale there, and
//! start over when it boxes again.
//!
//! `tests/shot_queries.rs` checks the rule itself against a model, on one
//! subject. This module sees what that one cannot: what the looks keep of
//! each alias, among several subjects, through every phase of a batch.

use std::collections::BTreeMap;
use std::ops::Range;

use super::*;
use crate::shot_queries::Sightings;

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
        SubjectId(1 + self.below(8))
    }
}

/// The prompts of a run.
const PROMPTS: [&str; 4] = ["alto", "bass", "guitarist", "speaker"];

/// One of four places on the stage, a little off it now and then, so that
/// boxes of several prompts coincide, overlap or stand apart.
fn place(rng: &mut Rng) -> Rect {
    let x = 0.15 + 0.22 * f64::from(rng.below(4)) + 0.004 * f64::from(rng.below(3));
    person(x, 0.5)
}

/// What a run keeps of each record after a call: the queries it answers
/// and those that make its shots.
type Lists = BTreeMap<SubjectId, (Vec<QueryId>, Vec<QueryId>)>;

/// The lists of every live record.
fn lists(s: &SubjectStore) -> Lists {
    s.records()
        .map(|r| {
            let all = r.queries().cloned().collect();
            (r.id(), (all, r.shot_queries().cloned().collect()))
        })
        .collect()
}

/// What a run keeps of each alias after a call: what the looks said of
/// it, and whether it makes shots.
type Kept = BTreeMap<(SubjectId, QueryId), (Sightings, bool)>;

/// What is kept of every alias of every live record.
fn kept(s: &SubjectStore) -> Kept {
    let mut out = Kept::new();
    for rec in s.records() {
        let makes: Vec<&QueryId> = rec.shot_queries().collect();
        for (alias, seen) in &rec.alias_looks.seen {
            let key = (rec.id(), alias.clone());
            out.insert(key, (*seen, makes.contains(&alias)));
        }
    }
    out
}

/// What a run saw happen to aliases, for the tests to ask whether it
/// took every road.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
struct Seen {
    /// Sightings that earned an alias its shots.
    earned: usize,
    /// Sightings of an alias that makes shots, after as many looks
    /// without it as would have ended a claim.
    kept_through_a_pause: usize,
    /// Looks without it that left an alias stale.
    went_stale: usize,
    /// Sightings of a stale alias: first ones again.
    started_over: usize,
    /// Sightings that came too late after the one before to earn shots.
    too_late: usize,
}

/// Holds every alias that was there `before` a call, and is there
/// `after` it, to the rule: a sighting counts as the rule says, by the
/// counted looks between it and the one before; an alias loses its shots
/// only to the look that is the [`STALE_LOOKS`]th running without it;
/// and nothing else changes what is kept of it.
fn follow(before: &Kept, after: &Kept, s: &SubjectStore, step: usize, seen: &mut Seen) {
    let (shot, earn, stale) = (SHOT_LOOKS, u64::from(EARN_WITHIN), u64::from(STALE_LOOKS));
    for (key, &(was, made)) in before {
        let Some(&(is, makes)) = after.get(key) else {
            continue;
        };
        let at = format!("step {step}, {key:?}: {was:?} to {is:?}");
        let counted = s.record(key.0).expect("live").alias_looks.counted;
        if is == was {
            // No sighting: the shots can only go, and only by looks.
            assert!(made || !makes, "{at}");
            if made && !makes {
                assert!(counted - is.at >= stale, "{at}");
                seen.went_stale += 1;
            }
            continue;
        }
        // A sighting, by a newer look, counted after the one before. (A
        // first sighting may be by the newest look, counted before a
        // late result made the alias.) Between it and the one before lie
        // this many counted looks.
        assert!(is.look > was.look && is.at >= was.at, "{at}");
        assert!(was.count == 0 || is.at > was.at, "{at}");
        let between = is.at.saturating_sub(was.at + 1);
        let count = match was.count {
            0 => 1,
            n if n >= shot && between < stale => shot,
            n if n < shot && between < earn => n + 1,
            _ => 1,
        };
        assert_eq!(is.count, count, "{at}");
        assert_eq!(makes, count >= shot && counted - is.at < stale, "{at}");
        // A sighting never takes shots away.
        assert!(makes || !made, "{at}");
        seen.earned += usize::from(makes && was.count < shot);
        seen.kept_through_a_pause += usize::from(made && between >= earn);
        seen.started_over += usize::from(was.count >= shot && count < shot);
        seen.too_late += usize::from(was.count == 1 && count == 1);
    }
}

/// Holds every record of `s` to the invariants of the module docs.
fn check(s: &SubjectStore, step: usize) {
    let (shot, stale) = (SHOT_LOOKS, u64::from(STALE_LOOKS));
    for rec in s.records() {
        let looks = &rec.alias_looks;
        let at = format!("step {step}, subject {:?}: {looks:?}", rec.id());
        // Looks are the store's, each counted once at most.
        assert!(
            looks.newest <= s.look && looks.counted <= looks.newest,
            "{at}"
        );
        // The store keeps the looks of every alias it makes, and of
        // nothing else.
        let kept: Vec<&QueryId> = looks.seen.keys().collect();
        let aliases: Vec<&QueryId> = rec.aliases.iter().collect();
        assert_eq!(kept, aliases, "{at}");
        assert!(!rec.aliases.contains(&rec.subject.query), "{at}");
        for seen in looks.seen.values() {
            assert!(
                seen.look <= looks.newest && seen.at <= looks.counted,
                "{at}"
            );
            assert!(
                seen.count <= shot && (seen.count == 0) == (seen.look == 0),
                "{at}"
            );
        }
        // The list is the primary query and the aliases that have earned
        // their shots, each found fewer than 120 counted looks ago.
        let makes = |alias: &&QueryId| {
            let seen = looks.seen[*alias];
            seen.count == shot && looks.counted - seen.at < stale
        };
        let mut want = vec![&rec.subject.query];
        want.extend(rec.aliases.iter().filter(makes));
        assert_eq!(rec.shot_queries().collect::<Vec<_>>(), want, "{at}");
    }
}

/// One run of `steps` random calls from `seed`: the lists after each
/// call, and what happened to aliases. Calls that are no detection batch
/// and remove no query must leave every list as it was. During the steps
/// of `silence`, a look has up to three times as many boxes, none of
/// them of the prompt that `seed` picks, and no query is removed: the
/// subjects are found on most looks, and never under that prompt.
fn run(seed: u64, steps: usize, silence: Range<usize>) -> (Vec<Lists>, Seen) {
    let mut rng = Rng::new(seed);
    let mut s = store();
    let mut now = 0.0_f64;
    let mut newest = 0.0_f64;
    let mut out = Vec::with_capacity(steps);
    let mut seen = Seen::default();
    let silent = PROMPTS[(seed % 4) as usize];
    for step in 0..steps {
        let before = lists(&s);
        let aliases = kept(&s);
        let quiet = silence.contains(&step);
        let mut may_change = false;
        match rng.below(10) {
            0..=4 => {
                // A look: about the present, about the newest frame
                // again, or late.
                now += 0.2 + rng.unit();
                let pts = match rng.below(6) {
                    0 => (newest - rng.unit()).max(0.0),
                    1 => newest,
                    _ => now,
                };
                newest = newest.max(pts);
                let mut dets = Vec::new();
                for _ in 0..rng.below(if quiet { 21 } else { 7 }) {
                    let query = PROMPTS[rng.below(4) as usize];
                    let score = [0.9, 0.6, 0.2][rng.below(3) as usize];
                    let bbox = place(&mut rng);
                    if !(quiet && query == silent) {
                        dets.push(Detection {
                            score,
                            ..det(query, bbox)
                        });
                    }
                }
                s.ingest_detections(t(pts), &dets);
                may_change = true;
            }
            5 => {
                now += 0.05;
                let obs: Vec<_> = (0..3).map(|_| track(rng.id(), place(&mut rng))).collect();
                s.ingest_tracks(t(now), &obs);
            }
            6 => {
                now += if rng.chance(0.1) { 6.0 } else { 0.4 };
                s.tick(t(now));
            }
            7 => {
                // An id that is not live is refused, which is fine here.
                let id = rng.id();
                let on = rng.chance(0.5);
                match rng.below(3) {
                    0 => {
                        let _ = s.set_pinned(id, on);
                    }
                    1 => {
                        let _ = s.set_hidden(id, on);
                    }
                    _ => s.set_protected(&HashSet::from([id, rng.id()])),
                }
            }
            8 => {
                let (id, bbox) = (rng.id(), place(&mut rng));
                if rng.chance(0.5) {
                    let _ = s.reacquire(id, bbox, t(now));
                } else {
                    s.tracker_failed(id);
                }
            }
            _ => {
                if rng.chance(0.3) {
                    let query = q(PROMPTS[rng.below(4) as usize]);
                    if !quiet {
                        s.remove_query(&query);
                        may_change = true;
                    }
                }
            }
        }
        check(&s, step);
        follow(&aliases, &kept(&s), &s, step, &mut seen);
        let after = lists(&s);
        if !may_change {
            for (id, list) in &after {
                assert_eq!(Some(list), before.get(id), "step {step}, {id:?}");
            }
        }
        out.push(after);
    }
    (out, seen)
}

#[test]
fn every_record_keeps_the_invariants_under_random_calls() {
    let (mut with_shots, mut for_matching_alone) = (0, 0);
    let mut seen = Seen::default();
    for seed in 0..60 {
        let first = run(seed, 400, 0..0);
        assert_eq!(run(seed, 400, 0..0), first, "seed {seed}");
        for (all, shot) in first.0.iter().flat_map(BTreeMap::values) {
            with_shots += usize::from(shot.len() > 1);
            for_matching_alone += usize::from(all.len() > shot.len());
        }
        seen.earned += first.1.earned;
        seen.too_late += first.1.too_late;
        seen.kept_through_a_pause += first.1.kept_through_a_pause;
    }
    // The runs take both roads, many times over: aliases that earn
    // their shots, sightings too late to, and pauses that an alias with
    // shots outlasts and a claim would not.
    assert!(with_shots > 1000 && for_matching_alone > 1000);
    assert!(seen.earned > 1000 && seen.too_late > 30, "{seen:?}");
    assert!(seen.kept_through_a_pause > 60, "{seen:?}");
}

/// Long runs in which one prompt falls silent from step 300 to step
/// 1500 and boxes again after: its aliases go stale, and those that are
/// found again start over. (The 16 runs have 34 aliases go stale and 21
/// start over.)
#[test]
fn aliases_go_stale_in_long_runs_with_a_silent_prompt_and_start_over() {
    let mut seen = Seen::default();
    for seed in 0..16 {
        let (_, run) = run(seed, 1800, 300..1500);
        seen.went_stale += run.went_stale;
        seen.started_over += run.started_over;
    }
    assert!(seen.went_stale >= 10 && seen.started_over >= 5, "{seen:?}");
}
