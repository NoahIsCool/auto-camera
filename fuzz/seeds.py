#!/usr/bin/env python3
"""Seeds for the fuzz targets, made from what the repository already has.

A fuzzer that starts from a file that parses reaches the code behind the
parser (validation, the scorer's counting) at once, instead of after nights
of guessing key names. This writes fuzz/corpus/<target>/seed-* from the
example studios, the evaluation's fixtures and the recorded ffmpeg logs.
With --run it also steps the eval-runner through half a simulated second of
the demo studio and adds the trace, the detection log and the report that
come of it, which the scorer's targets need. The corpus folder is ignored
by git, so run this after a fresh clone and when the examples change.

    python3 -B fuzz/seeds.py [--run]

Standard library only.
"""

from __future__ import annotations

import json
import re
import subprocess
import sys
import tempfile
from pathlib import Path

try:
    import tomllib
except ModuleNotFoundError:  # Python 3.10: no JSON twins of the TOML seeds
    tomllib = None

ROOT = Path(__file__).resolve().parent.parent
CORPUS = ROOT / "fuzz" / "corpus"

#: A show file as the module docs of crates/ac-engine/src/show.rs give it.
SHOW = """show = 1
studio = "/studios/sunday.toml"

[[queries]]
name = "Pastor"
prompt = "speaker upper body"
presets = ["medium", "medium_close"]

[director]
mode = "auto"
"""


#: An input of the ffmpeg_lines target in which the tee's reason quotes the
#: stream's address, which that target takes from the input's first line: a
#: start behind the stream key's filter.
TEE_QUOTES_ADDRESS = """rtmp://user:secret@live.example:1935/app/Key123?token=abcdefgh12345678
[tee @ 0x563da17d1080] [error] Slave muxer #0 failed: rtmp://user:secret@live.example:1935/app/Key123?token=abcdefgh12345678: Key123 was refused, continuing with 1/2 slaves.
"""


def seed(target: str, name: str, data: bytes) -> None:
    """Write one seed of `target`."""
    folder = CORPUS / target
    folder.mkdir(parents=True, exist_ok=True)
    (folder / f"seed-{name}").write_bytes(data)


def picked(text: str) -> list[tuple[str, bytes]]:
    """TOML `text` as inputs of a target whose first byte picks the format
    (even: TOML, odd: JSON): the text itself and, where Python can read
    TOML, the same document as JSON."""
    out = [("toml", b"\x00" + text.encode())]
    if tomllib is not None:
        out.append(("json", b"\x01" + json.dumps(tomllib.loads(text)).encode()))
    return out


def from_files() -> None:
    """The seeds that need nothing but the checkout."""
    for path in sorted((ROOT / "config").glob("*.toml")):
        text = path.read_text()
        for kind, data in picked(text):
            seed("studio_config", f"{path.stem}.{kind}", data)
        for i, prompt in enumerate(re.findall(r'^prompt = "(.*)"$', text, re.M)):
            seed("prompt", f"{path.stem}-{i}", prompt.encode())
    for kind, data in picked(SHOW):
        seed("show", f"docs.{kind}", data)
    fixtures = ROOT / "crates" / "ac-eval" / "tests" / "fixtures"
    labels = sorted(fixtures.glob("*.labels.json"))
    for path in labels:
        seed("eval_files", path.name, path.read_bytes())
    for path in sorted(fixtures.glob("*.gt.txt")):
        for clip in labels:
            seed("eval_files", f"{clip.stem}-{path.name}", clip.read_bytes() + b"\x00" + path.read_bytes())
    thresholds = ROOT / "crates" / "ac-eval" / "src" / "thresholds" / "default.toml"
    seed("eval_files", thresholds.name, thresholds.read_bytes())
    for path in sorted((ROOT / "crates" / "ac-output" / "tests" / "fixtures" / "stderr").glob("*.log")):
        seed("ffmpeg_lines", path.name, path.read_bytes())
    seed("ffmpeg_lines", "tee-quotes-address.log", TEE_QUOTES_ADDRESS.encode())


def from_a_run() -> None:
    """A real trace, detection log and report: half a simulated second of
    the eval-runner on the demo studio, scored. Short, because a fuzzer
    works best from small inputs."""
    with tempfile.TemporaryDirectory(prefix="ac-fuzz-seeds-") as tmp:
        trace, passes, report = (Path(tmp) / n for n in ("trace.jsonl", "passes.jsonl", "report.json"))
        cargo = ["cargo", "run", "--locked", "--quiet", "-p", "eval-runner"]
        subprocess.run(
            [*cargo, "--", "--config", "config/demo.toml", "--seconds", "0.5", "--trace", str(trace),
             "--record-detections", str(passes)],
            cwd=ROOT, check=True, stdout=subprocess.DEVNULL,
        )
        subprocess.run(
            [*cargo, "--bin", "eval-score", "--", "--trace", str(trace), "--passes", str(passes),
             "--out", str(report)],
            cwd=ROOT, check=True, stdout=subprocess.DEVNULL,
        )
        seed("detection_log", "trace.jsonl", trace.read_bytes())
        seed("detection_log", "passes.jsonl", passes.read_bytes())
        seed("score", "run", trace.read_bytes() + b"\x00" + passes.read_bytes())
        seed("eval_files", "consistency.json", report.read_bytes())


def main(argv: list[str]) -> int:
    """Write the seeds; `--run` adds the ones that need a build."""
    if any(arg != "--run" for arg in argv[1:]):
        print(__doc__)
        return 2
    from_files()
    if "--run" in argv[1:]:
        from_a_run()
    for folder in sorted(CORPUS.iterdir()):
        print(f"{folder.name}: {len(list(folder.glob('seed-*')))} seeds")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
