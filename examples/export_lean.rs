//! Writes dictionaries and encoded keys in the text format read by the Lean
//! checker (`lean/Main.lean`), one file per scheme:
//!
//! ```text
//! cargo run --release --example export_lean -- <out-dir> <keys-file> [dict-size-limit]
//! ```
//!
//! `hope_check` then validates each dictionary with the verified `check` and
//! recomputes every encoding with the verified model encoder.

use std::fmt::Write as _;
use std::fs;
use std::path::Path;

use hope_encoder::{Hope, Scheme};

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

fn hex(bytes: &[u8]) -> String {
    if bytes.is_empty() {
        return "-".to_string();
    }
    let mut s = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        write!(s, "{b:02x}").unwrap();
    }
    s
}

/// Test keys: real keys from the file plus keys aimed at interval edges.
fn test_keys(rng: &mut Rng, hope: &Hope, all: &[Vec<u8>], n: usize) -> Vec<Vec<u8>> {
    let dict = hope.dictionary();
    let mut keys: Vec<Vec<u8>> = vec![vec![], vec![0], vec![255], vec![0, 0], vec![255; 9]];
    while keys.len() < n {
        match rng.below(6) {
            0..=2 => keys.push(all[rng.below(all.len())].clone()),
            3 => {
                let len = rng.below(16);
                keys.push((0..len).map(|_| rng.next() as u8).collect());
            }
            4 => {
                let len = rng.below(10);
                keys.push((0..len).map(|_| [0u8, 1, 254, 255][rng.below(4)]).collect());
            }
            _ => {
                let mut k = dict.boundary(rng.below(dict.len())).to_vec();
                match rng.below(4) {
                    0 => k.push(0),
                    1 => k.push(255),
                    2 => {
                        let i = rng.below(k.len());
                        k[i] = k[i].wrapping_sub(1);
                    }
                    _ => k.extend_from_slice(dict.boundary(rng.below(dict.len()))),
                }
                keys.push(k);
            }
        }
    }
    keys
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 {
        eprintln!("usage: export_lean <out-dir> <keys-file> [dict-size-limit]");
        std::process::exit(2);
    }
    let out_dir = Path::new(&args[1]);
    let limit: usize = args
        .get(3)
        .map(|s| s.parse().expect("limit"))
        .unwrap_or(4096);
    let data = fs::read(&args[2]).expect("read keys file");
    let all: Vec<Vec<u8>> = data
        .split(|&b| b == b'\n')
        .filter(|l| !l.is_empty())
        .map(|l| l.to_vec())
        .collect();
    assert!(!all.is_empty(), "keys file is empty");
    fs::create_dir_all(out_dir).expect("create output directory");

    let samples: Vec<&[u8]> = all.iter().step_by(20).map(|k| k.as_slice()).collect();
    let mut rng = Rng(0x5EED);
    for scheme in Scheme::ALL {
        let hope = Hope::builder(scheme)
            .dict_size_limit(limit)
            .build(&samples)
            .expect("build");
        let dict = hope.dictionary();
        let keys = test_keys(&mut rng, &hope, &all, 2000);

        let mut text = String::new();
        writeln!(text, "hope-export v1").unwrap();
        writeln!(text, "scheme {}", scheme.name()).unwrap();
        writeln!(text, "entries {}", dict.len()).unwrap();
        for iv in dict.iter() {
            writeln!(text, "{} {} {}", hex(iv.boundary), iv.symbol.len(), iv.code).unwrap();
        }
        writeln!(text, "keys {}", keys.len()).unwrap();
        for key in &keys {
            writeln!(text, "{} {}", hex(key), hex(&hope.encode(key))).unwrap();
        }
        let name = format!("{}.txt", scheme.name().to_lowercase().replace('-', "_"));
        fs::write(out_dir.join(&name), text).expect("write export");
        println!(
            "wrote {name}: {} intervals, {} keys",
            dict.len(),
            keys.len()
        );
    }
}
