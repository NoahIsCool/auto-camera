//! A stand-in ffmpeg for the controller's tests, and for the runtime's
//! tests of an engine that stops while it records: a `/bin/sh` script in a
//! folder of its own that the test steers through files beside it.
//!
//! Asked for its encoders (or its help) it answers like an ffmpeg with
//! libx264; while the `hold-probe` file exists it keeps that answer back,
//! as an ffmpeg that hangs would. Asked whether it takes a queue length
//! before an input (a test run of a `lavfi` picture) it does, and that
//! run is not counted. Run as an encoder it numbers the run (the
//! `runs` file holds the newest number), writes `run <n>` into the
//! recording the tee names, so that every run leaves a file of its own,
//! prints the `stderr` file if the test wrote one, and then reads its input
//! away until either the input ends (a finish: it takes the time the
//! `flush` file names, if any, notes the run in the `finished` file and
//! exits with 0) or the test tells run `n` to die (the `die-<n>` file
//! appears: it prints an error and exits with 3, as a crashed ffmpeg
//! would). A run told to die before it starts dies at once. The test can
//! also take the program away, so that no encoder starts until it is put
//! back.
//!
//! The script is run once here before a controller gets it: another test
//! thread forking while the script was written can keep it "busy" for an
//! instant, which would fail a start that the test is not about.

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

use crate::config::{EncoderSetting, OutputSettings};

/// The script; `$dir` is its own folder.
const SCRIPT: &str = r#"#!/bin/sh
dir=$(dirname "$0")
case " $* " in
  *" -encoders "*)
    while [ -e "$dir/hold-probe" ]; do sleep 0.02; done
    echo ' V....D libx264   libx264 H.264'; exit 0;;
  *" -h "*) exit 0;;
  *" -f lavfi "*) exit 0;;
esac
n=$(($(cat "$dir/runs" 2>/dev/null || echo 0) + 1))
echo "$n" > "$dir/runs"
for last; do :; done
file=$(printf '%s' "$last" | sed -n "s/^'\[[^]]*\]file:\([^']*\)'.*/\1/p")
[ -n "$file" ] && echo "run $n" > "$file"
[ -e "$dir/stderr" ] && cat "$dir/stderr" >&2
exec 3<&0
cat <&3 > /dev/null 2>&1 &
reader=$!
while kill -0 "$reader" 2> /dev/null; do
  if [ -e "$dir/die-$n" ]; then
    echo '[error] fake ffmpeg died on purpose' >&2
    kill "$reader"
    exit 3
  fi
  sleep 0.02
done
[ -e "$dir/flush" ] && sleep "$(cat "$dir/flush")"
echo "$n" >> "$dir/finished"
exit 0
"#;

/// The stand-in and its folder, which is removed when this is dropped.
pub(crate) struct FakeFfmpeg {
    /// The folder of the script, its steering files and the recordings.
    dir: PathBuf,
}

impl FakeFfmpeg {
    /// A stand-in in a fresh folder named after `name`, ready to run.
    pub(crate) fn new(name: &str) -> Self {
        let dir =
            std::env::temp_dir().join(format!("ac-engine-output-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let script = dir.join("ffmpeg");
        std::fs::write(&script, SCRIPT).unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            match Command::new(&script).arg("-encoders").output() {
                Ok(out) if out.status.success() => break,
                Err(e) if e.kind() == std::io::ErrorKind::ExecutableFileBusy => {}
                other => panic!("the stand-in ffmpeg does not run: {other:?}"),
            }
            assert!(Instant::now() < deadline, "the stand-in ffmpeg stays busy");
            std::thread::sleep(Duration::from_millis(10));
        }
        Self { dir }
    }

    /// Settings that encode a small 30 fps program with the stand-in.
    pub(crate) fn settings(&self) -> OutputSettings {
        OutputSettings {
            width: 64,
            height: 36,
            fps: 30,
            encoder: EncoderSetting::Libx264,
            ffmpeg: self.dir.join("ffmpeg"),
            ..OutputSettings::default()
        }
    }

    /// The path of `name` in the stand-in's folder.
    pub(crate) fn path(&self, name: &str) -> PathBuf {
        self.dir.join(name)
    }

    /// Encoder runs started so far.
    pub(crate) fn runs(&self) -> u32 {
        std::fs::read_to_string(self.dir.join("runs"))
            .ok()
            .and_then(|n| n.trim().parse().ok())
            .unwrap_or(0)
    }

    /// Tells run `n` to die, now if it runs, else as soon as it starts.
    pub(crate) fn kill_run(&self, n: u32) {
        std::fs::write(self.dir.join(format!("die-{n}")), b"").unwrap();
    }

    /// Waits until run `n` has started, for at most 20 s.
    pub(crate) fn await_run(&self, n: u32) {
        let deadline = Instant::now() + Duration::from_secs(20);
        while self.runs() < n {
            assert!(Instant::now() < deadline, "run {n} never started");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Takes the program away (`gone`), so that starting an encoder
    /// fails, or puts it back.
    pub(crate) fn set_gone(&self, gone: bool) {
        let (here, away) = (self.dir.join("ffmpeg"), self.dir.join("ffmpeg.away"));
        let (from, to) = if gone { (here, away) } else { (away, here) };
        std::fs::rename(from, to).unwrap();
    }

    /// Keeps the answer about the encoders back (`held`), so that a start
    /// hangs in its probe, or lets it go.
    pub(crate) fn hold_probe(&self, held: bool) {
        let file = self.dir.join("hold-probe");
        if held {
            std::fs::write(file, b"").unwrap();
        } else {
            std::fs::remove_file(file).unwrap();
        }
    }

    /// Makes every later run take `seconds` to finish once its input has
    /// ended, as an ffmpeg flushing a long recording does.
    pub(crate) fn set_flush(&self, seconds: f32) {
        std::fs::write(self.dir.join("flush"), seconds.to_string()).unwrap();
    }

    /// The runs that finished by themselves (their input ended), in order.
    pub(crate) fn finished(&self) -> Vec<u32> {
        std::fs::read_to_string(self.dir.join("finished"))
            .unwrap_or_default()
            .lines()
            .filter_map(|n| n.trim().parse().ok())
            .collect()
    }

    /// True while a process of the stand-in runs: a probe or an encoder.
    pub(crate) fn is_running(&self) -> bool {
        Command::new("pgrep")
            .arg("-f")
            .arg(self.dir.join("ffmpeg"))
            .output()
            .is_ok_and(|out| out.status.success())
    }

    /// Makes every later run print `lines` on its stderr first.
    pub(crate) fn say(&self, lines: &str) {
        std::fs::write(self.dir.join("stderr"), lines).unwrap();
    }
}

impl Drop for FakeFfmpeg {
    /// Removes the folder with everything the runs left in it.
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
