#!/bin/sh
# Nightly: line and region coverage of the workspace tests (with ffmpeg),
# per file, kept as text and lcov beside the night's log. Informational:
# fails only when the instrumented tests cannot run.
set -u
out=${1:-/tmp}
export CARGO_TARGET_DIR=$HOME/repos/ac-ci/target-cov AC_REQUIRE_FFMPEG=1
cargo +1.97.0 llvm-cov --locked --workspace --no-fail-fast --lcov --output-path "$out/coverage.lcov"
status=$?
cargo +1.97.0 llvm-cov report --summary-only > "$out/coverage.txt" 2>&1
tail -1 "$out/coverage.txt"
exit $status
