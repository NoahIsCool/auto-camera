//! A stand-in ffmpeg for the controller's tests, and for the runtime's
//! tests of an engine that stops while it records: a `/bin/sh` script in a
//! folder of its own that the test steers through files beside it.
//!
//! Asked for its encoders (or its help) it answers like an ffmpeg with
//! libx264; while the `hold-probe` file exists it keeps that answer back,
//! as an ffmpeg that hangs would. With a `linger` file it answers and
//! exits, and leaves a process behind that keeps its output open for a
//! minute (its id is in the `lingerer` file): what a program does that
//! inherited the pipe of ffmpeg's answer when it was started in the same
//! instant. Asked whether it takes a queue length
//! before an input (a test run of a `lavfi` picture) it does, and that
//! run is not counted. Run as an encoder it numbers the run (the
//! `runs` file holds the newest number). If the test wrote a `crash`
//! file, the run prints that (as a rule nothing) and kills itself at
//! once, without a status, as an ffmpeg that the system kills ends. If
//! the test wrote a `refuse` file, the run prints that and exits with
//! 234 at once, as an ffmpeg that refuses its command line does. A
//! `late` file is printed too, but only 0.3 s after the run has exited
//! with 234, by a process it leaves behind: last words that are read
//! after the exit is seen. With a `held` file the run exits with 234
//! and leaves a process behind that says nothing and keeps the run's
//! stderr open until the test releases it (or the stand-in is dropped),
//! so that the end of its log never comes. Otherwise it writes `run <n>` into
//! the recording the tee names, so that every run leaves a file of its own
//! (with a `dry` file it writes nothing to the recording, at its start or
//! at its end, as an ffmpeg whose disk is full from the first byte),
//! prints the `stderr` file if the test wrote one, and then reads its input
//! away until either the input ends (a finish: it takes the time the
//! `flush` file names, if any, ends the recording as ffmpeg ends one,
//! notes the run in the `finished` file and exits with 0, or with the
//! status that the `status` file names) or the test
//! tells run `n` to die (the `die-<n>` file appears: it prints an error
//! and exits with 3, as a crashed ffmpeg would) or to end (the `end-<n>`
//! file: it ends its recording as ffmpeg ends one and exits with 255
//! without a word, as an ffmpeg does that was sent a signal of its own).
//! A run told to die or to end before it starts does so at once. The test
//! can also take the program away, so that no encoder starts until it is
//! put back.
//!
//! What ends a recording is the index a fragmented MP4 ends with, here an
//! empty one ([`WHOLE_END`]): it is what the encoder's finish reads the
//! file for ([`ac_output::recording_end`]), so a run that finished leaves
//! a recording that reads as complete ([`whole`]) and one that died
//! leaves one that reads as cut ([`cut`]). With an `endless` file a run
//! that finishes leaves that end out and exits with 0 all the same, as
//! an ffmpeg does that could not write the last of its recording and
//! did not say so.
//!
//! The script is run once here before a controller gets it: another test
//! thread forking while the script was written can keep it "busy" for an
//! instant, which would fail a start that the test is not about.

use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::process::Command;
use std::time::{Duration, Instant};

use ac_proc::Guarded;

use crate::config::{EncoderSetting, OutputSettings};

/// The script; `$dir` is its own folder.
const SCRIPT: &str = r#"#!/bin/sh
dir=$(dirname "$0")
case " $* " in
  *" -encoders "*)
    while [ -e "$dir/hold-probe" ]; do sleep 0.02; done
    if [ -e "$dir/linger" ]; then sleep 60 & echo "$!" > "$dir/lingerer"; fi
    echo ' V....D libx264   libx264 H.264'; exit 0;;
  *" -h "*) exit 0;;
  *" -f lavfi "*) exit 0;;
