//! End-to-end properties of every scheme, on adversarial and realistic keys:
//!
//! * the fast encoder agrees bit-for-bit with the reference encoder;
//! * encoding is strictly order-preserving on the padded bytes;
//! * decoding inverts encoding;
//! * the decoder accepts and rejects the same inputs as a reference decoder;
//! * built dictionaries pass validation and survive serialization.

use std::collections::HashMap;

use hope_encoder::{
    BuildError, Code, DictError, Dictionary, Hope, Scheme, MAX_CODE_LEN, MAX_DICT_SIZE,
};

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

const WORDS: &[&str] = &[
    "the", "there", "then", "thin", "ing", "ion", "tion", "http://", "https://", "www.", ".com",
    ".org", ".net", "/index", ".html", "user", "admin", "mail", "@", "gmail", "yahoo", "example",
    "com.", "org.", "wiki", "pedia", "a", "an", "and", "of", "in", "to", "data", "base", "key",
    "value", "store", "tree", "trie", "hash", "sort", "0", "1", "2", "2020", "2026", "_", "-", "/",
    ".", "?id=", "Alice", "Bob", "Carol", "Zürich", "東京", "naïve",
];

/// Keys that look like the data a dictionary is trained on.
fn wordy_keys(rng: &mut Rng, n: usize) -> Vec<Vec<u8>> {
    (0..n)
        .map(|_| {
            let parts = 1 + rng.below(6);
            let mut k = Vec::new();
            for _ in 0..parts {
                k.extend_from_slice(WORDS[rng.below(WORDS.len())].as_bytes());
            }
            k
        })
        .collect()
}

/// Keys designed to hit interval edges: tiny alphabets full of 0x00 and 0xFF,
/// boundary strings with one byte nudged, prefixes of each other.
fn nasty_keys(rng: &mut Rng, hope: &Hope, n: usize) -> Vec<Vec<u8>> {
    let dict = hope.dictionary();
    let alphabets: [&[u8]; 4] = [&[0], &[0, 1], &[0, 255], &[254, 255, 0, 97]];
    let mut keys: Vec<Vec<u8>> = vec![
        vec![],
        vec![0],
        vec![255],
        vec![0, 0],
        vec![255, 255, 255, 255, 255],
    ];
    for _ in 0..n {
        match rng.below(4) {
            0 => {
                let a = alphabets[rng.below(alphabets.len())];
                let len = rng.below(12);
                keys.push((0..len).map(|_| a[rng.below(a.len())]).collect());
            }
            1 => {
                let len = rng.below(20);
                keys.push((0..len).map(|_| rng.next() as u8).collect());
            }
            2 => {
                // A boundary, possibly truncated, extended or nudged.
                let mut k = dict.boundary(rng.below(dict.len())).to_vec();
                match rng.below(5) {
                    0 => k.push(0),
                    1 => k.push(255),
                    2 => {
                        k.pop();
                    }
                    3 => {
                        let i = rng.below(k.len());
                        k[i] = k[i].wrapping_add(if rng.below(2) == 0 { 1 } else { 255 });
                    }
                    _ => {}
                }
                keys.push(k);
            }
            _ => {
                // Concatenated boundaries: exercises symbol-to-symbol hand-over.
                let mut k = Vec::new();
                for _ in 0..1 + rng.below(4) {
                    k.extend_from_slice(dict.boundary(rng.below(dict.len())));
                }
                keys.push(k);
            }
        }
    }
    keys
}

fn build(scheme: Scheme, limit: usize, samples: &[Vec<u8>]) -> Hope {
    Hope::builder(scheme)
        .dict_size_limit(limit)
        .build(samples)
        .unwrap()
}

