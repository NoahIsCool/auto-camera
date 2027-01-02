# Operations

What helps before, during and after a show: the readiness check, staying
awake while live, the loudness meter, and the logs and crash reports.

## Readiness check

```sh
cargo run -p auto-camera -- --check --config config/sam3-sidecar.example.toml
auto-camera [--config PATH | --demo] --check
```

`--check` finds what would stop a studio before a show, without starting
it. It lists the problems in the config's values, all of them rather than
the first (the `lexicon`, `tracker`, `framing`, `subjects` and `director`
tables, which the crates that use them check, give their first problem
each), and looks at everything the config names: each file source's video
and each audio input's file (and that a device audio input is in a build
that can open it), the ffmpeg tools (`-version` of the output's
ffmpeg, of the ffmpeg and ffprobe file sources and audio inputs decode
with, and of that ffmpeg when capture sources list and capture their
cameras with it), the detector's model files (and
that an OWL detector is in the build), the sidecar's program, its venv (a
python link that points nowhere, a base Python that is gone) and the paths
in its command, and that the folder of `output.record_path` takes new
files, or is missing where starting the output can make it (a recording
that is already there is kept: the next one goes beside it). Whether a
camera is connected is not checked,
since it can be plugged in later. It opens no camera, source or model,
starts no sidecar and contacts no RTMP server: it runs nothing but the
ffmpeg tools' `-version`, and writes nothing but an empty probe file in the
recording folder (while that is missing, in the nearest folder above it),
removed at once. Each finding starts a line of its own
(a longer message, such as a parse error's excerpt of the file, goes on
indented under it):

```text
Checking config/sam3-sidecar.example.toml
  ok       config: schema 1, 1 source, 3 queries, detector "sidecar"
  problem  source "cam-1": config/../media/rehearsal.mp4 does not exist
  ok       output.ffmpeg and file sources' ffmpeg (AC_FFMPEG): ffmpeg runs (ffmpeg version 7.1.1)
  ok       file sources' ffprobe (AC_FFPROBE): ffprobe runs (ffprobe version 7.1.1)
  problem  detector.command[0]: config/../models/sam3/.venv/bin/python does not exist; make the sidecar's venv as its README says
  ok       detector.command[1]: config/../sidecars/sam3-mlx/server.py is readable
  problem  detector.command[5]: config/../models/sam31-mlx does not exist
  ok       output.record_path: folder recordings (from the working folder) does not exist yet; starting the output makes it
3 problems found; fix them and check again.
```

The exit status is 0 when nothing was found that would stop the studio
(warnings allowed) and 2 otherwise. Whether a model file holds the right
weights (a hash check) is not part of it yet.

## Staying awake while live

On macOS the app keeps the Mac from sleeping while program goes out: it
runs `caffeinate -i -m -s -w <its pid>` (no idle, disk or system sleep)
while an output session runs in the window, with `-d` added because the
window's monitors show program, and for the whole of a headless run, from
before the detector loads until the recording is final. `caffeinate` is a
supervised child like ffmpeg: it is killed and reaped when the session or
run ends, and `-w` ends it if the app dies. Other platforms have no
`caffeinate`; the app says so on stderr and in its log and runs on, as it
does when `caffeinate` cannot start or ends early (the window when an
output session turns out not to be held, a headless run at its start or
its end). A `caffeinate` that ends in the middle of an output session in
the window is replaced at once, so the Mac does not fall asleep later in
the show; one that does not last five seconds, or cannot start, is tried
again after a second, then after twice as long each time up to thirty,
until the session ends, and the window's log says when a session that
was not held is held after all, once that hold has lasted five seconds.
A headless run's own `caffeinate` is not replaced. The engine's output
view (`keep_awake`) says whether a live session is held, by the engine's
own `caffeinate` or by the headless run's, and if not, why. Keeping the
Mac awake does not keep the app at its pace once its window is out of
sight: that is the next section.

## Keeping time out of sight

macOS naps an app that shows nothing (App Nap): with its window
minimized, covered by other windows, on another desktop or behind the
lock screen, its timers fire late and it runs behind everything else.
Measured on the development Mac with the window behind the lock screen,
the app fell from its normal priority to the lowest within a minute and
began 72 % of its ticks late; the same run without a window was late on
none. So from its start to its end the app tells the system that it is
doing what its user asked for and that its timers matter (an
`NSProcessInfo` activity, `apps/auto-camera/src/nap.rs`), in the window
and headless. With it, on a quiet machine behind the lock screen, the
priority stayed normal for four minutes and no tick of 7,246 was late;
the app as it was, run right after, was late on 79 % of its ticks. It
does not protect the app from a machine that is overloaded by other
work. The activity does not keep the Mac awake: that stays with the
section above, tied to program going out.

## Program loudness

While the output runs with program audio (`output.audio_source`), the
paced audio the encoder gets is also metered after ITU-R BS.1770-4 and
EBU R 128 (`crates/ac-audio`): momentary (400 ms) and short-term (3 s)
loudness, integrated loudness over the session (gated at −70 LUFS and
10 LU below the programme, so silence and pauses do not count), and the
session's sample and 4× oversampled true peak. The output's statistics
in the side panel show
momentary and short-term as bars, integrated loudness and the true peak as
numbers (amber above −1 dBTP), and "—" where there is no reading yet or
the program is silent. It reads what goes out, so a muted program (the
header's Mute button) reads as silence. A headless run reports the session's values in
`output.loudness` (`integrated_lufs`, `momentary_lufs`, `short_term_lufs`,
`sample_peak_dbfs`, `true_peak_dbtp`, `null` without a reading, and the
`seconds` of audio measured).

## Logs and crash reports

Every run, in the window or headless (not `--check`, which starts
nothing), appends to a log in a per-user folder:
`~/Library/Logs/auto-camera` on macOS, `$XDG_STATE_HOME/auto-camera`
(else `~/.local/state/auto-camera`) on Linux; `--log-dir PATH` picks
another. The current file is `auto-camera.log`; at 8 MiB it moves to
`auto-camera.1.log` and the four newest old files are kept. A second app
running at the same time (the window beside a headless rehearsal) writes
`auto-camera-2.log` instead, and so on up to four. One line per event, in
UTC: the app's version and commit, the config's SHA-256 (for a show,
also that of the studio file it lies over) and the model files (path,
size and time at once, their SHA-256 from a background thread, so a
start never waits for gigabytes of weights), which lines start every
file again after a rotation, then what the studio did (sources and audio
inputs starting, going offline and stopping, with the reason, detectors
ready or failing, program changes, the output's lifecycle, a mute of
the program's sound and the stream's connection), every line ffmpeg and the detector sidecar print on
stderr (stream key redacted; a source decoder's repeats of one complaint
are written at most once a minute, with a count), the sidecar's starts,
losses and restarts, and the warnings and errors the app prints on stderr
(the config's warnings, a system not kept awake while live, a termination
signal, an engine that failed or did not shut down cleanly, a show saved
or not as the window closed). A panic writes `crash-<time>-<pid>-<n>.txt`
next to the log, with the panic, its backtrace and a summary of the
studio's newest state, and prints its path; each start keeps the 20 newest
reports. Nothing is sent anywhere. A headless summary also reports the
detector sidecar, when the studio has one (`sidecar`: `state`, `pid`,
`model`, `spawns`, `restarts`, `failures` and the other host counters).
