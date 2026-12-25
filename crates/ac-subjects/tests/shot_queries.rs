//! Property test of the rule for which queries make a subject's shots
//! (`ac_subjects::shot_queries`), against a model that is not the store's
//! counter.
//!
//! One pinned person stands still while four prompts box them or not:
//! in looks about a new frame (some in two results about that frame, some
//! with a prompt's box twice, in either order), in late results about an
//! older frame, with stretches in which nothing is reported and the
//! subject is lost, while the operator hides it, puts it on air and
//! removes prompts, the subject's own among them. How often each prompt
//! finds them is drawn per case, from never to nearly always, and drawn
//! again half way. Prompts that box at random are never silent for
//! [`STALE_LOOKS`] looks, so a case also has runs of looks that all find
//! the same prompts and no others, most of them as long as one of the
//! rule's two limits, or a look or two shorter or longer. So aliases are
//! made, earn their shots or come too late to, keep them through pauses,
//! go stale and start over.
//!
//! The model keeps the whole history: for each alias the looks that found
//! the subject under it, as positions among the looks that found the
//! subject at all. It states the rule in closed form, with a pause being
//! the looks that found the subject between two sightings of the alias:
//!
//! * an alias has earned its shots when [`SHOT_LOOKS`] sightings in a
//!   row have pauses shorter than [`EARN_WITHIN`] between them, and no
//!   pause since is as long as [`STALE_LOOKS`];
//! * it makes shots when it has earned them and fewer than
//!   [`STALE_LOOKS`] looks have found the subject since its newest
//!   sighting;
//! * its claim stands when it has not earned them and fewer than
//!   [`EARN_WITHIN`] looks have found the subject since its newest
//!   sighting, or since it was made if it has none;
//! * when the primary query is removed, the first alias in sorted order
//!   that makes shots takes its place, or else the first whose claim
//!   stands; with none, the subject is retired, or orphaned while on air.
//!
//! After every call the store's subject must have the model's primary
//! query, aliases and shot queries, and no call may make a second subject:
//! every box is the one person.

use std::collections::{BTreeMap, HashSet};
use std::time::Duration;

use ac_core::{Extent, Point, QueryId, Rect, SourceId, SubjectId};
use ac_subjects::shot_queries::{EARN_WITHIN, SHOT_LOOKS, STALE_LOOKS};
use ac_subjects::{Detection, RetireReason, StoreConfig, StoreEvent, SubjectStore};
use proptest::prelude::*;

/// The prompts, in sorted order: an index into them orders like the query
/// ids the store sorts aliases by.
const PROMPTS: [&str; 4] = ["alto", "bass", "choir", "speaker"];

/// The one subject.
const ONE: SubjectId = SubjectId(1);

/// One call on the store. A prompt is *drawn* by a call when the call's
/// roll for it is below the rate of the case's current half.
#[derive(Debug, Clone)]
enum Op {
    /// A look about a new frame, a second later.
    Look {
        /// The rolls of the look, one per prompt.
        rolls: [u8; 4],
        /// When given, the look comes in two results about its frame, and
        /// these are the rolls of the second.
        second: Option<[u8; 4]>,
        /// The prompts (as a bit mask) whose box comes twice, the second a
        /// few thousandths beside the first.
        twice: u8,
        /// The boxes come in reverse order.
        reversed: bool,
    },
    /// A run of looks, a second apart, that each find the same prompts,
    /// whatever the rates of the case.
    Run {
        /// How many looks.
        looks: u32,
        /// The prompts (as a bit mask) that every one of them finds.
        found: u8,
    },
    /// A result about a frame half a second before the newest that a look
    /// was about.
    Late {
        /// Its rolls, one per prompt.
        rolls: [u8; 4],
    },
    /// Two seconds in which nothing is reported: the subject is lost.
    Wait,
    /// The operator hides or shows the subject.
    Hide(bool),
    /// The switcher puts the subject on air or takes it off.
    OnAir(bool),
    /// The operator removes the prompt with this index, or, with none,
    /// the prompt that is the subject's primary query.
    Remove(Option<usize>),
}