fn check_keys(hope: &Hope, keys: &mut Vec<Vec<u8>>, what: &str) {
    let dict = hope.dictionary();
    keys.sort();
    keys.dedup();
    let mut buf = Vec::new();
    let mut prev: Option<Vec<u8>> = None;
    for key in keys.iter() {
        let enc = hope.encode(key);
        // fast == reference
        assert_eq!(
            enc,
            dict.encode_reference(key),
            "{what}: fast/reference mismatch for {key:?}"
        );
        // encode_into agrees and reports the exact bit length
        buf.clear();
        buf.extend_from_slice(b"prefix");
        let bits = hope.encode_into(key, &mut buf);
        assert_eq!(
            &buf[6..],
            &enc[..],
            "{what}: encode_into mismatch for {key:?}"
        );
        assert_eq!(
            bits,
            dict.encode_bits(key).len(),
            "{what}: bit length for {key:?}"
        );
        assert!(enc.len() <= hope.max_encoded_len(key.len()));
        // strictly increasing (keys are sorted and distinct)
        if let Some(p) = &prev {
            assert!(p < &enc, "{what}: order broken before {key:?}");
        }
        // round trip
        assert_eq!(
            &hope.decode(&enc).unwrap(),
            key,
            "{what}: round trip for {key:?}"
        );
        prev = Some(enc);
    }
}

#[test]
fn all_schemes_all_properties() {
    let mut rng = Rng(0xC0FFEE);
    let samples = wordy_keys(&mut rng, 4000);
    for scheme in Scheme::ALL {
        for limit in [256, 700, 4096, 65536] {
            if matches!(scheme, Scheme::SingleChar | Scheme::DoubleChar) && limit != 256 {
                continue;
            }
            let hope = build(scheme, limit, &samples);
            let what = format!("{scheme} limit {limit}");
            hope.dictionary().validate().unwrap();
            if !matches!(scheme, Scheme::SingleChar | Scheme::DoubleChar) {
                assert!(
                    hope.dictionary().len() <= limit,
                    "{what}: {} intervals",
                    hope.dictionary().len()
                );
            }
            let mut keys = wordy_keys(&mut rng, 3000);
            keys.extend(nasty_keys(&mut rng, &hope, 6000));
            check_keys(&hope, &mut keys, &what);
        }
    }
}

#[test]
fn empty_and_tiny_samples() {
    let mut rng = Rng(5);
    let empty: Vec<Vec<u8>> = Vec::new();
    let tiny = vec![b"a".to_vec()];
    for scheme in Scheme::ALL {
        for samples in [&empty, &tiny] {
            let hope = Hope::builder(scheme).build(samples).unwrap();
            let mut keys = wordy_keys(&mut rng, 300);
            keys.extend(nasty_keys(&mut rng, &hope, 1500));
            check_keys(
                &hope,
                &mut keys,
                &format!("{scheme} with {} samples", samples.len()),
            );
        }
    }
}

#[test]
fn binary_samples() {
    // Samples that are not text at all, including long runs of 0x00 / 0xFF.
    let mut rng = Rng(77);
    let samples: Vec<Vec<u8>> = (0..3000)
        .map(|i| {
            let len = 1 + rng.below(24);
            match i % 3 {
                0 => (0..len).map(|_| rng.next() as u8).collect(),
                1 => (0..len).map(|_| [0u8, 255][rng.below(2)]).collect(),
                _ => (0..len).map(|_| 250 + rng.below(6) as u8).collect(),
            }
        })
        .collect();
    for scheme in Scheme::ALL {
        let hope = build(scheme, 2048, &samples);
        let mut keys = samples.clone();
        keys.extend(nasty_keys(&mut rng, &hope, 4000));
        check_keys(&hope, &mut keys, &format!("{scheme} on binary samples"));
    }
}

