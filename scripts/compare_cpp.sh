#!/bin/sh
# Runs the original C++ HOPE and this crate on the same key file with the same
# shuffle, the same samples and the same dictionary size target, one after the
# other on this machine.
#
# usage: scripts/compare_cpp.sh <keys-file> [sample-pct] [reps]
set -eu
cd "$(dirname "$0")/.."
KEYS="$1"
PCT="${2:-10}"
REPS="${3:-7}"
[ -x target/cpp/hope_cpp_bench ] || scripts/build_cpp_bench.sh
cargo build --release --quiet --example bench
echo "### original C++ (efficient/HOPE)"
target/cpp/hope_cpp_bench "$KEYS" --sample "$PCT" --reps "$REPS" --limit 65536 --tune
echo "### this crate"
target/release/examples/bench "$KEYS" --sample "$PCT" --reps "$REPS"
