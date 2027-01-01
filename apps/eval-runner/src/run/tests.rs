//! Tests of the run loop on small synthetic studios.

use std::io;
use std::time::Duration;

use ac_core::TrackState;
use ac_director::ContentProfile;
use ac_engine::config::{DetectorSettings, QuerySettings};
use ac_eval::trace::{TraceRecord, parse_confidences, parse_trace};
use ac_sources::SourceConfig;
use ac_vision::{PassRecord, parse_pass_log};

use super::*;

/// A studio of one 160x90 synthetic source "cam" at `fps` with two
/// subjects, the synthetic detector at 10 passes a second and one query,
/// output at 160x90 and 30 fps.
fn studio(fps: f64) -> StudioConfig {
    let input = SourceConfig::Synthetic {
        width: 160,
        height: 90,
        fps,
        subjects: 2,
    };
    let mut c = StudioConfig::with_source("cam", input);
    c.detector = DetectorSettings::Synthetic { score: 0.9 };
    c.discovery.rate_hz = 10.0;
    c.queries.push(QuerySettings {
        id: None,
        name: "Person".into(),
        prompt: "person".into(),
        presets: None,
        literal: false,
        priority: None,
    });
    c.output.width = 160;
    c.output.height = 90;
    c.output.fps = 30;
    c
}

/// What a run wrote: its report, trace and detection log.
struct Outcome {
    /// The report.
    report: RunReport,
    /// The trace, as written.
    trace: String,
    /// The detection log, as written.
    log: String,
}

/// Runs `config` with `detections` and `options`, logging passes.
fn run(config: &StudioConfig, detections: &Detections, options: &RunOptions) -> Outcome {
    let runner = Runner::new(config, detections, options).unwrap();
    let (mut trace, mut log) = (Vec::new(), Vec::new());
    let report = runner
        .run(&VirtualClock::new(), &mut trace, Some(&mut log))
        .unwrap();
    Outcome {
        report,
        trace: String::from_utf8(trace).unwrap(),
        log: String::from_utf8(log).unwrap(),
    }
}

/// A run of `seconds`.
fn seconds(s: f64) -> RunOptions {
    RunOptions {
        seconds: Some(s),
        ..RunOptions::default()
    }
}

/// A replay of `log` at the default tolerance.
fn replay(log: &str) -> Detections {
    Detections::Replay {
        log: parse_pass_log(log).unwrap(),
        tolerance: None,
    }
}

/// The index of the first record where `a` and `b` differ.
fn first_difference(a: &[TraceRecord], b: &[TraceRecord]) -> Option<usize> {
    a.iter().zip(b).position(|(x, y)| x != y)
}

#[test]
fn a_live_run_traces_every_tick_on_simulated_time() {
    let out = run(&studio(30.0), &Detections::Live, &seconds(2.0));
    assert_eq!(out.report.ticks, 60);
    assert_eq!(out.report.detections, "live");
    let records = parse_trace(&out.trace).unwrap();
    assert_eq!(records.len(), 60);
    let period = Duration::from_secs_f64(1.0 / 30.0);
    for (n, r) in (0u32..).zip(&records) {
        assert_eq!(r.tick, u64::from(n) + 1);
        assert_eq!(r.pts, period * n);
        assert!(!r.late && r.skipped == 0, "never late on a virtual clock");
        // Tick n shows frame n of a source at the tick rate.
        assert_eq!(r.sources[0].frame.unwrap().seq, u64::from(n));
    }
    assert_eq!(out.report.media_s, (period * 59).as_secs_f64());
    // The operator took a wide after the first tick.
    assert!(records[0].switcher.program.is_none());
    assert!(records[1].switcher.program.is_some());
    // Discovery at 10 Hz found both subjects.
    let s = &out.report.sources[0];
    assert!(s.requests >= 15 && s.applied >= 15, "{s:?}");
    assert_eq!((s.misses, s.errors, s.recorded), (0, 0, None));
    assert_eq!(records[59].sources[0].subjects.len(), 2);
    let passes = parse_pass_log(&out.log).unwrap();
    assert_eq!(passes.len() as u64, s.applied);
    assert_eq!(out.report.logged, s.applied);
}

