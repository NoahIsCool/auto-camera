//! What must hold on any run, checked on generated ones: the sums, the
//! bounds between the counts, placing worked out the long way, the report
//! as its own baseline and as a file, and the orders that change nothing.
//!
//! The runs come from a small generator with a fixed seed per run, so
//! every machine checks the same four hundred, and a failure names its
//! seed.

use std::collections::BTreeMap;

use ac_core::{QueryId, Rect, SourceId, TrackState};

use crate::consistency::testkit::*;
use crate::consistency::{
    Kind, Look, Outcome, Report, Rules, Side, Tally, Tolerances, compare, score,
};
use crate::trace::{Confidences, SubjectTrace, TraceRecord};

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
/// made on: two people apart, a singer where one of them stands (one
/// thing under two prompts), and a microphone.
fn usual() -> [(&'static str, Rect); 4] {
    [
        (PERSON, person(0.10)),
        (PERSON, person(0.31)),
        ("singer", person(0.30)),
        ("mic", mic(0.50)),
    ]
}

/// A generated run: its trace, the confidences the trace carries, and
/// its looks.
type Run = (Vec<TraceRecord>, Confidences, Vec<Look>);

/// A generated run: up to sixty ticks of up to three sources whose
/// subjects come, go, move, change state and now and then change query,
/// some of them with a tracker's confidence, with looks at some of the
/// frames and at some frames the trace lacks.
fn any_run(seed: u64) -> Run {
    let mut dice = Dice(seed.wrapping_mul(0x9E37_79B9_7F4A_7C15) | 1);
    let (mut trace, mut looks) = (Vec::new(), Vec::new());
    let mut sure = Confidences::new();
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
                    dice.pick(&usual())
                };
                list.push(subject_of(query, new, bbox));
            }
            for subject in list.iter() {
                if dice.once_in(2) {
                    let confidence = dice.pick(&[0.1, 0.4, 0.5, 0.9, f32::NAN]);
                    sure.set(n, &SourceId(id.into()), subject.id, confidence);
                }
            }
            if frame == Some(n) && dice.once_in(3) {
                let queries: Vec<&str> = QUERIES.into_iter().filter(|_| !dice.once_in(4)).collect();
                let mut found: Vec<(&str, Rect)> =
                    usual().into_iter().filter(|_| !dice.once_in(4)).collect();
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
    (trace, sure, looks)
}

/// Checks what must hold between the counts of a row or of a total.
fn check_counts(t: &Tally, seed: u64) {
    let context = format!("seed {seed}: {t:?}");
    assert!(t.uncovered <= t.things, "{context}");
    assert!(t.on_nothing_episodes <= t.on_nothing, "{context}");
    assert!(t.on_nothing_longest <= t.on_nothing, "{context}");
    assert!(t.on_nothing_longest <= t.looks, "{context}");
    assert_eq!(t.on_nothing == 0, t.on_nothing_episodes == 0, "{context}");
    assert!(t.retired_late <= t.retired, "{context}");
    assert!(t.corrections + t.wrong_jumps <= t.jumps, "{context}");
    assert_eq!(
        t.jumps_unjudged(),
        t.jumps - t.corrections - t.wrong_jumps,
        "{context}"
    );
    assert!(t.unsure_on_a_thing <= t.unsure, "{context}");
    assert!(t.unsure <= t.tracked, "{context}");
    // A counted chain has a thing of its own.
    assert!(t.chains <= t.things, "{context}");
}

/// Checks what must hold in one query's row beyond [`check_counts`].
fn check_row(row: &Tally, seed: u64) {
    let context = format!("seed {seed}: {row:?}");
    check_counts(row, seed);
    // A thing nobody is on has no subject of the row's prompt on it.
    assert!(row.uncovered <= row.without_own_prompt, "{context}");
    assert!(row.without_own_prompt <= row.things, "{context}");
}

/// Checks what must hold in a source's totals beyond [`check_counts`].
fn check_total(total: &Tally, rules: &Rules, seed: u64) {
    let context = format!("seed {seed}: {total:?}");
    check_counts(total, seed);
    // A subject too many is on a thing, which is then covered.
    assert!(
        total.doubled == 0 || total.uncovered < total.things,
        "{context}"
    );
    // A counted chain has a thing at each of its looks, and fewer new
    // numbers than looks.
    assert!(
        total.chains * rules.chain_looks <= total.things,
        "{context}"
    );
    assert!(
        total.new_numbers + total.chains <= total.things,
        "{context}"
    );
}

