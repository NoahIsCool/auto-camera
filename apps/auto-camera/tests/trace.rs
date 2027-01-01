//! `--trace` end to end: the built binary runs the demo studio (synthetic,
//! no camera, model or network) headless for 2 s and writes one JSON line
//! per tick, as many as the summary's tick count; and a studio whose engine
//! does not start (a detector sidecar whose program is missing), headless
//! or in the window, leaves no trace behind. `--record-detections`
//! likewise: the demo writes one line per applied pass, which a replay
//! answers with the passes' boxes, and an engine that does not start leaves
//! no log.
//!
//! The window answers an engine that does not start with a card in the
//! window, which stays open for the operator. So the window mode is run
//! here only where no window can open ([`no_display`]): the app then says
//! why the studio did not start, fails to open its window and ends, with
//! no file left behind. What the window does with a display is tested on
//! its shell, without one (`ui::shell`'s tests).

use std::ffi::OsStr;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use ac_proc::Guarded;

/// The app built with these tests.
const APP: &str = env!("CARGO_BIN_EXE_auto-camera");

/// The demo studio, from the repository root.
const DEMO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../config/demo.toml");

/// Longest a run may take before it is killed as hung.
const LIMIT: Duration = Duration::from_secs(120);

/// Whether the app cannot open a window here: no display server is named
/// in the environment (a Mac always has one). Where it could, a window run
/// would stay open until the test's time limit.
fn no_display() -> bool {
    let unset = |name| std::env::var_os(name).is_none_or(|v| v.is_empty());
    !cfg!(target_os = "macos") && unset("DISPLAY") && unset("WAYLAND_DISPLAY")
}

/// The modes to run `of`, each `true` for headless and `false` for the
/// window: every one where no window can open, else the headless ones.
fn modes(of: &[bool]) -> Vec<bool> {
    let window = no_display();
    if !window {
        eprintln!("the window runs are skipped: a window could open here");
    }
    of.iter()
        .copied()
        .filter(|headless| *headless || window)
        .collect()
}