#[test]
fn with_the_director_on_auto_the_trace_says_why_each_shot_went_on_air() {
    let mut config = studio(30.0);
    config.director.mode = DirectorMode::Auto;
    config.director.profile = ContentProfile::Music;
    let out = run(&config, &Detections::Live, &seconds(20.0));
    let records = parse_trace(&out.trace).unwrap();
    assert_eq!(records.len(), 600);
    // No operator took a wide here: the first shot on program is the
    // director's, taken because nothing was on air.
    let first = records
        .iter()
        .find(|r| r.switcher.program.is_some())
        .expect("something went on air");
    let d = first.director.as_ref().expect("the trace has the decision");
    assert_eq!(d.reason, "nothing_on_air");
    assert_eq!(d.take, first.switcher.program);
    // Every change of program after it is a take in the same line, with
    // the director's reason for it (music cuts).
    let mut reasons = Vec::new();
    for w in records.windows(2) {
        if w[0].switcher.program == w[1].switcher.program || w[0].switcher.program.is_none() {
            continue;
        }
        let d = w[1].director.as_ref().expect("the trace has the decision");
        assert_eq!(d.take, w[1].switcher.program, "tick {}", w[1].tick);
        assert_eq!(d.take, d.suggestion, "tick {}", w[1].tick);
        if d.reason == "fallback" {
            // The line shows the cause too: the shot that was on air is
            // a poor picture on this tick, or no longer listed.
            let was = w[0].switcher.program.as_ref();
            let now = w[1].shots.iter().find(|s| Some(&s.id) == was);
            let quality = now.and_then(|s| s.quality);
            assert!(quality.is_none_or(|q| q < 0.3), "tick {}", w[1].tick);
        }
        reasons.push(d.reason.as_str());
    }
    assert!(reasons.len() >= 2, "{reasons:?}");
    assert!(
        reasons
            .iter()
            .all(|r| ["better", "max_dwell", "fallback"].contains(r)),
        "{reasons:?}"
    );
    // Between takes it says what it waits for, and every shot has the
    // quality the director went by.
    assert!(records.iter().any(|r| {
        let d = r.director.as_ref().unwrap();
        d.reason == "min_dwell" && d.take.is_none()
    }));
    let shots = records.iter().flat_map(|r| &r.shots);
    assert!(
        shots
            .clone()
            .all(|s| s.quality.is_some_and(|q| (0.0..=1.0).contains(&q)))
    );
    assert!(shots.clone().any(|s| s.quality == Some(1.0)));
}

#[test]
fn a_replay_of_a_runs_log_reproduces_its_trace_and_its_log() {
    let config = studio(30.0);
    let live = run(&config, &Detections::Live, &seconds(2.0));
    let again = run(&config, &Detections::Live, &seconds(2.0));
    assert_eq!(live.trace, again.trace, "a live run is deterministic too");
    let replayed = run(&config, &replay(&live.log), &seconds(2.0));
    assert_eq!(replayed.trace, live.trace, "byte for byte");
    assert_eq!(replayed.log, live.log, "every pass hit and was applied");
    let s = &replayed.report.sources[0];
    assert_eq!((s.misses, s.errors), (0, 0));
    assert_eq!(s.recorded, Some(parse_pass_log(&live.log).unwrap().len()));
    assert_eq!(s.applied, live.report.sources[0].applied);
    assert_eq!(replayed.report.detections, "replay");
}

