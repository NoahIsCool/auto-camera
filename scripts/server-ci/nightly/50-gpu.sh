#!/bin/sh
# Nightly: the detector on the server's GPU, when the checkout has the `cuda`
# feature: ac-vision's tests on a cuda build, and 30 s headless with the
# real OWLv2 split export (~/repos/ac-ci/models) on the demo pattern, which
# must apply detector passes with no timeout. Skipped (pass) on a checkout
# without the feature.
set -u
out=${1:-/tmp}
grep -q '^cuda = ' crates/ac-vision/Cargo.toml || { echo "no cuda feature here; skipped"; exit 0; }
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