#[test]
fn long_keys() {
    let mut rng = Rng(123);
    let samples = wordy_keys(&mut rng, 2000);
    for scheme in Scheme::ALL {
        let hope = build(scheme, 4096, &samples);
        let mut keys: Vec<Vec<u8>> = (0..40)
            .map(|i| {
                let len = 200 + rng.below(5000);
                match i % 3 {
                    0 => (0..len).map(|_| rng.next() as u8).collect(),
                    1 => vec![255u8; len],
                    _ => {
                        let mut k = Vec::new();
                        while k.len() < len {
                            k.extend_from_slice(WORDS[rng.below(WORDS.len())].as_bytes());
                        }
                        k
                    }
                }
            })
            .collect();
        check_keys(&hope, &mut keys, &format!("{scheme} long keys"));
    }
}

/// Turns a serialized dictionary into format version 1, which release 0.1.0
/// wrote: the same bytes without the checksum at the end.
fn to_version_1(bytes: &[u8]) -> Vec<u8> {
    let mut v1 = bytes[..bytes.len() - 4].to_vec();
    assert_eq!(v1[4], 2);
    v1[4] = 1;
    v1
}

#[test]
fn serialization_round_trip_and_rejection() {
    let mut rng = Rng(9);
    let samples = wordy_keys(&mut rng, 2000);
    for scheme in Scheme::ALL {
        let hope = build(scheme, 1024, &samples);
        let bytes = hope.to_bytes();
        let loaded = Hope::from_bytes(&bytes).unwrap();
        assert_eq!(loaded.dictionary(), hope.dictionary());
        for key in wordy_keys(&mut rng, 500) {
            assert_eq!(loaded.encode(&key), hope.encode(&key));
        }
        // Truncations and extra bytes are rejected.
        for cut in [0, 3, 15, bytes.len() / 2, bytes.len() - 4, bytes.len() - 1] {
            assert!(Hope::from_bytes(&bytes[..cut]).is_err());
        }
        assert!(Hope::from_bytes(&[&bytes[..], &[0]].concat()).is_err());
        // Damage is detected, wherever it is.
        for _ in 0..300 {
            let mut bad = bytes.clone();
            let i = rng.below(bad.len());
            bad[i] ^= 1 << rng.below(8);
            assert!(Hope::from_bytes(&bad).is_err(), "{scheme}: byte {i}");
        }
        // Without a checksum, damage either fails validation or gives another
        // valid dictionary; it must never be accepted as an invalid one.
        let v1 = to_version_1(&bytes);
        assert_eq!(
            Hope::from_bytes(&v1).unwrap().dictionary(),
            hope.dictionary()
        );
        for _ in 0..300 {
            let mut bad = v1.clone();
            let i = rng.below(bad.len());
            bad[i] ^= 1 << rng.below(8);
            if let Ok(h) = Hope::from_bytes(&bad) {
                h.dictionary().validate().unwrap();
                let mut keys = wordy_keys(&mut rng, 30);
                check_keys(&h, &mut keys, "corrupted-but-valid dictionary");
            }
        }
    }
}

#[test]
fn serialized_format() {
    // Both format versions written out by hand, independently of `to_bytes`:
    // 256 one-byte intervals with the 9-bit codes i + 1.
    let file = |version: u8| {
        let mut f = b"HOPE".to_vec();
        f.extend([version, 0, 0, 0]);
        f.extend(256u32.to_le_bytes()); // intervals
        f.extend(256u32.to_le_bytes()); // bytes of boundaries
        f.extend([1u8; 256]); // boundary lengths
        f.extend([1u8; 256]); // symbol lengths
        f.extend([9u8; 256]); // code lengths
        f.extend((1..=256u32).flat_map(|c| c.to_le_bytes()));
        f.extend(0..=255u8);
        f
    };
    let dict = Dictionary::from_intervals(
        (0..256u32).map(|i| ([i as u8], 1, Code::new(i + 1, 9).unwrap())),
    )
    .unwrap();

    let v1 = file(1);
    assert_eq!(Dictionary::from_bytes(&v1).unwrap(), dict);

    let mut v2 = file(2);
    v2.extend(0x43EA_5674u32.to_le_bytes()); // as computed by zlib
    assert_eq!(dict.to_bytes(), v2);
    assert_eq!(Dictionary::from_bytes(&v2).unwrap(), dict);

    // Every single-bit error in a version 2 file is detected.
    for bit in 0..v2.len() * 8 {
        let mut bad = v2.clone();
        bad[bit / 8] ^= 1 << (bit % 8);
        assert!(Dictionary::from_bytes(&bad).is_err(), "bit {bit}");
    }
    // The reserved bytes are checked in both versions, so that a later format
    // can give them a meaning.
    for good in [&v1, &v2] {
        for i in 5..8 {
            let mut bad = good.clone();
            bad[i] = 1;
            assert_eq!(
                Dictionary::from_bytes(&bad),
                Err(DictError::Malformed("reserved bytes are not zero"))
            );
        }
    }
    for version in [0, 3] {
        assert_eq!(
            Dictionary::from_bytes(&file(version)),
            Err(DictError::Malformed("unsupported format version"))
        );
    }
}

