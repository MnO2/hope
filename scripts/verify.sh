#!/bin/sh
# End-to-end verification:
#   1. Rust unit, property and doc tests;
#   2. the Lean proofs are rebuilt from scratch; the run fails on a build
#      error, on any warning (an unproved `sorry` is one), when the axiom audit
#      does not cover exactly the theorems listed below, and on any axiom other
#      than Lean's three standard ones (propext, Quot.sound, Classical.choice);
#   3. dictionaries and encodings produced by the Rust library are replayed
#      through the verified Lean model (`check` + `encodeBytes` + `decode`);
#   4. the replay tool must give the expected verdict, for the expected reason,
#      on every hand-made input in lean/testdata.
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
if ! (cd lean && lake build --wfail) > "$LOG" 2>&1; then
  cat "$LOG"
  echo "lake build failed" >&2
  exit 1
fi
cat "$LOG"
# HopeSpec/Axioms.lean prints, for each main theorem, either
# `'thm' depends on axioms: [a, b, c]` (possibly wrapped) or
# `'thm' does not depend on any axioms`.
AUDIT=target/axiom-audit
tr '\n' ' ' < "$LOG" |
  grep -oE "'[^' ]+' (depends on axioms: \[[^]]*\]|does not depend on any axioms)" > "$AUDIT.txt" || true
# The theorems the documentation relies on. One that disappears from the audit
# must fail the run instead of just going unchecked.
sort > "$AUDIT.expected" <<EOF
Hope.lookup_spec
Hope.lookup_sym_prefix
Hope.encode_lt
Hope.encode_lt_iff
Hope.encode_lt_iff_builtin
Hope.encode_injective
Hope.encodeBytes_lt
Hope.encodeBytes_lt_iff
Hope.encodeBytes_lt_iff_builtin
Hope.encodeBytes_injective
Hope.decode_encode
Hope.decodeBytes_encodeBytes
EOF
sed "s/^'\([^']*\)'.*/\1/" "$AUDIT.txt" | sort > "$AUDIT.found"
if ! diff "$AUDIT.expected" "$AUDIT.found"; then
  echo "the axiom audit does not cover the expected theorems (< expected, > found)" >&2
  exit 1
fi
EXTRA=$(sed -n 's/.*\[\(.*\)\]/\1/p' "$AUDIT.txt" | tr ',' '\n' | tr -d ' ' |
  grep -v -x -e propext -e Quot.sound -e Classical.choice -e '' | sort -u || true)
if [ -n "$EXTRA" ]; then
  echo "theorems depend on unexpected axioms:" $EXTRA >&2
  exit 1
fi
echo "axiom-audited theorems: $(wc -l < "$AUDIT.found" | tr -d ' ') (standard axioms only)"

echo "== export from Rust, replay in Lean (limit $LIMIT)"
rm -rf "$OUT"
cargo run --release --quiet --example export_lean -- "$OUT" "$KEYS" "$LIMIT"
(cd lean && lake exe hope_check ../"$OUT"/*.txt)

echo "== verdicts of hope_check on lean/testdata"
CASES=0
# expect <exit status of hope_check> <file>; lean/Main.lean defines the statuses.
expect() {
  rc=0
  (cd lean && lake exe hope_check "testdata/$2") > target/hope-check.log 2>&1 || rc=$?
  if [ "$rc" -ne "$1" ]; then
    cat target/hope-check.log
    echo "hope_check $2: exit status $rc, expected $1" >&2
    exit 1
  fi
  echo "$2: exit status $rc, as expected"
  CASES=$((CASES + 1))
}
expect 0 sample_single.txt
expect 0 sample_gram.txt
# 10: the dictionary is rejected
expect 10 bad_codes_unsorted.txt
expect 10 bad_symbol_too_long.txt
expect 10 bad_zero_code.txt
# 11: a valid dictionary with a wrong encoding
expect 11 bad_encoding.txt
FILES=$(find lean/testdata -type f | wc -l | tr -d ' ')
if [ "$CASES" -ne "$FILES" ]; then
  echo "lean/testdata has $FILES files, but $CASES have an expected verdict here" >&2
  exit 1
fi
echo "== all checks passed"
