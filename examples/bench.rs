//! Measures compression rate, speed and memory of every scheme on a file of
//! newline-separated keys:
//!
//! ```text
//! cargo run --release --example bench -- <keys-file> [--sample PCT] [--limit N]
//!     [--scheme NAME] [--reps N] [--min-secs S]
//! ```
//!
//! The dictionary is built from a `PCT`% sample (default 1), then all keys
//! are encoded in random order into a reused buffer. The reported time is the
//! fastest pass over the keys, out of at least `reps` passes (default 7) and
//! at least `S` seconds (default 2) of measurement.

use std::fs;
use std::hint::black_box;
use std::time::Instant;

use hope_encoder::{Hope, Scheme};

struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

/// Duration of the fastest call of `f`, out of at least `min_passes` calls and
/// at least `min_secs` seconds of calls. Measuring for a minimum time keeps a
/// short burst of interference, or the first passes on a core that has not
/// reached full speed, from deciding the result when one pass is very short.
fn best_of<F: FnMut()>(min_passes: usize, min_secs: f64, mut f: F) -> f64 {
    let mut best = f64::INFINITY;
    let start = Instant::now();
    let mut passes = 0usize;
    while passes < min_passes || start.elapsed().as_secs_f64() < min_secs {
        let t = Instant::now();
        f();
        best = best.min(t.elapsed().as_secs_f64());
        passes += 1;
    }
    best
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 2 {
        eprintln!(
            "usage: bench <keys-file> [--sample PCT] [--limit N] [--scheme NAME] [--reps N] [--min-secs S]"
        );
        std::process::exit(2);
    }
    let mut sample_pct = 1.0f64;
    let mut limit: Option<usize> = None;
    let mut only: Option<String> = None;
    let mut reps = 7usize;
    let mut min_secs = 2.0f64;
    let mut i = 2;
    while i + 1 < args.len() {
        match args[i].as_str() {
            "--sample" => sample_pct = args[i + 1].parse().expect("--sample"),
            "--limit" => limit = Some(args[i + 1].parse().expect("--limit")),
            "--scheme" => only = Some(args[i + 1].to_lowercase()),
            "--reps" => reps = args[i + 1].parse().expect("--reps"),
            "--min-secs" => min_secs = args[i + 1].parse().expect("--min-secs"),
            other => panic!("unknown option {other}"),
        }
        i += 2;
    }

    let data = fs::read(&args[1]).expect("read keys file");
    let mut keys: Vec<&[u8]> = data
        .split(|&b| b == b'\n')
        .filter(|l| !l.is_empty())
        .collect();
    // Random order: sorted input would flatter the branch predictor and caches.
    let mut rng = Rng(0x1234_5678_9ABC_DEF1);
    for i in (1..keys.len()).rev() {
        keys.swap(i, (rng.next() % (i as u64 + 1)) as usize);
    }
    let raw_bytes: usize = keys.iter().map(|k| k.len()).sum();
    let stride = ((100.0 / sample_pct).round() as usize).max(1);
    let samples: Vec<&[u8]> = keys.iter().step_by(stride).copied().collect();
    println!(
        "{}: {} keys, {:.1} bytes/key, {:.1} MB; dictionary from {} sampled keys ({}%)",
        args[1],
        keys.len(),
        raw_bytes as f64 / keys.len() as f64,
        raw_bytes as f64 / 1e6,
        samples.len(),
        sample_pct
    );
    println!(
        "{:<13} {:>9} {:>9} {:>7} {:>7} {:>9} {:>9} {:>9} {:>9} order-violations (sorted keys / key vs key+NUL)",
        "scheme", "intervals", "enc mem", "CPR", "CPRbit", "enc ns/ch", "enc MB/s", "dec ns/ch", "build ms"
    );
    let mut sorted: Vec<&[u8]> = keys.clone();
    sorted.sort_unstable();
    sorted.dedup();

    for scheme in Scheme::ALL {
        if let Some(name) = &only {
            if !scheme.name().to_lowercase().contains(name.as_str()) {
                continue;
            }
        }
        let mut builder = Hope::builder(scheme);
        if let Some(l) = limit {
            builder = builder.dict_size_limit(if scheme == Scheme::Alm { l - 1 } else { l });
        }
        let t = Instant::now();
        let hope = builder.build(&samples).expect("build");
        let build_ms = t.elapsed().as_secs_f64() * 1e3;

        // Compression rate and the encoded corpus for the decode benchmark.
        let mut encoded: Vec<u8> = Vec::new();
        let mut ends: Vec<usize> = Vec::with_capacity(keys.len());
        let mut total_bits = 0usize;
        for k in &keys {
            total_bits += hope.encode_into(k, &mut encoded);
            ends.push(encoded.len());
        }
        let cpr = raw_bytes as f64 / encoded.len() as f64;
        let cpr_bits = raw_bytes as f64 * 8.0 / total_bits as f64;

        // The same two order checks the C++ driver runs.
        let mut violations = 0usize;
        let mut prev: Option<Vec<u8>> = None;
        for k in &sorted {
            let cur = hope.encode(k);
            if let Some(p) = &prev {
                violations += (p >= &cur) as usize;
            }
            prev = Some(cur);
        }
        let mut nul_violations = 0usize;
        for k in sorted.iter().take(20000) {
            let mut longer = k.to_vec();
            longer.push(0);
            nul_violations += (hope.encode(k) >= hope.encode(&longer)) as usize;
        }

        let mut buf: Vec<u8> = Vec::with_capacity(1 << 16);
        let enc_s = best_of(reps, min_secs, || {
            let mut total = 0usize;
            for k in &keys {
                buf.clear();
                total += hope.encode_into(black_box(k), &mut buf);
            }
            black_box(total);
        });

        let mut out: Vec<u8> = Vec::with_capacity(1 << 16);
        let dec_s = best_of(reps.min(3), min_secs / 2.0, || {
            let mut start = 0usize;
            for &end in &ends {
                out.clear();
                hope.decode_into(black_box(&encoded[start..end]), &mut out)
                    .unwrap();
                start = end;
            }
            black_box(out.len());
        });

        println!(
            "{:<13} {:>9} {:>7}KB {:>7.3} {:>7.3} {:>9.2} {:>9.0} {:>9.2} {:>9.0} {}/{}",
            scheme.name(),
            hope.dictionary().len(),
            hope.encoder_memory_usage() / 1024,
            cpr,
            cpr_bits,
            enc_s * 1e9 / raw_bytes as f64,
            raw_bytes as f64 / 1e6 / enc_s,
            dec_s * 1e9 / raw_bytes as f64,
            build_ms,
            violations,
            nul_violations
        );
    }
}
