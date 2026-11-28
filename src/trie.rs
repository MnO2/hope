//! Predecessor search over the dictionary boundaries.
//!
//! Given the remaining key `x`, the encoder needs the index of the last
//! boundary that is `<= x`. This structure answers that with a few dependent
//! loads:
//!
//! * a direct table on the first two bytes (`root16`);
//! * below it, a byte-wise trie with one 64-byte node per branching prefix.
//!   A node holds a 256-bit bitmap of the next bytes that occur; `popcount`
//!   turns a key byte into a child rank, and the children of a node sit next
//!   to each other in rank order, so descending costs one cache line;
//! * runs of bytes shared by everything below a node are compared in one go
//!   (path compression), which keeps long ALM symbols cheap;
//! * nodes whose children are all complete boundaries ("dense" nodes — the
//!   last level of an n-gram dictionary) answer straight from the rank.
//!
//! Every way of leaving the trie has a precomputed answer, so the search
//! never backtracks.

use core::cmp::Ordering;

use crate::layout::Layout;

/// One trie node, exactly one cache line.
///
/// The node stands for the boundaries `[lo, hi)`, which share a prefix `P`;
/// the last `skip` bytes of `P` are the node's label (checked on entry), the
/// bytes before that were matched on the way down.
#[repr(C, align(64))]
#[derive(Clone, Copy, Default)]
struct Node {
    /// Bit `c` is set when some boundary below continues `P` with byte `c`.
    bitmap: [u64; 4],
    /// Number of set bits in the bitmap words before each word.
    cum: [u8; 4],
    /// Non-zero when every child is a single boundary ending right there
    /// (`P·c`); such children have no nodes of their own.
    dense: u8,
    /// Length of the label.
    skip: u8,
    _pad: u16,
    /// Index of the first child node (children are contiguous, in byte order).
    child_base: u32,
    /// Answer when the key is exactly `P`. The children's boundaries start
    /// right after it, so a dense node answers byte `c` with `eok + rank(c)`.
    eok: u32,
    /// `lo - 1`: answer for keys that sort before everything below this node.
    pred: u32,
    /// `hi - 1`: answer for keys that sort after everything below this node.
    last: u32,
    /// Offset of the label in the boundary blob.
    skip_off: u32,
}

pub(crate) struct Trie {
    /// `(idx << 1)` for a final answer, `(node << 1) | 1` for a node.
    root16: Box<[u32]>,
    single: [u32; 256],
    nodes: Vec<Node>,
    blob: Vec<u8>,
}

impl Trie {
    /// Builds the search structure for a layout in which every one-byte
    /// string is a boundary (true of every valid dictionary).
    pub(crate) fn build(layout: &Layout) -> Trie {
        let n = layout.len();
        assert!(n < (1 << 30), "dictionary too large");
        let mut t = Trie {
            root16: vec![0u32; 1 << 16].into_boxed_slice(),
            single: [0; 256],
            nodes: Vec::new(),
            blob: layout.blob.clone(),
        };
        let mut i = 0usize;
        for c0 in 0..256usize {
            while i < n && layout.boundary(i) < &[c0 as u8][..] {
                i += 1;
            }
            assert!(
                i < n && layout.boundary(i) == [c0 as u8],
                "every one-byte string must be a boundary"
            );
            t.single[c0] = i as u32;
            i += 1;
            for c1 in 0..256usize {
                let pre = [c0 as u8, c1 as u8];
                let lo = i;
                while i < n && layout.boundary(i).starts_with(&pre) {
                    i += 1;
                }
                t.root16[(c0 << 8) | c1] = match i - lo {
                    // Nothing starts this way: the answer is the boundary before.
                    0 => ((lo - 1) as u32) << 1,
                    1 if layout.boundary(lo).len() == 2 => (lo as u32) << 1,
                    _ => {
                        let id = t.nodes.len();
                        t.nodes.push(Node::default());
                        t.fill_node(layout, id, lo, i, 2);
                        ((id as u32) << 1) | 1
                    }
                };
            }
        }
        debug_assert_eq!(i, n);
        t
    }

    /// Fills node `id` for the boundaries `[lo, hi)`, which all have at least
    /// `d` bytes and agree on them.
    fn fill_node(&mut self, layout: &Layout, id: usize, lo: usize, hi: usize, d: usize) {
        let first_b = layout.boundary(lo);
        let last_b = layout.boundary(hi - 1);
        // Sorted, so what the first and last share is shared by all.
        let skip = first_b[d..]
            .iter()
            .zip(&last_b[d..])
            .take_while(|(a, b)| a == b)
            .count();
        let d = d + skip;
        let has_term = first_b.len() == d;
        let first = lo + has_term as usize;
        let mut node = Node {
            skip: skip as u8,
            skip_off: layout.offs[lo] + (d - skip) as u32,
            eok: (first - 1) as u32,
            pred: (lo - 1) as u32,
            last: (hi - 1) as u32,
            ..Node::default()
        };

        // Children: maximal runs of boundaries sharing the byte at depth `d`.
        let mut groups: Vec<(usize, usize)> = Vec::new();
        let mut dense = true;
        let mut g = first;
        while g < hi {
            let c = layout.boundary(g)[d];
            let mut e = g + 1;
            while e < hi && layout.boundary(e)[d] == c {
                e += 1;
            }
            node.bitmap[(c >> 6) as usize] |= 1u64 << (c & 63);
            dense &= e - g == 1 && layout.boundary(g).len() == d + 1;
            groups.push((g, e));
            g = e;
        }
        let mut acc = 0u32;
        for w in 0..4 {
            node.cum[w] = acc as u8;
            acc += node.bitmap[w].count_ones();
        }
        if dense {
            node.dense = 1;
            self.nodes[id] = node;
        } else {
            let base = self.nodes.len();
            node.child_base = base as u32;
            self.nodes[id] = node;
            self.nodes.resize(base + groups.len(), Node::default());
            for (r, &(s, e)) in groups.iter().enumerate() {
                self.fill_node(layout, base + r, s, e, d + 1);
            }
        }
    }

