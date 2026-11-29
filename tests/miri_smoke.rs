//! A small end-to-end pass meant to be run under Miri, which checks the
//! `unsafe` bit writer and symbol copies for undefined behaviour:
//!
//! ```text
//! cargo +nightly miri test --test miri_smoke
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
