#!/bin/sh
# Nightly: the detector on the server's GPU, when the checkout has the `cuda`
# feature: ac-vision's tests on a cuda build, and 30 s headless with the
# real OWLv2 split export (~/repos/ac-ci/models) on the demo pattern, which
# must apply detector passes with no timeout. Skipped (pass) on a checkout
# without the feature, and while the card is in use by anything else.
set -u
out=${1:-/tmp}
grep -q '^cuda = ' crates/ac-vision/Cargo.toml || { echo "no cuda feature here; skipped"; exit 0; }
# Other work on the card comes first: with another compute process on it,
# or less than AC_GPU_MIN_FREE_MB (default 6000) of its memory free, the
# tier is skipped (pass) and says so. A card that cannot be asked counts as
# busy.
command -v nvidia-smi > /dev/null 2>&1 || { echo "no nvidia-smi here; skipped"; exit 0; }
# A desktop's own clients (a terminal, a browser's GPU process) are always
# listed with a hundred MiB or so each; only a process holding
# AC_GPU_BUSY_MB (default 1000) or more counts as other work.
busy=$(nvidia-smi --query-compute-apps=used_memory --format=csv,noheader,nounits 2> /dev/null \
  | awk -v min="${AC_GPU_BUSY_MB:-1000}" '$1 + 0 >= min { n++ } END { print n + 0 }')
free=$(nvidia-smi --query-gpu=memory.free --format=csv,noheader,nounits 2> /dev/null | head -n 1 | tr -dc '0-9')
if [ "$busy" -gt 0 ] || [ "${free:-0}" -lt "${AC_GPU_MIN_FREE_MB:-6000}" ]; then
  echo "the GPU is in use ($busy compute processes, ${free:-unknown} MiB free); skipped"
  exit 0
fi
N=$HOME/repos/ac-ci/models/gpu-venv/lib/python3.12/site-packages/nvidia
M=$HOME/repos/ac-ci/models/owlv2-split-onnx
export LD_LIBRARY_PATH=$N/cu13/lib:$N/cudnn/lib CARGO_TARGET_DIR=$HOME/repos/ac-ci/target-cuda
cargo +1.97.0 test --locked -p ac-vision --features cuda || exit 1
cargo +1.97.0 build --release --locked -p auto-camera --features cuda || exit 1
python3 - "$M" "$out" <<'PY'
import sys
m, out = sys.argv[1], sys.argv[2]
s = open("config/demo.toml").read()
i, j = s.index("[detector]"), s.index("[discovery]")
s = s[:i] + f'[detector]\nkind = "owl"\nmodel = "{m}/detector.onnx"\ntext_encoder = "{m}/text_encoder.onnx"\ntokenizer = "{m}/tokenizer.json"\n\n' + s[j:]
s = s.replace("rate_hz = 10.0", "rate_hz = 5.0")
open(f"{out}/gpu-studio.toml", "w").write(s)
PY
"$CARGO_TARGET_DIR/release/auto-camera" --config "$out/gpu-studio.toml" --headless --seconds 30 \
  --log-dir "$out/gpu-logs" > "$out/gpu-summary.json" || exit 1
python3 - "$out/gpu-summary.json" <<'PY'
import json, sys
s = json.load(open(sys.argv[1])); src = s["sources"][0]
print({k: src[k] for k in ("detector_ready_s", "discovery_requests", "discovery_applied", "discovery_timeouts", "discovery_last_ms", "discovery_last_error")})
assert s["ok"], s.get("error")
assert src["discovery_last_error"] is None, src["discovery_last_error"]
assert src["discovery_applied"] >= 0.8 * src["discovery_requests"] and src["discovery_timeouts"] == 0, src
PY