/// The live run of `studio(30.0)` for two seconds, and a replay of its
/// log without pass `index`: the live and replayed traces, the tick (from
/// 0) that asked for the pass removed, and the passes each run applied.
fn without_pass(index: usize) -> (Vec<TraceRecord>, Vec<TraceRecord>, usize, (u64, u64)) {
    let config = studio(30.0);
    let live = run(&config, &Detections::Live, &seconds(2.0));
    let mut passes = parse_pass_log(&live.log).unwrap();
    let removed: PassRecord = passes.remove(index);
    let edited: String = passes.iter().map(PassRecord::to_json_line).collect();
    let replayed = run(&config, &replay(&edited), &seconds(2.0));
    assert_eq!(replayed.report.ticks, live.report.ticks, "it still runs");
    let s = &replayed.report.sources[0];
    assert_eq!((s.misses, s.errors), (1, 0));
    assert_eq!(replayed.log, edited, "every other pass was applied");
    let a = parse_trace(&live.trace).unwrap();
    let b = parse_trace(&replayed.trace).unwrap();
    // The pass was asked for at the tick that first showed its frame.
    let asked = a
        .iter()
        .position(|r| r.sources[0].frame.unwrap().seq == removed.seq)
        .unwrap();
    let applied = |o: &Outcome| o.report.sources[0].applied;
    (a, b, asked, (applied(&live), applied(&replayed)))
}

#[test]
fn a_pass_missing_from_the_log_skips_only_that_update() {
    // Without the first pass the subjects appear one pass later: the
    // replay matches the run until the tick that would have applied it.
    let (a, b, asked, _) = without_pass(0);
    assert_eq!(asked, 0);
    assert_eq!(first_difference(&a, &b), Some(asked + 1));
    assert!(a[1].sources[0].subjects.len() == 2 && b[1].sources[0].subjects.is_empty());
    // Without one in the middle, once the subjects are tracked, nothing
    // before that tick changes either, and every later pass still hits.
    let (a, b, asked, (live, replayed)) = without_pass(7);
    assert!(asked > 20, "{asked}");
    assert_eq!(a[..=asked], b[..=asked]);
    assert_eq!(a.len(), b.len());
    assert_eq!(replayed, live - 1);
}

#[test]
fn a_replay_with_a_wider_tolerance_answers_from_the_nearest_pass() {
    // A log made on a 30 fps source replayed on a 25 fps one: no frame
    // matches exactly, but within 20 ms every request finds a pass.
    let live = run(&studio(30.0), &Detections::Live, &seconds(1.0));
    let near = Detections::Replay {
        log: parse_pass_log(&live.log).unwrap(),
        tolerance: Some(Duration::from_millis(20)),
    };
    let out = run(&studio(25.0), &near, &seconds(1.0));
    let s = &out.report.sources[0];
    assert!(s.requests > 0 && s.misses == 0, "{s:?}");
    let exact = Detections::Replay {
        log: parse_pass_log(&live.log).unwrap(),
        tolerance: Some(Duration::ZERO),
    };
    let out = run(&studio(25.0), &exact, &seconds(1.0));
    assert!(out.report.sources[0].misses > 0);
}

#[test]
fn answers_arrive_after_the_stated_latency() {
    let first_applied = |latency_ticks| {
        let options = RunOptions {
            latency_ticks,
            ..seconds(1.0)
        };
        let out = run(&studio(30.0), &Detections::Live, &options);
        let records = parse_trace(&out.trace).unwrap();
        records
            .iter()
            .position(|r| !r.sources[0].subjects.is_empty())
            .unwrap()
    };
    // Asked on the first tick, applied on tick 1 or tick 4.
    assert_eq!(first_applied(1), 1);
    assert_eq!(first_applied(4), 4);
}

#[test]
fn a_studio_without_a_detector_runs_without_discovery() {
    let mut config = studio(30.0);
    config.detector = DetectorSettings::None;
    let out = run(&config, &Detections::Live, &seconds(0.5));
    assert_eq!(out.report.ticks, 15);
    assert_eq!(out.report.sources[0].requests, 0);
    assert!(out.log.is_empty());
}

#[test]
fn passes_of_other_sources_are_counted_and_never_used() {
    let live = run(&studio(30.0), &Detections::Live, &seconds(1.0));
    let foreign = live
        .log
        .replace("\"source\":\"cam\"", "\"source\":\"other\"");
    let out = run(&studio(30.0), &replay(&foreign), &seconds(1.0));
    let passes = parse_pass_log(&live.log).unwrap().len();
    assert_eq!(out.report.foreign_passes, passes);
    let s = &out.report.sources[0];
    assert_eq!((s.recorded, s.applied), (Some(0), 0));
    assert_eq!(s.misses, s.requests);
}