#[test]
fn builder_settings() {
    let mut rng = Rng(11);
    let samples = wordy_keys(&mut rng, 2000);
    for scheme in Scheme::ALL {
        for limit in [0, 255, MAX_DICT_SIZE + 1] {
            let built = Hope::builder(scheme).dict_size_limit(limit).build(&samples);
            assert_eq!(built.unwrap_err(), BuildError::SizeLimit { limit });
        }
        let largest = Hope::builder(scheme).dict_size_limit(MAX_DICT_SIZE);
        assert!(largest.build(&samples).is_ok());
    }
    // Any setting of the ALM knobs gives a working dictionary, and symbols
    // are no longer than asked for (at least 2, at most 255 bytes).
    let mut keys = wordy_keys(&mut rng, 300);
    let long_samples = vec![b"0123456789abcdef".repeat(40); 3];
    for scheme in [Scheme::Alm, Scheme::AlmImproved] {
        for samples in [&samples, &long_samples] {
            for (max_len, longest_allowed) in [(0, 2), (2, 2), (5, 5), (255, 255), (9999, 255)] {
                for stat_bytes in [0, 1, 1000, usize::MAX] {
                    let hope = Hope::builder(scheme)
                        .max_symbol_len(max_len)
                        .alm_stat_bytes(stat_bytes)
                        .build(samples)
                        .unwrap();
                    let longest = hope.dictionary().iter().map(|iv| iv.symbol.len()).max();
                    assert!(longest.unwrap() <= longest_allowed);
                    check_keys(
                        &hope,
                        &mut keys,
                        &format!("{scheme} {max_len} {stat_bytes}"),
                    );
                }
            }
        }
    }
}

#[test]
fn alm_power_of_two_limit_does_not_cost_a_bit() {
    // 2^k intervals would need fixed-length codes of k + 1 bits, because the
    // all-zero code is reserved: one interval less saves a bit in every code.
    let mut rng = Rng(16);
    let samples: Vec<Vec<u8>> = (0..4000)
        .map(|_| (0..12).map(|_| b'a' + rng.below(26) as u8).collect())
        .collect();
    for k in 9..=12 {
        let limit = 1usize << k;
        let hope = build(Scheme::Alm, limit, &samples);
        let len = hope.dictionary().len();
        assert!(
            len > limit / 2,
            "the samples must fill the dictionary: {len}"
        );
        assert_eq!(hope.dictionary().max_code_len(), k, "{len} intervals");
        let one_less = build(Scheme::Alm, limit - 1, &samples);
        assert_eq!(hope.dictionary(), one_less.dictionary());
    }
    // The smallest limit cannot be lowered: there are 256 one-byte intervals.
    let smallest = build(Scheme::Alm, 256, &samples);
    assert_eq!(smallest.dictionary().len(), 256);
    // The default is a power of two as well.
    let by_default = Hope::builder(Scheme::Alm).build(&samples).unwrap();
    let explicit = build(Scheme::Alm, 65_536, &samples);
    assert_eq!(by_default.dictionary(), explicit.dictionary());
}

