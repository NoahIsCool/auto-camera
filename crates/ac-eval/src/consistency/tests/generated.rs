//! What must hold on any run, checked on generated ones: the sums, the
//! bounds between the counts, placing worked out the long way, the report
//! as its own baseline and as a file, and the orders that change nothing.
//!
//! The runs come from a small generator with a fixed seed per run, so
//! every machine checks the same four hundred, and a failure names its
//! seed.

use std::collections::BTreeMap;

use ac_core::{QueryId, Rect, TrackState};

use crate::consistency::testkit::*;
use crate::consistency::{Look, Report, Rules, Tally, Tolerances, Verdict, compare, score};
use crate::trace::{SubjectTrace, TraceRecord};

/// A small generator of numbers (xorshift64*): the same runs every time,
/// and no crate to add for them.
struct Dice(u64);

impl Dice {
    /// The next number.
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_F491_4F6C_DD1D)
    }

    /// A number below `n`.
    fn below(&mut self, n: u64) -> u64 {
        self.next() % n
    }

    /// True once in `n` times.
    fn once_in(&mut self, n: u64) -> bool {
        self.below(n) == 0
    }

    /// One of `items`.
    fn pick<T: Copy>(&mut self, items: &[T]) -> T {
        items[self.below(items.len() as u64) as usize]
    }
}

/// The sources of a generated run.
const SOURCES: [&str; 3] = ["a", "b", "c"];

/// Its queries.
const QUERIES: [&str; 3] = ["mic", PERSON, "singer"];

/// A box of a generated run: one of a few places and sizes, close enough
/// to each other for every rule to decide both ways, and now and then no
/// box at all.
fn any_box(dice: &mut Dice) -> Rect {
    if dice.once_in(40) {
        return Rect::new(f64::NAN, 0.3, 0.1, 0.4);
    }
    if dice.once_in(40) {
        return Rect::new(0.3, 0.3, 0.0, 0.4);
    }
    let x = dice.pick(&[0.10, 0.12, 0.15, 0.20, 0.30, 0.31, 0.50, 0.70]);
    if dice.once_in(3) {
        Rect::new(x, 0.4, dice.pick(&[0.008, 0.012, 0.02]), 0.06)
    } else {
        Rect::new(x, 0.3, dice.pick(&[0.1, 0.12]), 0.4)
    }
}