#[test]
fn a_run_length_is_counted_in_ticks() {
    let pattern = || {
        let p = ac_sources::SyntheticPattern::new(16, 16, 30.0, 1).unwrap();
        vec![Input::pattern(ac_core::SourceId("p".into()), p)]
    };
    assert_eq!(tick_limit(Some(2.0), 30, &pattern()).unwrap(), Some(60));
    assert_eq!(tick_limit(Some(0.049), 30, &pattern()).unwrap(), Some(1));
    assert_eq!(tick_limit(Some(0.01), 30, &pattern()).unwrap(), Some(1));
    for bad in [0.0, -1.0, f64::NAN, f64::INFINITY] {
        let err = tick_limit(Some(bad), 30, &pattern()).unwrap_err();
        assert!(err.to_string().contains("positive"), "{bad}: {err}");
    }
    assert!(tick_limit(Some(1e300), 30, &pattern()).is_err());
    let err = tick_limit(None, 30, &pattern()).unwrap_err();
    assert!(err.to_string().contains("never ends"), "{err}");
    assert_eq!(tick_limit(None, 30, &[]).unwrap(), None);
}

#[test]
fn bad_options_and_studios_are_refused_before_running() {
    let config = studio(30.0);
    let zero = RunOptions {
        latency_ticks: 0,
        ..seconds(1.0)
    };
    let err = Runner::new(&config, &Detections::Live, &zero).unwrap_err();
    assert!(err.to_string().contains("at least one tick"), "{err}");
    let err = Runner::new(&config, &Detections::Live, &RunOptions::default()).unwrap_err();
    assert!(err.to_string().contains("never ends"), "{err}");
    let mut bad = config.clone();
    bad.output.width = 0;
    assert!(matches!(
        Runner::new(&bad, &Detections::Live, &seconds(1.0)),
        Err(RunError::Setup(_))
    ));
}

/// A writer that always fails.
struct Broken;

