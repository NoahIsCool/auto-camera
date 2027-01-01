//! The scorer binary end to end on the demo studio (synthetic, with the
//! scripted detector: no camera, model, network or ffmpeg): a run and the
//! replay of its detection log score to the same report, byte for byte; a
//! trace in which a fault count rose above its baseline's exits with 1
//! and says where; a report of other input exits with 3; a trace without
//! the tracker's confidences is compared without the counts made from
//! them; and input that cannot be used exits with 2, naming the file and
//! the line, and writes nothing.

use std::ffi::OsStr;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use ac_eval::consistency::Report;
use ac_eval::trace::{TraceRecord, parse_confidences, parse_trace};
use ac_proc::Guarded;
use ac_vision::parse_pass_log;

/// The runner built with these tests.
const RUNNER: &str = env!("CARGO_BIN_EXE_eval-runner");

/// The scorer built with these tests.
const SCORER: &str = env!("CARGO_BIN_EXE_eval-score");

/// The demo studio, from the repository root.
const DEMO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../config/demo.toml");

/// Longest a command may take before it is killed as hung.
const LIMIT: Duration = Duration::from_secs(120);

/// A temporary directory removed on drop.
struct TempDir(PathBuf);

impl TempDir {
    /// A fresh directory unique to this process and `name`.
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!("ac-eval-score-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        Self(dir)
    }