/// A fresh, unique path in the temp directory (not created), ending in
/// `name`. The name holds the number of the call: the time alone does not
/// tell two tests apart that start together on a clock that moves in
/// steps of a microsecond, as a Mac's does.
fn temp_path(name: &str) -> PathBuf {
    static CALLS: AtomicU64 = AtomicU64::new(0);
    let call = CALLS.fetch_add(1, Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    std::env::temp_dir().join(format!(
        "auto-camera-e2e-{}-{nanos}-{call}-{name}",
        std::process::id()
    ))
}

/// Runs the demo headless for `seconds` with `--trace trace`, and returns
/// its exit status, summary (stdout) and log (stderr).
fn run_demo(seconds: &str, trace: &Path) -> (ExitStatus, String, String) {
    run_app(
        [
            OsStr::new("--config"),
            OsStr::new(DEMO),
            OsStr::new("--headless"),
            OsStr::new("--seconds"),
            OsStr::new(seconds),
            OsStr::new("--trace"),
            trace.as_os_str(),
        ]
        .as_slice(),
    )
}

/// Runs the app with `args`, and returns its exit status, stdout and
/// stderr. Its log goes to a temporary folder, removed afterwards. A run
/// that takes longer than [`LIMIT`] is killed, so a hang fails the test
/// instead of outliving it.
fn run_app(args: &[&OsStr]) -> (ExitStatus, String, String) {
    let logs = temp_path("logs");
    let result = run_logged(args, &logs);
    let _ = std::fs::remove_dir_all(&logs);
    result
}

/// [`run_app`] with its log in `logs`.
fn run_logged(args: &[&OsStr], logs: &Path) -> (ExitStatus, String, String) {
    let mut child = Command::new(APP)
        .args(args)
        .arg("--log-dir")
        .arg(logs)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .start()
        .expect("the app starts");
    // Read both pipes while the app runs, so a full pipe cannot stall it.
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
            panic!("the app did not exit within {LIMIT:?}");
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    (status, stdout.join().unwrap(), stderr.join().unwrap())
}

/// Whether the engine of the run that wrote `summary` kept time: it
/// reports no tick that began late and none skipped. A run lasts its
/// seconds of real time, and only an engine that kept time has covered
/// as much of its own by the end: one that the machine held up has run
/// fewer ticks and applied fewer passes, and says so here. What a run of
/// a given length must have counted is therefore claimed of a run that
/// kept time.
fn kept_time(summary: &serde_json::Value) -> bool {
    let timing = &summary["timing"];
    let count = |name: &str| timing[name].as_u64().expect("a count in the timing");
    count("late_ticks") + count("skipped_ticks") == 0
}

#[test]
fn a_headless_demo_writes_one_trace_line_per_tick() {
    let path = temp_path("demo.jsonl");
    let (status, summary, log) = run_demo("2", &path);
    let text = std::fs::read_to_string(&path);
    let _ = std::fs::remove_file(&path);
    assert!(status.success(), "{status:?}: {log}");
    let text = text.expect("the trace was written");
    let summary: serde_json::Value = serde_json::from_str(&summary).expect("a JSON summary");
    let ticks = summary["ticks"].as_u64().expect("a tick count");
    assert!(
        ticks >= 60 || !kept_time(&summary),
        "2 s at 30 fps and the setup: {ticks}"
    );
    assert_eq!(text.lines().count() as u64, ticks);
    assert_eq!(summary["trace"]["records"], ticks);
    assert_eq!(summary["trace"]["missing"], 0);
    let records = ac_eval::parse_trace(&text).expect("every line is a record");
    assert!(records.iter().zip(1..).all(|(r, n)| r.tick == n));
    let last = records.last().unwrap();
    assert_eq!(last.sources[0].id.0, "stage");
    assert!(!last.sources[0].subjects.is_empty());
    assert_eq!(
        last.switcher.program.as_ref().map(|p| p.0.as_str()),
        summary["program"]["last"].as_str()
    );
}

#[test]
fn an_existing_trace_file_is_refused() {
    let path = temp_path("taken.jsonl");
    std::fs::write(&path, "keep me\n").unwrap();
    let (status, summary, _) = run_demo("1", &path);
    let text = std::fs::read_to_string(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    assert_eq!(status.code(), Some(1));
    let summary: serde_json::Value = serde_json::from_str(&summary).expect("a JSON summary");
    assert_eq!(summary["ok"], false);
    let error = summary["error"].as_str().unwrap();
    assert!(error.contains("cannot create the trace"), "{error}");
    assert_eq!(text, "keep me\n");
}

#[test]
fn an_engine_that_does_not_start_leaves_no_trace_to_refuse_the_next_run() {
    // A detector sidecar whose program does not exist: the engine refuses
    // it when it starts, before its first tick, and no engine runs in the
    // window that then cannot open. A missing source file would not do:
    // that source starts offline and is retried, so the engine starts and
    // ticks.
    let studio = temp_path("unstartable.toml");
    let missing = temp_path("missing-python");
    std::fs::write(
        &studio,
        format!(
            "[[sources]]\nid = \"stage\"\nkind = \"synthetic\"\nwidth = 320\nheight = 180\n\
             fps = 30\nsubjects = 1\n\n[detector]\nkind = \"sidecar\"\ncommand = [{:?}]\n",
            missing.display().to_string()
        ),
    )
    .unwrap();
    let path = temp_path("unstarted.jsonl");
    // Twice in each mode: the first run must not leave a file that the
    // second refuses, hiding the real cause.
    let mut runs = Vec::new();
    for headless in modes(&[true, true, false, false]) {
        let mut args = vec![OsStr::new("--config"), studio.as_os_str()];
        if headless {
            args.extend([
                OsStr::new("--headless"),
                OsStr::new("--seconds"),
                OsStr::new("1"),
            ]);
        }
        args.extend([OsStr::new("--trace"), path.as_os_str()]);
        let (status, summary, log) = run_app(&args);
        let leftover = path.exists();
        let _ = std::fs::remove_file(&path);
        runs.push((headless, status, summary, log, leftover));
    }
    std::fs::remove_file(&studio).unwrap();
    for (run, (headless, status, summary, log, leftover)) in runs.into_iter().enumerate() {
        let case = format!("run {run} (headless {headless})");
        assert_eq!(status.code(), Some(1), "{case}: {log}");
        let error = if headless {
            let summary: serde_json::Value =
                serde_json::from_str(&summary).expect("a JSON summary");
            assert!(summary["trace"].is_null(), "{case}: {summary}");
            summary["error"].as_str().unwrap().to_owned()
        } else {
            log
        };
        assert!(error.contains("program not found"), "{case}: {error}");
        assert!(!error.contains("the trace"), "{case}: {error}");
        assert!(!leftover, "{case} left its empty trace");
    }
}

#[test]
fn a_headless_demo_records_its_detections_for_replay() {
    use ac_vision::{Detector, PromptQuery, ReplayDetector, parse_pass_log};
    let (trace, log) = (
        temp_path("demo-trace.jsonl"),
        temp_path("demo-passes.jsonl"),
    );
    let (status, summary, stderr) = run_app(&[
        OsStr::new("--config"),
        OsStr::new(DEMO),
        OsStr::new("--headless"),
        OsStr::new("--seconds"),
        OsStr::new("2"),
        OsStr::new("--trace"),
        trace.as_os_str(),
        OsStr::new("--record-detections"),
        log.as_os_str(),
    ]);
    let text = std::fs::read_to_string(&log);
    let _ = std::fs::remove_file(&trace);
    let _ = std::fs::remove_file(&log);
    assert!(status.success(), "{status:?}: {stderr}");
    let summary: serde_json::Value = serde_json::from_str(&summary).expect("a JSON summary");
    let applied = summary["sources"][0]["discovery_applied"].as_u64().unwrap();
    assert!(
        applied >= 10 || !kept_time(&summary),
        "10 passes a second for 2 s: {applied}"
    );
    assert_eq!(summary["detections"]["records"], applied);
    assert_eq!(summary["detections"]["missing"], 0);
    let passes = parse_pass_log(&text.expect("the log was written")).expect("every line a pass");
    assert_eq!(passes.len() as u64, applied);
    // The demo's synthetic detector finds its three movers on every pass,
    // and a replay at each pass's PTS gives back exactly those boxes.
    let pattern = ac_sources::SyntheticPattern::new(1280, 720, 30.0, 3).unwrap();
    let id = ac_core::SourceId("stage".into());
    let mut replay = ReplayDetector::new(id.clone(), passes.clone(), Duration::ZERO);
    let query = [PromptQuery::new("person", "person")];
    for pass in &passes {
        assert_eq!(pass.detections.len(), 3);
        let frame = pattern.frame(&id, pass.seq);
        assert_eq!(frame.pts, pass.pts);
        let found = replay.detect(&frame, &query).expect("a recorded pass");
        let boxes: Vec<_> = found.iter().map(|d| d.bbox).collect();
        let recorded: Vec<_> = pass.detections.iter().map(|d| d.bbox).collect();
        assert_eq!(boxes, recorded, "frame {}", pass.seq);
    }
}

#[test]
fn an_engine_that_does_not_start_leaves_no_detection_log() {
    // As for the trace: a detector sidecar whose program does not exist (a
    // missing source file only keeps its source offline, and the engine
    // ticks).
    let studio = temp_path("unstartable-log.toml");
    let missing = temp_path("missing-log-python");
    std::fs::write(
        &studio,
        format!(
            "[[sources]]\nid = \"stage\"\nkind = \"synthetic\"\nwidth = 320\nheight = 180\n\
             fps = 30\nsubjects = 1\n\n[detector]\nkind = \"sidecar\"\ncommand = [{:?}]\n",
            missing.display().to_string()
        ),
    )
    .unwrap();
    let log = temp_path("unstarted-log.jsonl");
    let mut runs = Vec::new();
    for headless in modes(&[true, false]) {
        let mut args = vec![OsStr::new("--config"), studio.as_os_str()];
        if headless {
            args.extend([
                OsStr::new("--headless"),
                OsStr::new("--seconds"),
                OsStr::new("1"),
            ]);
        }
        args.extend([OsStr::new("--record-detections"), log.as_os_str()]);
        let (status, summary, stderr) = run_app(&args);
        let leftover = log.exists();
        let _ = std::fs::remove_file(&log);
        runs.push((headless, status, summary, stderr, leftover));
    }
    std::fs::remove_file(&studio).unwrap();
    for (headless, status, summary, stderr, leftover) in runs {
        assert_eq!(status.code(), Some(1), "headless {headless}: {stderr}");
        let why = if headless { summary } else { stderr };
        assert!(
            why.contains("program not found"),
            "headless {headless}: {why}"
        );
        assert!(!leftover, "headless {headless} left its empty log");
    }
}

#[test]
fn temporary_paths_of_one_name_differ_whatever_the_clock_reads() {
    // With the clock's reading struck out of each name, the field after
    // the process's id, the names must still differ: the time alone
    // does not tell apart two tests that start together, and a look at
    // whole names would pass on a fine clock by luck.
    let pid = format!("-{}-", std::process::id());
    let mut seen = std::collections::HashSet::new();
    for _ in 0..50 {
        let path = temp_path("same");
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let (before, after) = name.split_once(&pid).expect("the process's id");
        let (_time, rest) = after.split_once('-').expect("the time");
        assert!(rest.ends_with("-same"), "{name} has nothing but the time");
        let timeless = format!("{before}{pid}{rest}");
        assert!(seen.insert(timeless), "only the time tells {name} apart");
    }
}
