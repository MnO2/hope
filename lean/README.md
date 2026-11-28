# hope_spec — Lean 4 model and proofs for HOPE

Core Lean 4.36 only (no Mathlib, no dependencies).

| File | Contents |
| --- | --- |
| `HopeSpec/Order.lean` | lexicographic order `LexLt`/`LexLe` on lists (proper prefix is smaller), bridge to builtin `<` |
| `HopeSpec/Bits.lean` | code-word relations `SLt`, `Lt1`; `pad8`, `toBytes`, `fromBytes` |
| `HopeSpec/Dict.lean` | `Entry`, `lookup`, `encode`, `encodeBytes`, `decode`, `decodeBytes`, and the executable checker `check` |
| `HopeSpec/Theorems.lean` | correctness theorems for every dictionary accepted by `check` |
| `HopeSpec/Axioms.lean` | `#print axioms` audit of the main theorems |
| `Main.lean` | `hope_check`: replays Rust exports through the verified model |

## What is proved

For every dictionary `d` with `check d = true` and all byte strings `x`, `y`:

* `lookup_spec` — `lookup` returns the entry with the greatest boundary `≤ x`.
* `lookup_sym_prefix` — that entry's symbol is a nonempty prefix of `x`
  (completeness: every step consumes at least one byte; `encode` is total by construction).
* `encode_lt_iff`, `encodeBytes_lt_iff` — `enc x < enc y ↔ x < y`, on bits and on
  zero-padded bytes; `…_builtin` variants state it with Lean's own `<` on lists.
* `encode_injective`, `encodeBytes_injective`.
* `decode_encode`, `decodeBytes_encodeBytes` — decoding inverts encoding, with any zero padding.

Axioms used: `propext`, `Quot.sound`, `Classical.choice` only. No `sorry`.

## What `check` requires

* first boundary is `[0]`;
* each entry: `1 ≤ symLen ≤ lo.length`, code contains a `1` bit;
* adjacent entries `e`, `e'`: `e.lo < e'.lo`; `e.code` and `e'.code` first differ at a
  position with `0` in `e.code` and `1` in `e'.code`; `e'.lo ≤ prefixSucc (symbol e)`
  (vacuous if `prefixSucc` is `none`, i.e. the symbol is all `0xFF`);
* last entry: `prefixSucc symbol = none`.

## Running

```bash
lake build
```

```bash
lake exe hope_check testdata/sample_single.txt testdata/sample_gram.txt
```

`hope_check FILE...` prints one line per file and exits 1 if any dictionary is rejected,
any encoding differs from the exported bytes, or a decode round trip fails.
The `testdata/bad_*.txt` files are negative examples that must fail.

Export format (text):

```
hope-export v1
scheme <name>
entries <n>
<lo_hex> <sym_len> <code as 0/1 string>     (n lines)
keys <m>
<key_hex or -> <enc_hex or ->               (m lines; "-" is the empty string)
```
