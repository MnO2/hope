//! Measures compression rate, speed and memory of every scheme on a file of
//! newline-separated keys:
//!
//! ```text
//! cargo run --release --example bench -- <keys-file> [--sample PCT] [--limit N]
//!     [--scheme NAME] [--reps N] [--min-secs S]
//! ```
//!
//! The dictionary is built from a `PCT`% sample (default 1), evenly spread
//! over the shuffled keys, then all keys are encoded in random order into a reused buffer. The reported time is the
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

const USAGE: &str =
    "usage: bench <keys-file> [--sample PCT] [--limit N] [--scheme NAME] [--reps N] [--min-secs S]";

#[derive(Debug, PartialEq)]
struct Options {
    keys_file: String,
    sample_pct: f64,
    limit: Option<usize>,
    /// Lower-case part of a scheme name.
    only: Option<String>,
    reps: usize,
    min_secs: f64,
}

/// Parses the command line without the program name.
fn parse_args(args: &[String]) -> Result<Options, String> {
    let (keys_file, mut rest) = args.split_first().ok_or("no keys file given")?;
    let mut opts = Options {
        keys_file: keys_file.clone(),
        sample_pct: 1.0,
        limit: None,
        only: None,
        reps: 7,
        min_secs: 2.0,
    };
    fn parse<T: std::str::FromStr>(name: &str, value: &str) -> Result<T, String> {
        value
            .parse()
            .map_err(|_| format!("bad value '{value}' for {name}"))
    }
    while let Some((name, tail)) = rest.split_first() {
        let name = name.as_str();
        if !["--sample", "--limit", "--scheme", "--reps", "--min-secs"].contains(&name) {
            return Err(format!("unknown option {name}"));
        }
        let (value, tail) = tail
            .split_first()
            .ok_or_else(|| format!("{name} needs a value"))?;
        let in_range = match name {
            "--sample" => {
                opts.sample_pct = parse(name, value)?;
                opts.sample_pct > 0.0 && opts.sample_pct <= 100.0
            }
            "--limit" => {
                opts.limit = Some(parse(name, value)?);
                true // the builder checks it
            }
            "--scheme" => {
                let part = value.to_lowercase();
                let known = Scheme::ALL.iter().any(|&s| is_selected(s, &part));
                opts.only = Some(part);
                known
            }
            "--reps" => {
                opts.reps = parse(name, value)?;
                opts.reps >= 1
            }
            _ => {
                opts.min_secs = parse(name, value)?;
                opts.min_secs >= 0.0 && opts.min_secs.is_finite()
            }
        };
        if !in_range {
            return Err(format!("bad value '{value}' for {name}"));
        }
        rest = tail;
    }
    Ok(opts)
}

/// Whether `--scheme part` (in lower case) asks for `scheme`.
fn is_selected(scheme: Scheme, part: &str) -> bool {
    scheme.name().to_lowercase().contains(part)
}