/// Strategy for one call.
fn op() -> impl Strategy<Value = Op> {
    let rolls = || any::<[u8; 4]>();
    let second = prop::option::weighted(0.15, rolls());
    let look = (rolls(), second, 0u8..16, any::<bool>()).prop_map(|parts| {
        let (rolls, second, twice, reversed) = parts;
        Op::Look {
            rolls,
            second,
            twice,
            reversed,
        }
    });
    // A run is as long as one of the limits, a look or two shorter or
    // longer, or of any length up to a little over the longer limit.
    let (earn, stale) = (EARN_WITHIN, STALE_LOOKS);
    let length = prop_oneof![
        2 => prop::sample::select(vec![earn - 1, earn, earn + 1]),
        3 => prop::sample::select(vec![stale - 2, stale - 1, stale, stale + 1]),
        1 => 1..stale + 10,
    ];
    let run = (length, 0u8..16).prop_map(|(looks, found)| Op::Run { looks, found });
    prop_oneof![
        24 => look,
        3 => run,
        4 => rolls().prop_map(|rolls| Op::Late { rolls }),
        1 => Just(Op::Wait),
        1 => any::<bool>().prop_map(Op::Hide),
        1 => any::<bool>().prop_map(Op::OnAir),
        2 => prop::option::of(0..PROMPTS.len()).prop_map(Op::Remove),
    ]
}

/// Strategy for how often each prompt finds the person in one half of a
/// case, as the bound its rolls must stay below: never, one look in ten,
/// one in three, nine in ten, always.
fn rates() -> impl Strategy<Value = [u8; 4]> {
    let rate = || prop::sample::select(vec![0u8, 26, 85, 230, 255]);
    [rate(), rate(), rate(), rate()]
}

/// Where the person stands.
fn home() -> Rect {
    Rect::from_center(Point { x: 0.4, y: 0.5 }, 0.1, 0.3)
}

/// The id of prompt `i`.
fn query(i: usize) -> QueryId {
    QueryId(PROMPTS[i].into())
}

/// The prompts whose rolls are below their rates.
fn drawn(rolls: [u8; 4], rates: [u8; 4]) -> Vec<usize> {
    (0..PROMPTS.len())
        .filter(|&i| rolls[i] < rates[i])
        .collect()
}

/// The prompts in the bit mask `found`.
fn masked(found: u8) -> Vec<usize> {
    (0..PROMPTS.len())
        .filter(|&i| found & (1 << i) != 0)
        .collect()
}

/// The boxes of the prompts `drawn`: each at [`home`], and once more just
/// beside it for the prompts in `twice`.
fn boxes(drawn: &[usize], twice: u8, reversed: bool) -> Vec<Detection> {
    let mut dets = Vec::new();
    for &i in drawn {
        let det = |bbox| Detection {
            query: query(i),
            bbox,
            score: 0.9,
            extent: Extent::Person,
        };
        dets.push(det(home()));
        if twice & (1 << i) != 0 {
            dets.push(det(Rect {
                x: home().x + 0.004,
                ..home()
            }));
        }
    }
    if reversed {
        dets.reverse();
    }
    dets
}

/// What the model keeps of one alias.
#[derive(Debug, Clone, Default)]
struct History {
    /// How many looks had found the subject when the alias was made, the
    /// look that made it not included.
    made: u64,
    /// The looks that found the subject under the alias, each as its
    /// position among the looks that found the subject (from 1).
    sightings: Vec<u64>,
}

/// The model of the one subject; see the module docs.
#[derive(Debug, Clone)]
struct Model {
    /// The primary query, as an index into [`PROMPTS`].
    primary: usize,
    /// The aliases, by index into [`PROMPTS`], which is sorted order.
    aliases: BTreeMap<usize, History>,
    /// How many looks have found the subject.
    counted: u64,
    /// The newest look is among them.
    newest_counted: bool,
    /// The subject is on air.
    on_air: bool,
}