esac
n=$(($(cat "$dir/runs" 2>/dev/null || echo 0) + 1))
echo "$n" > "$dir/runs"
if [ -e "$dir/crash" ]; then cat "$dir/crash" >&2; kill -KILL $$; fi
if [ -e "$dir/refuse" ]; then cat "$dir/refuse" >&2; exit 234; fi
if [ -e "$dir/late" ]; then (sleep 0.3; cat "$dir/late" >&2) & exit 234; fi
if [ -e "$dir/held" ]; then sleep 60 & echo "$!" > "$dir/holder"; exit 234; fi
for last; do :; done
file=$(printf '%s' "$last" | sed -n "s/^'\[[^]]*\]file:\([^']*\)'.*/\1/p")
[ -e "$dir/dry" ] && file=""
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
  if [ -e "$dir/end-$n" ]; then
    kill "$reader"
    [ -n "$file" ] &&
      printf '\000\000\000\030mfra\000\000\000\020mfro\000\000\000\000\000\000\000\030' >> "$file"
    exit 255
  fi
  sleep 0.02
done
[ -e "$dir/flush" ] && sleep "$(cat "$dir/flush")"
[ -n "$file" ] && [ ! -e "$dir/endless" ] &&
  printf '\000\000\000\030mfra\000\000\000\020mfro\000\000\000\000\000\000\000\030' >> "$file"
echo "$n" >> "$dir/finished"
[ -e "$dir/status" ] && exit "$(cat "$dir/status")"
exit 0
"#;

/// What a run that finishes appends to its recording: an `mfra` box that
/// holds nothing but the `mfro` box that ends it, as the bytes the
/// script's `printf` writes.
pub(crate) const WHOLE_END: &str = "\0\0\0\x18mfra\0\0\0\x10mfro\0\0\0\0\0\0\0\x18";

/// The recording that run `n` leaves when it finished by itself.
pub(crate) fn whole(n: u32) -> String {
    format!("{}{WHOLE_END}", cut(n))
}

