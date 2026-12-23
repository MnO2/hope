//! Interval layouts: how the string axis is cut into dictionary intervals.
//!
//! A layout is a sorted list of *boundaries* `b_0 < b_1 < … < b_{n-1}`.
//! Interval `i` is `[b_i, b_{i+1})` (the last one is unbounded above) and its
//! *symbol* is the first `sym_len[i]` bytes of `b_i`, which must be a prefix of
//! every string in the interval.

use core::cmp::Ordering;

/// Boundaries and symbol lengths, without codes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Layout {
    pub(crate) blob: Vec<u8>,
    /// `n + 1` offsets into `blob`.
    pub(crate) offs: Vec<u32>,
    pub(crate) sym_len: Vec<u8>,
}

impl Layout {
    pub(crate) fn with_capacity(n: usize, bytes: usize) -> Layout {
        let mut offs = Vec::with_capacity(n + 1);
        offs.push(0);
        Layout {
            blob: Vec::with_capacity(bytes),
            offs,
            sym_len: Vec::with_capacity(n),
        }
    }

    #[inline]
    pub(crate) fn len(&self) -> usize {
        self.sym_len.len()
    }

    #[inline]
    pub(crate) fn boundary(&self, i: usize) -> &[u8] {
        &self.blob[self.offs[i] as usize..self.offs[i + 1] as usize]
    }

    pub(crate) fn push(&mut self, boundary: &[u8], sym_len: u8) {
        self.blob.extend_from_slice(boundary);
        self.offs.push(self.blob.len() as u32);
        self.sym_len.push(sym_len);
    }

    /// Gives back spare capacity, for a layout whose size was not known ahead.
    pub(crate) fn shrink_to_fit(&mut self) {
        self.blob.shrink_to_fit();
        self.offs.shrink_to_fit();
        self.sym_len.shrink_to_fit();
    }

    /// Index of the interval containing `key` (which must not be empty): the
    /// last boundary that is `<= key`. Plain binary search; this is the
    /// reference the fast lookup structures are tested against.
    pub(crate) fn lookup(&self, key: &[u8]) -> usize {
        debug_assert!(!key.is_empty());
        let (mut lo, mut hi) = (0usize, self.len());
        while lo < hi {
            let mid = lo + (hi - lo) / 2;
            if self.boundary(mid) <= key {
                lo = mid + 1;
            } else {
                hi = mid;
            }
        }
        lo.saturating_sub(1)
    }

    /// Single-Char: one interval per byte value.
    pub(crate) fn single_char() -> Layout {
        let mut l = Layout::with_capacity(256, 256);
        for c in 0..=255u8 {
            l.push(&[c], 1);
        }
        l
    }

    /// Double-Char: for every first byte `c1`, one interval for the key that
    /// ends right after `c1`, then one per pair `c1 c2`. Interval index is
    /// `c1 * 257` for the lone byte and `c1 * 257 + 1 + c2` for a pair.
    pub(crate) fn double_char() -> Layout {
        let mut l = Layout::with_capacity(DOUBLE_CHAR_INTERVALS, 2 * DOUBLE_CHAR_INTERVALS);
        for c1 in 0..=255u8 {
            l.push(&[c1], 1);
            for c2 in 0..=255u8 {
                l.push(&[c1, c2], 2);
            }
        }
        l
    }

    /// Builds the layout induced by a set of selected symbols.
    ///
    /// Every selected symbol `s` owns the range `[s, succ(s))`; the cut points
    /// are all `s`, all `succ(s)` and every one-byte string (so that no
    /// interval straddles two first bytes). Each interval's symbol is the
    /// longest prefix shared by all of its strings, so a key that starts with
    /// a selected symbol always consumes at least that symbol.
    pub(crate) fn from_symbols<S: AsRef<[u8]>>(symbols: &[S]) -> Layout {
        let bounds = boundaries_from_symbols(symbols);
        let bytes = bounds.iter().map(|b| b.len()).sum();
        let mut l = Layout::with_capacity(bounds.len(), bytes);
        for (i, b) in bounds.iter().enumerate() {
            let next = bounds.get(i + 1).map(|v| v.as_slice());
            l.push(b, common_prefix_len(b, next));
        }
        l
    }
}

/// Number of intervals in the Double-Char layout.
pub(crate) const DOUBLE_CHAR_INTERVALS: usize = 256 * 257;

/// Longest boundary a dictionary may hold, in bytes.
pub(crate) const MAX_BOUNDARY_LEN: usize = 255;

/// Sorted, de-duplicated cut points for a set of selected symbols.
pub(crate) fn boundaries_from_symbols<S: AsRef<[u8]>>(symbols: &[S]) -> Vec<Vec<u8>> {
    let mut bounds: Vec<Vec<u8>> = Vec::with_capacity(symbols.len() * 2 + 256);
    for c in 0..=255u8 {
        bounds.push(vec![c]);
    }
    for s in symbols {
        let s = s.as_ref();
        assert!(
            !s.is_empty() && s.len() <= MAX_BOUNDARY_LEN,
            "symbol length out of range"
        );
        bounds.push(s.to_vec());
        if let Some(succ) = prefix_succ(s) {
            bounds.push(succ);
        }
    }
    bounds.sort_unstable();
    bounds.dedup();
    bounds
}

