#!/bin/sh
# Nightly: cargo-mutants over one pure crate a night, in turn. A mutant
# that survives is behaviour no test pins down; the list is kept beside the
# night's log (mutants.out/). Informational: the tier fails only when the
# run itself breaks, so surviving mutants show as a count, not a red night.
set -u
out=${1:-/tmp}
set -- ac-core ac-framing ac-switcher ac-director ac-compositor ac-audio ac-media
n=$#
i=$(( $(date +%j | sed 's/^0*//') % n + 1 ))
crate=$(eval echo \${$i})
echo "crate: $crate"
# No CARGO_TARGET_DIR: cargo-mutants gives each of its jobs a copy of the
# tree with a target folder of its own. With one folder for all of them a
# job tests the binary another job built ("0s build" in its log), and the
# list of missed mutants is wrong and differs from run to run.
unset CARGO_TARGET_DIR
cargo +1.97.0 mutants --package "$crate" --output "$out" --timeout-multiplier 3 --jobs 2 --no-shuffle
r=$?
# 0: all caught; 2: some missed; 3: some timed out. Others are failures.
for f in caught missed timeout unviable; do
  printf '%s=%s ' "$f" "$(wc -l < "$out/mutants.out/$f.txt" 2>/dev/null || echo ?)"
done; echo
case $r in 0|2|3) exit 0 ;; *) exit $r ;; esac
