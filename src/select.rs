//! Symbol selection: turning sample keys into a dictionary layout and the
//! access counts that drive code assignment.
//!
//! Nothing here can break correctness. Whatever symbols are picked, the layout
//! built from them is complete and order-preserving (and is validated after
//! the fact); the choice only moves the compression rate.

use crate::layout::{boundaries_from_symbols, Layout};
use crate::trie::Trie;

/// Byte histogram for Single-Char.
pub(crate) fn count_single<K: AsRef<[u8]>>(samples: &[K]) -> Vec<u64> {
    let mut counts = vec![0u64; 256];
    for key in samples {
        for &b in key.as_ref() {
            counts[b as usize] += 1;
        }
    }
    counts
}

/// Interval access counts for Double-Char, parsing each key two bytes at a time.
pub(crate) fn count_double<K: AsRef<[u8]>>(samples: &[K]) -> Vec<u64> {
    let mut counts = vec![0u64; crate::layout::DOUBLE_CHAR_INTERVALS];
    for key in samples {
        let key = key.as_ref();
        let mut chunks = key.chunks_exact(2);
        for pair in &mut chunks {
            counts[pair[0] as usize * 257 + 1 + pair[1] as usize] += 1;
        }
        if let [last] = chunks.remainder() {
            counts[*last as usize * 257] += 1;
        }
    }
    counts
}

/// Interval access counts for a variable-interval layout: parses every sample
/// the way the encoder will.
pub(crate) fn count_usage<K: AsRef<[u8]>>(trie: &Trie, layout: &Layout, samples: &[K]) -> Vec<u64> {
    let mut counts = vec![0u64; layout.len()];
    for key in samples {
        let key = key.as_ref();
        let mut i = 0;
        while i < key.len() {
            let idx = trie.lookup(&key[i..]);
            counts[idx] += 1;
            i += layout.sym_len[idx] as usize;
        }
    }
    counts
}

