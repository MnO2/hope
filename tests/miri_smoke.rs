//! A small end-to-end pass meant to be run under Miri, which checks the
//! `unsafe` bit writer and symbol copies for undefined behaviour:
//!
//! ```text
//! cargo +nightly miri test --test miri_smoke
//! ```
//!
//! The lengths that overflow on 32-bit targets have a test of their own, which
//! exists only there:
//!
//! ```text
//! cargo +nightly miri test --target i686-unknown-linux-gnu --test miri_smoke huge
//! ```
//!
//! Double-Char is left out under Miri only because building its 65 792-entry
//! table is slow in the interpreter; it shares the writer with Single-Char.

use hope_encoder::{Hope, Scheme};

#[test]
fn encode_decode_smoke() {
    let samples: Vec<String> = (0..60)
        .map(|i| format!("com.example{}@user{}", i % 5, i * 37 % 100))
        .collect();
    let mut keys: Vec<Vec<u8>> = samples
        .iter()
        .take(20)
        .map(|s| s.as_bytes().to_vec())
        .collect();
    keys.extend([
        vec![],
        vec![0],
        vec![255; 7],
        b"zzz".to_vec(),
        vec![0, 255, 0, 255, 1],
        vec![b'x'; 300],
    ]);
    let mut buf = Vec::new();
    for scheme in Scheme::ALL {
        if cfg!(miri) && scheme == Scheme::DoubleChar {
            continue;
        }
        let hope = Hope::builder(scheme)
            .dict_size_limit(300)
            .build(&samples)
            .unwrap();
        let reloaded = Hope::from_bytes(&hope.to_bytes()).unwrap();
        for key in &keys {
            let enc = hope.encode(key);
            assert_eq!(enc, hope.dictionary().encode_reference(key));
            assert_eq!(enc, reloaded.encode(key));
            buf.clear();
            hope.encode_into(key, &mut buf);
            assert_eq!(buf, enc);
            assert_eq!(&hope.decode(&enc).unwrap(), key);
            let mut out = Vec::new();
            hope.decode_into(&enc, &mut out).unwrap();
            assert_eq!(&out, key);
        }
        // Arbitrary input must be handled without touching memory out of bounds.
        let _ = hope.decode(&[0xFF; 3]);
        let _ = hope.decode(&[0x00, 0x01]);
    }
}

#[cfg(target_pointer_width = "32")]
mod huge_on_32_bit {
    use super::*;

    fn single_char() -> Hope {
        let none: [&[u8]; 0] = [];
        Hope::builder(Scheme::SingleChar).build(&none).unwrap()
    }

    /// Four times this length is 2^32, which must not wrap to a reservation
    /// of a few bytes.
    #[test]
    #[should_panic(expected = "capacity overflow")]
    fn huge_key() {
        let key = vec![0u8; 1 << 30];
        single_char().encode_into(&key, &mut Vec::new());
    }

    /// 2^32 bits of input: the position of the error is only right if the
    /// length in bits did not wrap.
    #[test]
    fn huge_encoding() {
        let hope = single_char();
        let mut start = Vec::new();
        let bits = hope.encode_into(b"key", &mut start);
        // Allocated zeroed: Miri would take very long to fill it byte by byte.
        let mut encoded = vec![0u8; 1 << 29];
        encoded[..start.len()].copy_from_slice(&start);
        let mut out = Vec::new();
        let error = hope.decode_into(&encoded, &mut out).unwrap_err();
        assert_eq!((error.bit_offset, &out[..]), (bits, &b"key"[..]));
    }
}
