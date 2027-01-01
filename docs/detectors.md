# Detectors

The detector finds what the prompts describe. In the window,
**Settings…**, Detector chooses it: none, OWLv2 or SAM 3.1.

## The ONNX detector

Real footage needs the OWLv2 open-vocabulary detector, which runs on ONNX
Runtime and is behind the `onnx` feature (off by default, so the default
build has no native dependencies):

```sh
cargo run -p auto-camera --features onnx -- --config config/file-source.example.toml
```

The `ort` crate downloads ONNX Runtime at build time, or links a local one
(`ORT_LIB_LOCATION`, with `ORT_PREFER_DYNAMIC_LINK=1` for a shared
library). Exporting the model, the expected files and CoreML on
Apple Silicon are described in [`crates/ac-vision/README.md`](../crates/ac-vision/README.md).
On Linux with an NVIDIA GPU, `--features cuda` runs it on CUDA (same README,
"On an NVIDIA GPU").
Without the feature, a config with `kind = "owl"` fails at start with a
message saying so. A prompt about people picks the people holding the object
it names, so "a person playing guitar" frames guitarists, not guitars; a
prompt about a thing ("a guitar", "the lectern") frames the thing, with or
without anyone at it (see "Prompts" in the crate README). What two passes
have found is kept while the detector still sees it faintly: a box of its
prompt under the threshold, down to half of it, where the subject stands.
Such a box never makes or moves a subject.

## The SAM 3.1 sidecar

SAM 3.1 finds people by what they do ("a person speaking"), which OWLv2
cannot express. On a Mac it runs through mlx-vlm in Python, so it runs as a
separate process, a sidecar, behind the same detector interface
([ADR 0004](adr/0004-out-of-process-model-hosts.md)). One process
serves every source. `kind = "sidecar"` makes it the studio's detector, and
every query goes to it
([`config/sam3-sidecar.example.toml`](../config/sam3-sidecar.example.toml)):

```toml
[detector]
kind = "sidecar"
command = ["../models/sam3/.venv/bin/python", "../sidecars/sam3-mlx/server.py",
           "--backend", "mlx", "--model", "../models/sam31-mlx", "--side", "672"]
score_threshold = 0.3        # default 0.5; SAM's scores are not OWLv2's
# send_side = 1008           # longest side sent, unless the shorter would go below --side
# startup_timeout_s = 60     # wait for the model to load
# request_timeout_s = 5      # one pass; must be below discovery.timeout_s

[discovery]
rate_hz = 1.0
max_result_age_s = 3.0       # answers are one pass old; room for slower passes
```

```sh
cargo run -p auto-camera -- --config config/sam3-sidecar.example.toml
```

- `command` is a program and its arguments, never a shell line. Elements
  with a `/` that do not start with `-` or `~` are paths, resolved against
  the config file; a bare program name is looked up on `PATH`. The program
  and every such path must exist, and the process must start, or the
  studio does not start and says why. `--check` finds a missing program,
  venv or path without starting the studio or the sidecar.
- The model loads while the sources play (4.6 s on an M3 Max, then a
  warm-up pass). Until the sidecar's first start ends, with its hello or
  a failure, every source is preparing: no frame is sent and no timeout
  counted, the window says "preparing the detector", and a headless run
  waits for it (for at least `startup_timeout_s`), but not for a restart.
  A sidecar that fails to start (a wrong `--model` is
  reported in milliseconds, a cold load can miss `startup_timeout_s`), or
  that crashes or hangs later (no answer to a pass for 30 s), is restarted
  after a backoff of 1 s, doubling up to 30 s; meanwhile its passes fail
  with the reason, shown in amber in the window. A pass that only misses
  `request_timeout_s` fails by itself: the sidecar is left to finish it
  (passes are skipped meanwhile) rather than restarted and made to load
  its model again. Quitting, by closing the window or with
  Ctrl-C, closes its stdin, waits up to 2 s, then kills and reaps it, and
  the sidecar exits by itself if the app dies: no process is left behind.
- Sources take turns once the sidecar is ready: one frame is with it at a
  time, and the source that waited longest goes next with its newest frame. Answers are
  then about one pass old whatever the number of sources, so the 3 s
  `max_result_age_s` default fits; each source gets a pass about every
  N × the pass time, and a subject the model misses is kept until three
  of those passes in a row have missed it (or for `max_undetected_s`, if
  that is longer; never for more than four times `max_undetected_s`).
- Measured at 672 px: 0.48 s per pass for 1 prompt, 0.64 s for 3, 1.05 s
  for 9. "a person speaking" found the speaker in 10 of 20 labelled frames
  at a 0.5 threshold and 14 of 20 at 0.3. The subject store's floor follows
  a `score_threshold` below its own 0.35.
- The venv, the weights, the licence (Meta's SAM License) and the
  protocol are in [`sidecars/sam3-mlx/README.md`](../sidecars/sam3-mlx/README.md)
  and [`crates/ac-sidecar/README.md`](../crates/ac-sidecar/README.md). The
  real model has not run through this path yet; on the Mac, run the smoke
  test described there first.

This is Phase 2 of the model-picker design: one detector for the studio.
Every prompt gets SAM's false hits too, so it is for trying prompts rather
than for a show; choosing a model per query comes later.
