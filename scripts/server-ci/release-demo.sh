#!/bin/sh
# The release job of ci.yml: an optimized build and 3 s of the headless demo
# recorded to MP4, which must finish ok with frames and an H.264 track.
set -eu
cargo +1.97.0 build --release --locked -p auto-camera
tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
status=0
timeout 300 "$CARGO_TARGET_DIR/release/auto-camera" --demo --headless --seconds 3 --record "$tmp/demo.mp4" > "$tmp/summary.json" || status=$?
python3 -B -c '
import json, sys
s = json.load(open(sys.argv[1])); o = s.get("output") or {}
print(json.dumps({k: s.get(k) for k in ("ok", "error", "ticks", "program", "timing")})); print(json.dumps(o))
assert s.get("ok"), s.get("error")
assert o.get("state") == "finished" and o.get("frames_written", 0) > 0, o
' "$tmp/summary.json"
test "$status" -eq 0
test "$(ffprobe -v error -select_streams v:0 -show_entries stream=codec_name -of csv=p=0 "$tmp/demo.mp4")" = h264
