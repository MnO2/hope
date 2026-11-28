//! Code words and order-preserving prefix-code construction.
//!
//! HOPE needs codes that are *alphabetic*: when the dictionary intervals are
//! listed in key order, their code words must be strictly increasing and no
//! code word may be a prefix of another. Any binary tree whose leaves are the
//! intervals in order gives such a code; the Hu-Tucker tree is the one with the
//! smallest expected code length. We compute its leaf depths with the
//! Garsia–Wachs algorithm, which yields the same optimal cost.

use core::fmt;

/// Longest code word, in bits, that a dictionary may contain.
pub const MAX_CODE_LEN: u32 = 32;

/// A code word of `1..=32` bits.
///
/// The bits are kept right-aligned; [`Code::left_aligned`] gives the form that
/// compares in code order.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Code {
    bits: u32,
    len: u8,
}

impl Code {
    /// Creates a code word from its `len` low bits. Returns `None` when `len`
    /// is outside `1..=32` or `bits` does not fit in `len` bits.
    pub const fn new(bits: u32, len: u32) -> Option<Code> {
        if len == 0 || len > MAX_CODE_LEN {
            return None;
        }
        if len < 32 && (bits >> len) != 0 {
            return None;
        }
        Some(Code {
            bits,
            len: len as u8,
        })
    }

    /// The code word, right-aligned.
    #[inline]
    pub const fn bits(self) -> u32 {
        self.bits
    }

    /// Number of bits in the code word.
    #[allow(clippy::len_without_is_empty)]
    #[inline]
    pub const fn len(self) -> u32 {
        self.len as u32
    }

    /// The code word shifted so that its first bit is bit 31.
    #[inline]
    pub const fn left_aligned(self) -> u32 {
        self.bits << (32 - self.len as u32)
    }

    /// Whether `self` is a (possibly equal) prefix of `other`.
    #[inline]
    pub fn is_prefix_of(self, other: Code) -> bool {
        self.len <= other.len && (other.bits >> (other.len - self.len)) == self.bits
    }

    /// Whether `self` comes strictly before `other` *and* neither is a prefix
    /// of the other: there is a bit position, inside both words, where `self`
    /// has 0 and `other` has 1 and the words agree before it.
    ///
    /// This is the relation the Lean development calls `SLt`. It is transitive,
    /// so checking adjacent dictionary entries is enough.
    #[inline]
    pub fn strictly_precedes(self, other: Code) -> bool {
        self.left_aligned() < other.left_aligned() && !self.is_prefix_of(other)
    }

    /// The `i`-th bit, counted from the first (most significant) one.
    #[inline]
    pub fn bit(self, i: u32) -> bool {
        debug_assert!(i < self.len as u32);
        (self.bits >> (self.len as u32 - 1 - i)) & 1 == 1
    }
}

impl fmt::Debug for Code {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

impl fmt::Display for Code {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        for i in 0..self.len as u32 {
            f.write_str(if self.bit(i) { "1" } else { "0" })?;
        }
        Ok(())
    }
}

/// One combination step of the Garsia–Wachs first phase: merge `t[k-1]` and
/// `t[k]`, move the result left past every smaller element, then keep merging
/// while the freshly placed element makes an earlier pair right-minimal.
///
/// This is the classic recursive routine with the recursion turned into an
/// explicit stack (`pending`), so adversarial inputs cannot overflow the call
/// stack.
fn combine(
    t: &mut Vec<(u64, u32)>,
    k0: usize,
    n: usize,
    left: &mut Vec<u32>,
    right: &mut Vec<u32>,
    pending: &mut Vec<usize>,
) {
    debug_assert!(pending.is_empty());
    let mut k = k0;
    loop {
        let w = t[k - 1].0 + t[k].0;
        let id = (n + left.len()) as u32;
        left.push(t[k - 1].1);
        right.push(t[k].1);
        t.remove(k);
        let mut j = k - 1;
        while j > 0 && t[j - 1].0 < w {
            t[j] = t[j - 1];
            j -= 1;
        }
        t[j] = (w, id);
        loop {
            if j >= 2 && t[j].0 >= t[j - 2].0 {
                pending.push(t.len() - j);
                k = j - 1;
                break;
            }
            match pending.pop() {
                None => return,
                Some(d) => j = t.len() - d,
            }
        }
    }
}