impl Write for Broken {
    fn write(&mut self, _: &[u8]) -> io::Result<usize> {
        Err(io::Error::other("disk full"))
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[test]
fn a_trace_that_cannot_be_written_ends_the_run() {
    let runner = Runner::new(&studio(30.0), &Detections::Live, &seconds(1.0)).unwrap();
    let err = runner
        .run(&VirtualClock::new(), &mut Broken, None)
        .unwrap_err();
    assert!(matches!(err, RunError::Write(_)), "{err}");
    assert!(err.to_string().contains("disk full"), "{err}");
}

#[test]
fn the_clock_moves_by_exactly_the_ticks_run() {
    let clock = VirtualClock::new();
    let runner = Runner::new(&studio(30.0), &Detections::Live, &seconds(1.0)).unwrap();
    let report = runner.run(&clock, &mut io::sink(), None).unwrap();
    assert_eq!(report.ticks, 30);
    // It slept up to the last tick and no further.
    let period = Duration::from_secs_f64(1.0 / 30.0);
    assert_eq!(clock.now(), period * 29);
    assert_eq!(report.logged, 0, "no log was asked for");
}

/// [`studio`] at 30 fps with three subjects, which pass each other: its
/// trackers doubt now and then, and a subject is at times tracked from
/// its detections alone.
fn crowded() -> StudioConfig {
    let mut config = studio(30.0);
    config.sources[0].input = SourceConfig::Synthetic {
        width: 160,
        height: 90,
        fps: 30.0,
        subjects: 3,
    };
    config
}

/// Each subject entry of a trace as (tick, state, confidence).
fn entries(trace: &str) -> Vec<(u64, TrackState, Option<f32>)> {
    let confidences = parse_confidences(trace).unwrap();
    let mut entries = Vec::new();
    for record in parse_trace(trace).unwrap() {
        let source = &record.sources[0];
        for subject in &source.subjects {
            let confidence = confidences.of(record.tick, &source.id, subject.id);
            entries.push((record.tick, subject.state, confidence));
        }
    }
    entries
}

/// `line` without the confidences in its subjects' entries.
fn without_confidences(line: &str) -> String {
    let mut out = String::new();
    let mut rest = line;
    while let Some(at) = rest.find(",\"confidence\":") {
        out.push_str(&rest[..at]);
        let tail = &rest[at..];
        rest = &tail[tail.find('}').unwrap()..];
    }
    out + rest
}

#[test]
fn the_trace_carries_the_tracker_confidence_of_each_tracked_subject() {
    let out = run(&studio(30.0), &Detections::Live, &seconds(2.0));
    let entries = entries(&out.trace);
    // Two subjects from the second tick on, each tracked on every tick.
    assert_eq!(entries.len(), 2 * 59);
    for (tick, state, confidence) in &entries {
        assert_eq!(*state, TrackState::Tracking, "tick {tick}");
        let c = confidence.unwrap_or_else(|| panic!("tick {tick} has none"));
        assert!((0.0..=1.0).contains(&c), "tick {tick}: {c}");
    }
    // A tracker is sure of the patch it has just been given.
    assert_eq!(entries[0], (2, TrackState::Tracking, Some(1.0)));
    // The confidences move with the picture: they are the tracker's
    // reports, not one number written again and again.
    let mut seen: Vec<u32> = entries.iter().map(|e| e.2.unwrap().to_bits()).collect();
    seen.sort_unstable();
    seen.dedup();
    assert!(seen.len() > 30, "{}", seen.len());
}

#[test]
fn a_subject_no_tracker_runs_on_carries_no_confidence() {
    let out = run(&crowded(), &Detections::Live, &seconds(10.0));
    let entries = entries(&out.trace);
    let tracking = |e: &&(u64, TrackState, Option<f32>)| e.1 == TrackState::Tracking;
    let without = entries.iter().filter(tracking).filter(|e| e.2.is_none());
    // The third subject is created beside another and tracked from its
    // detections alone at first: its entries have no confidence, not the
    // score of its detection (0.9 in this studio), which the engine's
    // snapshot holds in the same field.
    assert!(without.count() >= 4, "this studio no longer has such ticks");
    assert!(entries.iter().all(|e| e.2 != Some(0.9)));
    // Where its trackers doubt, the trace says so.
    let unsure = entries.iter().filter(|e| e.2.is_some_and(|c| c < 0.5));
    assert!(unsure.count() >= 10, "this studio no longer has such ticks");
    assert!(entries.iter().all(|e| e.2.is_none() || tracking(&e)));
}

#[test]
fn a_trace_without_its_confidences_is_the_cores_record() {
    let out = run(&crowded(), &Detections::Live, &seconds(3.0));
    let confidences = parse_confidences(&out.trace).unwrap();
    assert!(!confidences.is_empty());
    let records = parse_trace(&out.trace).unwrap();
    assert_eq!(records.len(), 90);
    for (record, line) in records.iter().zip(out.trace.lines()) {
        // What was written is the record with its confidences, and
        // without them it is the line the record alone gives: a build
        // that wrote none wrote these bytes.
        assert_eq!(record.to_json_line_with(&confidences).trim_end(), line);
        assert_eq!(record.to_json_line().trim_end(), without_confidences(line));
    }
    // The first tick has no subject yet, so nothing is added to its line.
    assert!(!out.trace.lines().next().unwrap().contains("confidence"));
    assert!(out.trace.lines().nth(1).unwrap().contains("confidence"));
}

/// [`studio`] at 30 fps with one subject: nobody crosses its path, so its
/// tracker holds it for as long as it is believed.
fn solo() -> StudioConfig {
    let mut config = studio(30.0);
    config.sources[0].input = SourceConfig::Synthetic {
        width: 160,
        height: 90,
        fps: 30.0,
        subjects: 1,
    };
    config
}

/// `log` with the detection of every pass from pass `from` on made a
/// faint box (the detector sees the subject only faintly from then on),
/// or left out (it does not see it at all).
fn missed_from(log: &str, from: usize, faintly: bool) -> String {
    let mut passes = parse_pass_log(log).unwrap();
    for pass in passes.iter_mut().skip(from) {
        let mut missed = pass.detections.remove(0);
        missed.score = 0.2;
        if faintly {
            pass.faint.push(missed);
        }
    }
    passes.iter().map(PassRecord::to_json_line).collect()
}

/// The states of the subjects on the last tick of a run, in id order.
fn states_at_the_end(o: &Outcome) -> Vec<TrackState> {
    let records = parse_trace(&o.trace).unwrap();
    let last = &records.last().unwrap().sources[0];
    last.subjects.iter().map(|s| s.state).collect()
}

/// A pass's faint boxes come through a replay as they were recorded, are
/// counted in the report, and speak for the subject that the detector
/// sees only faintly after its tenth pass: it is tracked to the end. Not
/// seen at all it is lost, and until the detector's silence is believed
/// the two replays are the same run.
#[test]
fn a_replay_hands_on_the_faint_boxes_of_its_log() {
    let config = solo();
    let live = run(&config, &Detections::Live, &seconds(8.0));
    let passes = parse_pass_log(&live.log).unwrap();
    assert!(passes.len() >= 40, "{}", passes.len());
    assert!(
        passes
            .iter()
            .all(|p| p.detections.len() == 1 && p.faint.is_empty())
    );
    let s = &live.report.sources[0];
    assert_eq!((s.faint, s.glimpses), (0, 0), "a detector without any");
    assert_eq!(states_at_the_end(&live), [TrackState::Tracking]);

    let faint_log = missed_from(&live.log, 10, true);
    let faintly = run(&config, &replay(&faint_log), &seconds(8.0));
    assert_eq!(faintly.log, faint_log, "byte for byte");
    let s = &faintly.report.sources[0];
    let faint_passes = (passes.len() - 10) as u64;
    assert_eq!((s.misses, s.errors), (0, 0));
    assert_eq!(s.faint, faint_passes);
    assert_eq!(s.glimpses, faint_passes, "each speaks for the subject");
    assert_eq!(states_at_the_end(&faintly), [TrackState::Tracking]);

    let missed_log = missed_from(&live.log, 10, false);
    let missed = run(&config, &replay(&missed_log), &seconds(8.0));
    let s = &missed.report.sources[0];
    assert_eq!((s.faint, s.glimpses), (0, 0));
    assert_eq!(states_at_the_end(&missed), [TrackState::Lost]);
    // The first pass more than three seconds after the last that found
    // the subject is the one that is believed: the runs part within a
    // few ticks of its frame.
    let found_last = passes[9].pts;
    let believed = passes
        .iter()
        .map(|p| p.pts)
        .find(|&pts| pts > found_last + Duration::from_secs(3))
        .expect("a pass three seconds later");
    let tick = (believed.as_secs_f64() * 30.0).round() as usize;
    let a = parse_trace(&faintly.trace).unwrap();
    let b = parse_trace(&missed.trace).unwrap();
    let first = first_difference(&a, &b).expect("the runs part");
    assert!(
        (tick..=tick + 12).contains(&first),
        "they part at tick {first}, and the pass believed is about tick {tick}"
    );
}

/// Each source's report counts its own faint boxes and glimpses: of two
/// cameras on one scene, the detector sees the second one's subject only
/// faintly after its tenth pass.
#[test]
fn each_sources_report_counts_its_own_glimpses() {
    let mut config = solo();
    let mut second = config.sources[0].clone();
    second.id = "cam2".into();
    config.sources.push(second);
    let live = run(&config, &Detections::Live, &seconds(4.0));
    let of = |source: &str| -> String {
        let key = format!("\"source\":\"{source}\"");
        live.log
            .lines()
            .filter(|l| l.contains(&key))
            .map(|l| format!("{l}\n"))
            .collect()
    };
    let passes = parse_pass_log(&of("cam2")).unwrap().len() as u64;
    assert!(passes >= 20, "{passes}");
    let log = of("cam") + &missed_from(&of("cam2"), 10, true);

    let out = run(&config, &replay(&log), &seconds(4.0));

    let (first, second) = (&out.report.sources[0], &out.report.sources[1]);
    assert_eq!((first.faint, first.glimpses), (0, 0));
    assert_eq!((second.faint, second.glimpses), (passes - 10, passes - 10));
    assert_eq!((second.misses, second.errors), (0, 0));
}
