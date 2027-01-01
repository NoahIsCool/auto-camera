//! Who tells the error record that ffmpeg has exited, and when its
//! errors are final.
//!
//! The record gives what ffmpeg ended on only once it knows of the exit,
//! and judges by when it was told (see the `errors` module of the
//! transport). The stderr reader tells it at the end of stderr, which
//! comes with the exit. But the encoder can see the exit first: the
//! process is reaped while the reader has not run yet, or while something
//! else still holds ffmpeg's stderr open. A snapshot that shows ffmpeg
//! gone must then already be judged, so [`ProgramEncoder::stats`] tells
//! the record itself. A snapshot of an ffmpeg that runs must tell it
//! nothing: the earliest time counts, so one told at the start of a show
//! would make every later error look like what ffmpeg ended on.
//!
//! The stand-ins for ffmpeg are `/bin/sh` scripts, so these are Unix
//! only. One leaves a child behind that holds its stderr open and then
//! exits, so that the reader cannot have told the record: only the
//! snapshot can.
//!
//! The errors of such a snapshot are not final: what ffmpeg wrote as it
//! ended may still be on its way to the reader. They are final once the
//! reader has come to the end of stderr (`errors_final`), which another
//! stand-in holds off by leaving a child behind that writes a line late.

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::Command;
use std::time::Instant;

use ac_proc::Guarded;

use super::*;

/// Generous bound for something that is expected at once.
const SOON: Duration = Duration::from_secs(10);

/// What every stand-in answers to the questions of a start.
const ANSWERS: &str = r#"#!/bin/sh
case " $* " in *" -encoders "*) echo ' V....D libx264   libx264 H.264'; exit 0;; esac
case " $* " in *" -h "*) exit 0;; esac
case " $* " in *" -f lavfi "*) exit 0;; esac
"#;

