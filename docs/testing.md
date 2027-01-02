# Testing

What checks the code, where it runs, and how to run each layer by hand.
The manual gates every change must pass are in HANDOFF.md ("Manual
gates"); this page lists the layers beyond them.

## Where tests run

| Where | When | What |
| --- | --- | --- |
| GitHub Actions (`.github/workflows/ci.yml`) | every pull request and push to `main` | fmt, clippy (also for the Mac target), the workspace tests with ffmpeg and the window on an X server, the ONNX build, MSRV, the documentation build with warnings denied, module size, licences and advisories, Ruff, the release demo; the tests, the ONNX build and the demo on Linux and on macOS |
| The project's server (Linux, an NVIDIA GPU) | every new head of `main` and of each open pull request whose branch is in this repository, polled every 10 minutes | the manual gates of HANDOFF.md, plus the release demo, Ruff and cargo-deny |
| The server, nightly at 02:00 its time | the head of `main` | the heavy tiers below: fuzzing, coverage, mutation runs, the soak, the detector on the GPU |
| The development Mac | by hand | the window, CoreAudio, VideoToolbox, the footage measurements |

The server pulls; it never takes jobs from GitHub. The repository is
public, so a self-hosted Actions runner would run the code of any fork's
pull request there. `scripts/server-ci/` holds the poller and its
systemd units (see its README); a pull request from a fork is never run.
A server that cannot reach GitHub says why in one line and tests
nothing in that poll; its nightly tiers need no network and run all the
same, on `main` as last fetched (`scripts/test_server_ci.py`).

To ask the server about a commit before merging, run on it:

```sh
python3 -B ~/repos/ac-ci/ac-ci.py verdict <sha>
```

It prints one line per run: PASS or FAIL, when, which gates failed, and
which load-sensitive gates needed their one retry.

## Other ffmpegs, slower timers

The app runs the ffmpeg it finds, and ffmpeg's command line changes
between releases: 9.1 refuses an option every release before it took, and
an encode with that option never starts. GitHub's Linux legs have
Ubuntu's ffmpeg (6.1), its macOS legs Homebrew's (the newest release) and
the server 8.1. To run the tests against another, put it first on the
`PATH`:

```sh
PATH=/opt/ffmpeg-9.1/bin:$PATH AC_REQUIRE_FFMPEG=1 cargo test --workspace
```

Releases differ in what they report, too. When the last writes to a
recording fail, 6.1 and 7.1 exit well without a word and 9.1 says so.
`ac-output/tests/recording.rs` gives the ffmpeg at hand a file-size limit
(`ulimit -f` in a wrapper) that the recording's header fits under and
its first fragment does not, and holds the app to one answer with either:
that recording is not reported whole.

They differ in what a signal does as well. Run as the app runs it
(`-nostdin`), 7.0 to 7.1.1 and 8.0 take no notice of a first `SIGINT` or
`SIGTERM` and record to the show's end; every other release finishes its
file and exits. The tests that signal ffmpeg take what the one at hand
does, and `apps/auto-camera/tests/end_to_end.rs` runs the first case on
every machine with a stand-in.

A statically linked ffmpeg on Linux can crash as it opens an MPEG-TS
file, where its character-set conversion loads the system's modules. Put
`GCONV_PATH=/nonexistent` before the command for such a build.

GitHub's macOS machines end a sleep late: by about 18 ms going by the
counts of an engine test there, by over 50 ms when they are busy (a loop
that sleeps 20 ms came round four times in 300 ms), and at moments by
over 100 ms (a test of the sidecar's host failed there as it does here
with 100 and 150). Most engine tests run on a clock four times faster
than real time, where such a sleep is four times as late to the engine.
On Linux any command can be given such a timer, with every sleep and
timed wait up to that many milliseconds late:

```sh
python3 -B scripts/coarse_timer.py 34 cargo test --workspace
```

Those machines are busy as well: a test binary's tests run side by side,
each with an ffmpeg or two, and an ffmpeg then starts late. Busy loops
beside a test show what that does:

```sh
for i in $(seq 16); do (while :; do :; done) & done
AC_REQUIRE_FFMPEG=1 cargo test -p ac-output; kill $(jobs -p)
```

The suite passes with 17, 25, 34 and 50, and with 70 and 100 but for
tests that say why they cannot: with 100 the faster source of
`ac-engine/tests/alignment.rs`, which needs the engine awake within
50 ms, and from 70 on the silent ingests of `ac-output/tests/stream.rs`,
which meet a limit of ffmpeg's own. An ffmpeg that is told to end while
its stream waits on an ingest drops the packets queued for the stream
with a 10 ms sleep each, and once that takes longer than the 2 s between
two attempts it begins another attempt and is killed at the finish's
limit of 8 s (it ends in 5.1 s with a quick timer, 6.0 s with 50, 7 to
over 8 s with 70 and 13 s with 100). On any machine a stop in the first
seconds of an outage is killed at that limit: ffmpeg follows its first
failed attempt with a second at once, ten seconds in all. The recording
is finished before the stream is closed, so such a session reads
finished, with a note. From 100 on the end-to-end shows lose whole
flashes of their clip: a flash is three frames long, and a source whose
sleep ends that late hands out its pictures and the next one together.
Those tests ask a machine that measured such sleeps for fewer flashes
and pass with 100, 130 and 150. With 150 a sound test on the fast clock
fails. Look for a failure seen only on GitHub's machines this way first,
and try more than one lateness and the busy loops: the loop above failed
with 70 and not with 50.

Hold a new test that waits on time to twice their lateness, give one
that needs a number of sleeps within a time 400 ms for each, count what
happens instead of running for a fixed time, and run an engine that must
keep time closely (sound without a gap, frames a few milliseconds apart)
in real time (`start_real_time`). Wait for the thing itself, never for a
moment after something else: a file's sound can outlast its picture by
as long as a busy machine keeps its decoder waiting
(`ac-sources/tests/segment.rs`), and a stand-in ffmpeg begins its file
some time after it was started. Run the whole suite beside the busy
loops as well, more than once: each of three such runs found a test
that every other run had passed.

A claim that is exact only on a machine that keeps time follows what its
own run measured, so that it stays exact there and is not widened for
every run:

- What an encode dropped is counted from ffmpeg's first reported frame,
  not from the encoder's start: an ffmpeg that takes over a sixth of a
  second to start costs a frame or two, which says how busy the machine
  was (`ac-output/tests/common`, `Feed::until_started`).
- The end-to-end test runs a thread that sleeps 10 ms over and over
  beside each show, and widens its sync windows by twice the worst
  lateness it saw (a few milliseconds on a quiet machine).
- The second-camera test's margin grows with the frames the first
  camera's mailbox lost (`ac-engine/tests/alignment.rs`).
- What a clock jump made the engine skip is held to the clock, not to a
  count: the test reads the clock as each tick after the jump is shown,
  and no tick may be ahead of that. An engine that is behind when the
  clock jumps skips that as well, a second's worth beside busy loops on
  the fast clock (`ac-engine/tests/trace.rs`).
- What a headless run of 2 s must have counted (60 ticks, 10 detector
  passes) is claimed of a run whose engine reports no late and no
  skipped tick. Beside busy loops the engine ran 42 to 60 ticks in
  those 2 s, and said so (`apps/auto-camera/tests/trace.rs`).
- What the program's meter reads of a tone is held to the silence that
  the run's sound pacer counted: the tone's own level, a twentieth of a
  decibel either way, where it filled in none, and exactly as much less
  as the counted silence makes it where a machine kept the sound
  waiting (`ac-engine/tests/loudness.rs`).

The tests of one binary run at once in one process, so the name of a
temporary file must not hang on the time. A Mac's wall clock moves in
steps of a microsecond: two tests that ask for a name together read the
same step now and then (once in a hundred runs on Linux with a clock cut
to such steps), and then write, and remove, each other's files. Every
helper that names a temporary file counts its calls, and a test beside
each strikes the time out of the names and requires that they still
differ (`temp_path` in `ac-engine/tests/common` and
`apps/auto-camera/src/testing.rs`).

## End to end

`apps/auto-camera/tests/end_to_end.rs` runs the built app headless on a
sync clip (a white flash and a 1 kHz beep together every two seconds)
streaming to an ffmpeg RTMP receiver on 127.0.0.1 and recording to MP4.
It measures both outputs with ffprobe: H.264 at the configured size and
30 fps, AAC, a frame for every 1/30 s, a clean decode, the clip's
flashes, and every beep within EBU R37's window of its flash (sound at
most 40 ms early, 60 ms late) with less than a frame of drift, each
held to what the machine's own late sleeps allow (above). Four more runs
kill the encoder mid-show, tell it to end (`SIGTERM`, which makes ffmpeg
finish its file), send `SIGTERM` to the app, and send `SIGINT` to the
app's whole process group, as a terminal's Ctrl-C does. The first two
also hold the summary and the log to both files of the show and to how
each ended. Never a real ingest.

