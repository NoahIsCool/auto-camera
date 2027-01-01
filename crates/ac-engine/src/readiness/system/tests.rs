//! Tests for [`SystemInspector`] on this machine: entries in a scratch
//! folder, the probe file, `PATH` lookups and running tools, with `sh`
//! standing in for ffmpeg (so no executable is written while other tests
//! may be spawning processes) and the real ffmpeg when it is installed.

use std::thread;
use std::time::Instant;

use ac_proc::Guarded;

use super::*;

/// How often a process that is to end is looked for.
const POLL: Duration = Duration::from_millis(10);

/// A fresh, empty scratch folder for one test.
fn scratch(name: &str) -> PathBuf {
    let dir =
        std::env::temp_dir().join(format!("ac-engine-inspector-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

/// `sh -c script`, run as a tool would be (with `-version` after it):
/// its version, or why it does not run. It is always started.
fn sh(script: &str, timeout: Duration) -> Result<String, String> {
    let mut command = Command::new("sh");
    command.args(["-c", script, "-version"]);
    run_version(command, timeout).map_err(|e| match e {
        NoVersion::Tool(why) => why,
        NoVersion::NotStarted(why) => panic!("not started: {why}"),
    })
}

#[test]
fn entries_say_what_is_there() {
    let dir = scratch("entries");
    let file = dir.join("model.onnx");
    fs::write(&file, b"weights").unwrap();
    let inspector = SystemInspector::default();
    assert!(matches!(
        inspector.entry(&file),
        Entry::File { readable: true, .. }
    ));
    assert_eq!(inspector.entry(&dir), Entry::Dir { readable: true });
    assert_eq!(inspector.entry(&dir.join("nothing")), Entry::Missing);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let link = dir.join("python");
        std::os::unix::fs::symlink(dir.join("gone/python3.12"), &link).unwrap();
        assert_eq!(
            inspector.entry(&link),
            Entry::BrokenLink(dir.join("gone/python3.12"))
        );
        let script = dir.join("server.py");
        fs::write(&script, "print('hi')\n").unwrap();
        fs::set_permissions(&script, fs::Permissions::from_mode(0o644)).unwrap();
        assert!(matches!(
            inspector.entry(&script),
            Entry::File {
                executable: false,
                ..
            }
        ));
        fs::set_permissions(&script, fs::Permissions::from_mode(0o755)).unwrap();
        assert!(matches!(
            inspector.entry(&script),
            Entry::File {
                executable: true,
                ..
            }
        ));
        fs::set_permissions(&file, fs::Permissions::from_mode(0o000)).unwrap();
        // A privileged user (root in a container) opens it anyway.
        if File::open(&file).is_err() {
            assert!(matches!(
                inspector.entry(&file),
                Entry::File {
                    readable: false,
                    ..
                }
            ));
        }
        fs::set_permissions(&file, fs::Permissions::from_mode(0o644)).unwrap();
    }
    assert_eq!(
        inspector.read_text(&file).as_deref(),
        Ok("weights"),
        "read_text"
    );
    assert!(inspector.read_text(&dir.join("nothing")).is_err());
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_probe_file_is_made_and_removed() {
    let dir = scratch("probe");
    let inspector = SystemInspector::default();
    inspector.can_create_in(&dir).unwrap();
    inspector.can_create_in(&dir).unwrap();
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 0, "no probe is left");
    assert!(inspector.can_create_in(&dir.join("missing")).is_err());
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn programs_are_found_on_path() {
    let inspector = SystemInspector::default();
    let sh = inspector.find_program("sh").expect("sh is on PATH");
    assert!(sh.is_absolute() && sh.ends_with("sh"), "{}", sh.display());
    assert_eq!(
        inspector.find_program("no-such-program-for-ac-engine"),
        None
    );
}

#[test]
fn a_tool_runs_when_it_prints_a_version_and_exits_zero() {
    let second = Duration::from_secs(5);
    assert_eq!(
        sh(
            "echo 'ffmpeg version 7.1 Copyright (c) 2000-2024 the FFmpeg developers'; echo built",
            second
        ),
        Ok("ffmpeg version 7.1".into())
    );
    let msg = sh("echo 'ffmpeg version 7.1'; exit 3", second).unwrap_err();
    assert!(msg.contains("failed"), "{msg}");
    let msg = sh(":", second).unwrap_err();
    assert!(msg.contains("printed nothing"), "{msg}");
    let msg = sh("yes ffmpeg | head -c 200000", second).unwrap();
    assert_eq!(msg, "ffmpeg", "a chatty tool does not block on its pipe");
    let msg = SystemInspector::default()
        .version(Path::new("/no/such/dir/ffmpeg"))
        .unwrap_err();
    assert_eq!(msg, NoVersion::Tool("not found".into()));
}

#[test]
fn a_tool_whose_start_gave_way_to_another_programs_was_not_started() {
    // What `ac_proc` says of a start that waited its ten seconds for
    // another program's. Nothing is known of the tool then, so this is
    // told apart from every way in which a tool does not run.
    let busy = ac_proc::Busy {
        program: "/usr/bin/caffeinate".into(),
        under_way: Duration::from_secs(10),
    };
    let second = Duration::from_secs(1);
    assert_eq!(
        no_version(RunError::Start(busy.into()), second),
        NoVersion::NotStarted(
            "the start of another program (\"/usr/bin/caffeinate\") has not finished after \
             10.0 s, and programs are started one at a time"
                .into()
        )
    );
    let denied = std::io::Error::from(std::io::ErrorKind::PermissionDenied);
    let denied_says = denied.to_string();
    for (e, why) in [
        (
            RunError::Start(std::io::ErrorKind::NotFound.into()),
            "not found",
        ),
        (RunError::Start(denied), denied_says.as_str()),
        (RunError::Watch(std::io::Error::other("lost")), "lost"),
        (
            RunError::Unfinished { limit: second },
            "`-version` did not finish within 1 s and was stopped",
        ),
    ] {
        assert_eq!(no_version(e, second), NoVersion::Tool(why.into()));
    }
}

#[test]
fn a_hung_tool_is_killed_at_the_deadline() {
    let started = Instant::now();
    let msg = sh("exec sleep 30", Duration::from_millis(200)).unwrap_err();
    assert!(msg.contains("did not finish within 0.2 s"), "{msg}");
    assert!(
        started.elapsed() < Duration::from_secs(10),
        "it was stopped"
    );
}

/// True once the process `pid` is gone or a zombie (killed, awaiting a
/// reaper that may never come in a container), within five seconds.
#[cfg(unix)]
fn ends(pid: &str) -> bool {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        let out = Command::new("ps")
            .args(["-o", "stat=", "-p", pid])
            .answer()
            .expect("ps runs");
        let stat = String::from_utf8_lossy(&out.stdout);
        if stat.trim().is_empty() || stat.trim_start().starts_with('Z') {
            return true;
        }
        thread::sleep(POLL);
    }
    false
}

#[test]
#[cfg(unix)]
fn a_wrapper_is_stopped_at_the_deadline_with_what_it_started() {
    let dir = scratch("wrapper");
    let timeout = Duration::from_millis(300);
    // The shell forks `sleep`, which holds the output after the shell dies.
    let started = Instant::now();
    let msg = sh("sleep 30; :", timeout).unwrap_err();
    assert!(msg.contains("did not finish within 0.3 s"), "{msg}");
    assert!(
        started.elapsed() < Duration::from_secs(3),
        "returned at the deadline, after {:?}",
        started.elapsed()
    );
    let pid_file = dir.join("pid");
    let msg = sh(
        &format!("sleep 30 & echo $! > '{}'; wait", pid_file.display()),
        timeout,
    )
    .unwrap_err();
    assert!(msg.contains("did not finish"), "{msg}");
    let pid = fs::read_to_string(&pid_file).unwrap();
    assert!(ends(pid.trim()), "the wrapper's child {pid} was killed");
    // A tool that printed its version and exited at once has run, though
    // it leaves a child holding its output: the child is not waited for,
    // and is killed with the rest of what the tool started.
    let started = Instant::now();
    let version = sh(
        &format!(
            "echo 'ffmpeg version 7.1'; sleep 30 & echo $! > '{}'",
            pid_file.display()
        ),
        Duration::from_secs(20),
    );
    assert_eq!(version, Ok("ffmpeg version 7.1".into()));
    assert!(
        started.elapsed() < Duration::from_secs(15),
        "waited {:?}",
        started.elapsed()
    );
    let pid = fs::read_to_string(&pid_file).unwrap();
    assert!(ends(pid.trim()), "the tool's child {pid} was killed");
    fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn the_real_ffmpeg_reports_its_version() {
    let tools = FfmpegTools::from_env();
    if !tools.is_available() {
        let required =
            std::env::var_os("AC_REQUIRE_FFMPEG").is_some_and(|v| !v.is_empty() && v != "0");
        assert!(!required, "ffmpeg is required (AC_REQUIRE_FFMPEG)");
        eprintln!("skipping: no ffmpeg");
        return;
    }
    let inspector = SystemInspector::default();
    for tool in [&tools.ffmpeg, &tools.ffprobe] {
        let version = inspector.version(tool).unwrap();
        assert!(version.contains(" version "), "{version}");
        assert!(!version.contains("Copyright"), "{version}");
    }
    assert_eq!(inspector.decoder_tools(), tools);
}