/// Positions of a `pct`% sample of `n` keys, evenly spread. The C++ driver has
/// the same function: both programs must sample the same keys.
fn sample_positions(n: usize, pct: f64) -> impl Iterator<Item = usize> {
    // `pct` is at most 100, so no position comes twice.
    (0..n)
        .map(move |i| (i as f64 * 100.0 / pct) as usize)
        .take_while(move |&p| p < n)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let Options {
        keys_file,
        sample_pct,
        limit,
        only,
        reps,
        min_secs,
    } = parse_args(&args).unwrap_or_else(|e| {
        eprintln!("{e}\n{USAGE}");
        std::process::exit(2);
    });

    let data = fs::read(&keys_file).expect("read keys file");
    let mut keys: Vec<&[u8]> = data
        .split(|&b| b == b'\n')
        .filter(|l| !l.is_empty())
        .collect();
    if keys.is_empty() {
        eprintln!("{keys_file}: no keys");
        std::process::exit(1);
    }
    // Random order: sorted input would flatter the branch predictor and caches.
    let mut rng = Rng(0x1234_5678_9ABC_DEF1);
    for i in (1..keys.len()).rev() {
        keys.swap(i, (rng.next() % (i as u64 + 1)) as usize);
    }
    let raw_bytes: usize = keys.iter().map(|k| k.len()).sum();
    let samples: Vec<&[u8]> = sample_positions(keys.len(), sample_pct)
        .map(|p| keys[p])
        .collect();
    println!(
        "{}: {} keys, {:.1} bytes/key, {:.1} MB; dictionary from {} sampled keys ({}%)",
        keys_file,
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
            if !is_selected(scheme, name) {
                continue;
            }
        }
        let mut builder = Hope::builder(scheme);
        if let Some(l) = limit {
            builder = builder.dict_size_limit(l);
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

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(line: &str) -> Result<Options, String> {
        let args: Vec<String> = line.split_whitespace().map(String::from).collect();
        parse_args(&args)
    }

    #[test]
    fn arguments() {
        let defaults = parse("keys.txt").unwrap();
        assert_eq!((defaults.reps, defaults.limit), (7, None));
        assert_eq!(
            parse("keys.txt --sample 10 --limit 256 --scheme ALM --reps 3 --min-secs 0.5"),
            Ok(Options {
                keys_file: "keys.txt".into(),
                sample_pct: 10.0,
                limit: Some(256),
                only: Some("alm".into()),
                reps: 3,
                min_secs: 0.5,
            })
        );
        // Nothing may be ignored silently.
        for (line, error) in [
            ("", "no keys file given"),
            ("keys.txt --reps 3 --limit", "--limit needs a value"),
            ("keys.txt --limit many", "bad value 'many' for --limit"),
            ("keys.txt --size 3", "unknown option --size"),
            ("keys.txt extra", "unknown option extra"),
            (
                "keys.txt --scheme 5-grams",
                "bad value '5-grams' for --scheme",
            ),
            ("keys.txt --sample 0", "bad value '0' for --sample"),
            ("keys.txt --sample -5", "bad value '-5' for --sample"),
            ("keys.txt --sample 101", "bad value '101' for --sample"),
            ("keys.txt --sample nan", "bad value 'nan' for --sample"),
            ("keys.txt --reps 0", "bad value '0' for --reps"),
            ("keys.txt --min-secs -1", "bad value '-1' for --min-secs"),
            ("keys.txt --min-secs inf", "bad value 'inf' for --min-secs"),
        ] {
            assert_eq!(parse(line), Err(error.to_string()));
        }
    }

    #[test]
    fn sample_size_is_as_asked() {
        let positions = |n, pct| sample_positions(n, pct).collect::<Vec<_>>();
        for (pct, expected) in [
            (0.01, 1),
            (1.0, 50),
            (3.0, 150),
            (40.0, 2000),
            (70.0, 3500),
            (99.0, 4950),
            (100.0, 5000),
        ] {
            let p = positions(5000, pct);
            assert_eq!(p.len(), expected, "{pct}%");
            assert!(p.windows(2).all(|w| w[0] < w[1]), "{pct}%: a key twice");
        }
        // Every k-th key where that is exact, as in the published results.
        for (pct, k) in [(1.0, 100), (10.0, 10), (20.0, 5), (50.0, 2)] {
            let every_kth: Vec<usize> = (0..144_029).step_by(k).collect();
            assert_eq!(positions(144_029, pct), every_kth, "{pct}%");
        }
    }

    #[test]
    fn every_valid_limit_builds() {
        for limit in [256, 257, 4096] {
            for scheme in Scheme::ALL {
                let hope = Hope::builder(scheme)
                    .dict_size_limit(limit)
                    .build(&["a sample", "another sample"]);
                assert!(hope.is_ok(), "{scheme} with --limit {limit}");
            }
        }
    }
}