/// Writes a stand-in for ffmpeg that answers a start's questions and then
/// runs `encode` (shell text) into a folder of its own named after
/// `name`, and returns the folder with a config that uses it.
pub(super) fn stand_in(name: &str, encode: &str) -> (PathBuf, OutputConfig) {
    let dir = std::env::temp_dir().join(format!("ac-output-exit-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let script = dir.join("ffmpeg");
    std::fs::write(&script, format!("{ANSWERS}{encode}\n")).unwrap();
    std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
    // A file just written can be "busy" for an instant (see `hung_drive`).
    let deadline = Instant::now() + SOON;
    loop {
        match Command::new(&script).arg("-h").answer() {
            Ok(out) if out.status.success() => break,
            Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy => {}
            other => panic!("the stand-in ffmpeg does not run: {other:?}"),
        }
        assert!(Instant::now() < deadline, "the stand-in ffmpeg stays busy");
        thread::sleep(Duration::from_millis(5));
    }
    let config = OutputConfig {
        ffmpeg: script,
        width: 320,
        height: 180,
        encoder: Encoder::Libx264,
        record_path: Some(dir.join("program.mp4")),
        ..OutputConfig::default()
    };
    (dir, config)
}

/// True once the error record of `shared` was told of ffmpeg's exit.
fn told(shared: &Shared) -> bool {
    let log = shared.error_log.lock();
    log.unwrap_or_else(|e| e.into_inner()).has_ended()
}

/// The sleeper a stand-in left behind; ended when this is dropped, so
/// that the readers of the encoder end whatever the test does.
struct Sleeper(String);

impl Drop for Sleeper {
    fn drop(&mut self) {
        let _ = Command::new("kill").arg(&self.0).finish();
    }
}

#[test]
fn a_snapshot_that_finds_ffmpeg_gone_tells_the_error_record() {
    // It leaves a sleeper behind that holds its stderr, writes the
    // sleeper's process id beside itself and exits without a word.
    let (dir, config) = stand_in("gone", "sleep 60 &\necho \"$!\" > \"$0.pid\"\nexit 1");
    let enc = ProgramEncoder::start(config).unwrap();
    // ffmpeg exits, seen here without a snapshot.
    let deadline = Instant::now() + SOON;
    while matches!(enc.lock_child().try_wait(), Ok(None)) {
        assert!(Instant::now() < deadline, "the stand-in does not exit");
        thread::sleep(Duration::from_millis(2));
    }
    // Declared after the encoder, so dropped before it.
    let pid = std::fs::read_to_string(dir.join("ffmpeg.pid")).unwrap();
    let sleeper = Sleeper(pid.trim().to_owned());
    // Its stderr is still open, so the reader has told the record nothing.
    assert!(
        !told(&enc.shared),
        "the reader saw a stderr end that is open"
    );
    let stats = enc.stats();
    assert!(!stats.ffmpeg_alive);
    assert_eq!(stats.exit_code, Some(1));
    assert!(told(&enc.shared), "the snapshot did not tell the record");
    // It wrote nothing, and nothing is made up for it. But its stderr
    // has not ended, so that is not known to be all.
    assert_eq!(stats.ended_on(), None);
    assert!(!stats.errors_final);
    drop(sleeper);
    drop(enc);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn a_snapshot_of_an_ffmpeg_that_runs_tells_the_error_record_nothing() {
    // It reads its input until that closes, and exits cleanly.
    let (dir, config) = stand_in("runs", "cat > /dev/null");
    let enc = ProgramEncoder::start(config).unwrap();
    for _ in 0..3 {
        let stats = enc.stats();
        assert!(stats.ffmpeg_alive && !stats.errors_final);
        assert!(!told(&enc.shared), "told of an exit while ffmpeg runs");
    }
    // Its end is told, by the reader or by the finish's own snapshot,
    // and a finish has waited for the reader: its errors are final.
    let shared = enc.shared.clone();
    let stats = enc.finish().unwrap();
    assert!(!stats.ffmpeg_alive);
    assert!(told(&shared));
    assert!(stats.errors_final);
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn the_errors_are_final_once_stderr_has_ended_and_not_at_the_exit() {
    // It leaves a child behind that holds its stderr, says something on
    // it a little later and then sleeps on, and exits at once itself.
    let (dir, config) = stand_in(
        "late",
        "(sleep 0.3; echo '[error] said late' >&2; exec sleep 60) &\n\
         echo \"$!\" > \"$0.pid\"\nexit 1",
    );
    let enc = ProgramEncoder::start(config).unwrap();
    let deadline = Instant::now() + SOON;
    while matches!(enc.lock_child().try_wait(), Ok(None)) {
        assert!(Instant::now() < deadline, "the stand-in does not exit");
        thread::sleep(Duration::from_millis(2));
    }
    // Declared after the encoder, so dropped before it.
    let pid = std::fs::read_to_string(dir.join("ffmpeg.pid")).unwrap();
    let sleeper = Sleeper(pid.trim().to_owned());
    // ffmpeg is gone, and what it wrote is not known to be all.
    let stats = enc.stats();
    assert!(!stats.ffmpeg_alive && !stats.errors_final, "{stats:?}");
    // The line comes after the exit was seen, and is what ffmpeg ended
    // on all the same. More could follow.
    let stats = loop {
        let stats = enc.stats();
        if stats.last_error.is_some() {
            break stats;
        }
        assert!(Instant::now() < deadline, "the late line is not read");
        thread::sleep(Duration::from_millis(5));
    };
    assert_eq!(stats.ended_on().as_deref(), Some("said late"));
    assert!(!stats.errors_final, "final while stderr is open");
    // Its stderr ends: that was all.
    drop(sleeper);
    let stats = loop {
        let stats = enc.stats();
        if stats.errors_final {
            break stats;
        }
        assert!(Instant::now() < deadline, "the end of stderr is not seen");
        thread::sleep(Duration::from_millis(5));
    };
    assert_eq!(stats.ended_on().as_deref(), Some("said late"));
    assert_eq!(stats.exit_code, Some(1));
    drop(enc);
    std::fs::remove_dir_all(dir).unwrap();
}