/// Leaf depths of an optimal alphabetic binary tree for `weights`
/// (Garsia–Wachs). The depth of a single leaf is 0.
///
/// The working list is "2-decreasing", so with positive integer weights of
/// total `W` it never holds more than `2·sqrt(W)` elements; the running time
/// is `O(n·sqrt(W))` in the worst case and close to linear on real data.
pub(crate) fn alphabetic_depths(weights: &[u64]) -> Vec<u32> {
    let n = weights.len();
    if n == 0 {
        return Vec::new();
    }
    if n == 1 {
        return vec![0];
    }
    let mut left: Vec<u32> = Vec::with_capacity(n - 1);
    let mut right: Vec<u32> = Vec::with_capacity(n - 1);
    let mut t: Vec<(u64, u32)> = Vec::new();
    let mut pending: Vec<usize> = Vec::new();

    for (i, &w) in weights.iter().enumerate() {
        t.push((w, i as u32));
        while t.len() >= 3 && t[t.len() - 3].0 <= t[t.len() - 1].0 {
            let k = t.len() - 2;
            combine(&mut t, k, n, &mut left, &mut right, &mut pending);
        }
    }
    while t.len() > 1 {
        let k = t.len() - 1;
        combine(&mut t, k, n, &mut left, &mut right, &mut pending);
    }

    let mut depth = vec![0u32; n];
    let mut stack = vec![((2 * n - 2) as u32, 0u32)];
    while let Some((id, d)) = stack.pop() {
        let id = id as usize;
        if id < n {
            depth[id] = d;
        } else {
            stack.push((left[id - n], d + 1));
            stack.push((right[id - n], d + 1));
        }
    }
    depth
}

/// Turns the leaf depths of a complete alphabetic tree into code words, left
/// to right. Returns `None` when the depths do not describe such a tree or a
/// depth is outside `1..=32`.
pub(crate) fn codes_from_depths(depths: &[u32]) -> Option<Vec<Code>> {
    let (&first, rest) = depths.split_first()?;
    if first == 0 || first > MAX_CODE_LEN {
        return None;
    }
    let mut out = Vec::with_capacity(depths.len());
    let mut code: u64 = 0;
    let mut prev = first;
    out.push(Code {
        bits: 0,
        len: first as u8,
    });
    for &d in rest {
        if d == 0 || d > MAX_CODE_LEN {
            return None;
        }
        code += 1;
        if d >= prev {
            code <<= d - prev;
        } else {
            let s = prev - d;
            if code & ((1u64 << s) - 1) != 0 {
                return None;
            }
            code >>= s;
        }
        if code >> d != 0 {
            return None;
        }
        out.push(Code {
            bits: code as u32,
            len: d as u8,
        });
        prev = d;
    }
    if code + 1 != 1u64 << prev {
        return None;
    }
    Some(out)
}

/// Optimal order-preserving prefix codes (Hu-Tucker codes) for symbols with
/// the given weights, listed in symbol order.
///
/// The returned codes are strictly increasing, prefix-free, at most
/// [`MAX_CODE_LEN`] bits long, and **every code contains a 1 bit**: the
/// all-zero code is reserved by planting a zero-weight sentinel leaf in front
/// of the first symbol. That reservation is what makes zero-padded encodings
/// compare correctly as plain byte strings.
///
/// Zero weights are treated as 1. If the optimal tree would be deeper than
/// [`MAX_CODE_LEN`], the weights are flattened (halved, rounding up) until it
/// fits; this costs a little compression on extremely skewed inputs and never
/// affects correctness.
///
/// # Panics
///
/// Panics if there are 2^30 or more weights.
pub fn hu_tucker_codes(weights: &[u64]) -> Vec<Code> {
    let n = weights.len();
    if n == 0 {
        return Vec::new();
    }
    assert!(n < (1usize << 30), "too many symbols");
    // Keep the total small enough that sums cannot overflow and the
    // Garsia–Wachs working list stays short.
    let total: u128 = weights.iter().map(|&w| w.max(1) as u128).sum();
    let shift = (128 - total.leading_zeros()).saturating_sub(32);
    let mut w = Vec::with_capacity(n + 1);
    w.push(0u64); // sentinel: takes the all-zero code
    w.extend(weights.iter().map(|&x| (x.max(1) >> shift).max(1)));
    loop {
        let depths = alphabetic_depths(&w);
        if depths.iter().all(|&d| d <= MAX_CODE_LEN) {
            let codes = codes_from_depths(&depths)
                .expect("Garsia-Wachs depths always describe a complete alphabetic tree");
            return codes[1..].to_vec();
        }
        for x in &mut w[1..] {
            *x = (*x).div_ceil(2);
        }
    }
}

/// Fixed-length order-preserving codes for `n` symbols: symbol `i` gets the
/// number `i + 1` written in `ceil(log2(n + 1))` bits, so no code is all zeros.
///
/// # Panics
///
/// Panics if `n` is `u32::MAX` or more.
pub fn fixed_len_codes(n: usize) -> Vec<Code> {
    assert!(n < u32::MAX as usize, "too many symbols");
    if n == 0 {
        return Vec::new();
    }
    let len = (32 - (n as u32).leading_zeros()) as u8;
    (0..n)
        .map(|i| Code {
            bits: i as u32 + 1,
            len,
        })
        .collect()
}

