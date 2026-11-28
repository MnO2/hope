#!/bin/sh
# End-to-end verification:
#   1. Rust unit, property and doc tests;
#   2. the Lean proofs are rebuilt from scratch; the run fails on a build
#      error, on any `sorry`, and on any axiom other than Lean's three standard
#      ones (propext, Quot.sound, Classical.choice);
#   3. dictionaries and encodings produced by the Rust library are replayed
#      through the verified Lean model (`check` + `encodeBytes` + `decode`);
#   4. the replay tool must reject the hand-made invalid inputs in
#      lean/testdata.
#
# usage: scripts/verify.sh [keys-file] [dict-size-limit]
#
# The keys file (newline-separated keys) supplies the dictionary samples and
# part of the test keys of step 3. Needs cargo and lake (Lean 4) on the PATH.
set -eu
cd "$(dirname "$0")/.."
KEYS="${1:-/usr/share/dict/words}"
LIMIT="${2:-65536}"
OUT=target/lean-export
LOG=target/lake-build.log
if [ ! -f "$KEYS" ]; then
  echo "keys file $KEYS not found; pass a file of newline-separated keys" >&2
  exit 2
fi

echo "== cargo test"
cargo test --release --quiet

echo "== lake build (clean)"
rm -rf lean/.lake/build
mkdir -p target
if ! (cd lean && lake build) > "$LOG" 2>&1; then
  cat "$LOG"
  echo "lake build failed" >&2
  exit 1
fi
cat "$LOG"
# A proof with a hole compiles with a warning and shows up as `sorryAx` in the
# axiom audit printed by HopeSpec/Axioms.lean; either one fails verification.
if grep -q "declaration uses 'sorry'\|sorryAx" "$LOG"; then
  echo "the Lean development contains an unproved statement" >&2
  exit 1
fi
AUDITED=$(grep -c "depends on axioms" "$LOG" || true)
if [ "$AUDITED" -eq 0 ]; then
  echo "the build log contains no axiom audit" >&2
  exit 1
fi
# The audit prints `'thm' depends on axioms: [a, b, c]`, possibly wrapped.
EXTRA=$(tr '\n' ' ' < "$LOG" | grep -o 'depends on axioms: \[[^]]*\]' |
  sed 's/.*\[//; s/\]//' | tr ',' '\n' | tr -d ' ' |
  grep -v -x -e propext -e Quot.sound -e Classical.choice -e '' | sort -u || true)
if [ -n "$EXTRA" ]; then
  echo "theorems depend on unexpected axioms:" $EXTRA >&2
  exit 1
fi
echo "axiom-audited theorems: $AUDITED (standard axioms only)"

echo "== export from Rust, replay in Lean (limit $LIMIT)"
rm -rf "$OUT"
cargo run --release --quiet --example export_lean -- "$OUT" "$KEYS" "$LIMIT"
(cd lean && lake exe hope_check ../"$OUT"/*.txt)

echo "== hope_check must reject the negative examples"
for f in lean/testdata/bad_*.txt; do
  if (cd lean && lake exe hope_check "testdata/$(basename "$f")") > /dev/null 2>&1; then
    echo "hope_check accepted $f" >&2
    exit 1
  fi
  echo "rejected $(basename "$f")"
done
echo "== all checks passed"