#[test]
fn max_encoded_len_does_not_wrap() {
    let samples = [b"abc"];
    let hope = Hope::builder(Scheme::SingleChar).build(&samples).unwrap();
    let bits = hope.dictionary().max_code_len() as usize;
    assert_eq!(hope.max_encoded_len(0), 0);
    assert_eq!(hope.max_encoded_len(1), bits.div_ceil(8));
    assert_eq!(hope.max_encoded_len(800), bits * 100);
    assert_eq!(hope.max_encoded_len(usize::MAX), usize::MAX);
}

#[test]
fn hand_made_dictionaries() {
    let c = |bits: u32, len: u32| Code::new(bits, len).unwrap();
    // 256 one-byte intervals with 9-bit codes i + 1.
    let ok: Vec<(Vec<u8>, usize, Code)> = (0..256u32)
        .map(|i| (vec![i as u8], 1, c(i + 1, 9)))
        .collect();
    let dict = Dictionary::from_intervals(ok.clone()).unwrap();
    let hope = Hope::from_dictionary(dict).unwrap();
    assert_eq!(hope.encode(b"\x00"), vec![0b0000_0000, 0b1000_0000]);
    assert_eq!(hope.decode(&hope.encode(b"hello")).unwrap(), b"hello");

    // An all-zero code would make "a" and "a\0" collide after padding.
    let mut bad = ok.clone();
    bad[0].2 = c(0, 9);
    assert_eq!(
        Dictionary::from_intervals(bad).unwrap_err(),
        DictError::ZeroCode { index: 0 }
    );

    // A hole in the key space.
    let mut bad = ok.clone();
    bad.remove(100);
    assert_eq!(
        Dictionary::from_intervals(bad).unwrap_err(),
        DictError::SymbolNotCommonPrefix { index: 99 }
    );

    // Keys below the first boundary.
    let mut bad = ok.clone();
    bad.remove(0);
    assert_eq!(
        Dictionary::from_intervals(bad).unwrap_err(),
        DictError::FirstBoundary
    );

    // Boundaries out of order: swapping two entries first shows up as a hole
    // (interval 6 would have to stretch to "\x08"), a repeated boundary as
    // an ordering error.
    let mut bad = ok.clone();
    bad.swap(7, 8);
    assert_eq!(
        Dictionary::from_intervals(bad).unwrap_err(),
        DictError::SymbolNotCommonPrefix { index: 6 }
    );
    let mut bad = ok.clone();
    bad[8].0 = vec![7];
    assert_eq!(
        Dictionary::from_intervals(bad).unwrap_err(),
        DictError::BoundaryOrder { index: 7 }
    );

    // Codes out of order.
    let mut bad = ok.clone();
    bad[8].2 = c(8, 9);
    assert_eq!(
        Dictionary::from_intervals(bad).unwrap_err(),
        DictError::CodeOrder { index: 7 }
    );

    // A code that is a prefix of the next one.
    let mut bad = ok.clone();
    bad[3].2 = c(0b0000_0010, 8); // prefix of 000000101 (= 5)
    assert_eq!(
        Dictionary::from_intervals(bad).unwrap_err(),
        DictError::CodeOrder { index: 3 }
    );

    // A symbol longer than what the interval shares: [a, b) with symbol "ab".
    let mut bad = ok.clone();
    bad[97] = (b"ab".to_vec(), 2, c(98, 9));
    assert!(Dictionary::from_intervals(bad).is_err());

    // The last interval must be closed off by an all-0xFF symbol.
    let mut bad = ok.clone();
    bad.pop();
    assert_eq!(
        Dictionary::from_intervals(bad).unwrap_err(),
        DictError::SymbolNotCommonPrefix { index: 254 }
    );
}