    /// The path of `file` in the directory (not created).
    fn join(&self, file: &str) -> PathBuf {
        self.0.join(file)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Runs `program` with `args`, and returns its exit code, stdout and
/// stderr. A command that takes longer than [`LIMIT`] is killed, so a hang
/// fails the test instead of outliving it.
fn run(program: &str, args: &[&OsStr]) -> (Option<i32>, String, String) {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .start()
        .expect("the command starts");
    // Read both pipes while it runs, so a full pipe cannot stall it.
    let read = |mut pipe: Box<dyn Read + Send>| {
        std::thread::spawn(move || {
            let mut text = String::new();
            let _ = pipe.read_to_string(&mut text);
            text
        })
    };
    let stdout = read(Box::new(child.stdout.take().unwrap()));
    let stderr = read(Box::new(child.stderr.take().unwrap()));
    let deadline = Instant::now() + LIMIT;
    let status = loop {
        if let Some(status) = child.try_wait().expect("try_wait") {
            break status;
        }
        if Instant::now() > deadline {
            let _ = child.kill();
            let _ = child.wait();
            panic!("{program} did not exit within {LIMIT:?}");
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    (
        status.code(),
        stdout.join().unwrap_or_default(),
        stderr.join().unwrap_or_default(),
    )
}

/// `args` as the operating system takes them.
fn os<'a>(args: &[&'a str]) -> Vec<&'a OsStr> {
    args.iter().map(|arg| OsStr::new(*arg)).collect()
}

/// Runs the demo studio for 2 s with the further `args`, writing its
/// trace to `trace`; asserts success.
fn run_demo(trace: &Path, args: &[&OsStr]) {
    let mut all = os(&["--config", DEMO, "--seconds", "2", "--trace"]);
    all.push(trace.as_os_str());
    all.extend_from_slice(args);
    let (code, _, stderr) = run(RUNNER, &all);
    assert_eq!(code, Some(0), "{stderr}");
}

/// Records the demo's passes in a live run into `dir`: the trace's and
/// the log's paths.
fn record(dir: &TempDir) -> (PathBuf, PathBuf) {
    let (trace, log) = (dir.join("live.jsonl"), dir.join("passes.jsonl"));
    run_demo(
        &trace,
        &[OsStr::new("--record-detections"), log.as_os_str()],
    );
    (trace, log)
}

/// Runs the scorer on `trace` and `passes` with the further `args`.
fn score(trace: &Path, passes: &Path, args: &[&OsStr]) -> (Option<i32>, String, String) {
    let mut all = vec![
        OsStr::new("--trace"),
        trace.as_os_str(),
        OsStr::new("--passes"),
        passes.as_os_str(),
    ];
    all.extend_from_slice(args);
    run(SCORER, &all)
}

/// The file at `path` as text.
fn read(path: &Path) -> String {
    std::fs::read_to_string(path).unwrap_or_else(|e| panic!("{}: {e}", path.display()))
}

#[test]
fn a_replay_of_the_demo_studio_scores_like_the_live_run() {
    let dir = TempDir::new("replay");
    let (live, log) = record(&dir);
    let (replay, relog) = (dir.join("replay.jsonl"), dir.join("relog.jsonl"));
    run_demo(
        &replay,
        &[
            OsStr::new("--replay"),
            log.as_os_str(),
            OsStr::new("--record-detections"),
            relog.as_os_str(),
        ],
    );
    // The live run, scored against the log it recorded.
    let live_report = dir.join("live.json");
    let (code, stdout, stderr) =
        score(&live, &log, &[OsStr::new("--out"), live_report.as_os_str()]);
    assert_eq!(code, Some(0), "{stderr}");
    assert!(
        stdout.starts_with("60 ticks over 2.0 s: "),
        "the table: {stdout}"
    );
    assert!(stdout.contains("\nfaults ") && stdout.contains("\ninformation "));
    assert_eq!(stdout.matches("\nstage / person ").count(), 2, "{stdout}");
    assert!(!stdout.contains("against"), "no baseline, no comparison");
    // What uncovered means is under the table, and no share is in it.
    assert!(
        stdout.contains("\n\nuncovered: things a look found that no tracking subject"),
        "{stdout}"
    );
    assert!(stdout.contains("\nit includes things with no subject by design: "));
    assert!(!stdout.contains('%'), "{stdout}");
    // The runner's trace carries the trackers' confidences.
    assert!(!stdout.contains("no tracker confidence"), "{stdout}");
    // The replay, scored against the log it recorded in turn, with the
    // live run's report as its baseline.
    let replay_report = dir.join("replay.json");
    let (code, stdout, stderr) = score(
        &replay,
        &relog,
        &[
            OsStr::new("--out"),
            replay_report.as_os_str(),
            OsStr::new("--baseline"),
            live_report.as_os_str(),
        ],
    );
    assert_eq!(code, Some(0), "{stderr}");
    let verdict = format!("\nagainst {}: no count differs\n", live_report.display());
    assert!(stdout.ends_with(&verdict), "{stdout}");
    assert_eq!(read(&live_report), read(&replay_report), "byte for byte");
    // The report is of what the log holds, and the run did have faults
    // to count: nobody can cover a thing at the look that first shows it.
    let report = Report::from_json(&read(&live_report)).expect("the report reads back");
    let passes = parse_pass_log(&read(&log)).unwrap();
    let boxes: usize = passes.iter().map(|p| p.detections.len()).sum();
    let total = report.total;
    assert_eq!(report.ticks, 60);
    assert_eq!(
        (total.looks, total.looks_unplaced),
        (passes.len() as u64, 0)
    );
    // The demo has one prompt, so every box is a thing.
    assert_eq!((total.things, total.boxes_ignored), (boxes as u64, 0));
    assert!(passes.len() >= 10 && boxes >= 3 * passes.len(), "{boxes}");
    assert_eq!(total.created, 3, "the studio's three subjects");
    assert!(total.uncovered >= 3 && total.uncovered < total.things);
    assert!(total.chains >= 3, "{total:?}");
    // The trackers ran, and their confidences were counted.
    assert!(report.certain());
    assert!(
        total.tracked > 0 && total.unsure_on_a_thing <= total.unsure,
        "{total:?}"
    );
    assert!(total.corrections + total.wrong_jumps <= total.jumps);
    let stage = report.source("stage").expect("the demo's source");
    assert_eq!(stage.ticks, 60);
    assert_eq!(stage.query("person"), Some(&total));
}

/// `trace` with the lowest-numbered subject of its first source taken out
/// of every record from the middle on: a subject the store gave up. The
/// other subjects keep the confidences the trace carries for them.
fn damaged(trace: &str) -> String {
    let mut records: Vec<TraceRecord> = parse_trace(trace).expect("the trace reads");
    let confidences = parse_confidences(trace).expect("its confidences read");
    assert!(!confidences.is_empty(), "the runner writes them");
    let half = records.len() / 2;
    let gone = records[half].sources[0]
        .subjects
        .iter()
        .map(|s| s.id)
        .min()
        .expect("the demo has subjects by then");
    for record in &mut records[half..] {
        record.sources[0].subjects.retain(|s| s.id != gone);
    }
    let lines = records.iter().map(|r| r.to_json_line_with(&confidences));
    lines.collect()
}

/// The lines of `stdout` that tell a change of `metric` with `word`.
fn told<'a>(stdout: &'a str, word: &str, metric: &str) -> Vec<&'a str> {
    let begins = format!("  {word} ");
    let names = format!("  {metric}  ");
    stdout
        .lines()
        .filter(|line| line.starts_with(&begins) && line.contains(&names))
        .collect()
}

