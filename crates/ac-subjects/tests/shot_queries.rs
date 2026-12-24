//! Property test of the rule for which queries make a subject's shots
//! (`ac_subjects::shot_queries`), against a model that is not the store's
//! counter.
//!
//! One pinned person stands still while four prompts box them or not:
//! in looks about a new frame (some in two results about that frame, some
//! with a prompt's box twice, in either order), in late results about an
//! older frame, with stretches in which nothing is reported and the
//! subject is lost, while the operator hides it, puts it on air and
//! removes prompts. How often each prompt finds them is drawn per case,
//! from never to nearly always, and drawn again half way, so that aliases
//! are made, earn their shots, go stale and come back.
//!
//! The model keeps the whole history: for each alias the looks that found
//! the subject under it, as positions among the looks that found the
//! subject at all. It states the rule in closed form:
//!
//! * an alias makes shots when at least [`SHOT_LOOKS`] looks found it,
//!   fewer than [`STALE_LOOKS`] looks that found the subject lie between
//!   each two of the newest [`SHOT_LOOKS`] of them, and fewer than
//!   [`STALE_LOOKS`] lie after the newest;
//! * it is stale when [`STALE_LOOKS`] or more looks have found the subject
//!   since the newest that found it, or since it was made if none did;
//! * when the primary query is removed, the first alias in sorted order
//!   that makes shots takes its place, or else the first that is not
//!   stale; with none, the subject is retired, or orphaned while on air.
//!
//! After every call the store's subject must have the model's primary
//! query, aliases and shot queries, and no call may make a second subject:
//! every box is the one person.

use std::collections::{BTreeMap, HashSet};
use std::time::Duration;

use ac_core::{Extent, Point, QueryId, Rect, SourceId, SubjectId};
use ac_subjects::shot_queries::{SHOT_LOOKS, STALE_LOOKS};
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
    /// The operator removes the prompt with this index.
    Remove(usize),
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
    prop_oneof![
        24 => look,
        4 => rolls().prop_map(|rolls| Op::Late { rolls }),
        1 => Just(Op::Wait),
        1 => any::<bool>().prop_map(Op::Hide),
        1 => any::<bool>().prop_map(Op::OnAir),
        1 => (0..PROMPTS.len()).prop_map(Op::Remove),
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

/// The boxes of the prompts whose rolls are below their rates: each at
/// [`home`], and once more just beside it for the prompts in `twice`.
fn boxes(
    rolls: [u8; 4],
    rates: [u8; 4],
    twice: u8,
    reversed: bool,
) -> (Vec<usize>, Vec<Detection>) {
    let drawn: Vec<usize> = (0..PROMPTS.len())
        .filter(|&i| rolls[i] < rates[i])
        .collect();
    let mut dets = Vec::new();
    for &i in &drawn {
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
    (drawn, dets)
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

    /// The rule for making shots, in closed form.
    fn makes_shots(&self, alias: &History) -> bool {
        let (need, stale) = (SHOT_LOOKS as usize, u64::from(STALE_LOOKS));
        let seen = &alias.sightings;
        let newest = &seen[seen.len().saturating_sub(need)..];
        seen.len() >= need
            && newest.windows(2).all(|pair| pair[1] - pair[0] - 1 < stale)
            && self.without(alias) < stale
    }

    /// The rule for being stale.
    fn is_stale(&self, alias: &History) -> bool {
        self.without(alias) >= u64::from(STALE_LOOKS)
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
            .or_else(|| self.aliases.iter().find(|(_, a)| !self.is_stale(a)))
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
        let (_, dets) = boxes([0; 4], [0, 0, 0, 1], 0, false);
        store.ingest_detections(t(0.0), &dets);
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
                            let (drawn, dets) = boxes(part, rates, twice, reversed);
                            events.extend(store.ingest_detections(t(now), &dets));
                            model.found(&drawn, false);
                            compare(&store, &model)?;
                        }
                        events.extend(store.tick(t(now)));
                    }
                    Op::Late { rolls } => {
                        let (drawn, dets) = boxes(rolls, rates, 0, false);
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
