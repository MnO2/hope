# Benchmarks: this crate and the original C++ HOPE

This directory compares the Rust crate with the C++ implementation released
with the paper ([efficient/HOPE](https://github.com/efficient/HOPE), commit
`aa9a71f`). Both programs run on the same machine, one after the other, on
identical inputs.

The raw output of both programs is in [`results/`](results). The tables below
are generated from those files by
[`scripts/bench_report.py`](../scripts/bench_report.py); the only derived value
in them is the speed-up.

## Summary

On the five text datasets (Apple M4 Pro, one thread; the sixth dataset,
`binary_nul`, is a stress test for the order checks):

- **Trie-based schemes** (3-Grams, 4-Grams, ALM, ALM-Improved): this crate
  encodes 2.0× to 2.9× faster than the original in every case.
- **Array-based schemes** (Single-Char, Double-Char): 1.1× to 2.1× faster on
  four datasets. On the fifth, the small `paper_wikis`, Single-Char is a tie
  and the original's Double-Char is faster (0.43 against 0.54 ns/char).
- **Compression.** Single-Char is identical to three decimals on all five
  datasets: two independent implementations of the optimal order-preserving
  code agree. For the other schemes this crate compresses as well or better:
  by 0.3% to 9% for Double-Char and the n-gram schemes, and by 17% to 174% for
  the ALM schemes.
- **Dictionary construction** takes at most 0.4 s here and 0.4 s to 19 s in
  the original (except Single-Char, which is instant in both).
- **Decoding**, where the original's decoder reproduces the keys (Single-Char
  and Double-Char): 21 to 40 ns/char against 2.0 to 4.1 ns/char.
