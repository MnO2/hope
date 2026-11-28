#!/bin/sh
# End-to-end verification:
#   1. Rust unit, property and doc tests;
#   2. the Lean proofs are rebuilt from scratch (any `sorry` or error fails the build);
#   3. dictionaries and encodings produced by the Rust library are replayed
#      through the verified Lean model (`check` + `encodeBytes` + `decode`).
#
# usage: scripts/verify.sh [keys-file] [dict-size-limit]
set -eu
cd "$(dirname "$0")/.."
KEYS="${1:-/usr/share/dict/words}"
LIMIT="${2:-65536}"
OUT=target/lean-export

echo "== cargo test"
cargo test --release --quiet

echo "== lake build (clean)"
rm -rf lean/.lake/build
LOG=target/lake-build.log
mkdir -p target
(cd lean && lake build) | tee "$LOG"
# A proof with a hole compiles with a warning and shows up as `sorryAx` in the
# axiom audit printed by HopeSpec/Axioms.lean; either one fails verification.
if grep -q "declaration uses 'sorry'\|sorryAx" "$LOG"; then
  echo "the Lean development contains an unproved statement" >&2
  exit 1
fi
grep -c "depends on axioms" "$LOG" | sed 's/^/axiom-audited theorems: /'

echo "== export from Rust, replay in Lean (limit $LIMIT)"
rm -rf "$OUT"
cargo run --release --quiet --example export_lean -- "$OUT" "$KEYS" "$LIMIT"
(cd lean && lake exe hope_check ../"$OUT"/*.txt)
echo "== all checks passed"
