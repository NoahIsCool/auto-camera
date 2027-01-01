# Development

Status: rebuild in progress. The full pipeline runs end to end on synthetic
and file sources: discovery, tracking, framing, switching, the director,
compositing and output, driven by a native operator window or headless.
Design decisions live in [`docs/adr/`](adr/); the runtime architecture
(threads, mailboxes, clocks, ownership) is
[ADR 0002](adr/0002-pipeline-architecture.md).

## Crates

| Crate | Role |
|---|---|
| `ac-core` | Domain model (sources, queries, subjects, presets, shots), the prompt parser and its lexicon (shot and role words), and normalized geometry |
| `ac-media` | Frames, audio blocks, the source and audio input traits, latest-frame mailboxes and audio rings, and the stereo channel pick |
| `ac-audio` | Program loudness and peak meter (BS.1770-4, EBU R 128): K-weighting, momentary, short-term and gated integrated loudness, sample and true peak; drift correction of audio inputs (drift estimator, band-limited resampler) |
| `ac-sources` | File (ffmpeg), synthetic and capture (avfoundation, by unique ID) sources, file segments, audio-only file inputs (WAV, RF64), CoreAudio device inputs by UID (feature `coreaudio`) and a fake input that drifts and stalls, a frame-by-frame clip reader for offline tools; injectable clocks |
| `ac-vision` | Detector and tracker traits, template tracker, OWLv2 ONNX detector, replay of recorded detections |
| `ac-sidecar` | Out-of-process detector host (SAM 3.1 on MLX): protocol v1 over a child's pipes, deadlines, restarts, one process shared by every source |
| `ac-subjects` | Per-source subject store: identities from detections and tracks |
| `ac-framing` | Ideal crops (fill rule for objects, body cut lines for whole people, zoom-limit flags) and per-shot smoothing |
| `ac-director` | Shot scoring, suggestions and opt-in auto-takes |
| `ac-switcher` | Preview/program, cut/auto/T-bar transitions, the take queued during one |
| `ac-compositor` | CPU program compositor |
| `ac-output` | One ffmpeg encode to RTMP and fragmented MP4; `caffeinate` while live |
| `ac-proc` | Starting other programs: one at a time, with a bounded wait for the turn, so that on macOS no program inherits another's pipes, and one time-limited run that takes a tool's exit as its end. Clippy refuses `Command::spawn`, `output` and `status` everywhere else (`clippy.toml`) |
| `ac-eval` | Evaluation-set label files (versioned JSON schema, validator with field paths, MOT import), the per-tick trace schema (`TraceRecord`) the engine emits, and the framing, motion, tracking and switching scorers that measure a trace against the labels, judged by a TOML thresholds file into a JSON report; and, for footage without labels, the consistency scorer: a trace counted against the detection log of its own run, and the report compared with a baseline |
| `ac-engine` | The runtime that wires them together (ADR 0002), the studio config and its readiness check |
| `apps/auto-camera` | Operator window, headless runner, `--check` and `--list-audio-devices` |
| `apps/eval-runner` | The engine stepped over a clip on simulated time, with live or replayed detections, writing the trace; and `eval-score`, which scores a trace against its detection log ([Scoring a replay](headless.md#scoring-a-replay)) |

## Develop

```sh
cargo fmt --all
cargo clippy --all-targets -- -D warnings
cargo test                                   # no GPU, camera or network needed;
                                             # ffmpeg tests skip without ffmpeg
RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --document-private-items
```

Set `AC_REQUIRE_FFMPEG=1` to make the ffmpeg tests fail instead of skip when
ffmpeg is missing; CI does, after installing it, and one CI job (`no-ffmpeg`)
runs the tests with ffmpeg out of reach. The sidecar host's tests
also drive `sidecars/sam3-mlx/server.py` on its fake backend when
`python3` (3.10 or newer) is on `PATH`, and skip otherwise. The sidecar's
own tests need only the standard library:

```sh
(cd sidecars/sam3-mlx && python3 -m unittest)
```

[`testing.md`](testing.md) lists every layer beyond these and how to run
it: the window on a real X server, the end-to-end stream test, fuzzing,
coverage and mutation runs, the soak, and where each runs.

No Rust module may be over 600 lines unless it is a test module (a
`tests.rs`, a file under a `tests` directory, or a module declared with
`#[cfg(test)]`); CI checks it with a standard-library script and its tests:

```sh
python3 -B scripts/module_size.py            # lists any module over budget
python3 -B -m unittest discover -s scripts   # -B: no __pycache__ in the tree
```

CI also lints the sidecar with Ruff 0.16.8 (`ruff check` and `ruff format
--check` in `sidecars/sam3-mlx`), builds the app with `--release` and
records three seconds of the headless demo, and checks the supply chain.
cargo-deny holds every crate to [`deny.toml`](../deny.toml): RustSec
advisories, and licences, where AGPL, GPL and LGPL crates are denied (a
probe package that depends on an AGPL crate must fail). The parts that are
not crates (ffmpeg, macOS's `caffeinate` and `system_profiler`, ONNX
Runtime, model weights, the sidecar's interpreter and Python packages) have
their licences in [`docs/licence-manifest.md`](licence-manifest.md),
and a standard-library script fails when one the repository uses has no
entry:

```sh
python3 -B scripts/licence_manifest.py       # lists any component without an entry
```

The workflow's actions are pinned to commit SHAs; its header says how to
update one.
