# Auto Camera

Auto Camera is an AI camera crew for live streams. You say in words who or
what to film, for example `speaker upper body` or `drummer wide`. It finds
those subjects in the picture of each camera or video file and gives each
one its own smoothly framed shots, cut out of that picture. You switch
between the shots in a preview and program window. A director can suggest
shots, or take them by itself if you turn that on. The program goes out as
an RTMP stream and as an MP4 recording on your disk, both from one encode.

Status: rebuild in progress. The full pipeline runs end to end on the
built-in test picture and on video files, with the window or without one
([details](docs/development.md)).

## What you need

- An Apple Silicon Mac (M1 or newer). 16 GB of memory is recommended.
- About 15 GB of free disk, and a network connection for the install.
- An administrator account, for Homebrew and the Xcode Command Line Tools.
- Something to film: a USB webcam, an HDMI-to-USB capture dongle, or a
  video file.
- For a stream: the RTMP address and stream key of your streaming service.

## Install

```sh
xcode-select --install          # if the Command Line Tools are not there yet
# Homebrew, if missing: follow https://brew.sh
git clone https://github.com/NoahIsCool/auto-camera.git ~/repos/auto-camera
cd ~/repos/auto-camera
scripts/install-mac.sh
```

The installer installs ffmpeg, Python and Rust, sets up both detectors
(OWLv2 and SAM 3.1), builds the app and runs it once. It takes 15 to 30
minutes. Leave it running until it prints **Done**. It never uses `sudo`,
and you can run it again at any time: it skips what is already there.
[`docs/install-mac.md`](docs/install-mac.md) is the full guide.

## Start

Double-click **Auto Camera.command** in the folder you cloned
(`~/repos/auto-camera`). The installer wrote it there. From a terminal in
that folder, the same is:

```sh
target/release/auto-camera
target/release/auto-camera --demo     # demo studio: no camera or model needed
```

The demo studio is a test picture with three moving figures. Use it to try
the window before you plug anything in. It also runs from source, without
the installer: `cargo run -p auto-camera -- --demo` needs Rust 1.92 or
newer, and ffmpeg to record or stream.

## In the window

1. **Choose what to film.** The first time, the window asks "What should
   Auto Camera film?" Pick **Video file** and give a file (**Choose…**, a
   typed path, or drop the file on the window), or pick **Cameras** and
   tick the cameras you want. Then press **Open studio**. **Sources…** in
   the header opens this choice again later.
2. **Say who to film.** In the **Prompts** panel, type a **Name** and a
   **Prompt**, for example `Speaker` and `speaker upper body`, and press
   **Add query**. A line under the prompt shows how it is read. A new
   studio starts with three example prompts. The **×** beside one removes it.
3. **Look at the shots.** Each subject that is found gets its own framed
   shots. They appear as tiles under **Shots**, beside a wide shot of each
   camera. The **Subjects** panel lists who was found.
4. **Switch.** Click a tile to put it on preview (green). Press **CUT** or
   `Space` to cut it to program (red). Press **AUTO** or `Enter` for a
   transition: **Cut**, **Mix** or **Dip**, chosen above the two buttons. A
   double click on a tile cuts it to program at once. Keys `1` to `9` put
   the first nine tiles on preview. Program is black until your first take.
5. **Let the director help, if you like.** In the **Director** panel,
   **Suggest** proposes the next shot and **Accept** takes it. **Auto**
   lets the director switch by itself. **Off** turns it off.
6. **Go live.** In the **Output** panel, type the RTMP address of your
   stream, ending in the stream key, in **Stream**, and a file name in
   **Record**. Either one may stay empty. Press **Start**. The header shows
   **ON AIR** while the stream is connected and **REC** while it records.
   **Stop** asks before it ends the output. A recording that is already
   there is never overwritten.
7. **Keep your setup.** **Save show** keeps your prompts, the director's
   mode and the transition for the next start. **Settings…** sets where the
   sound comes from, the detector and the output.

Panel titles are drawn in capitals in the window (PROMPTS, OUTPUT). You
never need to edit a config file.

## When something is wrong

- Alarms are listed at the bottom of the window, one row each, for as long
  as their cause lasts. Each says what is wrong.
- If the studio does not open, the window shows a card that says why and
  offers ways out, such as **Start a fresh studio** and **Try again**.
- `target/release/auto-camera --check` lists every missing file, tool or
  folder without starting anything.
- Logs and crash reports are in `~/Library/Logs/auto-camera`.
- [When something goes wrong](docs/install-mac.md#when-something-goes-wrong)
  in the install guide lists known problems and what to do about each.

## More

- [`docs/install-mac.md`](docs/install-mac.md): install, first run, macOS
  permissions, updating.
- [`docs/window.md`](docs/window.md): the operator window in full.
- [`docs/prompts.md`](docs/prompts.md): how a prompt is read, and the words
  that choose a framing.
- [`docs/demo.md`](docs/demo.md) and [`docs/headless.md`](docs/headless.md):
  the demo studio, and running without a window.
- [`docs/configuration.md`](docs/configuration.md): the studio and show
  files, for automation and for the curious.
- [`docs/detectors.md`](docs/detectors.md): OWLv2 and SAM 3.1.
- [`docs/operations.md`](docs/operations.md): the readiness check, staying
  awake while live, program loudness, logs and crash reports.
- [`docs/development.md`](docs/development.md): status, crates, how to
  build and test. Design decisions are in [`docs/adr/`](docs/adr/),
  licences in [`docs/licence-manifest.md`](docs/licence-manifest.md).
