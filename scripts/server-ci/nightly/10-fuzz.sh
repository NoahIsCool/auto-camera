#!/bin/sh
# Nightly: every fuzz target for AC_FUZZ_SECONDS (default 600) each, two at
# a time, corpora kept in ~/repos/ac-ci/fuzz-corpus between nights and read
# together with the seeds fuzz/seeds.py makes from the checkout. A crash
# leaves its input under <out>/fuzz-<target>/ and fails the tier.
# Run from the checkout under test (ac-ci.py runs it in work/).
set -u
out=${1:-/tmp}
secs=${AC_FUZZ_SECONDS:-600}
corpus=$HOME/repos/ac-ci/fuzz-corpus
export CARGO_TARGET_DIR=$HOME/repos/ac-ci/target-fuzz
cd fuzz || { echo "no fuzz/ in this checkout"; exit 0; }
cargo +nightly fuzz build || exit 1
# The seeds are an extra: a night without them still fuzzes from the corpus.
[ -f seeds.py ] && { python3 -B seeds.py --run || echo "no seeds from a run"; }
status=0
run() {
  t=$1
  mkdir -p "$corpus/$t" "corpus/$t" "$out/fuzz-$t"
  cargo +nightly fuzz run "$t" "$corpus/$t" "corpus/$t" -- -max_total_time="$secs" -rss_limit_mb=2048 \
    -timeout=10 -artifact_prefix="$out/fuzz-$t/" -print_final_stats=1 > "$out/fuzz-$t.log" 2>&1
  r=$?
  echo "$t: exit $r, $(ls "$corpus/$t" | wc -l) inputs, $(tail -1 "$out/fuzz-$t.log")"
  return $r
}
set -- $(cargo +nightly fuzz list)
while [ $# -gt 0 ]; do
  a=$1; shift; b=${1:-}; [ -n "$b" ] && shift
  run "$a" & pa=$!
  pb=
  [ -n "$b" ] && { run "$b" & pb=$!; }
  wait $pa || status=1
  [ -n "$pb" ] && { wait $pb || status=1; }
done
exit $status
