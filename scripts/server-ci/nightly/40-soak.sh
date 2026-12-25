#!/bin/sh
# Nightly: the two-hour soak (soak.py) of the release build.
set -u
out=${1:-/tmp}
export CARGO_TARGET_DIR=$HOME/repos/ac-ci/target
cargo +1.97.0 build --release --locked -p auto-camera || exit 1
# The app as a unit of its own at normal priority (soak.py's docs).
export AC_SOAK_UNIT=1
exec python3 -B "$(dirname "$0")/soak.py" "$out" "$CARGO_TARGET_DIR/release/auto-camera"