/// What a generated run's looks mostly find, and its subjects are mostly
/// made on: two people apart, a singer where one of them stands, and a
/// microphone.
fn things() -> [(&'static str, Rect); 4] {
    [
        (PERSON, person(0.10)),
        (PERSON, person(0.31)),
        ("singer", person(0.30)),
        ("mic", mic(0.50)),
    ]
}

/// A generated run: up to sixty ticks of up to three sources whose
/// subjects come, go, move, change state and now and then change query,
/// with looks at some of the frames and at some frames the trace lacks.
fn any_run(seed: u64) -> (Vec<TraceRecord>, Vec<Look>) {
    let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let (mut trace, mut looks) = (Vec::new(), Vec::new());
    let mut showing: BTreeMap<&str, u64> = BTreeMap::new();
    let mut subjects: BTreeMap<&str, Vec<SubjectTrace>> = BTreeMap::new();
    let mut n = dice.below(3);
    for _ in 0..dice.below(60) {
        // A gap in the ticks now and then.
        n += 1 + u64::from(dice.once_in(10));
        let mut sources = Vec::new();
        for id in SOURCES {
            if dice.once_in(8) {
                continue;
            }
            // A slow source shows its frame again.
            let frame = if dice.once_in(4) {
                showing.get(id).copied()
            } else {
                Some(n)
            };
            showing.extend(frame.map(|f| (id, f)));
            let list = subjects.entry(id).or_default();
            list.retain(|_| !dice.once_in(12));
            for subject in list.iter_mut() {
                if dice.once_in(8) {
                    subject.bbox = any_box(&mut dice);
                }
                if dice.once_in(6) {
                    subject.state = match subject.state {
                        TrackState::Tracking => TrackState::Lost,
                        TrackState::Lost => TrackState::Tracking,
                    };
                }
                if dice.once_in(30) {
                    subject.query = QueryId(dice.pick(&QUERIES).into());
                }
            }
            let new = dice.below(8) as u32;
            if dice.once_in(3) && list.iter().all(|s| s.id.0 != new) {
                let (query, bbox) = if dice.once_in(2) {
                    (dice.pick(&QUERIES), any_box(&mut dice))
                } else {
                    dice.pick(&things())
                };
                list.push(subject_of(query, new, bbox));
            }
            if frame == Some(n) && dice.once_in(3) {
                let queries: Vec<&str> = QUERIES.into_iter().filter(|_| !dice.once_in(4)).collect();
                let mut found: Vec<(&str, Rect)> =
                    things().into_iter().filter(|_| !dice.once_in(4)).collect();
                for _ in 0..dice.below(3) {
                    found.push((dice.pick(&QUERIES), any_box(&mut dice)));
                }
                looks.push(look_on(id, at(n), &queries, &found));
            }
            sources.push(source(id, frame.map(at), list.clone()));
        }
        let mut record = record(n, sources);
        record.skipped = u64::from(dice.once_in(15));
        trace.push(record);
    }
    if dice.once_in(2) {
        let found = [(PERSON, person(0.3))];
        looks.push(look_on(dice.pick(&SOURCES), at(1000), &QUERIES, &found));
    }
    if dice.once_in(4) {
        looks.push(look_on("d", at(1), &QUERIES, &[]));
    }
    (trace, looks)
}

/// Checks what must hold between the counts of one query's row.
fn check_row(row: &Tally, rules: &Rules, seed: u64) {
    let context = format!("seed {seed}: {row:?}");
    assert!(row.uncovered <= row.detections, "{context}");
    // A subject too many is on a detection, which is then covered.
    assert!(
        row.doubled == 0 || row.uncovered < row.detections,
        "{context}"
    );
    assert!(row.uncovered_under_other <= row.uncovered, "{context}");
    assert!(row.on_nothing_episodes <= row.on_nothing, "{context}");
    assert!(row.on_nothing_longest <= row.on_nothing, "{context}");
    assert!(row.on_nothing_longest <= row.looks, "{context}");
    assert_eq!(
        row.on_nothing == 0,
        row.on_nothing_episodes == 0,
        "{context}"
    );
    assert!(row.retired_late <= row.retired, "{context}");
    // A counted chain has a detection at each of its looks, and fewer
    // new numbers than looks.
    assert!(
        row.chains * rules.chain_looks <= row.detections,
        "{context}"
    );
    assert!(row.new_numbers + row.chains <= row.detections, "{context}");
}

#[test]
fn generated_runs_keep_what_must_hold() {
    let rules = Rules::default();
    let mut seen = Tally::default();
    for seed in 0..400 {
        let (trace, looks) = any_run(seed);
        let scored = score(&trace, &looks, &rules).expect("a generated run scores");
        let mut total = Tally::default();
        for source in &scored.sources {
            let mut sum = Tally::default();
            for query in &source.queries {
                check_row(&query.counts, &rules, seed);
                assert!(query.counts.looks <= source.total.looks, "seed {seed}");
                sum.add(&query.counts);
            }
            // A source's looks are its own; everything else is the sum.
            sum.looks = source.total.looks;
            sum.looks_unplaced = source.total.looks_unplaced;
            assert_eq!(sum, source.total, "seed {seed}");
            // Whatever went had come, and whatever came back had gone.
            assert!(sum.retired <= sum.created, "seed {seed}");
            assert!(sum.recovered <= sum.lost + sum.created, "seed {seed}");
            total.add(&source.total);
        }
        assert_eq!(total, scored.total, "seed {seed}");
        assert_eq!(scored.ticks, trace.len() as u64);
        // Placing, worked out the long way: a look is placed when some
        // record shows its frame.
        let placed = |look: &&Look| {
            trace
                .iter()
                .flat_map(|r| &r.sources)
                .any(|s| s.id == look.source && s.frame.is_some_and(|frame| frame.pts == look.pts))
        };
        let on_trace: Vec<&Look> = looks.iter().filter(placed).collect();
        let boxes: usize = on_trace.iter().map(|look| look.found.len()).sum();
        assert_eq!(total.looks, on_trace.len() as u64, "seed {seed}");
        assert_eq!(total.looks + total.looks_unplaced, looks.len() as u64);
        assert_eq!(total.detections + total.detections_ignored, boxes as u64);
        // The report is its own baseline, and reads back from its file.
        let same = compare(&scored, &scored, &Tolerances::exact()).expect("it compares");
        assert!(same.passes() && same.deltas.is_empty(), "seed {seed}");
        assert_eq!(Report::from_json(&scored.to_json()), Ok(scored.clone()));
        seen.add(&scored.total);
    }
    // The runs are not idle: every count the checks are about occurs.
    for (name, count) in [
        ("looks", seen.looks),
        ("unplaced", seen.looks_unplaced),
        ("ignored", seen.detections_ignored),
        ("retired", seen.retired),
        ("lost", seen.lost),
        ("recovered", seen.recovered),
        ("jumps", seen.jumps),
        ("uncovered", seen.uncovered),
        ("under another", seen.uncovered_under_other),
        ("doubled", seen.doubled),
        ("on nothing", seen.on_nothing),
        ("chains", seen.chains),
        ("new numbers", seen.new_numbers),
    ] {
        assert!(count > 0, "no generated run has {name}");
    }
}

#[test]
fn the_order_of_sources_and_of_looks_changes_nothing() {
    for seed in 0..200 {
        let (mut trace, mut looks) = any_run(seed);
        let scored = report(&trace, &looks);
        for record in &mut trace {
            record.sources.reverse();
        }
        let mut dice = Dice(seed + 77);
        for i in (1..looks.len()).rev() {
            looks.swap(i, dice.below(i as u64 + 1) as usize);
        }
        assert_eq!(report(&trace, &looks), scored, "seed {seed}");
        // Nor does the order of a source's subjects or of a look's
        // queries.
        for source in trace.iter_mut().flat_map(|r| &mut r.sources) {
            source.subjects.reverse();
        }
        for look in &mut looks {
            look.queries.reverse();
        }
        assert_eq!(report(&trace, &looks), scored, "seed {seed}");
    }
}

#[test]
fn a_comparison_turned_round_swaps_worse_and_better() {
    use Verdict::{Better, Changed, Equal, Worse};
    let none = Tolerances::exact();
    for seed in 0..100 {
        let (trace, looks) = any_run(seed);
        let (other_trace, other_looks) = any_run(seed + 1000);
        let (a, b) = (report(&trace, &looks), report(&other_trace, &other_looks));
        let there = compare(&a, &b, &none).expect("the reports compare");
        let back = compare(&b, &a, &none).expect("the reports compare");
        assert_eq!(
            there.count(Equal) + there.deltas.len() as u64,
            there.compared
        );
        assert_eq!(there.compared, back.compared, "seed {seed}");
        assert_eq!(there.count(Worse), back.count(Better), "seed {seed}");
        assert_eq!(there.count(Better), back.count(Worse), "seed {seed}");
        assert_eq!(there.count(Changed), back.count(Changed), "seed {seed}");
        assert_eq!(there.absent.len(), back.absent.len(), "seed {seed}");
        // Both ways pass only when nothing differs at all.
        let alike = there.deltas.is_empty() && there.absent.is_empty();
        assert_eq!(there.passes() && back.passes(), alike, "seed {seed}");
    }
}