/// Reference decoder, written from the documented contract of `Hope::decode`:
/// the input must be a sequence of code words followed by fewer than eight zero
/// bits. Returns the key, or the bit offset at which that stops being true.
fn decode_reference(
    dict: &Dictionary,
    index: &HashMap<(u32, u32), usize>,
    enc: &[u8],
) -> Result<Vec<u8>, usize> {
    let bits: Vec<u32> = enc
        .iter()
        .flat_map(|&b| (0..8).rev().map(move |i| (b as u32 >> i) & 1))
        .collect();
    let mut key = Vec::new();
    let mut pos = 0;
    'next_code: loop {
        let rest = &bits[pos..];
        // Every code contains a 1 bit, so padding cannot be mistaken for one.
        if rest.len() < 8 && rest.iter().all(|&b| b == 0) {
            return Ok(key);
        }
        let mut word = 0;
        for (i, &b) in rest.iter().take(MAX_CODE_LEN as usize).enumerate() {
            word = (word << 1) | b;
            let len = i as u32 + 1;
            if let Some(&interval) = index.get(&(len, word)) {
                key.extend_from_slice(dict.symbol(interval));
                pos += len as usize;
                continue 'next_code;
            }
        }
        return Err(pos);
    }
}

#[test]
fn decoder_matches_reference() {
    // Encodings, damaged encodings and junk: the decoder must accept exactly
    // what the contract allows and report the right offset for the rest. (It
    // checks that the input is a sequence of code words, not that it is the
    // encoding the encoder would have chosen.)
    let mut rng = Rng(31);
    let samples = wordy_keys(&mut rng, 1000);
    for scheme in Scheme::ALL {
        let hope = build(scheme, 1024, &samples);
        let dict = hope.dictionary();
        let index: HashMap<(u32, u32), usize> = dict
            .iter()
            .enumerate()
            .map(|(i, iv)| ((iv.code.len(), iv.code.bits()), i))
            .collect();
        let mut inputs: Vec<Vec<u8>> = vec![vec![], vec![0], vec![0, 0], vec![255; 9]];
        for _ in 0..2000 {
            let len = rng.below(24);
            inputs.push((0..len).map(|_| rng.next() as u8).collect());
        }
        let mut keys = wordy_keys(&mut rng, 1000);
        keys.extend(nasty_keys(&mut rng, &hope, 1000));
        for key in &keys {
            let enc = hope.encode(key);
            let mut longer = enc.clone();
            longer.push(0);
            inputs.push(longer);
            if !enc.is_empty() {
                inputs.push(enc[..rng.below(enc.len())].to_vec());
                let mut flipped = enc.clone();
                flipped[rng.below(enc.len())] ^= 1 << rng.below(8);
                inputs.push(flipped);
            }
            inputs.push(enc);
        }
        let mut rejected = 0;
        for input in &inputs {
            let expected = decode_reference(dict, &index, input);
            rejected += expected.is_err() as usize;
            assert_eq!(
                hope.decode(input).map_err(|e| e.bit_offset),
                expected,
                "{scheme}: decoding {input:?}"
            );
        }
        // Both outcomes must have been exercised.
        assert!(rejected > 1000 && inputs.len() - rejected > 1000);
    }
}

#[test]
fn compresses_text() {
    let mut rng = Rng(2024);
    let samples = wordy_keys(&mut rng, 20000);
    let test = wordy_keys(&mut rng, 5000);
    let raw: usize = test.iter().map(|k| k.len()).sum();
    for scheme in Scheme::ALL {
        let hope = Hope::builder(scheme).build(&samples).unwrap();
        let enc: usize = test.iter().map(|k| hope.encode(k).len()).sum();
        let rate = raw as f64 / enc as f64;
        assert!(rate > 1.2, "{scheme}: compression rate only {rate:.2}");
    }
}

#[test]
fn hope_is_send_and_sync() {
    fn assert_send_sync<T: Send + Sync>() {}
    assert_send_sync::<Hope>();
}