/// The least string greater than every string that has `s` as a prefix, or
/// `None` when there is none (`s` is empty or all `0xFF`).
pub(crate) fn prefix_succ(s: &[u8]) -> Option<Vec<u8>> {
    let mut m = s.len();
    while m > 0 && s[m - 1] == 0xFF {
        m -= 1;
    }
    if m == 0 {
        return None;
    }
    let mut out = s[..m].to_vec();
    out[m - 1] += 1;
    Some(out)
}

/// `next <= prefix_succ(sym)`, with a missing successor read as +infinity.
/// Allocation-free form of the check; it holds exactly when every string in
/// `[sym, next)` has `sym` as a prefix.
pub(crate) fn le_prefix_succ(next: &[u8], sym: &[u8]) -> bool {
    let mut m = sym.len();
    while m > 0 && sym[m - 1] == 0xFF {
        m -= 1;
    }
    if m == 0 {
        return true;
    }
    let k = next.len().min(m - 1);
    match next[..k].cmp(&sym[..k]) {
        Ordering::Less => true,
        Ordering::Greater => false,
        Ordering::Equal => {
            if next.len() < m {
                // `next` is a proper prefix of the successor.
                return true;
            }
            match next[m - 1].cmp(&(sym[m - 1] + 1)) {
                Ordering::Less => true,
                Ordering::Greater => false,
                Ordering::Equal => next.len() == m,
            }
        }
    }
}

/// Whether `prefix_succ(sym)` is `None`.
pub(crate) fn prefix_succ_is_none(sym: &[u8]) -> bool {
    sym.iter().all(|&b| b == 0xFF)
}

/// Length of the longest prefix of `b` shared by every string in
/// `[b, next)` (`next = None` means the interval is unbounded). Returns 0
/// only if the interval has no common first byte, which cannot happen when
/// every one-byte string is a boundary.
pub(crate) fn common_prefix_len(b: &[u8], next: Option<&[u8]>) -> u8 {
    let mut k = b.len().min(MAX_BOUNDARY_LEN);
    while k > 0 {
        let ok = match next {
            Some(nb) => le_prefix_succ(nb, &b[..k]),
            None => prefix_succ_is_none(&b[..k]),
        };
        if ok {
            break;
        }
        k -= 1;
    }
    k as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefix_succ_basics() {
        assert_eq!(prefix_succ(b"ab"), Some(b"ac".to_vec()));
        assert_eq!(prefix_succ(&[1, 255, 255]), Some(vec![2]));
        assert_eq!(prefix_succ(&[255, 255]), None);
        assert_eq!(prefix_succ(&[]), None);
    }

    #[test]
    fn le_prefix_succ_matches_allocating_version() {
        let alphabet = [0u8, 1, 97, 254, 255];
        let mut strings: Vec<Vec<u8>> = vec![vec![]];
        for &a in &alphabet {
            strings.push(vec![a]);
            for &b in &alphabet {
                strings.push(vec![a, b]);
                for &c in &alphabet {
                    strings.push(vec![a, b, c]);
                }
            }
        }
        for sym in &strings {
            for next in &strings {
                let expect = match prefix_succ(sym) {
                    None => true,
                    Some(t) => next.as_slice() <= t.as_slice(),
                };
                assert_eq!(
                    le_prefix_succ(next, sym),
                    expect,
                    "next={next:?} sym={sym:?}"
                );
            }
        }
    }

    #[test]
    fn layout_from_symbols_nests_intervals() {
        let l = Layout::from_symbols(&[b"the".as_slice(), b"there", b"ing"]);
        let find = |b: &[u8]| (0..l.len()).find(|&i| l.boundary(i) == b).unwrap();
        // [the, there) -> "the"; [there, therf) -> "there"; [therf, thf) -> "the"
        assert_eq!(l.sym_len[find(b"the")], 3);
        assert_eq!(l.sym_len[find(b"there")], 5);
        assert_eq!(l.sym_len[find(b"therf")], 3);
        // the gap after "ing" up to "j" only shares "i"
        assert_eq!(l.sym_len[find(b"inh")], 1);
        assert_eq!(l.lookup(b"thereafter"), find(b"there"));
        assert_eq!(l.lookup(b"these"), find(b"therf"));
        assert_eq!(l.lookup(b"th"), find(b"t"));
        assert_eq!(l.len(), 256 + 6);
    }

    #[test]
    fn fixed_layouts() {
        let s = Layout::single_char();
        assert_eq!(s.len(), 256);
        let d = Layout::double_char();
        assert_eq!(d.len(), DOUBLE_CHAR_INTERVALS);
        assert_eq!(d.boundary(97 * 257), b"a");
        assert_eq!(d.boundary(97 * 257 + 1 + 98), b"ab");
        assert_eq!(d.lookup(b"ab"), 97 * 257 + 1 + 98);
        assert_eq!(d.lookup(b"a"), 97 * 257);
        assert_eq!(d.lookup(b"abc"), 97 * 257 + 1 + 98);
    }
}
