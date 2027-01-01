//! A run keeps a log: the built binary, run headless for a second on the
//! demo studio (synthetic, no camera, model or network) with `--log-dir`
//! set to a temporary folder, must leave a log there that says which build
//! ran which config, what the studio did and that the app exited, and no
//! crash report. What the app prints on stderr is in that log too. Two runs
//! at once on one folder write a log each. A run of a saved show also
//! names, and hashes, the studio file it lies over.

use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};

use ac_proc::Guarded;

/// The app built with these tests.
const APP: &str = env!("CARGO_BIN_EXE_auto-camera");

/// The demo studio, from the repository root.
const DEMO: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../config/demo.toml");

/// A fresh folder under the temporary directory, removed when dropped.
struct TempDir(PathBuf);

impl TempDir {
    /// Creates a folder whose name contains `name`, the process id, the
    /// time and the number of the call: the time alone does not tell
    /// two tests apart that start together on a clock that moves in
    /// steps of a microsecond, as a Mac's does.
    fn new(name: &str) -> Self {
        static CALLS: AtomicU64 = AtomicU64::new(0);
        let call = CALLS.fetch_add(1, Ordering::Relaxed);
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let path = std::env::temp_dir().join(format!(
            "auto-camera-log-test-{}-{nanos}-{call}-{name}",
            std::process::id()
        ));
        std::fs::create_dir_all(&path).unwrap();
        Self(path)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The files in `dir` whose names start with `prefix`.
fn named(dir: &Path, prefix: &str) -> Vec<String> {
    std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .filter(|n| n.starts_with(prefix))
        .collect()
}

#[test]
fn a_headless_run_leaves_a_log_that_says_what_ran() {
    let dir = TempDir::new("run");
    // The folder is created when missing.
    let logs = dir.0.join("logs");
    let out = Command::new(APP)
        .args([
            "--config",
            DEMO,
            "--headless",
            "--seconds",
            "1",
            "--log-dir",
        ])
        .arg(&logs)
        .stdin(Stdio::null())
        .answer()
        .expect("the app runs");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{stderr}");
    let log = std::fs::read_to_string(logs.join("auto-camera.log")).expect("a log");
    let lines: Vec<&str> = log.lines().collect();
    // Every line: RFC 3339 UTC time, level, target, thread, message.
    for line in &lines {
        let time = line.split(' ').next().unwrap();
        assert!(time.len() == 24 && time.ends_with('Z'), "{line}");
    }
    let has = |level: &str, target: &str, text: &str| {
        lines
            .iter()
            .any(|l| l.contains(&format!(" {level:<5} {target} [")) && l.contains(text))
    };
    let version = env!("CARGO_PKG_VERSION");
    assert!(
        has(
            "INFO",
            "auto_camera::logs",
            &format!("auto-camera {version} (git ")
        ),
        "{log}"
    );
    assert!(
        lines[0].contains(" starting: pid "),
        "the header comes first: {log}"
    );
    let config = std::fs::read(DEMO).unwrap();
    let sha: String = hmac_sha256::Hash::hash(&config)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    assert!(
        has(
            "INFO",
            "auto_camera::logs",
            &format!("demo.toml: sha256 {sha}, 1 sources")
        ),
        "{log}"
    );
    assert!(
        has("INFO", "auto_camera::engine", "engine running: 1 sources"),
        "{log}"
    );
    assert!(
        has(
            "INFO",
            "auto_camera::engine",
            "source stage (Stage): 1280x720"
        ),
        "{log}"
    );
    assert!(has("INFO", "auto_camera::engine", "program: "), "{log}");
    assert!(
        has("INFO", "auto_camera::engine", "engine stopped after "),
        "{log}"
    );
    assert!(has("INFO", "auto_camera", "headless run done"), "{log}");
    assert!(
        lines.last().unwrap().ends_with("auto-camera exiting"),
        "the last line: {log}"
    );
    assert!(!log.contains(" ERROR "), "{log}");
    assert!(named(&logs, "crash-").is_empty());
}

#[test]
fn what_the_app_prints_on_stderr_is_in_its_log_too() {
    let dir = TempDir::new("stderr");
    let out = Command::new(APP)
        .args([
            "--config",
            DEMO,
            "--headless",
            "--seconds",
            "1",
            "--log-dir",
        ])
        .arg(&dir.0)
        .stdin(Stdio::null())
        .answer()
        .expect("the app runs");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{stderr}");
    let log = std::fs::read_to_string(dir.0.join("auto-camera.log")).expect("a log");
    let notes: Vec<&str> = stderr
        .lines()
        .filter_map(|l| l.strip_prefix("auto-camera: "))
        .map(|n| n.strip_prefix("warning: ").unwrap_or(n))
        .collect();
    for note in &notes {
        assert!(
            log.lines()
                .any(|l| l.contains(" WARN  ") && l.ends_with(note)),
            "{note:?} is not a warning in the log: {log}"
        );
    }
    // Only macOS has `caffeinate`: elsewhere a run says it is not kept
    // awake, which is the note checked here.
    if !cfg!(target_os = "macos") {
        assert!(
            notes
                .iter()
                .any(|n| n.starts_with("not keeping the system awake while live: ")),
            "{stderr}"
        );
    }
}

#[test]
fn two_apps_at_once_write_a_log_each() {
    let dir = TempDir::new("two");
    let start = || {
        Command::new(APP)
            .args([
                "--config",
                DEMO,
                "--headless",
                "--seconds",
                "1",
                "--log-dir",
            ])
            .arg(&dir.0)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::piped())
            .start()
            .expect("the app runs")
    };
    // Each holds its log from its start to its exit, a second or more.
    let apps = [start(), start()];
    for app in apps {
        let out = app.wait_with_output().unwrap();
        assert!(
            out.status.success(),
            "{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }
    let mut pids = Vec::new();
    for name in ["auto-camera.log", "auto-camera-2.log"] {
        let log = std::fs::read_to_string(dir.0.join(name)).expect(name);
        let starts: Vec<&str> = log
            .lines()
            .filter_map(|l| l.split_once(" starting: pid ").map(|(_, rest)| rest))
            .collect();
        assert_eq!(starts.len(), 1, "one session in {name}: {log}");
        pids.push(starts[0].split(',').next().unwrap().to_owned());
        assert_eq!(log.matches("auto-camera exiting").count(), 1, "{log}");
        assert!(log.ends_with("auto-camera exiting\n"), "{log}");
    }
    assert_ne!(pids[0], pids[1], "two processes");
    assert!(named(&dir.0, "auto-camera-3").is_empty());
}

/// The SHA-256 of `bytes`, in lower-case hex, as the log writes it.
fn sha256_hex(bytes: &[u8]) -> String {
    hmac_sha256::Hash::hash(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[test]
fn a_show_logs_the_studio_file_it_lies_over() {
    let dir = TempDir::new("show");
    let studio = std::fs::canonicalize(DEMO).unwrap();
    let show = dir.0.join("sunday.show.toml");
    let text = format!("show = 1\nstudio = {:?}\n", studio.display().to_string());
    std::fs::write(&show, &text).unwrap();
    let logs = dir.0.join("logs");
    let out = Command::new(APP)
        .arg("--config")
        .arg(&show)
        .args(["--headless", "--seconds", "1", "--log-dir"])
        .arg(&logs)
        .stdin(Stdio::null())
        .answer()
        .expect("the app runs");
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "{stderr}");
    let log = std::fs::read_to_string(logs.join("auto-camera.log")).expect("a log");
    let show_sha = sha256_hex(text.as_bytes());
    assert!(
        log.contains(&format!("sunday.show.toml: sha256 {show_sha}, 1 sources")),
        "the show itself: {log}"
    );
    let studio_sha = sha256_hex(&std::fs::read(&studio).unwrap());
    assert!(
        log.contains(&format!(
            "the show lies over studio {}: sha256 {studio_sha}",
            studio.display()
        )),
        "the studio file under it: {log}"
    );
    assert!(!log.contains(" ERROR "), "{log}");
}

#[test]
fn temporary_folders_of_one_name_differ_whatever_the_clock_reads() {
    // With the clock's reading struck out of each name, the field after
    // the process's id, the names must still differ: the time alone
    // does not tell apart two tests that start together, and a look at
    // whole names would pass on a fine clock by luck.
    let pid = format!("-{}-", std::process::id());
    let mut seen = std::collections::HashSet::new();
    for _ in 0..50 {
        let dir = TempDir::new("same");
        let path = dir.0.clone();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        let (before, after) = name.split_once(&pid).expect("the process's id");
        let (_time, rest) = after.split_once('-').expect("the time");
        assert!(rest.ends_with("-same"), "{name} has nothing but the time");
        let timeless = format!("{before}{pid}{rest}");
        assert!(seen.insert(timeless), "only the time tells {name} apart");
    }
}