#[test]
fn a_run_in_which_a_fault_count_rose_exits_with_1_and_says_where() {
    let dir = TempDir::new("worse");
    let (live, log) = record(&dir);
    let baseline = dir.join("baseline.json");
    let (code, _, stderr) = score(&live, &log, &[OsStr::new("--out"), baseline.as_os_str()]);
    assert_eq!(code, Some(0), "{stderr}");
    let worse = dir.join("worse.jsonl");
    std::fs::write(&worse, damaged(&read(&live))).unwrap();
    let report = dir.join("worse.json");
    let (code, stdout, stderr) = score(
        &worse,
        &log,
        &[
            OsStr::new("--baseline"),
            baseline.as_os_str(),
            OsStr::new("--out"),
            report.as_os_str(),
        ],
    );
    assert_eq!(code, Some(1), "{stdout}{stderr}");
    assert_eq!(stderr, "", "a count that rose is an answer, not an error");
    // The first line of the comparison says what was counted.
    let against = format!("against {}: ", baseline.display());
    let first = stdout.lines().find_map(|line| line.strip_prefix(&against));
    let first = first.unwrap_or_else(|| panic!("no comparison in: {stdout}"));
    assert!(
        first.contains(" fault count rose, ") || first.contains(" fault counts rose, "),
        "{first}"
    );
    assert!(!first.contains("worse") && !first.contains("not the same"));
    // The subject that went leaves its thing uncovered at every look
    // from then on: a fault count that rose, told once, in its query's
    // row. Its retirement is information.
    let uncovered = told(&stdout, "rose", "uncovered");
    assert_eq!(uncovered.len(), 1, "{stdout}");
    assert!(uncovered[0].contains("stage / person"), "{}", uncovered[0]);
    let retired = told(&stdout, "info", "retired");
    assert_eq!(retired.len(), 1, "{stdout}");
    assert!(retired[0].contains("stage / person"), "{}", retired[0]);
    // The report is written all the same, for whoever looks into it.
    let scored = Report::from_json(&read(&report)).expect("the report reads back");
    let before = Report::from_json(&read(&baseline)).expect("the baseline reads back");
    assert_eq!(scored.total.retired, before.total.retired + 1);
    assert!(scored.total.uncovered > before.total.uncovered);
    assert_eq!(scored.total.things, before.total.things);
    assert!(scored.certain() && before.certain());
    // A tolerance wide enough for the fault count lets it pass; the
    // retirement needs none.
    let rose: Vec<&str> = stdout
        .lines()
        .filter(|line| line.starts_with("  rose "))
        .collect();
    assert_eq!(rose, uncovered, "nothing else rose");
    let (code, stdout, stderr) = score(
        &worse,
        &log,
        &[
            OsStr::new("--baseline"),
            baseline.as_os_str(),
            OsStr::new("--tolerance"),
            OsStr::new("uncovered=1000"),
        ],
    );
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    assert!(!stdout.contains("\n  rose "), "{stdout}");
    assert_eq!(told(&stdout, "info", "retired").len(), 1, "{stdout}");
    // A tolerance for the information changes nothing about the fault.
    let (code, stdout, _) = score(
        &worse,
        &log,
        &[
            OsStr::new("--baseline"),
            baseline.as_os_str(),
            OsStr::new("--tolerance"),
            OsStr::new("retired=1"),
        ],
    );
    assert_eq!(code, Some(1), "{stdout}");
    assert!(told(&stdout, "info", "retired").is_empty(), "{stdout}");
    // The other way round the fault count fell: it passes, and says so.
    let (code, stdout, stderr) =
        score(&live, &log, &[OsStr::new("--baseline"), report.as_os_str()]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    let verdict = format!("\nagainst {}: no fault count rose, ", report.display());
    assert!(stdout.contains(&verdict), "{stdout}");
    assert_eq!(told(&stdout, "fell", "uncovered").len(), 1, "{stdout}");
}

#[test]
fn a_trace_without_confidences_does_not_pass_a_baseline_that_has_them() {
    let dir = TempDir::new("plain");
    let (live, log) = record(&dir);
    let baseline = dir.join("baseline.json");
    let (code, _, stderr) = score(&live, &log, &[OsStr::new("--out"), baseline.as_os_str()]);
    assert_eq!(code, Some(0), "{stderr}");
    // The same run as a build before the confidences wrote it, and as
    // the app's `--trace` writes it: the engine's records alone.
    let records = parse_trace(&read(&live)).expect("the trace reads");
    let plain_text: String = records.iter().map(TraceRecord::to_json_line).collect();
    assert_ne!(plain_text, read(&live));
    assert!(!plain_text.contains("\"confidence\""));
    let plain = dir.join("plain.jsonl");
    std::fs::write(&plain, &plain_text).unwrap();
    let report = dir.join("plain.json");
    let (code, stdout, stderr) = score(
        &plain,
        &log,
        &[
            OsStr::new("--baseline"),
            baseline.as_os_str(),
            OsStr::new("--out"),
            report.as_os_str(),
        ],
    );
    // The baseline was accepted with a fault count this trace cannot
    // show: that is neither passed nor failed, it is other input. The
    // table says that nothing was counted from confidences, and the
    // comparison why it is other input and which counts were left out;
    // every other count is the same.
    assert_eq!(code, Some(3), "{stdout}{stderr}");
    assert!(
        stdout.contains("\nno tracker confidence in the trace: "),
        "{stdout}"
    );
    let verdict = format!(
        "\nagainst {}: not the same input (this run's trace carried no tracker confidence and \
         the baseline's did)\n  not compared: unsure_on_a_thing, tracked, unsure (this run's \
         trace carried no tracker confidence)\n",
        baseline.display()
    );
    assert!(stdout.ends_with(&verdict), "{stdout}");
    // The other way round nothing the baseline holds is missing: the run
    // with confidences passes against the report without, and is told
    // that three of its counts were not judged.
    let (code, stdout, stderr) =
        score(&live, &log, &[OsStr::new("--baseline"), report.as_os_str()]);
    assert_eq!(code, Some(0), "{stdout}{stderr}");
    let verdict = format!(
        "\nagainst {}: no count differs\n  not compared: unsure_on_a_thing, tracked, unsure \
         (the baseline's trace carried no tracker confidence)\n",
        report.display()
    );
    assert!(stdout.ends_with(&verdict), "{stdout}");
    let scored = Report::from_json(&read(&report)).expect("the report reads back");
    let before = Report::from_json(&read(&baseline)).expect("the baseline reads back");
    assert!(before.certain() && !scored.certain());
    assert_eq!(
        (
            scored.total.tracked,
            scored.total.unsure,
            scored.total.unsure_on_a_thing
        ),
        (0, 0, 0)
    );
    let mut same = before.total;
    (same.tracked, same.unsure, same.unsure_on_a_thing) = (0, 0, 0);
    assert_eq!(scored.total, same);
}

#[test]
fn a_report_of_other_input_exits_with_3() {
    let dir = TempDir::new("changed");
    let (live, log) = record(&dir);
    let baseline = dir.join("baseline.json");
    let (code, _, stderr) = score(&live, &log, &[OsStr::new("--out"), baseline.as_os_str()]);
    assert_eq!(code, Some(0), "{stderr}");
    // The same run cut short: fewer ticks and fewer looks on its frames.
    // Its faults are fewer too, which is no improvement.
    let short = dir.join("short.jsonl");
    let lines: Vec<String> = read(&live).lines().take(40).map(String::from).collect();
    std::fs::write(&short, lines.join("\n")).unwrap();
    let (code, stdout, stderr) = score(
        &short,
        &log,
        &[OsStr::new("--baseline"), baseline.as_os_str()],
    );
    assert_eq!(code, Some(3), "{stdout}{stderr}");
    assert_eq!(stderr, "", "other input is an answer, not an error");
    let verdict = format!("\nagainst {}: not the same input (", baseline.display());
    assert!(stdout.contains(&verdict), "{stdout}");
    assert!(stdout.contains("\n  differs  "), "{stdout}");
    assert_eq!(told(&stdout, "differs", "ticks").len(), 1, "{stdout}");
    assert!(
        stdout.contains("passes on no frame of the trace, left out: "),
        "{stdout}"
    );
}

#[test]
fn unusable_input_exits_with_2_and_names_the_file_and_the_line() {
    let dir = TempDir::new("unusable");
    let (live, log) = record(&dir);
    let (trace_text, log_text) = (read(&live), read(&log));
    let baseline = dir.join("baseline.json");
    let (code, _, stderr) = score(&live, &log, &[OsStr::new("--out"), baseline.as_os_str()]);
    assert_eq!(code, Some(0), "{stderr}");
    let write = |name: &str, text: &str| -> PathBuf {
        let path = dir.join(name);
        std::fs::write(&path, text).unwrap();
        path
    };
    let missing = dir.join("missing.jsonl");
    let cut_trace = write(
        "cut-trace.jsonl",
        &trace_text.replacen("\n{\"version\":1,", "\n{\"version\":1;", 1),
    );
    let cut_log = {
        let mut lines: Vec<&str> = log_text.lines().collect();
        lines[2] = &lines[2][..lines[2].len() / 2];
        write("cut-log.jsonl", &lines.join("\n"))
    };
    let other_log = write(
        "other-log.jsonl",
        &log_text.replace("\"source\":\"stage\"", "\"source\":\"side\""),
    );
    let empty = write("empty.jsonl", "");
    let newer = write(
        "newer.json",
        &read(&baseline).replace("\"version\": 2", "\"version\": 3"),
    );
    let older = write(
        "older.json",
        &read(&baseline).replace("\"version\": 2", "\"version\": 1"),
    );
    let not_json = write("not.json", "{\n  \"version\": 2,\n  nothing\n}\n");
    let name = |path: &Path| path.display().to_string();
    // What is scored, the baseline if any, and what the message says.
    let cases: [(&Path, &Path, Option<&Path>, Vec<String>); 11] = [
        (
            &missing,
            &log,
            None,
            vec!["cannot read the trace".into(), name(&missing)],
        ),
        (
            &live,
            &missing,
            None,
            vec!["cannot read the detection log".into(), name(&missing)],
        ),
        (
            &cut_trace,
            &log,
            None,
            vec![format!("{}: trace line 2: ", name(&cut_trace))],
        ),
        (
            &live,
            &cut_log,
            None,
            vec![format!("{}: detection log line 3: ", name(&cut_log))],
        ),
        (
            &live,
            &other_log,
            None,
            vec![
                format!("{}: none of its ", name(&other_log)),
                "is not the log of that run".into(),
            ],
        ),
        (
            &empty,
            &log,
            None,
            vec![format!("{}: the trace has no records", name(&empty))],
        ),
        (
            &live,
            &log,
            Some(&missing),
            vec!["cannot read the baseline".into(), name(&missing)],
        ),
        (
            &live,
            &log,
            Some(&newer),
            vec![format!(
                "{}: format version 3 is not supported (this build reads 2)",
                name(&newer)
            )],
        ),
        (
            // A baseline of the version before: its counts were other
            // counts, and the message says what to do.
            &live,
            &log,
            Some(&older),
            vec![
                format!("{}: format version 1 is not supported", name(&older)),
                "score that run again with this build".into(),
            ],
        ),
        (
            &live,
            &log,
            Some(&not_json),
            vec![format!("{}: ", name(&not_json)), "line 3".into()],
        ),
        (
            // A trace is not a report.
            &live,
            &log,
            Some(&live),
            vec![format!("{}: ", name(&live)), "line ".into()],
        ),
    ];
    let out = dir.join("out.json");
    for (trace, passes, baseline, expected) in cases {
        let mut args = vec![OsStr::new("--out"), out.as_os_str()];
        if let Some(baseline) = baseline {
            args.extend([OsStr::new("--baseline"), baseline.as_os_str()]);
        }
        let (code, stdout, stderr) = score(trace, passes, &args);
        assert_eq!(code, Some(2), "{expected:?}: {stdout}{stderr}");
        assert!(stderr.starts_with("eval-score: "), "{stderr}");
        for part in &expected {
            assert!(stderr.contains(part), "{part:?} is not in: {stderr}");
        }
        assert_eq!(stdout, "", "{expected:?}: nothing is printed");
        assert!(!out.exists(), "{expected:?}: no report is written");
    }
}

#[test]
fn an_existing_report_is_never_overwritten() {
    let dir = TempDir::new("exists");
    let (live, log) = record(&dir);
    let out = dir.join("report.json");
    std::fs::write(&out, "keep me\n").unwrap();
    let (code, stdout, stderr) = score(&live, &log, &[OsStr::new("--out"), out.as_os_str()]);
    assert_eq!(code, Some(2), "{stdout}{stderr}");
    assert!(stderr.contains("cannot create the report"), "{stderr}");
    assert!(stderr.contains(&out.display().to_string()), "{stderr}");
    assert_eq!(stdout, "");
    assert_eq!(read(&out), "keep me\n");
    // Nor is one of the inputs, should a path be given twice.
    let before = read(&log);
    let (code, _, _) = score(&live, &log, &[OsStr::new("--out"), log.as_os_str()]);
    assert_eq!(code, Some(2));
    assert_eq!(read(&log), before);
}

#[test]
fn arguments_that_do_not_parse_exit_with_2_and_help_with_0() {
    let (code, stdout, stderr) = run(SCORER, &os(&["--trace", "t.jsonl"]));
    assert_eq!((code, stdout.as_str()), (Some(2), ""), "{stderr}");
    assert!(stderr.contains("--passes"), "{stderr}");
    let base = ["--trace", "t.jsonl", "--passes", "p.jsonl"];
    let with = |extra: &[&str]| run(SCORER, &os(&[&base[..], extra].concat()));
    // A tolerance has nothing to be within without a baseline.
    let (code, _, stderr) = with(&["--tolerance", "jumps=1"]);
    assert_eq!(code, Some(2), "{stderr}");
    assert!(stderr.contains("--baseline"), "{stderr}");
    // A metric there is none of is answered with those there are.
    let (code, _, stderr) = with(&["--baseline", "b.json", "--tolerance", "coverage=1"]);
    assert_eq!(code, Some(2), "{stderr}");
    assert!(
        stderr.contains("no metric is named \"coverage\"") && stderr.contains("new_numbers"),
        "{stderr}"
    );
    // A metric given twice is refused before any file is read.
    let (code, _, stderr) = with(&["--baseline", "b.json", "--tolerance", "jumps=1", "jumps=2"]);
    assert_eq!(code, Some(2), "{stderr}");
    assert_eq!(stderr, "eval-score: --tolerance gives jumps twice\n");
    let (code, stdout, stderr) = run(SCORER, &os(&["--help"]));
    assert_eq!((code, stderr.as_str()), (Some(0), ""));
    for part in ["--trace <PATH>", "--tolerance <METRIC=N>", "Exit status: 0"] {
        assert!(stdout.contains(part), "{part:?} is not in: {stdout}");
    }
}