#[test]
fn generated_runs_keep_what_must_hold() {
    let rules = Rules::default();
    let mut seen = Tally::default();
    let mut under_two = 0;
    for seed in 0..400 {
        let (trace, sure, looks) = any_run(seed);
        let scored = score(&trace, &sure, &looks, &rules).expect("a generated run scores");
        let mut total = Tally::default();
        for source in &scored.sources {
            let mut sum = Tally::default();
            let mut most = Tally::default();
            for query in &source.queries {
                let row = &query.counts;
                check_row(row, seed);
                sum.add(row);
                most.looks = most.looks.max(row.looks);
                most.looks_unplaced = most.looks_unplaced.max(row.looks_unplaced);
                most.things = most.things.max(row.things);
                most.uncovered = most.uncovered.max(row.uncovered);
                most.chains = most.chains.max(row.chains);
                most.new_numbers = most.new_numbers.max(row.new_numbers);
            }
            check_total(&source.total, &rules, seed);
            // What a source counts once is at least its largest row and
            // at most the sum of its rows; everything else is the sum.
            let own = [
                (most.looks, source.total.looks, sum.looks),
                (
                    most.looks_unplaced,
                    source.total.looks_unplaced,
                    sum.looks_unplaced,
                ),
                (most.things, source.total.things, sum.things),
                (most.uncovered, source.total.uncovered, sum.uncovered),
                (most.chains, source.total.chains, sum.chains),
                (most.new_numbers, source.total.new_numbers, sum.new_numbers),
            ];
            for (least, own, most) in own {
                assert!(least <= own && own <= most, "seed {seed}: {source:?}");
            }
            under_two += u64::from(source.total.things < sum.things);
            sum.looks = source.total.looks;
            sum.looks_unplaced = source.total.looks_unplaced;
            sum.things = source.total.things;
            sum.uncovered = source.total.uncovered;
            sum.chains = source.total.chains;
            sum.new_numbers = source.total.new_numbers;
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
        // Every box of a placed look is in its prompt's row, as a thing
        // that prompt boxed or as a box left out.
        let rows = scored.sources.iter().flat_map(|s| &s.queries);
        let in_rows: u64 = rows.map(|q| q.counts.things + q.counts.boxes_ignored).sum();
        assert_eq!(in_rows, boxes as u64, "seed {seed}");
        // Tracked, the long way: the tracking subjects that carry a
        // confidence on a tick.
        let tracked: usize = trace
            .iter()
            .flat_map(|r| r.sources.iter().map(move |s| (r.tick, s)))
            .map(|(tick, s)| {
                let tracking = s
                    .subjects
                    .iter()
                    .filter(|x| x.state == TrackState::Tracking);
                let sure = tracking.filter(|x| sure.of(tick, &s.id, x.id).is_some());
                sure.count()
            })
            .sum();
        assert_eq!(total.tracked, tracked as u64, "seed {seed}");
        assert_eq!(scored.certain(), tracked > 0, "seed {seed}");
        // The report is its own baseline, and reads back from its file.
        let same = compare(&scored, &scored, &Tolerances::exact()).expect("it compares");
        assert!(same.passes() && same.deltas.is_empty(), "seed {seed}");
        assert_eq!(same.outcome(), Outcome::Passes);
        assert_eq!(Report::from_json(&scored.to_json()), Ok(scored.clone()));
        seen.add(&scored.total);
    }
    // The runs are not idle: every count the checks are about occurs.
    for (name, count) in [
        ("looks", seen.looks),
        ("unplaced", seen.looks_unplaced),
        ("ignored", seen.boxes_ignored),
        ("retired", seen.retired),
        ("lost", seen.lost),
        ("recovered", seen.recovered),
        ("jumps", seen.jumps),
        ("corrections", seen.corrections),
        ("wrong jumps", seen.wrong_jumps),
        ("jumps not judged", seen.jumps_unjudged()),
        ("tracked", seen.tracked),
        ("unsure", seen.unsure),
        ("unsure on a thing", seen.unsure_on_a_thing),
        ("uncovered", seen.uncovered),
        ("without own prompt", seen.without_own_prompt),
        ("doubled", seen.doubled),
        ("on nothing", seen.on_nothing),
        ("chains", seen.chains),
        ("new numbers", seen.new_numbers),
        ("things under two prompts", under_two),
    ] {
        assert!(count > 0, "no generated run has {name}");
    }
}

#[test]
fn the_order_of_sources_and_of_looks_changes_nothing() {
    for seed in 0..200 {
        let (mut trace, sure, mut looks) = any_run(seed);
        let scored = report_with(&trace, &sure, &looks);
        for record in &mut trace {
            record.sources.reverse();
        }
        let mut dice = Dice(seed + 77);
        for i in (1..looks.len()).rev() {
            looks.swap(i, dice.below(i as u64 + 1) as usize);
        }
        assert_eq!(report_with(&trace, &sure, &looks), scored, "seed {seed}");
        // Nor does the order of a source's subjects or of a look's
        // queries.
        for source in trace.iter_mut().flat_map(|r| &mut r.sources) {
            source.subjects.reverse();
        }
        for look in &mut looks {
            look.queries.reverse();
        }
        assert_eq!(report_with(&trace, &sure, &looks), scored, "seed {seed}");
    }
}

#[test]
fn a_comparison_turned_round_swaps_rose_and_fell() {
    let none = Tolerances::exact();
    let (mut passed, mut failed, mut other) = (0, 0, 0);
    for seed in 0..100 {
        let (trace, sure, looks) = any_run(seed);
        // Another run altogether, and the same run with some of its
        // subjects taken out, which is the same input.
        let (other_trace, other_sure, other_looks) = any_run(seed + 1000);
        let mut thinned = trace.clone();
        for source in thinned.iter_mut().flat_map(|r| &mut r.sources) {
            source.subjects.retain(|s| s.id.0 % 2 == 0);
        }
        let a = report_with(&trace, &sure, &looks);
        for b in [
            report_with(&other_trace, &other_sure, &other_looks),
            report_with(&thinned, &sure, &looks),
        ] {
            let there = compare(&a, &b, &none).expect("the reports compare");
            let back = compare(&b, &a, &none).expect("the reports compare");
            assert_eq!(there.compared, back.compared, "seed {seed}");
            assert_eq!(there.deltas.len(), back.deltas.len(), "seed {seed}");
            for kind in [Kind::Input, Kind::Fault, Kind::Information] {
                assert_eq!(there.rose(kind), back.fell(kind), "seed {seed}");
                assert_eq!(there.fell(kind), back.rose(kind), "seed {seed}");
            }
            assert_eq!(there.absent.len(), back.absent.len(), "seed {seed}");
            let turned = |side: Side| match side {
                Side::Baseline => Side::Current,
                Side::Current => Side::Baseline,
            };
            assert_eq!(there.uncertain, back.uncertain.map(turned), "seed {seed}");
            assert_eq!((there.tolerated, back.tolerated), (0, 0), "seed {seed}");
            // Other input by what was counted is other input both ways.
            // Where only one trace carried confidences it is other input
            // one way, for the report that lacks them. Both ways pass
            // only when neither is other input and no fault count
            // differs at all.
            type Compared = crate::consistency::Comparison;
            let counted = |c: &Compared| !c.absent.is_empty() || c.of(Kind::Input).next().is_some();
            let unlike = |c: &Compared| c.outcome() == Outcome::OtherInput;
            assert_eq!(counted(&there), counted(&back), "seed {seed}");
            assert_eq!(unlike(&there), counted(&there) || there.lacks_certainty());
            assert_eq!(unlike(&back), counted(&back) || back.lacks_certainty());
            assert!(!(there.lacks_certainty() && back.lacks_certainty()));
            let faults = there.of(Kind::Fault).count();
            assert_eq!(
                there.passes() && back.passes(),
                !unlike(&there) && !unlike(&back) && faults == 0,
                "seed {seed}"
            );
            match there.outcome() {
                Outcome::Passes => passed += 1,
                Outcome::FaultRose => failed += 1,
                Outcome::OtherInput => other += 1,
            }
        }
    }
    // Every outcome occurs among the comparisons.
    assert!(
        passed > 0 && failed > 0 && other > 0,
        "{passed} {failed} {other}"
    );
}
