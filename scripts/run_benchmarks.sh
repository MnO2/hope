#!/bin/sh
# Runs the whole comparison against the original C++ HOPE and stores the raw
# output of both programs, one file per dataset, together with a description
# of the machine and the toolchains.
#
# usage: scripts/run_benchmarks.sh [out-dir]
#
# The default output directory is benchmarks/results/<date>-<arch>. Builds the
# C++ driver and the key files first if they are missing. Takes about 15
# minutes, most of it the original's dictionary construction. Timings are only
# meaningful on an otherwise idle machine.
# scripts/bench_report.py turns the output into the tables of
# benchmarks/README.md.
#
# Environment: REPS (minimum number of timed passes per scheme, default 7; both
# programs also measure for at least two seconds), CPP_TIME_LIMIT (seconds
# allowed per C++ scheme on the binary keys, default 120).
set -eu
cd "$(dirname "$0")/.."
OUT="${1:-benchmarks/results/$(date +%Y-%m-%d)-$(uname -m)}"
REPS="${REPS:-7}"
H="${HOPE_CPP_DIR:-target/third_party/HOPE}"

scripts/build_cpp_bench.sh
[ -f data/email.txt ] && [ -f data/binary_nul.txt ] && [ -f data/paper/wikis.txt ] || scripts/prepare_data.sh
cargo build --release --quiet --example bench
mkdir -p "$OUT"

cpu() {
  sysctl -n machdep.cpu.brand_string 2>/dev/null ||
    sed -n 's/^model name[^:]*: *//p' /proc/cpuinfo 2>/dev/null | head -1
}
{
  echo "date:           $(date -u +%Y-%m-%d)"
  echo "cpu:            $(cpu)"
  echo "os:             $(uname -srm)"
  echo "rustc:          $(rustc --version)"
  echo "c++:            $(${CXX:-c++} --version | head -1)"
  echo "this crate:     $(git describe --always --dirty 2>/dev/null || echo unknown)"
  echo "original HOPE:  $(git -C "$H" rev-parse HEAD)"
  echo "timing:         fastest pass of >= $REPS passes and >= 2 s per scheme"
} > "$OUT/environment.txt"
cat "$OUT/environment.txt"

run() { # <name> <keys-file> <sample-pct>
  echo "== $1"
  scripts/compare_cpp.sh "$2" "$3" "$REPS" > "$OUT/$1.txt"
}
run email data/email.txt 10
run url data/url.txt 10
run paths data/paths.txt 10
run paper_wikis data/paper/wikis.txt 20
run paper_urls data/paper/urls.txt 20

# The original's ALM construction does not finish in reasonable time on these
# keys, so every C++ scheme gets its own process and a time limit.
echo "== binary_nul"
CPP_TIME_LIMIT="${CPP_TIME_LIMIT:-120}" scripts/compare_cpp.sh data/binary_nul.txt 10 "$REPS" \
  > "$OUT/binary_nul.txt"

echo "results written to $OUT"