## The window

Most window tests drive egui's AccessKit tree with no display, on every
platform. `apps/auto-camera/tests/x11_window.rs` is the one that opens the
built app on a display: the demo studio in an X server of the test's own
(Xvfb with Mesa's software OpenGL), with real key presses from xdotool, so
winit, the X11 event loop and the GL renderer are in the path. Digits
stage tiles, Enter takes, Space cuts, a digit with Ctrl does nothing and
Ctrl-Q quits; what the switcher did is read from `--trace`, never from the
picture. It is also the one in which eframe itself decides whether a
frame is drawn: with the window moved off the screen, a close request as
a window manager sends it (written to the X server by hand, since the
releases' xdotool cannot) must not end a recording that a click on Start
began, and must close a window with no show running. Linux only. It
skips itself without the tools unless `AC_REQUIRE_X11=1` is set, as CI
sets it:

```sh
sudo apt-get install -y xvfb xdotool libgl1-mesa-dri libglx-mesa0 libxkbcommon-x11-0
AC_REQUIRE_X11=1 cargo test -p auto-camera --test x11_window
```

A card of the side panel is tested in a window of its own without an egui
panel (`ui/fixtures.rs`, `side`). A panel is as wide as its contents were
one frame before, so a test that reads a panel's width reads the frame
before; that window says on every frame what width its card took. Each
card is drawn at every panel width from 300 to 420 points in quarters of a
point: text that wraps misses its width by fractions of a point, which
only some widths show. A headless window draws its very first frame in
egui's own look (the app's comes with the console's first frame), so
sizes are read from the second frame on.

A press on a tile counts only for the shot that stood there through the
quarter of a second before it (`ui/places.rs`), so the tests of that rule
press with the pointer itself, at a place and at a time that they give
(`console/tests/places.rs`). The rule takes a layout to be seen from the
frame after the one that drew it, and a press to be as old as the frame
before the one that brings it, so those tests draw the frames that bound
a quarter of a second themselves (`stand`, `almost`). A headless window
is drawn until nothing asks for another frame while it is built, about a
second by its own clock, so its first tiles have stood when a test
begins. The harness's own `click()` is a pointer's click too, at the
middle of its node: a move, a press and a release, each on a frame of its
own, a quarter of a second apart. `click_accesskit()` names its node and
needs no place. A window that stood still is a frame that is given all of
its input at once (`input_mut().events`): egui then looks for the widget
of every press where the last event left the pointer, and reports one
click, which is what those tests are about.

## Fuzzing

`fuzz/` holds cargo-fuzz targets for everything that parses outside input:
studio and show files (TOML and JSON; a studio that parses is validated, a
show is laid over a studio and must come back from a save as the same
config), the sidecar's wire protocol (with a decode, encode, decode round
trip), detection logs and tick traces, the replay scorer from its two
files to its report (which must read back as itself and pass against
itself), the evaluation's label, threshold, report and MOT files, every
reader of ffmpeg's output (log lines, progress, recording and stream
failures with the stream key's filter, frame rates, device listings),
ffprobe's JSON and the camera report, and prompts. None may panic, hang or
use more than 2 GB on any input.

```sh
cargo install cargo-fuzz
python3 -B fuzz/seeds.py --run     # seeds from the examples and a short run
cd fuzz
cargo +nightly fuzz list
cargo +nightly fuzz run studio_config -- -max_total_time=60
```

`seeds.py` fills `fuzz/corpus/<target>/` (ignored by git) from the example
studios, the evaluation's fixtures, the recorded ffmpeg logs and, with
`--run`, a real trace and detection log, so a run starts behind the
parsers instead of guessing key names. The fuzz crate is a workspace of its
own (nightly and sanitizers): the repository's gates do not run it, and CI
only keeps it formatted and compiling (the `fuzz-targets` job). The server
keeps a corpus per target between nights; a crash's input is kept beside
that night's log, and a crash found once becomes a unit test in the crate
that panicked.

## Coverage and mutation runs

```sh
cargo install cargo-llvm-cov cargo-mutants
cargo llvm-cov --workspace --summary-only
cargo mutants -p ac-framing --in-place --timeout-multiplier 3
```

A mutant that survives is a behaviour no test pins down: write the test.
The server runs coverage nightly and mutation runs over the pure crates in
turn (`ac-core`, `ac-framing`, `ac-switcher`, `ac-director`,
`ac-compositor`, `ac-audio`, `ac-media`), and keeps the surviving mutants
and the per-file coverage beside the night's log.

## Soak

`scripts/server-ci/nightly/soak.py` runs the release build headless on the
demo studio, recording, for two hours, and samples the app and its ffmpeg
every 30 s: resident memory, open files, threads and the machine's load.
It judges two things apart. Leaks: after a warm-up of a tenth of the run,
memory must stay within 10 % and 16 MB of its warm level and files and
threads within 4 of theirs; a breach always fails. Real time: no frame
dropped and no output restart; when the machine's load was above 1.5 per
core in a fifth of the samples or more, a breach of these is reported as
INCONCLUSIVE instead, since no program gets its 33 ms tick on a machine
with several times more runnable work than cores. On the server the app
runs as a unit of its own at normal priority (it needs about a tenth of a
core), since the checks' lowest priority starves a real-time program
first. `AC_SOAK_SECONDS` shortens it for a trial. The verdict itself is
`soak_verdict.py` beside it, tested over made-up runs by
`scripts/test_soak_verdict.py`.

The coverage tier measures and does not test: instrumented binaries are
several times slower, so real-time tests that fail under it are named in
its log and the tier is red only when no report could be made.

## The detector on the GPU

The nightly GPU tier runs ac-vision's tests on a build with the `cuda`
feature, where one of them runs the fixture graphs on the GPU and checks
what they answer, and then 30 s headless with the real OWLv2
split export on the server's GPU, which must apply detector passes with no
timeout (crates/ac-vision/README.md says how to get the libraries). A
`cuda` build never runs the detector on the CPU unasked, so a tier that
passes ran on the GPU, unless it says it was skipped: other work on the
card comes first, and the tier does not start while another process
computes there or less than 6 GB of its memory is free. GitHub's `onnx`
job only lints the feature.
