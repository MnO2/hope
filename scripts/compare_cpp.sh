#!/bin/sh
# Runs the original C++ HOPE and this crate on the same key file with the same
# shuffle, the same samples and the same dictionary size target, one after the
# other on this machine, and prints the raw output of both.
#
# usage: scripts/compare_cpp.sh <keys-file> [sample-pct] [reps]
#
# With CPP_TIME_LIMIT=<seconds> in the environment, every scheme of the C++
# program runs as its own process under that time limit, and a scheme that
# does not finish is reported instead of blocking the run. (On some inputs the
# original's ALM dictionary construction takes extremely long.)
set -eu
cd "$(dirname "$0")/.."
if [ $# -lt 1 ]; then
  echo "usage: scripts/compare_cpp.sh <keys-file> [sample-pct] [reps]" >&2
  exit 2
fi
KEYS="$1"
PCT="${2:-10}"
REPS="${3:-7}"
[ -x target/cpp/hope_cpp_bench ] || scripts/build_cpp_bench.sh
cargo build --release --quiet --example bench

cpp() {
  target/cpp/hope_cpp_bench "$KEYS" --sample "$PCT" --reps "$REPS" --limit 65536 --tune "$@"
}

scheme_name() {
  case "$1" in
    1) echo "Single-Char" ;;
    2) echo "Double-Char" ;;
    3) echo "3-Grams" ;;
    4) echo "4-Grams" ;;
    5) echo "ALM" ;;
    6) echo "ALM-Improved" ;;
  esac
}

echo "### original C++ (efficient/HOPE)"
if [ -z "${CPP_TIME_LIMIT:-}" ]; then
  cpp
else
  header=1
  for scheme in 1 2 3 4 5 6; do
    # `alarm` survives `exec`, so the benchmark is killed when the limit expires.
    out=$(perl -e 'alarm shift; exec @ARGV' "$CPP_TIME_LIMIT" \
      target/cpp/hope_cpp_bench "$KEYS" --sample "$PCT" --reps "$REPS" --limit 65536 --tune \
      --scheme "$scheme" 2>/dev/null) || true
    if [ -z "$out" ]; then
      printf '%-13s did not finish within %s s\n' "$(scheme_name "$scheme")" "$CPP_TIME_LIMIT"
    elif [ "$header" = 1 ]; then
      printf '%s\n' "$out"
      header=0
    else
      printf '%s\n' "$out" | tail -n +3
    fi
  done
fi
echo "### this crate"
target/release/examples/bench "$KEYS" --sample "$PCT" --reps "$REPS"