impl Model {
    /// Looks that found the subject since the newest that found `alias`,
    /// or since the alias was made.
    fn without(&self, alias: &History) -> u64 {
        self.counted - alias.sightings.last().copied().unwrap_or(alias.made)
    }

    /// The rule for having earned shots, in closed form: since the last
    /// pause that was too long to keep them through, if there was one,
    /// some [`SHOT_LOOKS`] sightings in a row lay close enough together.
    fn has_earned(alias: &History) -> bool {
        let (earn, stale) = (u64::from(EARN_WITHIN), u64::from(STALE_LOOKS));
        let pauses: Vec<u64> = (alias.sightings.windows(2))
            .map(|pair| pair[1] - pair[0] - 1)
            .collect();
        let too_long = pauses.iter().rposition(|&pause| pause >= stale);
        let since = &pauses[too_long.map_or(0, |at| at + 1)..];
        // Sightings in a row have one pause fewer between them.
        let row = SHOT_LOOKS as usize - 1;
        (since.windows(row)).any(|close| close.iter().all(|&pause| pause < earn))
    }

    /// The rule for making shots.
    fn makes_shots(&self, alias: &History) -> bool {
        Self::has_earned(alias) && self.without(alias) < u64::from(STALE_LOOKS)
    }

    /// The rule for a claim that stands.
    fn claims(&self, alias: &History) -> bool {
        !Self::has_earned(alias) && self.without(alias) < u64::from(EARN_WITHIN)
    }

    /// A result found the subject under the prompts `drawn`: a part of
    /// the newest look, or, when `late`, a result about an older frame.
    fn found(&mut self, drawn: &[usize], late: bool) {
        if drawn.is_empty() {
            return;
        }
        if !late && !self.newest_counted {
            self.counted += 1;
            self.newest_counted = true;
        }
        let (counted, primary) = (self.counted, self.primary);
        for &i in drawn.iter().filter(|&&i| i != primary) {
            let made = if late { counted } else { counted - 1 };
            let alias = self.aliases.entry(i).or_insert(History {
                made,
                sightings: Vec::new(),
            });
            if !late && alias.sightings.last() != Some(&counted) {
                alias.sightings.push(counted);
            }
        }
    }

    /// The operator removed prompt `i`. False when the subject goes with
    /// it: no alias may take the primary query's place.
    fn remove(&mut self, i: usize) -> bool {
        self.aliases.remove(&i);
        if i != self.primary {
            return true;
        }
        let heir = (self.aliases.iter().find(|(_, a)| self.makes_shots(a)))
            .or_else(|| self.aliases.iter().find(|(_, a)| self.claims(a)))
            .map(|(&i, _)| i);
        let Some(heir) = heir else {
            return false;
        };
        self.aliases.remove(&heir);
        self.primary = heir;
        true
    }

    /// The queries that make shots: the primary, then the aliases that
    /// do, in sorted order.
    fn shot_queries(&self) -> Vec<QueryId> {
        let aliases = self.aliases.iter().filter(|(_, a)| self.makes_shots(a));
        std::iter::once(self.primary)
            .chain(aliases.map(|(&i, _)| i))
            .map(query)
            .collect()
    }
}

/// Media time `secs` seconds into the stream.
fn t(secs: f64) -> Duration {
    Duration::from_secs_f64(secs)
}

/// Holds the store's one subject to the model.
fn compare(store: &SubjectStore, model: &Model) -> Result<(), TestCaseError> {
    prop_assert_eq!(store.len(), 1);
    let rec = store.record(ONE).expect("the one subject");
    prop_assert_eq!(&rec.subject.query, &query(model.primary));
    let aliases: Vec<QueryId> = model.aliases.keys().map(|&i| query(i)).collect();
    prop_assert_eq!(rec.aliases.iter().cloned().collect::<Vec<_>>(), aliases);
    let shots: Vec<QueryId> = rec.shot_queries().cloned().collect();
    prop_assert_eq!(shots, model.shot_queries());
    Ok(())
}

