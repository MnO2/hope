//! Compressed keys in an ordered index.
//!
//! ```text
//! cargo run --release --example btree_index
//! ```
//!
//! The keys of a `BTreeMap` are stored in encoded form. Because the encoding
//! preserves order, point lookups and range scans run directly on the encoded
//! keys: only the query bounds have to be encoded, and nothing is decoded
//! until a result is shown.

use std::collections::BTreeMap;

use hope_encoder::{Hope, Scheme};

fn main() {
    let keys: Vec<String> = (0..2000)
        .map(|i| format!("com.example/users/{:04}/profile", i * 7 % 2000))
        .chain((0..500).map(|i| format!("org.sample/articles/2020/{i:03}.html")))
        .collect();

    // Build the dictionary from a sample of the keys (every 10th one here).
    let samples: Vec<&str> = keys.iter().step_by(10).map(|k| k.as_str()).collect();
    let hope = Hope::builder(Scheme::ThreeGrams)
        .build(&samples)
        .expect("build dictionary");

    let mut index: BTreeMap<Vec<u8>, usize> = BTreeMap::new();
    for (id, key) in keys.iter().enumerate() {
        index.insert(hope.encode(key.as_bytes()), id);
    }

    // Point lookup: encode the probe and compare bytes.
    let probe = "com.example/users/0042/profile";
    let id = index[&hope.encode(probe.as_bytes())];
    assert_eq!(keys[id], probe);

    // Range scan over ["com.example/users/0100", "com.example/users/0105"):
    // the bounds were never inserted, and they need not be.
    let lo = hope.encode(b"com.example/users/0100");
    let hi = hope.encode(b"com.example/users/0105");
    let hits: Vec<Vec<u8>> = index
        .range(lo..hi)
        .map(|(encoded, _)| hope.decode(encoded).expect("valid encoding"))
        .collect();
    assert_eq!(hits.len(), 5);
    for key in &hits {
        println!("{}", String::from_utf8_lossy(key));
    }

    // Iterating the index visits the keys in their original order.
    let mut sorted = keys.clone();
    sorted.sort();
    let in_index_order: Vec<&str> = index.values().map(|&id| keys[id].as_str()).collect();
    assert_eq!(in_index_order, sorted);

    let raw: usize = keys.iter().map(|k| k.len()).sum();
    let encoded: usize = index.keys().map(|k| k.len()).sum();
    println!(
        "{} keys: {raw} bytes raw, {encoded} bytes encoded ({:.2}x smaller)",
        keys.len(),
        raw as f64 / encoded as f64
    );
}