/// Maps raw access counts to Hu-Tucker weights: frequencies are rescaled to a
/// total of about 2^24 and every symbol gets a floor of 1, so unseen intervals
/// still receive a (long) code and the tree depth stays bounded.
pub(crate) fn weights_from_counts(counts: &[u64]) -> Vec<u64> {
    let total: u128 = counts.iter().map(|&c| c as u128).sum::<u128>().max(1);
    counts
        .iter()
        .map(|&c| (((c as u128) << 24) / total) as u64 + 1)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Rng(u64);
    impl Rng {
        fn next(&mut self) -> u64 {
            self.0 ^= self.0 << 13;
            self.0 ^= self.0 >> 7;
            self.0 ^= self.0 << 17;
            self.0
        }
    }

    /// O(n^3) dynamic program for the cost of an optimal alphabetic tree.
    fn optimal_cost(w: &[u64]) -> u64 {
        let n = w.len();
        let mut pre = vec![0u64; n + 1];
        for i in 0..n {
            pre[i + 1] = pre[i] + w[i];
        }
        let mut c = vec![vec![0u64; n]; n];
        for len in 2..=n {
            for i in 0..=n - len {
                let j = i + len - 1;
                let mut best = u64::MAX;
                for k in i..j {
                    best = best.min(c[i][k] + c[k + 1][j]);
                }
                c[i][j] = best + pre[j + 1] - pre[i];
            }
        }
        c[0][n - 1]
    }

    fn cost(w: &[u64], depths: &[u32]) -> u64 {
        w.iter().zip(depths).map(|(&w, &d)| w * d as u64).sum()
    }

    #[test]
    fn garsia_wachs_is_optimal_and_alphabetic() {
        let mut rng = Rng(0x9E3779B97F4A7C15);
        for round in 0..4000 {
            let n = 2 + (rng.next() % 24) as usize;
            let range = [2u64, 5, 100, 1_000_000][round % 4];
            let w: Vec<u64> = (0..n).map(|_| rng.next() % range).collect();
            let depths = alphabetic_depths(&w);
            assert_eq!(cost(&w, &depths), optimal_cost(&w), "weights {w:?}");
            // The depth sequence must be realisable as an alphabetic tree.
            if depths.iter().all(|&d| d <= MAX_CODE_LEN) {
                let codes = codes_from_depths(&depths).expect("alphabetic");
                for p in codes.windows(2) {
                    assert!(p[0].strictly_precedes(p[1]));
                }
            }
        }
    }

    #[test]
    fn hu_tucker_codes_are_valid() {
        let mut rng = Rng(42);
        for round in 0..300 {
            let n = 1 + (rng.next() % 600) as usize;
            let w: Vec<u64> = match round % 5 {
                0 => (0..n).map(|_| rng.next() % 3).collect(),
                1 => (0..n as u64).map(|i| 1u64 << (i % 60)).collect(),
                2 => (0..n as u64).rev().collect(),
                3 => (0..n as u64).collect(),
                _ => (0..n).map(|_| rng.next() >> (rng.next() % 64)).collect(),
            };
            let codes = hu_tucker_codes(&w);
            assert_eq!(codes.len(), n);
            for c in &codes {
                assert!(c.len() >= 1 && c.len() <= MAX_CODE_LEN);
                assert!(c.bits() != 0, "code must contain a 1 bit");
            }
            for p in codes.windows(2) {
                assert!(p[0].strictly_precedes(p[1]), "{} !< {}", p[0], p[1]);
            }
        }
    }

    #[test]
    fn extreme_skew_is_length_limited() {
        // Fibonacci-like weights force a degenerate (deep) optimal tree.
        let mut w = vec![1u64, 1];
        for i in 2..80 {
            let next = w[i - 1].saturating_add(w[i - 2]);
            w.push(next);
        }
        let codes = hu_tucker_codes(&w);
        assert!(codes
            .iter()
            .all(|c| c.len() <= MAX_CODE_LEN && c.bits() != 0));
        for p in codes.windows(2) {
            assert!(p[0].strictly_precedes(p[1]));
        }
    }

    #[test]
    fn large_inputs_finish_quickly() {
        // Decreasing weights are the slow case for the simple working list.
        let n = 70_000u64;
        let w: Vec<u64> = (0..n).map(|i| n - i).collect();
        let codes = hu_tucker_codes(&weights_from_counts(&w));
        assert_eq!(codes.len(), n as usize);
        let w: Vec<u64> = vec![0; 300_000];
        let codes = hu_tucker_codes(&weights_from_counts(&w));
        assert!(codes.iter().all(|c| c.len() <= 20));
    }

    #[test]
    fn fixed_codes() {
        assert_eq!(fixed_len_codes(1)[0].to_string(), "1");
        let c = fixed_len_codes(255);
        assert_eq!(c[0].len(), 8);
        assert_eq!(c[254].bits(), 255);
        assert_eq!(fixed_len_codes(256)[0].len(), 9);
        for p in fixed_len_codes(1000).windows(2) {
            assert!(p[0].strictly_precedes(p[1]));
        }
    }

    #[test]
    fn code_relations() {
        let a = Code::new(0b01, 2).unwrap();
        let b = Code::new(0b011, 3).unwrap();
        let c = Code::new(0b1, 1).unwrap();
        assert!(a.is_prefix_of(b));
        assert!(!a.strictly_precedes(b));
        assert!(a.strictly_precedes(c));
        assert!(b.strictly_precedes(c));
        assert!(!c.strictly_precedes(a));
        assert!(Code::new(4, 2).is_none());
        assert!(Code::new(0, 0).is_none());
        assert!(Code::new(u32::MAX, 32).is_some());
    }
}
