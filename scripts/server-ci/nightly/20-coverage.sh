#!/bin/sh
# Nightly: line and region coverage of the workspace tests (with ffmpeg),
# per file, kept as text and lcov beside the night's log.
#
# The tier measures; it does not test. Instrumented binaries run several
# times slower, so the real-time tests (the engine's alignment and
# loudness, the stream's reconnection) fail under it on a busy machine
# though the same commit passes the test gate: on the first night eight
# test targets did, and the report (96.7 % of lines) was complete all the
# same. So tests that fail here are counted and named, and the tier fails
# only when no report could be made.
set -u
out=${1:-/tmp}
export CARGO_TARGET_DIR=$HOME/repos/ac-ci/target-cov AC_REQUIRE_FFMPEG=1
cargo +1.97.0 llvm-cov --locked --workspace --no-fail-fast --lcov --output-path "$out/coverage.lcov" \
  > "$out/coverage-tests.log" 2>&1
echo "instrumented tests: exit $?, $(grep -c '^    `-p ' "$out/coverage-tests.log") targets with failures"
grep '^    `-p ' "$out/coverage-tests.log"
cargo +1.97.0 llvm-cov report --summary-only > "$out/coverage.txt" 2>&1 || exit 1
total=$(grep '^TOTAL' "$out/coverage.txt") || exit 1
echo "$total"