/// The recording that run `n` leaves when it did not finish: it died, or
/// could not write the end.
pub(crate) fn cut(n: u32) -> String {
    format!("run {n}\n")
}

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
            match Command::new(&script).arg("-encoders").answer() {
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

    /// Tells run `n` to end by itself in order, now if it runs, else as
    /// soon as it starts: it finishes its recording and exits with 255
    /// without a word.
    pub(crate) fn end_run(&self, n: u32) {
        std::fs::write(self.dir.join(format!("end-{n}")), b"").unwrap();
    }

    /// Waits until run `n` has started, for at most 20 s.
    pub(crate) fn await_run(&self, n: u32) {
        let deadline = Instant::now() + Duration::from_secs(20);
        while self.runs() < n {
            assert!(Instant::now() < deadline, "run {n} never started");
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Waits until run `n` has begun its recording `name`, for at most
    /// 20 s. A run is counted before it writes its first words, and it
    /// writes them to the recording's name, not to an open file as ffmpeg
    /// does: a test that moves the recording away waits for this first,
    /// or a run that starts late makes a new file where the old one was.
    pub(crate) fn await_recording(&self, name: &str, n: u32) {
        let deadline = Instant::now() + Duration::from_secs(20);
        while std::fs::read_to_string(self.path(name)).ok() != Some(cut(n)) {
            assert!(Instant::now() < deadline, "run {n} never began {name}");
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

    /// Makes the answer about the encoders leave a process behind that
    /// keeps its output open for a minute.
    pub(crate) fn linger(&self) {
        std::fs::write(self.dir.join("linger"), b"").unwrap();
    }

    /// The id of the process that the answer about the encoders left
    /// behind, once it has.
    pub(crate) fn lingerer(&self) -> Option<u32> {
        let pid = std::fs::read_to_string(self.dir.join("lingerer")).ok()?;
        pid.trim().parse().ok()
    }

    /// Forgets the process that the answer about the encoders left
    /// behind: for a test that has seen it gone. Its id may be another
    /// program's from then on, which the clean-up must not signal.
    pub(crate) fn lingerer_is_gone(&self) {
        let _ = std::fs::remove_file(self.dir.join("lingerer"));
    }

    /// Makes every later run take `seconds` to finish once its input has
    /// ended, as an ffmpeg flushing a long recording does.
    pub(crate) fn set_flush(&self, seconds: f32) {
        std::fs::write(self.dir.join("flush"), seconds.to_string()).unwrap();
    }

    /// Makes every later run that finishes leave the end of its recording
    /// out, and exit with 0 as if it had written it.
    pub(crate) fn leave_the_end_out(&self) {
        std::fs::write(self.dir.join("endless"), b"").unwrap();
    }

    /// Makes every later run that finishes exit with `status` once it
    /// has ended its recording, as an ffmpeg does that was sent a signal
    /// of its own: the file is finished, and the exit is a failure's.
    pub(crate) fn exit_with(&self, status: u8) {
        std::fs::write(self.dir.join("status"), status.to_string()).unwrap();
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
            .answer()
            .is_ok_and(|out| out.status.success())
    }

    /// Makes every later run write nothing to its recording (`true`),
    /// or write it again (`false`).
    pub(crate) fn write_nothing(&self, dry: bool) {
        let file = self.dir.join("dry");
        if dry {
            std::fs::write(file, b"").unwrap();
        } else {
            let _ = std::fs::remove_file(file);
        }
    }

    /// Makes every later run print `lines` on its stderr first.
    pub(crate) fn say(&self, lines: &str) {
        std::fs::write(self.dir.join("stderr"), lines).unwrap();
    }

    /// Makes every later run end at once with `lines` on its stderr and
    /// status 234, as an ffmpeg that refuses its command line does.
    pub(crate) fn refuse(&self, lines: &str) {
        std::fs::write(self.dir.join("refuse"), lines).unwrap();
    }

    /// Makes every later run kill itself at once: no word, no status.
    pub(crate) fn crash(&self) {
        self.crash_saying("");
    }

    /// Makes every later run print `lines` on its stderr and kill itself
    /// at once: no status.
    pub(crate) fn crash_saying(&self, lines: &str) {
        std::fs::write(self.dir.join("crash"), lines).unwrap();
    }

    /// Makes every later run exit at once with status 234, and `lines`
    /// come on its stderr only 0.3 s after that.
    pub(crate) fn say_late(&self, lines: &str) {
        std::fs::write(self.dir.join("late"), lines).unwrap();
    }

    /// Makes every later run exit at once with status 234 and without a
    /// word, while its stderr stays open until [`FakeFfmpeg::release`].
    pub(crate) fn hold_stderr(&self) {
        std::fs::write(self.dir.join("held"), b"").unwrap();
    }

    /// Ends the process that holds a run's stderr open, if there is one,
    /// so that the run's log ends.
    pub(crate) fn release(&self) {
        let holder = self.dir.join("holder");
        if let Ok(pid) = std::fs::read_to_string(&holder) {
            let _ = Command::new("kill").arg(pid.trim()).finish();
            let _ = std::fs::remove_file(holder);
        }
    }
}

/// Releases the stand-in's held stderr when dropped
/// ([`FakeFfmpeg::release`]). Declared after a controller it goes first,
/// so that a test which fails does not leave the controller's encoder
/// waiting for a log that is still held.
pub(crate) struct Released<'a>(pub(crate) &'a FakeFfmpeg);

impl Drop for Released<'_> {
    /// Ends the hold.
    fn drop(&mut self) {
        self.0.release();
    }
}

impl Drop for FakeFfmpeg {
    /// Ends a process that still holds a run's stderr, and one that an
    /// answer left behind unless a test saw it gone, and removes the
    /// folder with everything the runs left in it.
    fn drop(&mut self) {
        self.release();
        if let Some(pid) = self.lingerer() {
            let _ = Command::new("kill").arg(pid.to_string()).finish();
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}
