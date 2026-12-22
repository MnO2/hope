# hope_spec — Lean 4 model and proofs for HOPE

A model of the HOPE encoder and decoder, an executable dictionary checker, and
proofs that every dictionary the checker accepts gives a total, strictly
order-preserving, injective and decodable encoding.

Plain Lean 4 (the toolchain is pinned in `lean-toolchain`): no Mathlib and no
other dependencies. Everything lives in the namespace `Hope`.

| File | Contents |
| --- | --- |
| `HopeSpec/Order.lean` | lexicographic order `LexLt`/`LexLe` on lists (a proper prefix is smaller), and the bridge to the builtin `<` |
| `HopeSpec/Bits.lean` | relations on code words `SLt`, `Lt1`; `pad8`, `toBytes`, `fromBytes` |
| `HopeSpec/Dict.lean` | `Entry`, `lookup`, `encode`, `encodeBytes`, `decode`, `decodeBytes`, and the executable checker `check` |
| `HopeSpec/Theorems.lean` | correctness theorems for every dictionary accepted by `check` |
| `HopeSpec/Axioms.lean` | `#print axioms` audit of the main theorems |
| `Main.lean` | `hope_check`: replays exports of the Rust library through the verified model |

## What is proved

For every dictionary `d` with `check d = true` and all byte strings `x`, `y`:

* `lookup_spec` — `lookup` returns the entry with the greatest boundary `≤ x`.
* `lookup_sym_prefix` — the symbol of that entry is a nonempty prefix of `x`
  (completeness: every step consumes at least one byte; `encode` is total by construction).
* `encode_lt_iff`, `encodeBytes_lt_iff` — `enc x < enc y ↔ x < y`, on bits and on
  zero-padded bytes; the `…_builtin` variants state it with Lean's own `<` on lists.
* `encode_injective`, `encodeBytes_injective`.
* `decode_encode`, `decodeBytes_encodeBytes` — decoding inverts encoding, whatever the zero padding.

Axioms used: `propext`, `Quot.sound` and `Classical.choice` only. There is no `sorry`.

The proofs are about this model. The Rust library is connected to it by
`Dictionary::validate`, which mirrors `check`, and by replaying Rust's output
through the model (below); the Rust source itself is not verified.

## What `check` requires

* the first boundary is `[0]`;
* each entry: `1 ≤ symLen ≤ lo.length`, and the code contains a `1` bit;
* adjacent entries `e`, `e'`: `e.lo < e'.lo`; `e.code` and `e'.code` first differ at a
  position with `0` in `e.code` and `1` in `e'.code`; `e'.lo ≤ prefixSucc (symbol e)`
  (vacuous if `prefixSucc` is `none`, i.e. the symbol is all `0xFF`);
* the last entry: `prefixSucc symbol = none`.

## Running

Install Lean with [elan](https://github.com/leanprover/elan), then, in this directory:

```bash
lake build
```

```bash
lake exe hope_check testdata/sample_single.txt testdata/sample_gram.txt
```

`hope_check FILE...` runs `check` on the dictionary of each file, recomputes
`encodeBytes` for every key and compares it with the exported bytes, and checks
the `decodeBytes` round trip on the first 50 keys. It prints one line per file.
The exit status tells the reasons for a failure apart (with several files, it
is the one of the first file that failed):

| Status | Meaning |
| ---: | --- |
| 0 | every dictionary is accepted and every encoding matches |
| 10 | `check` rejected a dictionary |
| 11 | an encoding differs, or a round trip fails |
| 12 | a file is missing or malformed, so nothing was checked |

The `testdata/bad_*.txt` files are negative examples; `scripts/verify.sh` lists
the status each of them must give.

From the repository root, `scripts/verify.sh` rebuilds the proofs from scratch,
fails on any warning (such as a `sorry`), on a main theorem missing from the
axiom audit and on any non-standard axiom, exports dictionaries and encodings
from the Rust library and replays them with `hope_check`.

Export format (text):

```text
hope-export v1
scheme <name>
entries <n>
<lo_hex> <sym_len> <code as 0/1 string>     (n lines)
keys <m>
<key_hex or -> <enc_hex or ->               (m lines; "-" is the empty string)
```
