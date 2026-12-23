# Changelog

## 0.2.0

The API is the same as in 0.1.0; code that compiles with 0.1.0 needs no change.
What differs is the format of saved dictionaries.

### Upgrading

- **0.1.0 cannot read dictionaries saved by this release.** It reports
  "unsupported format version". Where both releases read the same files,
  upgrade every reader before the first writer.
- Dictionaries saved by 0.1.0 load as before and produce the same encodings.
  They have no checksum; to add one, load them and save them again.
- Keep using the saved dictionary for data that is already encoded. A dictionary
  built again from the same keys is the same as with 0.1.0, with two exceptions:
  `Alm` and `AlmImproved` may choose other symbols once the sample text reaches
  `alm_stat_bytes` (4 MiB by default), and `Alm` has one interval less if
  `dict_size_limit` was set to a power of two and reached. Encodings made with
  different dictionaries cannot be compared with each other.

### Changed

- `to_bytes` writes format version 2, which is version 1 followed by a CRC-32.
  The format is described at `Dictionary::to_bytes`.
- `from_bytes` rejects files whose reserved bytes are not zero.
- `encode` and `encode_into` document when they panic. This takes a key of
  512 MiB or more on a 32-bit target.

### Fixed

- **Out-of-bounds write on 32-bit targets.** For a key of about 1 GiB or more,
  the size of the output buffer wrapped around, and `encode` and `encode_into`
  wrote past its end. They now panic. 64-bit targets were not affected.
- On 32-bit targets, `decode` gave wrong results for encodings of 512 MiB or
  more, and `max_encoded_len` could wrap around. The latter now returns
  `usize::MAX` if the size does not fit.
- A damaged file could load as a different, valid dictionary, which then decoded
  existing data to the wrong keys. The checksum detects this.
- `Dictionary::from_intervals`, `from_bytes` and `validate` accepted
  dictionaries with more than `MAX_DICT_SIZE` (2²⁴) intervals. Only the builder
  enforced the limit.
- `HopeBuilder::alm_stat_bytes` could be exceeded, by far if some keys were very
  long, which made the build slow. It is now an upper bound.
- `Alm` with a `dict_size_limit` of 2ᵏ could end up with 2ᵏ intervals, which made
  every code a bit longer and the encoded keys larger than with a limit of
  2ᵏ − 1 (by 9% on one of the benchmark datasets at 65,536). The builder now
  stops one interval short; the default already did.
- `memory_usage` and `encoder_memory_usage` left out spare capacity that the
  encoder kept: an ALM dictionary could hold 31% more than `memory_usage`
  reported. The spare capacity is now released.
- The `bench` example panicked on `--limit 256` with the ALM schemes. It ignored
  a trailing option without a value, unknown scheme names and values out of
  range, and `--sample` only came near the percentage asked for unless that
  divided 100. The C++ benchmark driver had the same problems with its arguments
  and crashed on a file without keys.

### Proofs and checks

- The Lean replay tool `hope_check` exits with 10 for a rejected dictionary, 11
  for a wrong encoding and 12 for an unreadable file. The Lean model and the
  theorems are unchanged.
- Miri also runs the length calculations on a 32-bit target.

## 0.1.0

First release: the six HOPE schemes, the Lean 4 model and proofs, and the
benchmark comparison with the original C++ implementation.
