# Demo

To install on a show Mac (tools, models, release build and the first CoreML
compile in one script), see [`docs/install-mac.md`](install-mac.md).

Requires Rust 1.92 or newer, and `ffmpeg` for file sources and output:
`AC_FFMPEG` / `AC_FFPROBE` name the executables, else they are looked up on
`PATH`, and on macOS also in `/opt/homebrew/bin` and `/usr/local/bin` (an
app started from Finder or the Dock gets a `PATH` without Homebrew). The
demo studio (`--demo`, [`config/demo.toml`](../config/demo.toml)) is one synthetic 720p
camera with three moving subjects and a ground-truth detector, so it needs
no camera, model or video file. Its director starts in Suggest mode: it
proposes shots and the operator takes them.

```sh
cargo run -p auto-camera -- --demo           # operator window on the demo studio
```

What the window shows is described in [The operator window](window.md).
[Headless mode](headless.md) runs the same studio without a window.
