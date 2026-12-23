#!/bin/sh
# Checks the command line of the C++ benchmark driver: wrong arguments must be
# refused, not ignored, and it must sample as many keys as examples/bench.rs.
# Builds both programs first (see scripts/build_cpp_bench.sh). Not part of CI,
# which does not fetch the original C++ HOPE.
#
# usage: scripts/check_cpp_bench.sh
set -eu
cd "$(dirname "$0")/.."
scripts/build_cpp_bench.sh
cargo build --release --quiet --example bench
CPP=target/cpp/hope_cpp_bench
RUST="${CARGO_TARGET_DIR:-target}/release/examples/bench"
TMP=$(mktemp -d)
trap 'rm -rf "$TMP"' EXIT
KEYS="$TMP/keys.txt"
seq -f 'com.example/item%.0f' 1000 1999 > "$KEYS"
: > "$TMP/empty.txt"

# refuse <exit status> <message> <arguments...>
refuse() {
  want=$1
  message=$2
  shift 2
  rc=0
  "$CPP" "$@" > "$TMP/out" 2> "$TMP/err" || rc=$?
  if [ "$rc" -ne "$want" ] || [ -s "$TMP/out" ] || ! grep -qF -e "$message" "$TMP/err"; then
    echo "hope_cpp_bench $*: exit status $rc, expected $want and '$message'" >&2
    cat "$TMP/out" "$TMP/err" >&2
    exit 1
  fi
}
refuse 2 "no keys file given"
refuse 2 "unknown option --size" "$KEYS" --size 3
refuse 2 "unknown option extra" "$KEYS" extra
refuse 2 "--limit needs a value" "$KEYS" --reps 3 --limit
refuse 2 "bad value 'many' for --limit" "$KEYS" --limit many
refuse 2 "bad value '3x' for --reps" "$KEYS" --reps 3x
refuse 2 "bad value '0' for --reps" "$KEYS" --reps 0
refuse 2 "bad value '1.5' for --scheme" "$KEYS" --scheme 1.5
refuse 2 "bad value '7' for --scheme" "$KEYS" --scheme 7
refuse 2 "bad value '0' for --sample" "$KEYS" --sample 0
refuse 2 "bad value '-5' for --sample" "$KEYS" --sample -5
refuse 2 "bad value 'nan' for --sample" "$KEYS" --sample nan
refuse 2 "bad value 'inf' for --min-secs" "$KEYS" --min-secs inf
refuse 1 "no keys" "$TMP/empty.txt"
refuse 1 "no keys" "$TMP/missing.txt"

# The first line of both programs says how many keys were sampled.
for pct in 1 3 10 40 70 100; do
  "$CPP" "$KEYS" --sample "$pct" --scheme 1 --reps 1 --min-secs 0 > "$TMP/out"
  head -1 "$TMP/out" > "$TMP/cpp"
  "$RUST" "$KEYS" --sample "$pct" --scheme single --reps 1 --min-secs 0 > "$TMP/out"
  head -1 "$TMP/out" > "$TMP/rust"
  if ! grep -qF "from $((pct * 10)) sampled keys" "$TMP/cpp" || ! cmp -s "$TMP/cpp" "$TMP/rust"; then
    echo "--sample $pct: the programs disagree" >&2
    cat "$TMP/cpp" "$TMP/rust" >&2
    exit 1
  fi
done
echo "hope_cpp_bench: command line checks passed"
