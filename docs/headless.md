# Headless mode

```sh
cargo run -p auto-camera -- --demo --headless --seconds 5 --record /tmp/demo.mp4
auto-camera [--config PATH | --demo] --headless [--seconds N] [--record PATH] [--trace PATH]
```

A headless run starts the engine without a window, waits for the first
picture, puts a shot on air (the director does it in Auto mode, otherwise
the first wide is cut to program), waits up to five minutes for the
detector to load (a CoreML compile can take minutes; the run fails if it is
still loading then), starts recording when `--record` is given
(the stream also goes to `output.rtmp_url` if the config sets one), runs for
`--seconds` (default 10) after recording started, finalizes the recording,
shuts down and prints a JSON summary on stdout. Besides counters, each
source gives its `state` and the `error` that keeps it off the air (`null`
while it delivers), and says whether its detector was still preparing and
when it was ready (`discovery_preparing`, `detector_ready_s`), `queries`
says how each prompt was read (with the parse's `notes`), each shot gives
the range of its crop size over the run (`crop_width_min` to
`crop_height_max`) and whether the zoom ceiling limits it
(`limited_by_zoom`, with `same_picture_as` naming the shot it then looks
the same as), `subjects` lists the subjects at the end with the queries
they answer, and for a stream `output.stream` says how its connection
stood while the output last ran (`state`, `attempt`, `stalled`,
`bitrate_kbps`, which is `null` on an ffmpeg older than 6.0) and how often
it was lost and opened again (`outages`, `reconnects`);
`output.audio_delay_ms` is the
[sound delay](configuration.md#sound-and-picture-in-step) it ran with. An output that
stops by itself in the middle of a run is started again by the engine, as
in the window, and the run goes on: `output.restarts` counts those
restarts and `output.restart_error` says why the newest was needed (each
restart records to the next free file name, and the output's other counts
are the last session's). `output.recordings` lists the files the
recording is in, oldest first, each with how it ended: `end` in a word
(`complete`; `cut`, without the end a finished recording has; `given_up`,
ffmpeg gave the recording up, during the run or as it finished; `empty`,
the output ran and nothing was recorded, so no file is left and `path` is
`null`;
`unchecked`, nobody read its end), `interrupted` (the output stopped by
itself while it was written) and `words` as the window says it. Nothing
is recorded between two files. The run fails only when the output failed
for good, is still down when its time is up, or left its last file without
its end or unread (the file is read after the stop, since ffmpeg does not
always say); an earlier file that stops short is in the list and does not
fail the run. An ffmpeg that exited badly or had to be
killed at the end does not fail a run whose recording is complete all
the same: `output.finish_note` then says so, as it does when the
recording had stopped during the run while the stream went on (`null`
otherwise):

```json
{
  "ok": true,
  "ticks": 160,
  "sources": [{ "id": "stage", "state": "running", "error": null, "fps": 31.0, "frames": 155, "missed": 3, "discovery_preparing": false, "detector_ready_s": 0.03, "discovery_applied": 40 }],
  "queries": [{ "prompt": "person", "detector_phrase": "person", "presets": ["medium", "close"], "basis": "person",
                "parse": "Detector sees: person · Framing: no shot words (person)",
                "matches": [{ "source": "stage", "count": 3, "best": 0.9, "seq": 148, "pts_seconds": 4.933 }] }],
  "max_subjects": 3,
  "program": { "last": "stage/wide", "changes": 1, "log": [[0.23, "stage/wide"]] },
  "director": { "mode": "suggest", "profile": "talk", "takes": 0, "reason": "best available shot" },
  "timing": { "budget_ms": 33.33, "avg_ms": 6.52, "max_ms": 19.44, "late_ticks": 0, "skipped_ticks": 0 },
  "output": { "state": "finished", "frames_written": 151, "frames_dropped": 0, "encoder": "libx264", "exit_code": 0, "restarts": 0, "recordings": [{ "path": "demo.mp4", "end": "complete", "interrupted": false, "words": "complete" }] }
}
```

(abridged). Each query's `matches` is the prompt feedback of the window:
what the newest applied detector pass of each source found for it, and on
which frame; its `ignored` counts the boxes that lay in an area the source
leaves out (`sources[].ignore`, see
[Areas to ignore](configuration.md#areas-to-ignore)), which are in neither
`count` nor `kept`. The exit status is 0 on success, 1 when the engine, the output
or the trace failed or a source never delivered a picture during the run
(`ok` is false and `error` says why), 2 for usage and configuration errors.
Recordings are never overwritten: when the `--record` path exists, the
recording goes to the next free name beside it (`demo-2.mp4`), and its
folder is made if it is missing.

## Per-tick trace

`--trace PATH` (headless or in the window) writes what the engine did on
every tick as JSON Lines, one compact JSON object per tick, for scoring
framing offline with `ac-eval` (spec V9: containment, framing error, jerk,
latency):

```sh
cargo run -p auto-camera -- --demo --headless --seconds 2 --trace /tmp/demo.jsonl
```

Each line has the tick number and its PTS (`tick`, `pts_ns`), whether it
started late and how many ticks were skipped before it (`late`,
`skipped`), each source's newest frame and its subjects with box and track
state, each shot's `target` (the ideal crop for its subject's box, `null`
while the subject is lost), its `crop` (where the smoothing actually
drew it) and its `quality` (how good a picture the director took it for),
the program, preview and running transition, and the director's decision
(`director`: its suggestion, the kind of its reason such as `min_dwell` or
`max_dwell`, and the shot it took, if any). The schema is
`ac_eval::TraceRecord`; its docs show a full record. The line count equals
the summary's `ticks`, which the summary's `trace` repeats (`records`, with
`missing` for ticks a writer that fell over half a minute behind had to
drop). The file must not exist (unlike `--record`'s); a run whose engine does
not start (a setup no retry mends, such as a detector sidecar whose program
is missing) removes its empty trace, so the same command works once the
cause is fixed. A source that cannot be opened does not stop the engine (it
starts offline and is retried, see
[Studio configuration](configuration.md#studio-configuration)), so a run with a
missing file ticks and, like every run that ticked, keeps its trace: move
or remove it before running the same command again. Quitting never waits
on a trace: an engine that hangs is given up after half a minute, and its
trace (and detection log) is closed a few seconds later with every line
written before the hang; the app says that the file was cut short and
exits with status 1.

## Recorded detections and the eval runner

`--record-detections PATH` (headless or in the window) writes every
detector pass the engine applied as JSON Lines: the source, the frame's
sequence number and PTS, the queries looked for, and each detection's
query, box, score and extent (`ac_vision::PassRecord`). The summary's
`detections` gives the lines written (`records`, with `missing` for passes
a writer that fell behind had to drop). As for the trace, the file must not
exist, and a run whose engine does not start removes it.

The eval runner (`apps/eval-runner`) steps the engine over a studio's
sources on simulated time, tick after tick on one thread, so the same input
always gives the same trace, and it can answer discovery from such a log
instead of from a model, so scoring needs no inference:

```sh
# Record once, with the studio's own detector ...
cargo run -p eval-runner -- --config config/demo.toml --seconds 10 \
  --trace /tmp/live.jsonl --record-detections /tmp/passes.jsonl
# ... and replay without it: the same trace, byte for byte.
cargo run -p eval-runner -- --config config/demo.toml --seconds 10 \
  --trace /tmp/replay.jsonl --replay /tmp/passes.jsonl
```

Synthetic sources are drawn, and file sources decoded frame by frame, in
step with the ticks: each tick shows the newest frame due by then. A
discovery request is answered `--latency-ticks` ticks later (default 1),
and the first wide goes on program as in a headless run. A replayed pass
answers a frame at most half a frame interval from it, so a log the runner
recorded matches frame for frame; a log the app recorded live looked at
whichever frames real time handed its detector, so replay it with a wider
`--tolerance-ms` (half the discovery interval, say). A request with no pass
is a miss, which changes nothing, so a pass left out of a log skips just
that update. The run ends after `--seconds`, or once every file source has
played to its end, and prints a JSON report: ticks, and for each source the
requests, applied passes, misses and detector errors. The sidecar detector
answers in real time and cannot run in the runner: record it with the app
and replay it.

The runner's trace says one thing more than the app's: the entry of each
subject a fast tracker runs on ends with that tracker's `confidence`
(`ac_eval::trace::confidence`), which `eval-score` counts. Readers that do
not know the field pass over it. A trace written by a build from before the
field has none, so the two differ by exactly those entries: take them out
(`sed -E 's/,"confidence":[0-9.eE+-]+//g'`) before comparing such traces
byte for byte.

A file source can play part of its file as a clip of its own: `start_s`
seconds in (default 0), for `duration_s` seconds (default: to the end).
The first frame at or after `start_s` comes first, with PTS 0, and the
audio starts with it, so a segment of a long recording is scored like a
short clip, against the labels of the whole file once the scoring scope
gives the same `start_s` (`ac_eval::Scope`), and a detection log recorded
on the segment replays on it. The cut is exact in MP4 and Matroska
files, and in a container without a seek index, such as an MPEG-TS
recording, when it has a keyframe at least every 15 s. A `start_s` below
0 or a `duration_s` not above 0 is a config error, as a bad `max_width`
is: no retry of the file would mend it, so the load and `--check` refuse
it rather than leave the source offline.

## Scoring a replay

Stage footage has no label file. `eval-score`, the runner's second binary,
scores a run from its trace and the detection log it recorded: each pass
is a *look*, taken as the truth of its frame, and the trace is counted
against it. What is counted is a *thing*: boxes of different prompts that
one look puts on the same place (IoU 0.5) are one thing found under
several prompts, and a subject of any prompt covers it. It prints a table,
writes the report with `--out` (never over a file that exists) and, with
`--baseline`, compares it with an earlier report:

```sh
cargo run -p eval-runner --bin eval-score -- --trace /tmp/replay.jsonl \
  --passes /tmp/passes.jsonl --out /tmp/report.json --baseline baseline.json
```

The fault counts decide the outcome:

| Fault | What it counts |
| --- | --- |
| `uncovered` | things with no tracking subject of any prompt on them (IoU 0.3; for narrow boxes such as microphones, near) |
| `doubled` | subjects too many: plainly on a thing (IoU 0.5) that another subject, of any prompt, already has |
| `on_nothing` | tracking subjects with nothing where they are at a look, nor at the look before; also as `on_nothing_episodes` and `on_nothing_longest` |
| `new_numbers` | subject ids beyond the first on a thing found at three or more looks running, once however many prompts box it |
| `wrong_jumps` | ticks on which a tracking subject's box moved by more than half its size (a narrow box counts as 0.02 of the frame wide) and landed on nothing |
| `lost`, `retired_late` | changes from tracking to lost; subject ids that went after the first minute |
| `unsure_on_a_thing` | ticks on which the fast tracker's confidence in a tracking subject was below 0.5 while a thing was on its box |

The rest is information, reported and compared and never failed for:
`created`, `retired`, `recovered`; `jumps`, and those that landed on a
thing, `corrections`; `tracked` and `unsure` (the ticks with a tracker
confidence, and those below 0.5); `chains`; and `without_own_prompt`
(things with no subject listed under the prompt that boxed them). A jump is
judged by the newest look before its tick and the first one on or after
it, a doubt by the nearer of the two, each at most 3 s away. `uncovered` is
not "not followed": it includes things that have no subject by design
(below the store's score floor, beyond its capacity), so the table shows
no share of it, and only its change on the same footage means anything.

The comparison says what was counted (`2 fault counts rose, 9 fell`) and
lists each count that differs. The exit status is 0 without a baseline or
when no fault count rose; 1 when one rose; 3 when the baseline is of other
input (`ticks`, `looks`, `looks_unplaced`, `things` or `boxes_ignored`
differs, or a source or prompt is in one report only); 2 when a file
cannot be used, with the file and the line in the message. A replay is
exact, so a fault count that is one higher fails and an input count that
is one off is other input, unless `--tolerance uncovered=2` (any count's
name) allows a difference that large; the first line then says how many
counts differ within their tolerance. Information counts, and fault
counts that fell, are listed and never fail. A report written before
things were counted (version 1) is refused: score that run again for a
new baseline. The three counts of certainty need `eval-runner`'s trace.
Against a baseline without them a run passes on the other counts, and the
comparison says that they were left out; a run without them against a
baseline that has them is other input (3), since one of the three is a
fault count the baseline was accepted with. Passes are matched to frames by
PTS: score a run against the log that same run wrote
(`--record-detections` works on a replay too). The counts take the
detector's word, so a thing it misses or makes up counts against the
build, a walk-on is uncovered until admitted, and people who stand in each
other's boxes break the chains `new_numbers` needs. What each count
assumes and where it misleads is in the docs of `ac_eval::consistency`.
