//! A launch without `--config` finds its studio from any folder: the built
//! app is put into a scratch checkout as the installer leaves one
//! (`config` with the examples, the executable at
//! `target/release/auto-camera`) and started from other folders.
//!
//! The scratch checkouts are in the system's temporary folder, outside the
//! repository, so the only home above their executable is the scratch one.
//! The executable is a hard link to the app built with these tests (a copy
//! when the temporary folder is on another disk). Nothing here needs a
//! camera, a model, a network or a real ffmpeg: the tools are scripts that
//! print a version. Unix only, for those scripts.
//!
//! Writing an executable while another thread forks can leave the child a
//! writable copy of it, and executing it then fails ("text file busy"), so
//! every executable is written, and every process spawned, under one lock.

#![cfg(unix)]

use std::fs;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use ac_proc::Guarded;

/// The app built with these tests.
const APP: &str = env!("CARGO_BIN_EXE_auto-camera");

/// The repository's example configs.
const EXAMPLES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/../../config");

/// Held while writing an executable or spawning a process; see the module
/// docs.
static FORK: Mutex<()> = Mutex::new(());

/// A scratch folder holding a checkout (`app`) and whatever folders a test
/// starts the app from; removed when dropped.
struct Scratch {
    /// The folder.
    root: PathBuf,
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

impl Scratch {
    /// A scratch folder with a checkout in `app`: the examples, the built
    /// app at `app/target/release/auto-camera`, and fake tools in `bin`.
    fn new(name: &str) -> Self {
        let root = std::env::temp_dir().join(format!("ac-home-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&root);
        let scratch = Self { root };
        fs::create_dir_all(scratch.path("app/config")).unwrap();
        fs::copy(
            Path::new(EXAMPLES).join("file-source.example.toml"),
            scratch.path("app/config/file-source.example.toml"),
        )
        .unwrap();
        let exe = scratch.exe();
        fs::create_dir_all(exe.parent().unwrap()).unwrap();
        {
            let _fork = FORK.lock().unwrap_or_else(|e| e.into_inner());
            if fs::hard_link(APP, &exe).is_err() {
                fs::copy(APP, &exe).unwrap();
            }
        }
        for tool in ["ffmpeg", "ffprobe"] {
            scratch.script(
                &format!("bin/{tool}"),
                &format!("echo '{tool} version 0.0-fake Copyright (c) nobody'\n"),
            );
        }
        scratch
    }

    /// `rel` under the scratch folder.
    fn path(&self, rel: &str) -> PathBuf {
        self.root.join(rel)
    }

    /// The checkout's executable.
    fn exe(&self) -> PathBuf {
        self.path("app/target/release/auto-camera")
    }

    /// Makes the folder `rel` and returns it.
    fn dir(&self, rel: &str) -> PathBuf {
        let path = self.path(rel);
        fs::create_dir_all(&path).unwrap();
        path
    }

    /// Writes `text` to `rel`, making its folder.
    fn write(&self, rel: &str, text: &str) {
        let path = self.path(rel);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    /// Writes an executable shell script with `body` to `rel`.
    fn script(&self, rel: &str, body: &str) {
        let _fork = FORK.lock().unwrap_or_else(|e| e.into_inner());
        self.write(rel, &format!("#!/bin/sh\n{body}"));
        fs::set_permissions(self.path(rel), fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// Gives the checkout a studio of its own, `config/show.toml`: the
    /// demo's (a test pattern, no detector, nothing to open).
    fn studio(&self) {
        fs::copy(
            Path::new(EXAMPLES).join("demo.toml"),
            self.path("app/config/show.toml"),
        )
        .unwrap();
    }

    /// Runs the checkout's app with `args` in the folder `cwd`, its tools
    /// being the fakes; waits up to a minute and kills it after that.
    fn run(&self, cwd: &Path, args: &[&str]) -> Output {
        let child = {
            let _fork = FORK.lock().unwrap_or_else(|e| e.into_inner());
            Command::new(self.exe())
                .args(args)
                .current_dir(cwd)
                .env("AC_FFMPEG", self.path("bin/ffmpeg"))
                .env("AC_FFPROBE", self.path("bin/ffprobe"))
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped())
                .start()
                .expect("the app starts")
        };
        let id = child.id();
        let deadline = Instant::now() + Duration::from_secs(60);
        let waiter = std::thread::spawn(move || child.wait_with_output().unwrap());
        while !waiter.is_finished() {
            if Instant::now() > deadline {
                let _ = Command::new("kill").args(["-9", &id.to_string()]).finish();
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        waiter.join().unwrap()
    }
}

/// The exit status, stdout and stderr of a run.
fn told(out: &Output) -> (Option<i32>, String, String) {
    (
        out.status.code(),
        String::from_utf8_lossy(&out.stdout).into_owned(),
        String::from_utf8_lossy(&out.stderr).into_owned(),
    )
}

/// The line a launch prints when it moved to the checkout in `scratch`.
fn moved(scratch: &Scratch) -> String {
    // The app names the folder as it found it, above its own path with
    // links followed (the temporary folder is one on a Mac).
    let app = fs::canonicalize(scratch.path("app")).unwrap();
    format!("auto-camera: working in {}", app.display())
}

#[test]
fn a_launch_from_another_folder_opens_the_studio_of_its_checkout() {
    let scratch = Scratch::new("elsewhere");
    scratch.studio();
    let desktop = scratch.dir("desktop");
    let (code, report, err) = told(&scratch.run(&desktop, &["--check"]));
    assert!(err.contains(&moved(&scratch)), "{err}");
    assert!(
        report.starts_with("Checking config/show.toml\n"),
        "{report}"
    );
    assert!(!report.contains("cannot read"), "{report}");
    assert_eq!(code, Some(0), "{report}");
    // Nothing was made where the launch came from.
    assert_eq!(fs::read_dir(&desktop).unwrap().count(), 0);

    // Started in the checkout itself, nothing moves and nothing is said.
    let (code, report, err) = told(&scratch.run(&scratch.path("app"), &["--check"]));
    assert_eq!((code, err.as_str()), (Some(0), ""), "{report}");
}

#[test]
fn the_paths_of_a_launch_from_another_folder_stay_where_they_were_meant() {
    let scratch = Scratch::new("paths");
    scratch.studio();
    let desktop = scratch.dir("desktop");
    let out = scratch.run(
        &desktop,
        &[
            "--headless",
            "--seconds",
            "0.2",
            "--trace",
            "t.jsonl",
            "--log-dir",
            "logs",
        ],
    );
    let (code, summary, err) = told(&out);
    assert_eq!(code, Some(0), "{err}");
    assert!(err.contains(&moved(&scratch)), "{err}");
    assert!(summary.contains("\"ok\": true"), "{summary}");
    // The trace and the log are where the launch was started, as their
    // relative paths said there; the studio came from the checkout.
    let trace = fs::read_to_string(desktop.join("t.jsonl")).unwrap();
    assert!(trace.lines().count() > 0, "the run ticked");
    let log = fs::read_to_string(desktop.join("logs/auto-camera.log")).unwrap();
    assert!(log.contains("working in"), "the log says where: {log}");
    assert!(log.contains("config config/show.toml"), "{log}");
    assert!(!scratch.path("app/t.jsonl").exists());
    assert!(!scratch.path("app/logs").exists());
}

#[test]
fn a_folder_with_a_studio_of_its_own_is_not_left() {
    let scratch = Scratch::new("own");
    scratch.studio();
    // Another folder's studio, which does not parse: the report can only
    // be about this one.
    scratch.write("church/config/show.toml", "this is = = not a studio\n");
    let church = scratch.path("church");
    let (code, report, err) = told(&scratch.run(&church, &["--check"]));
    assert_eq!(err, "", "nothing moved");
    assert_eq!(code, Some(2), "{report}");
    assert!(report.contains("cannot parse config/show.toml"), "{report}");
}

#[test]
fn a_checkout_without_a_studio_says_so_from_any_folder() {
    let scratch = Scratch::new("bare");
    let desktop = scratch.dir("desktop");
    let (code, _, err) = told(&scratch.run(&desktop, &["--headless"]));
    assert_eq!(code, Some(2), "{err}");
    assert!(err.contains(&moved(&scratch)), "{err}");
    assert!(
        err.contains("no studio config at config/show.toml"),
        "{err}"
    );
    // And an explicit config is read where the launch was started, with
    // nothing moved: this one is not there.
    let (code, _, err) = told(&scratch.run(
        &desktop,
        &["--headless", "--config", "mine.toml", "--seconds", "0.2"],
    ));
    assert_eq!(code, Some(2), "{err}");
    assert!(!err.contains("working in"), "{err}");
    assert!(err.contains("mine.toml"), "{err}");
}