/// Largest `k` such that the layout built from `symbol(0..k)` has at most
/// `limit` intervals. The interval count never decreases as symbols are
/// added, so a binary search is enough.
fn fit_prefix<F: Fn(usize) -> Vec<u8>>(total: usize, limit: usize, symbol: F) -> usize {
    let count = |k: usize| -> usize {
        let syms: Vec<Vec<u8>> = (0..k).map(&symbol).collect();
        boundaries_from_symbols(&syms).len()
    };
    // Each symbol adds at most two boundaries on top of the 256 one-byte ones.
    let mut lo = (limit.saturating_sub(256) / 2).min(total);
    let mut hi = total.min(limit);
    if count(hi) <= limit {
        return hi;
    }
    // Invariant: count(lo) <= limit < count(hi).
    while hi - lo > 1 {
        let mid = lo + (hi - lo) / 2;
        if count(mid) <= limit {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    lo
}

/// Distinct `n`-byte substrings of the samples, most frequent first (ties
/// broken by value, so the result is deterministic).
fn grams_by_frequency<K: AsRef<[u8]>>(samples: &[K], n: usize) -> Vec<Vec<u8>> {
    let total: usize = samples
        .iter()
        .map(|k| k.as_ref().len().saturating_sub(n - 1))
        .sum();
    let mut grams: Vec<u32> = Vec::with_capacity(total);
    for key in samples {
        for w in key.as_ref().windows(n) {
            let mut v = 0u32;
            for &b in w {
                v = (v << 8) | b as u32;
            }
            grams.push(v);
        }
    }
    grams.sort_unstable();
    let mut freq: Vec<(u32, u32)> = Vec::new(); // (count, gram)
    for &g in &grams {
        match freq.last_mut() {
            Some(last) if last.1 == g => last.0 += 1,
            _ => freq.push((1, g)),
        }
    }
    drop(grams);
    freq.sort_unstable_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    freq.iter()
        .map(|&(_, g)| g.to_be_bytes()[4 - n..].to_vec())
        .collect()
}

/// 3-Grams / 4-Grams: the most frequent `n`-byte substrings of the samples,
/// as many as fit in a dictionary of `limit` intervals.
///
/// If every sampled `n`-gram fits with room to spare, the rest of the budget
/// goes to the most frequent shorter grams (`n-1`, …, 2 bytes). They only
/// split gap intervals, so a key that leaves the sampled n-grams still gives
/// up two or three bytes per code instead of one.
pub(crate) fn select_ngrams<K: AsRef<[u8]>>(samples: &[K], n: usize, limit: usize) -> Vec<Vec<u8>> {
    debug_assert!(n == 3 || n == 4);
    let mut cands: Vec<Vec<u8>> = Vec::new();
    for order in (2..=n).rev() {
        cands.extend(grams_by_frequency(samples, order));
    }
    let k = fit_prefix(cands.len(), limit, |i| cands[i].clone());
    cands.truncate(k);
    cands
}

/// A repeated substring of the sample text.
#[derive(Clone, Copy)]
struct Candidate {
    pos: u32,
    len: u32,
    freq: u32,
}

impl Candidate {
    fn score(&self) -> u64 {
        self.len as u64 * self.freq as u64
    }
}

/// Every right-maximal repeated substring (length `2..=max_len`) of the
/// sample text with its occurrence count, best `len × freq` first.
///
/// Computed by sorting the (length-capped) suffixes and walking the LCP
/// intervals, which is the suffix-tree view of "all substrings": a substring
/// that is always followed by the same byte is represented by its extension.
fn repeated_substrings(text: &[u8], lim: &[u8]) -> Vec<Candidate> {
    let sub = |p: u32| -> &[u8] { &text[p as usize..p as usize + lim[p as usize] as usize] };
    // Sort (8-byte big-endian head, position); the head settles most comparisons.
    let mut sa: Vec<(u64, u32)> = (0..text.len() as u32)
        .map(|p| {
            let s = sub(p);
            let mut head = [0u8; 8];
            let k = s.len().min(8);
            head[..k].copy_from_slice(&s[..k]);
            (u64::from_be_bytes(head), p)
        })
        .collect();
    sa.sort_unstable_by(|a, b| a.0.cmp(&b.0).then_with(|| sub(a.1).cmp(sub(b.1))));

    let m = sa.len();
    let mut cands = Vec::new();
    let mut stack: Vec<(u32, u32)> = vec![(0, 0)]; // (lcp, left bound)
    for i in 1..=m {
        let cur = if i < m {
            let (a, b) = (sub(sa[i - 1].1), sub(sa[i].1));
            a.iter().zip(b).take_while(|(x, y)| x == y).count() as u32
        } else {
            0
        };
        let mut lb = (i - 1) as u32;
        while cur < stack.last().unwrap().0 {
            let (len, start) = stack.pop().unwrap();
            if len >= 2 {
                cands.push(Candidate {
                    pos: sa[start as usize].1,
                    len,
                    freq: i as u32 - start,
                });
            }
            lb = start;
        }
        if cur > stack.last().unwrap().0 {
            stack.push((cur, lb));
        }
    }
    cands.sort_unstable_by(|a, b| {
        b.score()
            .cmp(&a.score())
            .then(b.len.cmp(&a.len))
            .then_with(|| {
                text[a.pos as usize..][..a.len as usize]
                    .cmp(&text[b.pos as usize..][..b.len as usize])
            })
    });
    cands
}

/// ALM / ALM-Improved symbol selection: the repeated substrings (2 to
/// `max_symbol_len` bytes) with the largest `length × frequency`, as many as
/// fit in a dictionary of `limit` intervals.
///
/// Statistics come from at most `max_stat_bytes` of sample text (every k-th
/// key), which bounds the cost of the suffix sort.
pub(crate) fn select_alm<K: AsRef<[u8]>>(
    samples: &[K],
    limit: usize,
    max_symbol_len: usize,
    max_stat_bytes: usize,
) -> Vec<Vec<u8>> {
    let total: usize = samples.iter().map(|k| k.as_ref().len()).sum();
    let stride = total / max_stat_bytes.max(1) + 1;
    let max_len = max_symbol_len.clamp(2, 255);
    let mut text: Vec<u8> = Vec::new();
    // lim[p]: how far a substring starting at p may extend (key end or cap).
    let mut lim: Vec<u8> = Vec::new();
    for key in samples.iter().step_by(stride) {
        let key = key.as_ref();
        if text.len() + key.len() >= u32::MAX as usize {
            break;
        }
        text.extend_from_slice(key);
        lim.extend((0..key.len()).map(|j| (key.len() - j).min(max_len) as u8));
    }
    let cands = repeated_substrings(&text, &lim);
    let sym = |c: &Candidate| -> Vec<u8> { text[c.pos as usize..][..c.len as usize].to_vec() };
    let k = fit_prefix(cands.len(), limit, |i| sym(&cands[i]));
    cands[..k].iter().map(sym).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ngram_selection_respects_limit() {
        // Pseudo-random lowercase text: far more distinct n-grams than any limit below.
        let mut state = 0x2545F4914F6CDD1Du64;
        let samples: Vec<String> = (0..2000)
            .map(|_| {
                (0..24)
                    .map(|_| {
                        state ^= state << 13;
                        state ^= state >> 7;
                        state ^= state << 17;
                        (b'a' + (state % 26) as u8) as char
                    })
                    .collect()
            })
            .collect();
        for n in [3, 4] {
            for limit in [256, 300, 1000, 5000] {
                let syms = select_ngrams(&samples, n, limit);
                let layout = Layout::from_symbols(&syms);
                assert!(layout.len() <= limit, "{} > {limit}", layout.len());
                assert!(
                    syms.iter().all(|s| s.len() == n),
                    "plenty of n-grams: no shorter ones expected"
                );
                if limit >= 1000 {
                    assert!(
                        layout.len() > limit / 2,
                        "limit {limit} poorly used: {}",
                        layout.len()
                    );
                }
            }
        }
    }

    #[test]
    fn repeated_substrings_counts() {
        // "abab" + "abc": "ab" occurs 3 times, "aba"/"bab" once (not repeated).
        let text = b"abababc";
        let lim = [4u8, 3, 2, 1, 3, 2, 1];
        let cands = repeated_substrings(text, &lim);
        let get = |s: &[u8]| {
            cands
                .iter()
                .find(|c| &text[c.pos as usize..][..c.len as usize] == s)
                .map(|c| c.freq)
        };
        assert_eq!(get(b"ab"), Some(3));
        assert_eq!(get(b"aba"), None);
        assert!(cands.iter().all(|c| c.len >= 2 && c.freq >= 2));
    }

    #[test]
    fn alm_selection_respects_limit() {
        let samples: Vec<String> = (0..3000)
            .map(|i| {
                format!(
                    "http://www.site{}.com/path/{}/index.html",
                    i % 37,
                    i * 31 % 1000
                )
            })
            .collect();
        for limit in [256, 400, 2000] {
            let syms = select_alm(&samples, limit, 16, 1 << 20);
            let layout = Layout::from_symbols(&syms);
            assert!(layout.len() <= limit, "{} > {limit}", layout.len());
        }
        let syms = select_alm(&samples, 2000, 16, 1 << 20);
        assert!(
            syms.iter().any(|s| s.len() >= 8),
            "expected long symbols such as 'http://www.'"
        );
    }
}
