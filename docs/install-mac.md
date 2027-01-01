# Installing Auto Camera on a Mac

For a show machine such as an M3 Mac mini: any Apple Silicon Mac on a recent
macOS. One script installs the tools, sets up both detectors, builds the app
and runs it once so the slow first-time CoreML compile is out of the way.

## What you need

- An Apple Silicon Mac (M1 or newer). 16 GB of memory or more is
  recommended: the first CoreML compile of OWLv2 peaks near 7 GB, and the
  SAM 3.1 sidecar needs about 3.3 GB on top of the app while it runs.
  8 GB works for OWLv2 alone if nothing else is open.
- About 15 GB of free disk: the Rust build (about 4 GB), the OWLv2 export
  and its CoreML cache (about 3 GB), PyTorch for the export (about 2 GB),
  and SAM 3.1's weights and venv (about 4 GB).
- An administrator account, for Homebrew and the Xcode Command Line Tools.
- A network connection for the install. The show itself runs offline except
  for the RTMP stream.

## Install

```sh
xcode-select --install          # if the Command Line Tools are not there yet
# Homebrew, if missing: follow https://brew.sh
git clone https://github.com/NoahIsCool/auto-camera.git ~/repos/auto-camera
cd ~/repos/auto-camera
scripts/install-mac.sh
```

It takes 15 to 30 minutes, most of it downloads, the Rust build and the
CoreML compile. Leave it running until it prints **Done**: the warm-up at
the end is the CoreML compile, and stopping it part way means the first
real run pays it again. The script can be run again at any time; it skips
whatever is already there.

What it does, in order:

| Step | Result | Where |
|---|---|---|
| Checks | macOS on arm64, Command Line Tools, Homebrew, memory | |
| Tools | `ffmpeg`, Python 3.12 (Homebrew), Rust 1.97 (rustup) | Homebrew, `~/.cargo`, `~/.rustup` |
| OWLv2 | `google/owlv2-base-patch16-ensemble` exported to ONNX | `models/.venv`, `models/hf`, `models/owlv2-split-onnx` |
| SAM 3.1 | sidecar venv, MLX weights checked against their SHA-256, CLIP tokenizer | `models/sam3/.venv`, `models/sam31-mlx` |
| Build | `cargo build --release --features onnx,coreaudio`, and a launcher to double-click | `target/release/auto-camera`, `Auto Camera.command` |
| Warm-up | a 5 s headless run on a generated test clip | `models/warmup`, CoreML caches |

Options: `--skip-sam` leaves out SAM 3.1 (OWLv2 alone), `--skip-warmup`
skips the warm-up run, `--rust VERSION` builds with another toolchain
(1.92 is the oldest the workspace accepts).

SAM 3.1's weights are under Meta's SAM License; read
[`sidecars/sam3-mlx/SAM_LICENSE.txt`](../sidecars/sam3-mlx/SAM_LICENSE.txt)
before using them.

## First run

Double-click **Auto Camera.command** in the checkout
(`~/repos/auto-camera`); the installer wrote it there, and it can be
dragged to the Dock or the Desktop. It opens a Terminal window, which stays
open while Auto Camera runs: macOS asks about the camera and the microphone
in Terminal's name. From a terminal the same is:

```sh
target/release/auto-camera
target/release/auto-camera --demo     # demo studio: no camera or model
```

Either way, and from whichever folder it is started, Auto Camera works in
its own folder (the checkout): your studio, the models and the
`recordings` folder are always the ones there.

The first time, the window asks what to film: choose a video file
(Choose…, a typed path, or drop it on the window) or tick the cameras macOS
lists, and press Open studio. That makes `config/show.toml`, your own
studio, which the app opens from then on (it is not in git: each machine
has its own). You never need to edit it. Everything an operator chooses is
in the window's header:

- **Sources…**: another video file, or another set of cameras.
- **Settings…**, Sound: where program sound comes from. Pick the soundboard
  (or a microphone) from the list of audio inputs, and for a board that
  sends more than two channels, the two that carry the main mix; or use the
  video's own sound, an audio file, or none.
- **Settings…**, Detector: none, OWLv2 (fast; people and objects) or
  SAM 3.1 (slower; understands longer descriptions). One this Mac cannot
  run is greyed, with the reason: run the installer again to get it. With
  OWLv2, "Look closer for small or far-away subjects (slower)" is ticked at
  first: it finds small and distant people and objects, and makes each
  look about three times as long.
- **Settings…**, Output: picture size, frame rate, video bitrate, encoder,
  and the stream address and recording file, which are remembered from
  then on. The stream address is hidden as you type, since it ends in your
  stream key.

Sources… and Settings… restart the studio, so both are off while the
output is live. The window says "Restarting the studio…" and does not
answer for the few seconds that takes: wait for it rather than clicking
again. Your prompts, the director's mode, the transition and what
you typed in the Output panel are kept across the restart, and a change
that does not start leaves the studio as it was.

**Save show** keeps your prompts, the director's mode and the transition
for next time: the next start opens the studio with them, and says so once
at the bottom of the window. Nothing is saved until you press it.

The demo is a synthetic camera with three moving subjects, so it shows the
window, the switcher and the director without any setup. It is not changed
from the window.

To quit, close the window, or press Cmd-Q or Cmd-W. While the stream or the
recording is running, Auto Camera asks first, so a stray key cannot end a
show; either way it ends the stream and finishes the recording before it
goes, and the window says "Closing Auto Camera…" while it does. If the show
did not end cleanly (the output failed, a file needs a look, the show is in
several files) and the Output panel has not shown you that already, the
window stays up to say so until you press Quit Auto Camera or close it once
more. The menu bar has no Auto Camera menu. Quit in the Dock's menu works
too, but does not ask and shows no such card: how the show ended is in the
log then.