    /// Index of the last boundary `<= x`. `x` must not be empty.
    #[inline]
    pub(crate) fn lookup(&self, x: &[u8]) -> usize {
        debug_assert!(!x.is_empty());
        if x.len() < 2 {
            return self.single[x[0] as usize] as usize;
        }
        let r = self.root16[((x[0] as usize) << 8) | x[1] as usize];
        if r & 1 == 0 {
            return (r >> 1) as usize;
        }
        let mut node = &self.nodes[(r >> 1) as usize];
        let mut d = 2usize;
        loop {
            let skip = node.skip as usize;
            if skip != 0 {
                let label = &self.blob[node.skip_off as usize..][..skip];
                let rest = &x[d..];
                let m = rest.len().min(skip);
                match rest[..m].cmp(&label[..m]) {
                    Ordering::Less => return node.pred as usize,
                    Ordering::Greater => return node.last as usize,
                    // The key ends inside the label: it is a proper prefix of
                    // everything below, hence smaller.
                    Ordering::Equal if m < skip => return node.pred as usize,
                    Ordering::Equal => d += skip,
                }
            }
            if d == x.len() {
                return node.eok as usize;
            }
            let c = x[d] as usize;
            let w = c >> 6;
            let bit = c & 63;
            let word = node.bitmap[w];
            let below = (word & ((1u64 << bit) - 1)).count_ones() + node.cum[w] as u32;
            let hit = ((word >> bit) & 1) as u32;
            if node.dense != 0 {
                return (node.eok + below + hit) as usize;
            }
            if hit == 0 {
                // Between two children: the answer is the end of the one before.
                return if below == 0 {
                    node.eok as usize
                } else {
                    self.nodes[(node.child_base + below - 1) as usize].last as usize
                };
            }
            node = &self.nodes[(node.child_base + below) as usize];
            d += 1;
        }
    }

    /// Heap bytes used by the search structure.
    pub(crate) fn memory_usage(&self) -> usize {
        self.root16.len() * 4
            + core::mem::size_of_val(&self.single)
            + self.nodes.len() * core::mem::size_of::<Node>()
            + self.blob.len()
    }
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

    fn random_string(rng: &mut Rng, alphabet: &[u8], max_len: usize) -> Vec<u8> {
        let len = 1 + (rng.next() as usize % max_len);
        (0..len)
            .map(|_| alphabet[rng.next() as usize % alphabet.len()])
            .collect()
    }

    #[test]
    fn matches_binary_search() {
        let mut rng = Rng(7);
        let alphabets: [&[u8]; 3] = [&[0, 1, 254, 255], b"abc", &[0, 97, 98, 255]];
        for round in 0..60 {
            let alphabet = alphabets[round % alphabets.len()];
            let nsym = 1 + rng.next() as usize % 200;
            let max_len = 1 + round % 7;
            let symbols: Vec<Vec<u8>> = (0..nsym)
                .map(|_| random_string(&mut rng, alphabet, max_len))
                .collect();
            let layout = Layout::from_symbols(&symbols);
            let trie = Trie::build(&layout);
            // Every boundary, its neighbours, and random probes.
            let mut probes: Vec<Vec<u8>> = Vec::new();
            for i in 0..layout.len() {
                let b = layout.boundary(i).to_vec();
                let mut longer = b.clone();
                longer.push(0);
                probes.push(longer);
                let mut longer = b.clone();
                longer.push(255);
                probes.push(longer);
                if b.len() > 1 {
                    probes.push(b[..b.len() - 1].to_vec());
                }
                probes.push(b);
            }
            for _ in 0..2000 {
                probes.push(random_string(&mut rng, alphabet, max_len + 3));
            }
            for p in &probes {
                assert_eq!(trie.lookup(p), layout.lookup(p), "probe {p:?}");
            }
        }
    }

    #[test]
    fn fixed_layouts() {
        for layout in [Layout::single_char(), Layout::double_char()] {
            let trie = Trie::build(&layout);
            let mut rng = Rng(99);
            for _ in 0..20000 {
                let len = 1 + rng.next() as usize % 4;
                let p: Vec<u8> = (0..len).map(|_| rng.next() as u8).collect();
                assert_eq!(trie.lookup(&p), layout.lookup(&p));
            }
        }
    }
}
