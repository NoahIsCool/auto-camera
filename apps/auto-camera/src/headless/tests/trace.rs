//! Headless runs with `--trace`: a line for every tick, a trace file that
//! cannot be created failing the run before the engine starts, no empty
//! trace left behind by an engine that does not start, and a trace whose
//! engine was left behind closed without holding the run.

use super::*;
use ac_engine::TraceRecord;

/// Run options with a trace at `trace`.
fn traced(seconds: f64, trace: &Path) -> HeadlessOptions {
    HeadlessOptions {
        trace: Some(trace.to_owned()),
        ..options(seconds, None)
    }
}

#[test]
fn a_traced_run_writes_a_line_for_every_tick() {
    let path = temp_path("run.jsonl");
    let s = run(
        studio(),
        Path::new("studio.toml"),
        &traced(0.6, &path),
        &QuitSignal::new(),
    );
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    assert!(s.ok, "{:?}", s.error);
    let trace = s.trace.as_ref().expect("the summary reports the trace");
    assert_eq!(trace.path, path);
    assert_eq!((trace.records, trace.missing), (s.ticks, 0));
    let records = ac_eval::parse_trace(&text).unwrap();
    let ticks: Vec<u64> = records.iter().map(|r| r.tick).collect();
    assert_eq!(ticks, (1..=s.ticks).collect::<Vec<u64>>());
    // The trace ends where the summary does.
    let last = records.last().unwrap();
    assert_eq!(
        last.switcher.program.as_ref().map(|p| p.0.as_str()),
        s.program.last.as_deref()
    );
    assert_eq!(round(last.pts.as_secs_f64(), 3), s.media_seconds);
    let late = records.iter().filter(|r| r.late).count() as u64;
    let skipped: u64 = records.iter().map(|r| r.skipped).sum();
    assert_eq!(
        (late, skipped),
        (s.timing.late_ticks, s.timing.skipped_ticks)
    );
    let json = serde_json::to_value(&s).unwrap();
    assert_eq!(json["trace"]["records"], s.ticks);
    // Without `--trace` there is no trace.
    let plain = run(
        studio(),
        Path::new("studio.toml"),
        &options(0.2, None),
        &QuitSignal::new(),
    );
    assert!(plain.ok && plain.trace.is_none(), "{:?}", plain.error);
}

#[test]
fn a_trace_that_cannot_be_created_fails_the_run_at_once() {
    let path = temp_path("taken.jsonl");
    std::fs::write(&path, "keep me\n").unwrap();
    let s = run(
        studio(),
        Path::new("studio.toml"),
        &traced(30.0, &path),
        &QuitSignal::new(),
    );
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    assert!(!s.ok);
    let error = s.error.unwrap();
    assert!(
        error.starts_with("the engine did not start: cannot create the trace"),
        "{error}"
    );
    assert_eq!((s.ticks, s.trace.is_none()), (0, true));
    assert_eq!(text, "keep me\n", "never overwritten");
}

#[test]
fn a_run_whose_engine_does_not_start_leaves_no_trace_behind() {
    let path = temp_path("unstarted.jsonl");
    // A studio without sources is refused when the engine starts.
    let mut config = studio();
    config.sources.clear();
    for attempt in 1..=2 {
        let s = run(
            config.clone(),
            Path::new("studio.toml"),
            &traced(30.0, &path),
            &QuitSignal::new(),
        );
        let leftover = path.exists();
        let _ = std::fs::remove_file(&path);
        assert!(!s.ok);
        // The engine's own error, on the second attempt too: the first one
        // left nothing at the path to be refused.
        let error = s.error.unwrap();
        assert!(
            error.starts_with("the engine did not start") && !error.contains("the trace"),
            "attempt {attempt}: {error}"
        );
        assert!(!leftover, "attempt {attempt} left its empty trace");
        assert!(s.trace.is_none());
    }
}

/// What a cut trace adds to a run's failures.
const CUT: &str = "the trace failed: the trace was cut short: the engine writing it did not stop";

#[test]
fn the_summary_names_the_first_failure_and_the_log_gets_the_rest() {
    let mut said = Vec::new();
    let mut log = |note: &str| said.push(note.to_owned());
    // Nothing failed, or one thing did: nothing more to say.
    assert_eq!(first(None, None, &mut log), None);
    assert_eq!(first(Some("a".into()), None, &mut log), Some("a".into()));
    assert_eq!(first(None, Some("b".into()), &mut log), Some("b".into()));
    // Two things failed: the summary keeps the first, the log gets the
    // second.
    assert_eq!(
        first(Some("a".into()), Some("b".into()), &mut log),
        Some("a".into())
    );
    assert_eq!(said, ["b"]);
}

#[test]
fn a_trace_whose_engine_was_left_behind_is_closed_and_fails_the_run() {
    let path = temp_path("left-behind.jsonl");
    // A sender that never goes, as the one a hung engine thread keeps.
    let (file, tx) = TraceFile::<TraceRecord>::create(&path).unwrap();
    let mut said = Vec::new();
    let mut log = |note: &str| said.push(note.to_owned());
    let started = Instant::now();
    let (summary, error) = finish_trace(Some(file), 0, None, &mut log);
    let limit = crate::trace::LEFT_OPEN + Duration::from_secs(20);
    assert!(started.elapsed() < limit, "the run goes on");
    let _ = std::fs::remove_file(&path);
    let summary = summary.expect("the summary reports the trace");
    assert_eq!((summary.records, summary.missing), (0, 0));
    assert_eq!(error.as_deref(), Some(CUT));
    assert!(said.is_empty(), "{said:?}");
    drop(tx);
}
