# hope-encoder

[![CI](https://github.com/MnO2/hope/actions/workflows/ci.yml/badge.svg)](https://github.com/MnO2/hope/actions/workflows/ci.yml)
[![crates.io](https://img.shields.io/crates/v/hope-encoder.svg)](https://crates.io/crates/hope-encoder)
[![docs.rs](https://docs.rs/hope-encoder/badge.svg)](https://docs.rs/hope-encoder)

Order-preserving compression for string keys, written in Rust, with correctness
proofs machine-checked in Lean 4.

[繁體中文說明](README.zh-TW.md)

HOPE (High-speed Order-Preserving Encoder; Zhang et al., SIGMOD 2020) shortens
arbitrary byte strings with a small dictionary in such a way that the
compressed keys sort exactly like the original ones:

```text
a < b   if and only if   encode(a) < encode(b)        (plain memcmp order on both sides)
```

An ordered index (a B+tree, trie, ART, skip list or LSM memtable) can therefore
store and compare the compressed keys directly, and a point or range query only
has to encode its bounds.

This repository contains

- a **Rust library** with no dependencies that implements all six schemes of
  the paper;
- a **Lean 4 model** of the encoder, with proofs that encoding is total,
  strictly order-preserving, injective and decodable for every dictionary that
  passes a checker. The Rust library runs the same check on every dictionary it
  builds or loads;
- a **benchmark harness** that runs this crate and the paper's original C++
  implementation on identical inputs.

It is an independent implementation and shares no code with the original.

## Quick start

The crate is published as [`hope-encoder`](https://crates.io/crates/hope-encoder)
(the name `hope` was already taken on crates.io):

```toml
[dependencies]
hope-encoder = "0.2"
```

```rust
use hope_encoder::{Hope, Scheme};

// 1. Build a dictionary from a sample of the keys. The sample only affects
//    the compression rate, never correctness.
let samples = ["com.example/index", "com.example/about", "org.sample/home"];
let hope = Hope::builder(Scheme::ThreeGrams).build(&samples).unwrap();

// 2. Encode. Every byte string can be encoded, and order is preserved.
let a = hope.encode(b"com.example/about");
let b = hope.encode(b"com.example/index");
assert!(a < b);

// 3. Hot path: reuse a buffer, no allocation. Returns the exact length in bits.
let mut buf = Vec::new();
let bits = hope.encode_into(b"com.example/zzz", &mut buf);
assert_eq!(buf.len(), bits.div_ceil(8));

// 4. Decode, and save or load the dictionary (it is checked on load).
assert_eq!(hope.decode(&a).unwrap(), b"com.example/about");
let restored = Hope::from_bytes(&hope.to_bytes()).unwrap();
assert_eq!(restored.encode(b"x"), hope.encode(b"x"));
```

[`examples/btree_index.rs`](examples/btree_index.rs) stores encoded keys in a
`BTreeMap` and runs point and range queries on them:

```bash
cargo run --release --example btree_index
```

API documentation is on [docs.rs](https://docs.rs/hope-encoder). Changes between
releases, including the format of saved dictionaries, are listed in
[CHANGELOG.md](CHANGELOG.md).

## The six schemes

All possible keys are laid out on a line in sorted order and the line is cut
into intervals. Every interval has a *symbol* (a non-empty prefix shared by all
keys inside it) and a *code*. To encode a key, find the interval it falls in,
emit the code, drop the symbol from the front of the key, and repeat. The
schemes differ in how the line is cut and how codes are assigned.

| `Scheme` | Intervals | Codes | Lookup | Notes |
|---|---|---|---|---|
| `SingleChar` | 256, one per byte | Hu-Tucker | array | 2 KB encoder, fastest to build |
| `DoubleChar` | 65,792, one per byte pair | Hu-Tucker | array | fastest encoder |
| `ThreeGrams` | frequent 3-grams + gap intervals | Hu-Tucker | bitmap trie | middle ground |
| `FourGrams` | frequent 4-grams + gap intervals | Hu-Tucker | bitmap trie | |
| `Alm` | frequent variable-length substrings + gaps | fixed length | bitmap trie | |
| `AlmImproved` | frequent variable-length substrings + gaps | Hu-Tucker | bitmap trie | best compression |

`HopeBuilder::dict_size_limit(n)` sets the dictionary size of the last four
schemes (default: 65,536 intervals). Which scheme is best depends on the keys;
measure on your own data:

```bash
cargo run --release --example bench -- <file with one key per line> --sample 10
```

## Correctness: what is proved and what is tested

HOPE is correct because of two properties of the dictionary. It is **complete**:
every input falls into some interval, and every step consumes at least one
byte. And it is **order-preserving**: the codes of the intervals increase and
none is a prefix of another. This project establishes them in three layers.

### 1. Machine-checked proofs

[`lean/`](lean) is plain Lean 4: no Mathlib, no `sorry`, and no axioms beyond
Lean's three standard ones.

[`lean/HopeSpec/Dict.lean`](lean/HopeSpec/Dict.lean) defines dictionaries,
`lookup`, `encode`, `decode` and an executable checker `check`.
[`lean/HopeSpec/Theorems.lean`](lean/HopeSpec/Theorems.lean) proves, for every
dictionary `d` with `check d = true` and all byte strings `x` and `y`:

| Theorem | Statement |
|---|---|
| `lookup_spec` | `lookup` returns the interval with the greatest boundary `≤ x` |
| `lookup_sym_prefix` | the symbol of that interval is a non-empty prefix of `x` (completeness: every step consumes at least one byte) |
| `encodeBytes_lt_iff` | `encodeBytes d x < encodeBytes d y ↔ x < y`, about the **zero-padded bytes** the library returns |
| `encodeBytes_injective` | different keys never encode to the same bytes |
| `decodeBytes_encodeBytes` | `decodeBytes d (encodeBytes d x) = x` |
| `…_builtin` | the order theorems restated with Lean's own `<` on lists, which rules out a mistake in the project's definition of the order |

The same results hold for the unpadded bit strings (`encode_lt_iff`,
`encode_injective`, `decode_encode`). Building the Lean project prints the
axioms every main theorem depends on: `propext`, `Quot.sound` and
`Classical.choice` only. See [`lean/README.md`](lean/README.md).

### 2. A certificate check in Rust

`Dictionary::validate()` is the Rust counterpart of `check` and tests the same
conditions. A `Hope` can only be made from a dictionary that passed it, whether
the dictionary was just built or loaded with `from_bytes`. The heuristic parts
(sampling, symbol selection, Hu-Tucker) can therefore have bugs without ever
producing a wrong encoding: the build fails instead.

### 3. Tests

The theorems are about the Lean model, not about the Rust source. The Rust
fast paths (trie lookup, bit packing, `unsafe` writes) and `validate()` itself
are tied to the model by tests:

- [`scripts/verify.sh`](scripts/verify.sh) exports the six dictionaries built
  by Rust, with 12,000 keys and their encodings, and replays them in the
  **verified Lean model**: every dictionary must pass `check`, every encoding
  must be reproduced byte for byte by `encodeBytes`, and a sample of the keys
  must survive `decodeBytes`.
- [`tests/properties.rs`](tests/properties.rs) compares the fast encoder bit
  for bit with a reference encoder (`Dictionary::encode_reference`, a direct
  transcription of the Lean model), checks that sorted keys encode to strictly
  increasing bytes, and checks round trips. On valid, damaged and random
  encodings it compares the decoder with a reference decoder, including what
  is rejected and at which bit. The inputs include keys made of
  `0x00` and `0xFF`, keys one step to either side of an interval boundary,
  keys that are prefixes of each other, binary samples, empty samples, keys of
  several kilobytes and corrupted serialized dictionaries.
- The Garsia–Wachs code construction is compared with an O(n³) dynamic program
  for the optimal alphabetic tree on 4,000 random weight vectors.
- Miri runs the `unsafe` code without finding undefined behaviour
  (`cargo +nightly miri test --test miri_smoke`). Lengths that overflow a
  32-bit `usize` are tested the same way on a 32-bit target.

```bash
scripts/verify.sh
```

runs the Rust tests, rebuilds the Lean proofs from scratch and performs the
replay. It needs `cargo` and `lake` (Lean 4, installed with
[elan](https://github.com/leanprover/elan)) and a file of keys, by default
`/usr/share/dict/words`.

### One deliberate difference from the paper

After zero-padding to whole bytes, `encode("a")` and `encode("a\0")` can become
the same bytes if the code of `"\0"` is all zeros, and more generally the order
of keys that differ in trailing zero bytes can be lost. In this implementation
**every code contains at least one 1 bit**: the Hu-Tucker tree gets a
zero-weight sentinel leaf on its far left, which takes the all-zero code, and
the fixed-length codes are numbered from 1. `check` and `validate()` enforce
it, the byte-level theorems depend on it, and it lets the decoder find the end
of a key without a separate length.

The original implementation does not reserve the all-zero code. On keys that
contain `0x00` it produces encodings that are equal or out of order;
[`benchmarks/README.md`](benchmarks/README.md#order-checks) has the
measurements. On keys without `0x00`, such as the text keys used in the paper,
the problem cannot occur.

## Performance

Measured on an Apple M4 Pro with one thread. The dictionary is built from a 10%
sample of the keys; then all keys are encoded in random order into a reused
buffer. CPR, the compression rate, is source bytes ÷ encoded bytes.

**This crate** on 500,000 synthetic e-mail keys of 26.4 bytes on average:

| Scheme | Intervals | Encoder memory | CPR | Encode ns/char | Encode MB/s | Decode ns/char | Build |
|---|---:|---:|---:|---:|---:|---:|---:|
| Single-Char | 256 | 2 KB | 1.63 | 1.02 | 982 | 4.1 | 1 ms |
| Double-Char | 65,792 | 514 KB | 1.87 | 0.77 | 1,298 | 2.2 | 4 ms |
| 3-Grams | 19,819 | 549 KB | 2.13 | 4.10 | 244 | 2.4 | 35 ms |
| 4-Grams | 65,536 | 1.6 MB | 2.29 | 5.52 | 181 | 3.3 | 135 ms |
| ALM | 65,535 | 4.4 MB | 2.68 | 8.21 | 122 | 1.0 | 266 ms |
| ALM-Improved | 65,535 | 4.4 MB | 2.93 | 7.70 | 130 | 1.7 | 256 ms |

**Against the original C++ implementation**, on the same machine with the same
keys, the same samples and the same dictionary size target:

| Scheme | Encode ns/char, original | Encode ns/char, this crate | Speed-up | CPR, original | CPR, this crate | Build, original | Build, this crate |
|---|---:|---:|---:|---:|---:|---:|---:|
| Single-Char | 1.35 | 1.02 | 1.3× | 1.627 | 1.627 | 1 ms | 1 ms |
| Double-Char | 0.85 | 0.77 | 1.1× | 1.828 | 1.872 | 3.2 s | 4 ms |
| 3-Grams | 9.10 | 4.10 | 2.2× | 2.085 | 2.132 | 538 ms | 35 ms |
| 4-Grams | 11.03 | 5.52 | 2.0× | 2.278 | 2.285 | 6.3 s | 135 ms |
| ALM | 22.19 | 8.21 | 2.7× | 2.081 | 2.683 | 11.1 s | 266 ms |
| ALM-Improved | 17.47 | 7.70 | 2.3× | 2.406 | 2.934 | 9.3 s | 256 ms |

Over the five text datasets that were measured:

- the trie-based schemes (3-Grams, 4-Grams, ALM, ALM-Improved) encode 2.0× to
  2.9× faster than the original;
- the array-based schemes (Single-Char, Double-Char) are 1.1× to 2.1× faster
  on four datasets; on the fifth, a 0.3 MB sample of Wikipedia titles,
  Single-Char is a tie and the original's Double-Char is faster (0.43 against
  0.54 ns/char);
- Single-Char compresses identically to three decimals everywhere; the other
  schemes compress as well or better, by up to 9% for Double-Char and the
  n-gram schemes and by 17% to 174% for the ALM schemes (the two
  implementations select ALM symbols differently; the cause of the gap was
  not investigated);
- dictionaries build in at most 0.4 s, against 0.4 s to 19 s.

[`benchmarks/README.md`](benchmarks/README.md) has the method, all datasets,
the raw output, the conditions of the measurement and its caveats. The most
important ones: everything was measured on a single AArch64 machine, the
datasets are synthetic or small, and nothing was measured on x86-64. Measure
on your own keys before choosing a scheme.

How to read the numbers:

- Single-Char and Double-Char take 0.5 to 1.0 ns per key byte; their loop is a
  table lookup feeding a single 64-bit accumulator.
- The four trie-based schemes are limited by a chain of dependent loads: where
  the next lookup starts depends on the length of the symbol found by the
  current one.
- Decoding takes 0.5 to 5 ns per byte of the original key.

### What makes it fast

- **One `u64` per dictionary entry.** The code (left-aligned), its length and
  the symbol length are packed together, so one load gives everything a step
  needs.
- **Branch-free bit writer.** The code is merged into a 64-bit accumulator and
  every symbol does exactly one unaligned 8-byte store; no branch depends on
  the data.
- **Lookup trie.** The first two bytes index a table of 65,536 entries. Below
  it, a node is 64 bytes (one cache line) with a 256-bit bitmap; `popcount`
  gives the rank of the child, and the children of a node are stored next to
  each other. Common prefixes are path-compressed. The last level of an n-gram
  dictionary is a "dense" node that answers directly from the rank. Every way
  of leaving the trie has a precomputed answer, so the search never backtracks.
- **Symbol lengths in their own `u8` array.** The position of the next lookup
  depends only on this small table, not on the wider entry load.
- **Hu-Tucker codes by Garsia–Wachs.** It yields an optimal alphabetic tree of
  the same cost, in O(n·√W) worst-case time for integer weights of total W;
  weights are normalised to a total of about 2²⁴. If the tree is deeper than 32
  the weights are flattened and it is rebuilt.
- **Decoding.** The codes are prefix-free and increasing, so the next code in
  the stream is the largest left-aligned code that is `≤` the next 32 bits.
  Short codes are resolved by a table on the leading bits, the rest by a narrow
  binary search.

## Limitations

- **The proofs are about the Lean model and its checker, not about the Rust
  source.** That the Rust fast paths and `validate()` agree with the model
  rests on tests and on the replay through Lean. Verifying the Rust source
  itself would take a tool such as Aeneas and a substantial rewrite; this was
  not attempted.
- **Optimality of the codes is not proved.** It does not need to be for
  correctness, since it only affects the compression rate. The optimality of
  the Garsia–Wachs implementation is supported by tests only.
- **`decode` checks only that its input is a sequence of valid codes**, not
  that it is the sequence the encoder would have produced.
  `decode(encode(k)) == k` always holds, but arbitrary bytes may decode to some
  string without an error.
- **The dictionary is static.** It is built once from samples. If the key
  distribution drifts, the encoding stays correct but compresses less; adapting
  means building a new dictionary and re-encoding the keys.
- **ALM symbol selection is the classic rule**: the repeated substrings with
  the largest `length × frequency`, counted by suffix sorting over at most
  4 MiB of sample text by default. Two refinements were tried (re-selecting by
  actual parse usage, and keeping only left-maximal repeats); both made
  compression worse on some datasets and were dropped. `Alm` and `AlmImproved`
  therefore differ only in their codes.
- **The n-gram schemes go one step beyond the paper.** If the budget is not
  used up after every sampled n-gram is in the dictionary, shorter grams (n−1
  down to 2 bytes) split the gap intervals.
- The paper's pair and batch encoding of sorted keys is not implemented.
- Representation limits: a boundary is at most 255 bytes, a code at most 32
  bits, a dictionary at most 2²⁴ intervals. On 32-bit targets, encoding a key
  of 512 MiB or more panics.
- **Dictionaries saved by 0.2.0 cannot be read by 0.1.0.** Those saved by 0.1.0
  still load, but they have no checksum, so damage to them can go unnoticed.
- The n-gram encoders use more memory than the original's (64-byte trie nodes
  trade space for touching one cache line per level).
- Speed has only been measured on Apple Silicon. CI runs the tests on x86-64
  Linux and on AArch64 macOS.

## Repository layout

```text
src/
  lib.rs         public API: Scheme, HopeBuilder, Hope
  dict.rs        Dictionary, validate() (the twin of the Lean checker),
                 reference encoder, serialization
  code.rs        Code, Hu-Tucker codes (Garsia–Wachs), fixed-length codes
  layout.rs      cutting the key space: boundaries, symbol lengths
  select.rs      symbol selection and access statistics for every scheme
  trie.rs        predecessor search over the boundaries
  encode.rs      bit writer and the encoder's hot loops
  decode.rs      decoding tables
tests/           property tests, Miri smoke test
examples/        btree_index (usage), bench, gen_data, export_lean
lean/            Lean 4 model, proofs and the hope_check replay tool
benchmarks/      driver for the original C++ HOPE, raw results, write-up
scripts/         verify.sh and the benchmark scripts
```

## Development

```bash
cargo test --release
```

```bash
cargo clippy --all-targets -- -D warnings
```

```bash
scripts/verify.sh
```

```bash
cargo +nightly miri test --test miri_smoke
```

```bash
cargo +nightly miri test --target i686-unknown-linux-gnu --test miri_smoke huge
```

The minimum supported Rust version is 1.74.

## References

- H. Zhang, X. Liu, D. G. Andersen, M. Kaminsky, K. Keeton, A. Pavlo.
  *Order-Preserving Key Compression for In-Memory Search Trees.* SIGMOD 2020.
  Original implementation: <https://github.com/efficient/HOPE>.
- A. M. Garsia, M. L. Wachs. *A New Algorithm for Minimum Cost Binary Trees.*
  SIAM Journal on Computing, 1977.
- T. C. Hu, A. C. Tucker. *Optimal Computer Search Trees and Variable-Length
  Alphabetical Codes.* SIAM Journal on Applied Mathematics, 1971.
- G. Antoshenkov. *Dictionary-Based Order-Preserving String Compression.*
  The VLDB Journal, 1997.

## License

Licensed under either of

- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE))
- MIT license ([LICENSE-MIT](LICENSE-MIT))

at your option. Unless you explicitly state otherwise, any contribution
intentionally submitted for inclusion in this work, as defined in the
Apache-2.0 license, shall be dual licensed as above, without any additional
terms or conditions.
