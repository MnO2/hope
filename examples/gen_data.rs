//! Generates synthetic key sets from a word list, shaped like the paper's
//! Email and URL workloads (host-reversed e-mail addresses, web URLs):
//!
//! ```text
//! cargo run --release --example gen_data -- <words-file> <out-dir> [count]
//! ```
//!
//! The output is deterministic. These are stand-ins: real key sets have their
//! own statistics, so measure on your own data before choosing a scheme.

use std::collections::BTreeSet;
use std::fs;
use std::io::Write;
use std::path::Path;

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
    /// Skewed pick: small indices are much more likely (roughly Zipfian).
    fn skewed(&mut self, n: usize) -> usize {
        let u = (self.next() >> 11) as f64 / (1u64 << 53) as f64;
        ((n as f64).powf(u) - 1.0) as usize % n
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 {
        eprintln!("usage: gen_data <words-file> <out-dir> [count]");
        std::process::exit(2);
    }
    let count: usize = args
        .get(3)
        .map(|s| s.parse().expect("count"))
        .unwrap_or(500_000);
    let text = fs::read_to_string(&args[1]).expect("read words file");
    let words: Vec<String> = text
        .lines()
        .filter(|w| w.len() >= 3 && w.bytes().all(|b| b.is_ascii_alphabetic()))
        .map(|w| w.to_ascii_lowercase())
        .collect();
    assert!(words.len() > 1000, "word list too small");
    let out = Path::new(&args[2]);
    fs::create_dir_all(out).expect("create output directory");
    let mut rng = Rng(0x0DA7_A5E7);

    // A few thousand hosts with skewed popularity, a handful of TLDs.
    let tlds = [
        "com", "com", "com", "com", "org", "net", "edu", "io", "de", "co.uk", "fr", "jp",
    ];
    let hosts: Vec<String> = (0..4000)
        .map(|_| words[rng.below(words.len())].clone())
        .collect();
    let big_mail = [
        "gmail", "yahoo", "hotmail", "outlook", "aol", "icloud", "qq", "mail",
    ];

    // Host-reversed e-mail addresses: "com.gmail@john.smith42".
    let mut emails = BTreeSet::new();
    while emails.len() < count {
        let (tld, host) = if rng.below(10) < 6 {
            ("com", big_mail[rng.skewed(big_mail.len())].to_string())
        } else {
            (
                tlds[rng.below(tlds.len())],
                hosts[rng.skewed(hosts.len())].clone(),
            )
        };
        let a = &words[rng.skewed(words.len())];
        let local = match rng.below(5) {
            0 => a.to_string(),
            1 => format!("{a}{}", rng.below(100)),
            2 => format!("{a}.{}", words[rng.skewed(words.len())]),
            3 => format!(
                "{a}_{}{}",
                words[rng.below(words.len())],
                1950 + rng.below(60)
            ),
            _ => format!("{}{a}", (b'a' + rng.below(26) as u8) as char),
        };
        emails.insert(format!("{tld}.{host}@{local}"));
    }

    // URLs: "http://www.host.com/section/page.html".
    let exts = [
        "", "", "/", ".html", ".html", ".php", ".htm", ".jpg", "?id=",
    ];
    let mut urls = BTreeSet::new();
    while urls.len() < count {
        let scheme = if rng.below(4) == 0 { "https" } else { "http" };
        let www = if rng.below(3) < 2 { "www." } else { "" };
        let host = &hosts[rng.skewed(hosts.len())];
        let tld = tlds[rng.below(tlds.len())];
        let mut url = format!("{scheme}://{www}{host}.{tld}");
        for _ in 0..1 + rng.below(4) {
            url.push('/');
            url.push_str(&words[rng.skewed(words.len())]);
        }
        let ext = exts[rng.below(exts.len())];
        url.push_str(ext);
        if ext == "?id=" {
            url.push_str(&rng.below(100_000).to_string());
        }
        urls.insert(url);
    }

    for (name, set) in [("email.txt", &emails), ("url.txt", &urls)] {
        let mut f = fs::File::create(out.join(name)).expect("create");
        for k in set {
            writeln!(f, "{k}").unwrap();
        }
        let bytes: usize = set.iter().map(|k| k.len()).sum();
        println!(
            "{name}: {} keys, {:.1} bytes/key",
            set.len(),
            bytes as f64 / set.len() as f64
        );
    }
}