proptest! {
    /// The store's shot queries are the model's after every call; see the
    /// module docs.
    #[test]
    fn shot_queries_follow_the_looks(
        first_half in (rates(), prop::collection::vec(op(), 0..70)),
        second_half in (rates(), prop::collection::vec(op(), 0..70)),
    ) {
        let mut store = SubjectStore::new(SourceId("cam".into()), StoreConfig::default())
            .expect("the default config is valid");
        // The person, found as a speaker, and pinned: nothing but the
        // removal of their last prompt retires them.
        store.ingest_detections(t(0.0), &boxes(&[3], 0, false));
        store.set_pinned(ONE, true).expect("the subject is live");
        let mut model = Model {
            primary: 3,
            aliases: BTreeMap::new(),
            counted: 0,
            newest_counted: false,
            on_air: false,
        };
        compare(&store, &model)?;
        // The time, and the frame the newest look was about.
        let (mut now, mut newest) = (0.0_f64, 0.0_f64);
        'case: for (rates, ops) in [first_half, second_half] {
            for op in ops {
                let mut events = Vec::new();
                match op {
                    Op::Look { rolls, second, twice, reversed } => {
                        now += 1.0;
                        newest = now;
                        model.newest_counted = false;
                        for part in std::iter::once(rolls).chain(second) {
                            let drawn = drawn(part, rates);
                            let dets = boxes(&drawn, twice, reversed);
                            events.extend(store.ingest_detections(t(now), &dets));
                            model.found(&drawn, false);
                            compare(&store, &model)?;
                        }
                        events.extend(store.tick(t(now)));
                    }
                    Op::Run { looks, found } => {
                        let drawn = masked(found);
                        let dets = boxes(&drawn, 0, false);
                        for _ in 0..looks {
                            now += 1.0;
                            newest = now;
                            model.newest_counted = false;
                            events.extend(store.ingest_detections(t(now), &dets));
                            model.found(&drawn, false);
                            compare(&store, &model)?;
                            events.extend(store.tick(t(now)));
                        }
                    }
                    Op::Late { rolls } => {
                        let drawn = drawn(rolls, rates);
                        let dets = boxes(&drawn, 0, false);
                        let pts = (newest - 0.5).max(0.0);
                        events.extend(store.ingest_detections(t(pts), &dets));
                        // Before the second look there is no older frame:
                        // the first frame again is part of the first look.
                        model.found(&drawn, pts < newest);
                    }
                    Op::Wait => {
                        now += 2.0;
                        events.extend(store.tick(t(now)));
                    }
                    Op::Hide(hidden) => store.set_hidden(ONE, hidden).expect("live"),
                    Op::OnAir(on_air) => {
                        let ids = if on_air { HashSet::from([ONE]) } else { HashSet::new() };
                        store.set_protected(&ids);
                        model.on_air = on_air;
                        events.extend(store.tick(t(now)));
                    }
                    Op::Remove(i) => {
                        let i = i.unwrap_or(model.primary);
                        let removed = store.remove_query(&query(i));
                        if !model.remove(i) {
                            // Their last prompt: an orphan on air, as it
                            // was but for the mark, and gone otherwise.
                            if model.on_air {
                                prop_assert!(removed.is_empty(), "{:?}", removed);
                                let rec = store.record(ONE).expect("the orphan");
                                prop_assert!(rec.orphaned);
                                compare(&store, &model)?;
                            } else {
                                let retired = StoreEvent::Retired {
                                    id: ONE,
                                    reason: RetireReason::QueryRemoved,
                                };
                                prop_assert!(removed.contains(&retired), "{:?}", removed);
                                prop_assert!(store.is_empty());
                            }
                            break 'case;
                        }
                    }
                }
                let twin = events.iter().any(|e| matches!(e, StoreEvent::Created { .. }));
                prop_assert!(!twin, "{:?}", events);
                compare(&store, &model)?;
            }
        }
    }
}