`target/release/auto-camera --check` lists every missing file, tool or
folder without starting anything, and exits 2 when there is a problem.

A studio file can hold more than the window sets (tuning for the tracker,
the framing and the director). The examples explain every key, for anyone
who wants to write one by hand and open it with `--config`:

| Config | For |
|---|---|
| [`config/file-source.example.toml`](../config/file-source.example.toml) | a video file, OWLv2 |
| [`config/capture.example.toml`](../config/capture.example.toml) | cameras and capture cards |
| [`config/sam3-sidecar.example.toml`](../config/sam3-sidecar.example.toml) | a video file, SAM 3.1 |

[Studio configuration](configuration.md#studio-configuration),
[Cameras and capture devices](configuration.md#cameras-and-capture-devices)
and the [Readiness check](operations.md#readiness-check) cover the rest.

## macOS permissions

macOS asks once per app, the first time it is needed. Allow each one, or
grant it in System Settings, Privacy & Security:

- **Camera**, for capture sources: the request names the app you start
  Auto Camera from (Terminal, iTerm), because ffmpeg reads the cameras.
  Without it ffmpeg cannot open the camera and the source keeps retrying,
  with ffmpeg's error in the window and the log.
- **Microphone**, for the board's audio input (`kind = "device"`).
- Keep the Mac from sleeping during a show: Auto Camera holds it awake
  while program goes out (see
  [Staying awake while live](operations.md#staying-awake-while-live)).
  The window may be minimized or covered during a show, and the screen
  locked: Auto Camera asks macOS not to slow it down out of sight (see
  [Keeping time out of sight](operations.md#keeping-time-out-of-sight)).

## Updating

```sh
cd ~/repos/auto-camera
git pull
scripts/install-mac.sh --skip-warmup     # rebuilds; models are kept
target/release/auto-camera --check
```

Each new build pays part of the CoreML compile again (about 2 minutes, while
the window shows `preparing detector m:ss`), because macOS keeps that cache
per executable. Run the warm-up again (`scripts/install-mac.sh` without
`--skip-warmup`) or start the app once before the show and wait for the
detector to be ready.

## When something goes wrong

- **"The engine has stopped responding"** in a red banner across the top
  of the window: the pictures have frozen and nothing new is going out.
  Quit (Cmd-Q) and start Auto Camera again. Closing can take up to half a
  minute this once, while Auto Camera waits for the engine to let go of the
  recording. The window says "Closing Auto Camera…" for that time: wait for
  it rather than using Force Quit. The recording is finished as Auto Camera
  quits, and nothing has checked it: play its end before you rely on it.
  If the banner goes away by itself, the engine was only held up for a
  moment and is running again.
- **"The studio did not open"** or **"The studio did not start"** in the
  window: the card says why, in a grey box, and offers what can be done
  about it. Settings… turns the detector off or chooses another when the
  reason is about the detector, and changes where the sound comes from
  when it is about the sound; Sources… chooses another video file or other
  cameras; Start a fresh studio sets up a new one and keeps the file you
  had beside it (`config/show.kept.toml`); Try again reads the studio once
  more. Nothing is changed until you press a form's own button.
- **"The detector is slow"** or **"new people and objects are not
  found"** in the window's alarms: a look takes too long for its result to
  be used, so new people are found late or not at all (those already
  framed are still followed). The alarm says what to do. Removing prompts
  you do not need works at once; with OWLv2, unticking "Look closer for
  small or far-away subjects (slower)" in Settings… helps most, once the
  output is stopped.
- **The stream or the recording stopped by itself in the middle of a
  show**: Auto Camera starts the output again after a short wait and keeps
  trying, and the Output panel says so; Stop ends it. The recording goes
  on in a new file beside the first (`show-2.mp4`), and what was recorded
  before plays; the time the output was down is in neither. The Output
  panel lists the files and says how each ended.
- **"Recording stopped"** in the alarms, and REC FAILED in the header,
  while the stream goes on: the alarm says why (the disk is full, the
  drive was unplugged). The stream is not touched; free some space or
  choose another recording file before the next start. It is the same
  when the output stopped by itself and could only be started again
  without the recording.
- **After Stop the Output panel says something about the recording**:
  the app reads the end of the file after every stop. "The recording is
  complete" needs nothing from you: the file is whole, though ffmpeg did
  not end as it should (most often it "was killed" because the stream's
  server had stopped answering and it did not end within 8 s). "Its end
  may be missing" means the last seconds were not written: the disk
  filled up, or the drive was too slow or stopped answering; what came
  before plays. "Could not be checked" means the file could not be read
  just then (it was moved, or its drive did not answer): play its end to
  see whether it is all there. "Stopped during the show" repeats the
  "Recording stopped" alarm of the show: the file holds the show up to
  there. "Nothing was recorded" says that there is no such file: the
  recording stopped before anything was written. It says "since the
  output was last started again" when there is a file from before
  that, which is listed under it.
- **"Error compiling model"** when OWLv2 loads: a first compile was
  interrupted. Delete `models/owlv2-split-onnx/coreml-cache` and start
  again.
- **SHA-256 mismatch** for `model.safetensors`: the download was corrupted
  or the upstream file changed. The bad file is kept as
  `model.safetensors.bad`; delete it and run the script again.
- **The SAM sidecar does not start**: run its smoke test, described in
  [`sidecars/sam3-mlx/README.md`](../sidecars/sam3-mlx/README.md).
- **Logs and crash reports** are in `~/Library/Logs/auto-camera`.