- **Order.** On keys that contain `0x00` the original produces encodings that
  are equal or out of order; this crate never does (see
  [Order checks](#order-checks)).

These are measurements on one machine and mostly small or synthetic data; the
[caveats](#caveats) apply.

## Method

- **Same keys, same order.** Both programs read the same file of
  newline-separated keys, skip empty lines, and shuffle the keys with the same
  Fisher–Yates shuffle (xorshift64 with the same seed). The keys are encoded in
  that order; sorted input would flatter the caches and the branch predictor.
- **Same samples.** The dictionary is built from every k-th key of the shuffled
  list: 10% of the keys, or 20% for the two small files.
- **Same size target: 65,536 dictionary entries.** This crate takes the limit
  directly (65,535 for ALM, so that its fixed-length codes are 16 bits). The
  n-gram selectors of the original take an input size that is not the
  resulting number of entries, so the driver searches for the input that comes
  closest to 65,536 entries without exceeding it. The ALM selectors of the
  original search their own frequency threshold until the dictionary is within
  2% of the target; the driver sets the upper end of that search with
  `--alm-w`, 2²⁰ by default. Single-Char has 256 entries in both; Double-Char has
  65,536 entries in the original and 65,792 intervals here (see
  [Order checks](#order-checks)).
- **Timing.** As in the paper's own microbenchmark, all keys are encoded into
  one reused buffer and the elapsed time is divided by the number of source
  bytes (ns/char). The result is the fastest pass over the keys, out of at
  least 7 passes and at least 2 seconds of measurement (3 passes and 1 second
  for decoding); the paper reports a single pass. The build time is a single
  measurement and covers symbol selection, code assignment and construction
  of the lookup structures.
- **Compression rate (CPR)** is source bytes ÷ encoded bytes, where the
  encoding of every key is padded to whole bytes.
- **Decoding** is timed only where it reproduces the keys. For the original
  that is Single-Char and Double-Char: its tests cover exactly these two, and
  its source describes the decoder as experimental. The other schemes are
  shown as `n/a`.
- **Order checks.** After building a dictionary, both drivers encode all
  distinct keys in sorted order and count the adjacent pairs whose padded
  encodings are not strictly increasing; and for the first 20,000 sorted keys
  `k` they compare the encodings of `k` and `k + "\0"`. The comparison is on
  the padded bytes, as in the original's `example.cpp`.
- **Memory** is what each implementation reports about itself. The two
  definitions differ (this crate reports the tables the encoder touches), so
  the column is given for orientation and not compared.

The C++ driver is [`cpp/hope_cpp_bench.cpp`](cpp/hope_cpp_bench.cpp), the Rust
one [`examples/bench.rs`](../examples/bench.rs).

### How the original is built

No file of the original repository is modified. It is compiled with
`-O3 -std=c++14 -DNDEBUG`, and on AArch64 with `-mcpu=native` in place of its
x86-only `-march=native -mavx`. The header `<emmintrin.h>`, which the original
includes although it mentions SSE intrinsics only in comments, is satisfied by
an empty file ([`cpp/shim/emmintrin.h`](cpp/shim/emmintrin.h)). `-DNDEBUG` is
not among the original's release flags; adding it can only help the C++ side.

## Environment

```text
date:           2026-11-28
cpu:            Apple M4 Pro
os:             Darwin 27.0.0 arm64
rustc:          rustc 1.97.0 (2d8144b78 2026-07-07)
c++:            Apple clang version 17.0.0 (clang-1700.6.3.2)
this crate:     6951431
original HOPE:  aa9a71f848675d23b0d1fb6b0044890157d8a691
timing:         fastest pass of >= 7 passes and >= 2 s per scheme
```

### Measurement conditions

The published run was made on 2026-11-28 with `scripts/run_benchmarks.sh` at
the commit named above, on a personal machine in normal use (desktop
applications open, no other compute jobs), not on an isolated benchmark host.
What is known about how stable the timings are:

- **Run to run, large files.** An earlier run of 2026-11-27 is kept in
  [`results/2026-11-27-apple-m4-pro`](results/2026-11-27-apple-m4-pro). On the
  three large datasets the two runs agree within 5% in every cell except three
  of the original on `url`, which were 6% to 13% faster in the later run.
- **Run to run, small files.** On `paper_wikis` and `paper_urls` the later run
  is up to 24% faster, for both programs, and the speed-ups on these two files
  differ by up to 0.4 between the runs; their second digit should not be
  relied on. The earlier run timed exactly 7 passes instead of at least two
  seconds, but that is not the cause: 7 passes give the same times today
  (checked on `paper_wikis` for the two array-based schemes). The cause, some
  difference in the state of the machine, was not identified.
- **Other load.** In between, a run was attempted while unrelated compute jobs
  were running on the machine; it was discarded. On `paths` the original's
  Single-Char and Double-Char times were 50% to 80% higher than in the
  published run, and all other times, including all of this crate's, 10% to
  25% higher. Load does not affect the two programs equally, so the comparison
  is only meaningful on an idle machine.

The columns that are not timings (entries, memory, compression rate, order
checks) are deterministic and identical in all runs. `binary_nul.txt` of the
earlier directory was produced while other jobs were running; only its
deterministic columns should be used.

## Datasets

| Name | Keys | Bytes per key | Sample | Contents |
|---|---:|---:|---:|---|
| `email` | 500,000 | 26.4 | 10% | synthetic host-reversed e-mail addresses such as `com.gmail@john.smith42`, made from a word list by [`examples/gen_data.rs`](../examples/gen_data.rs) |
| `url` | 500,000 | 49.5 | 10% | synthetic URLs such as `http://www.host.com/section/page.html`, same generator |
| `paths` | 144,029 | 129.5 | 10% | paths of the files under `/usr/share`, `/System/Library/Frameworks` and `/System/Library/PrivateFrameworks` of the benchmark machine (macOS) |
| `paper_wikis` | 14,000 | 20.4 | 20% | Wikipedia titles: `datasets/wikis.txt` of the original repository |
| `paper_urls` | 5,000 | 111.8 | 20% | URLs: `datasets/urls.txt` of the original repository |
| `binary_nul` | 30,000 | 6.5 | 10% | random binary keys of 1 to 8 bytes over ten byte values, with `0x00` drawn 12 times out of 21 ([`scripts/gen_binary_keys.py`](../scripts/gen_binary_keys.py)) |

## Results

All tables of all datasets, generated from the raw files, are in
[`results/2026-11-28-apple-m4-pro/REPORT.md`](results/2026-11-28-apple-m4-pro/REPORT.md).
The two tables below summarise them. On `binary_nul` the original's encodings
do not preserve order (see [Order checks](#order-checks)), so its compression
rate there is not that of a working encoder, and two of its dictionaries
could not be built (`–`).

**Encoding speed-up** of this crate over the original (C++ ns/char ÷ Rust
ns/char; above 1 means this crate is faster):

| Scheme | `email` | `url` | `paths` | `paper_wikis` | `paper_urls` | `binary_nul` |
|---|---:|---:|---:|---:|---:|---:|
| Single-Char | 1.3× | 2.1× | 1.5× | 1.0× | 1.4× | 1.0× |
| Double-Char | 1.1× | 1.8× | 1.5× | 0.8× | 1.1× | 0.9× |
| 3-Grams | 2.2× | 2.9× | 2.7× | 2.3× | 2.5× | 2.9× |
| 4-Grams | 2.0× | 2.1× | 2.1× | 2.3× | 2.1× | 2.2× |
| ALM | 2.7× | 2.3× | 2.9× | 2.9× | 2.5× | – |
| ALM-Improved | 2.3× | 2.0× | 2.6× | 2.9× | 2.4× | – |

**Compression rate**, original → this crate:

| Scheme | `email` | `url` | `paths` | `paper_wikis` | `paper_urls` | `binary_nul` |
|---|---:|---:|---:|---:|---:|---:|
| Single-Char | 1.627 → 1.627 | 1.661 → 1.661 | 1.598 → 1.598 | 1.463 → 1.463 | 1.404 → 1.404 | 2.355 → 2.081 |
| Double-Char | 1.828 → 1.872 | 1.929 → 1.963 | 1.914 → 1.956 | 1.456 → 1.588 | 1.479 → 1.581 | 1.766 → 2.179 |
| 3-Grams | 2.085 → 2.132 | 2.267 → 2.305 | 2.492 → 2.520 | 1.577 → 1.661 | 1.600 → 1.695 | 1.868 → 2.097 |
| 4-Grams | 2.278 → 2.285 | 2.549 → 2.557 | 3.068 → 3.086 | 1.542 → 1.685 | 1.583 → 1.602 | 1.993 → 2.095 |
| ALM | 2.081 → 2.683 | 2.461 → 3.041 | 2.377 → 5.364 | 1.497 → 1.744 | 1.446 → 1.903 | – → 1.665 |
| ALM-Improved | 2.406 → 2.934 | 2.933 → 3.473 | 2.627 → 7.196 | 1.510 → 1.835 | 1.472 → 2.103 | – → 1.969 |

**All columns for `email`** ("C++" is the original, "Rust" this crate):

| Scheme | Entries C++ | Entries Rust | Encode ns/char C++ | Encode ns/char Rust | Speed-up | CPR C++ | CPR Rust | Build ms C++ | Build ms Rust | Decode ns/char C++ | Decode ns/char Rust | Memory C++ | Memory Rust |
|---|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|---:|
| Single-Char | 256 | 256 | 1.35 | 1.02 | 1.3× | 1.627 | 1.627 | 1 | 1 | 26.37 | 4.09 | 4KB | 2KB |
| Double-Char | 65536 | 65792 | 0.85 | 0.77 | 1.1× | 1.828 | 1.872 | 3232 | 4 | 29.42 | 2.23 | 1058KB | 514KB |
| 3-Grams | 18532 | 19819 | 9.10 | 4.10 | 2.2× | 2.085 | 2.132 | 538 | 35 | n/a | 2.38 | 203KB | 549KB |
| 4-Grams | 65490 | 65536 | 11.03 | 5.52 | 2.0× | 2.278 | 2.285 | 6319 | 135 | n/a | 3.32 | 875KB | 1612KB |
| ALM | 65868 | 65535 | 22.19 | 8.21 | 2.7× | 2.081 | 2.683 | 11107 | 266 | n/a | 1.02 | 8197KB | 4547KB |
| ALM-Improved | 64477 | 65535 | 17.47 | 7.70 | 2.3× | 2.406 | 2.934 | 9318 | 256 | n/a | 1.71 | 7331KB | 4547KB |

## Order checks

Counts of key pairs whose padded encodings are **not** strictly increasing.
The first test covers every pair of adjacent distinct keys in sorted order;
the second covers the first 20,000 sorted keys of a dataset (all 14,000 and
5,000 keys of the two small files). Rows with nothing to report are omitted.

| Dataset | Scheme | C++: adjacent sorted keys not strictly increasing | C++: `k`, `k+NUL` not strictly increasing (identical) | Rust: both checks |
|---|---|---:|---:|---:|
| `email` | Double-Char | 0 | 9994 (9994) | 0 / 0 |
| `url` | Double-Char | 0 | 10000 (10000) | 0 / 0 |
| `paths` | Double-Char | 0 | 10262 (10262) | 0 / 0 |
| `paper_wikis` | Double-Char | 0 | 6884 (6884) | 0 / 0 |
| `paper_urls` | Double-Char | 0 | 2556 (2556) | 0 / 0 |
| `binary_nul` | Single-Char | 5233 | 17431 (17431) | 0 / 0 |
| `binary_nul` | Double-Char | 4675 | 14237 (14237) | 0 / 0 |
| `binary_nul` | 3-Grams | 3084 | 12313 (12313) | 0 / 0 |
| `binary_nul` | 4-Grams | 5001 | 13793 (13793) | 0 / 0 |
| `binary_nul` | ALM | did not finish | did not finish | 0 / 0 |
| `binary_nul` | ALM-Improved | did not finish | did not finish | 0 / 0 |

The other 25 dataset/scheme combinations have no violation in either implementation.

Two separate things go wrong in the original when keys can contain `0x00`.

1. **The all-zero code.** In a complete prefix code the first code word
   consists only of zeros, and the original gives it to the smallest symbol. A
   key, and the same key followed by more of that symbol, then differ only in
   trailing zero bits, which the zero padding hides. With `0x00` as the most
   frequent byte (`binary_nul`), thousands of adjacent keys come out equal or
   in the wrong order, in all four schemes that could be built.
2. **The lone last byte in Double-Char.** The original indexes its table with
   `256·c1 + c2` and takes `c2 = 0` when the key ends after `c1`. A key of odd
   length and the same key followed by `0x00` therefore use the same entries
   and get identical encodings, whatever the codes are. This shows on every
   dataset: on the five text datasets the count in the table is exactly the
   number of odd-length keys among the keys tested.

Keys that never contain `0x00`, such as the text keys of the paper, are not
affected by either: for them `k + "\0"` is a probe of the code, not a pair of
keys that can occur.

This crate reserves the all-zero code (a zero-weight sentinel leaf takes it)
and gives the lone byte its own interval, which is why its Double-Char
dictionary has 256 × 257 = 65,792 intervals. Reserving the code has a price:
on `binary_nul`, where the cheapest code would have gone to the most frequent
byte, this crate's Single-Char compression rate is 2.081 against the
original's 2.355.

On `binary_nul` the original's ALM and ALM-Improved dictionaries were not
built within the limit of 120 seconds per scheme. The same happened within 45
seconds with the original's own default values of `--alm-w` (10,000 and
20,000). The cause was not investigated.

## Caveats

- **One machine, one architecture.** Everything was measured on AArch64. The
  original was written for x86-64; the results there may differ.
- **Small or synthetic data.** The paper's full Email, Wiki and URL datasets
  are not in its repository; only the samples used here are. The `email` and
  `url` files are synthetic stand-ins, so compression rates are not comparable
  with the numbers in the paper.
- **Different selection algorithms.** The two implementations choose n-gram
  and ALM symbols differently, so they do not build the same dictionaries, and
  the entry counts match only approximately. The cause of the large gap in ALM
  compression was not investigated.
- **Not compared:** the paper's pair and batch encoding of sorted keys (not
  implemented here), and the integration into search trees.

## Reproducing

```bash
scripts/run_benchmarks.sh
```

clones the original at the pinned commit into `target/third_party/HOPE`, builds
the driver, builds the key files into `data/`, runs everything and writes the
raw output to `benchmarks/results/<date>-<arch>/`. It takes about 15 minutes,
and the timings are only meaningful on an otherwise idle machine.

The key files are rebuilt by [`scripts/prepare_data.sh`](../scripts/prepare_data.sh).
`paper_wikis`, `paper_urls` and `binary_nul` are identical on every machine.
`email` and `url` are generated from the system word list
(`/usr/share/dict/words`; the published run used the one of macOS), so on a
system with a different list they have the same shape but are not the same
keys. `paths` lists files of the local machine and always differs.

```bash
python3 scripts/bench_report.py benchmarks/results/<date>-<arch>
```

prints the tables. To compare the two implementations on a single file:

```bash
scripts/compare_cpp.sh <keys-file> [sample-percent] [timed-passes]
```

To measure only this crate on your own keys, no C++ needed:

```bash
cargo run --release --example bench -- <keys-file> --sample 10
```
