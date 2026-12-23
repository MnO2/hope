//! The encoder's hot loops.
//!
//! Every dictionary entry is packed into one `u64`:
//!
//! ```text
//!   63 ........ 32 | 31 .. 16 | 15 ..... 8 | 7 ...... 0
//!   code, left-    |  unused  | symbol     | code length
//!   aligned        |          | length     | in bits
//! ```
//!
//! so one load gives everything a step needs. Codes are appended to a 64-bit
//! accumulator and whole bytes are flushed with a single unconditional
//! unaligned store per symbol: no branch depends on the data.

use crate::code::Code;
use crate::trie::Trie;

const CODE_MASK: u64 = 0xFFFF_FFFF_0000_0000;

/// Bytes of slack the output buffer needs past the last byte written.
pub(crate) const WRITE_SLACK: usize = 8;

#[inline]
pub(crate) fn pack_entry(code: Code, sym_len: u8) -> u64 {
    ((code.left_aligned() as u64) << 32) | ((sym_len as u64) << 8) | code.len() as u64
}

/// Appends code words to a raw byte buffer, most significant bit first.
///
/// Invariants between calls: `nbits < 8`; the top `nbits` bits of `acc` are
/// pending output and the rest are zero; at least [`WRITE_SLACK`] bytes are
/// writable at `p`.
struct BitWriter {
    p: *mut u8,
    acc: u64,
    nbits: u32,
}

impl BitWriter {
    /// # Safety
    /// `e` must be a packed entry (code length `1..=32`) and 8 bytes must be
    /// writable at `self.p`. Advances `p` by at most 4 bytes.
    #[inline(always)]
    unsafe fn put(&mut self, e: u64) {
        self.acc |= (e & CODE_MASK) >> self.nbits;
        self.nbits += (e & 0xff) as u32;
        // SAFETY: the caller guarantees 8 writable bytes at `p`.
        unsafe { core::ptr::write_unaligned(self.p as *mut u64, self.acc.to_be()) };
        // SAFETY: nbits <= 7 + 32, so this moves at most 4 bytes forward,
        // inside the region the caller reserved.
        self.p = unsafe { self.p.add((self.nbits >> 3) as usize) };
        self.acc <<= self.nbits & !7;
        self.nbits &= 7;
    }
}

/// The lookup structure behind a [`crate::Hope`] encoder.
// One value per encoder, never moved around: the size gap between variants is harmless.
#[allow(clippy::large_enum_variant)]
pub(crate) enum Fast {
    /// Single-Char: one entry per byte.
    Single(Box<[u64; 256]>),
    /// Double-Char: entry `c1 * 257` for a trailing byte, `c1 * 257 + 1 + c2`
    /// for a pair.
    Double(Box<[u64]>),
    /// Any other dictionary: predecessor search, then the entry table.
    /// `sym_len` repeats the symbol lengths in a compact array: the position
    /// of the next lookup depends only on it, not on the wider entry load.
    Trie {
        trie: Trie,
        sym_len: Box<[u8]>,
        entries: Box<[u64]>,
    },
}

impl Fast {
    /// Encodes `key` into the buffer at `base`, returning the number of bits
    /// written (as `u64`: on 32-bit targets it may not fit in a `usize`). The
    /// bytes holding those bits are fully initialised; padding bits in the
    /// last byte are zero.
    ///
    /// # Safety
    /// `base` must be valid for writes of `key.len() * 4 + WRITE_SLACK` bytes
    /// (each key byte yields at most one 32-bit code).
    #[inline]
    pub(crate) unsafe fn encode(&self, key: &[u8], base: *mut u8) -> u64 {
        let mut w = BitWriter {
            p: base,
            acc: 0,
            nbits: 0,
        };
        // SAFETY (all `put` calls below): every iteration consumes at least
        // one key byte and advances `p` by at most 4 bytes, so `p` stays
        // within `key.len() * 4` of `base` and 8 more bytes are writable.
        match self {
            Fast::Single(table) => {
                for &b in key {
                    unsafe { w.put(table[b as usize]) };
                }
            }
            Fast::Double(table) => {
                debug_assert_eq!(table.len(), crate::layout::DOUBLE_CHAR_INTERVALS);
                let mut pairs = key.chunks_exact(2);
                for pair in &mut pairs {
                    let idx = pair[0] as usize * 257 + 1 + pair[1] as usize;
                    // SAFETY: idx <= 255 * 257 + 256 < 256 * 257 = table.len().
                    unsafe { w.put(*table.get_unchecked(idx)) };
                }
                if let [last] = pairs.remainder() {
                    unsafe { w.put(table[*last as usize * 257]) };
                }
            }
            Fast::Trie {
                trie,
                sym_len,
                entries,
            } => {
                let mut i = 0usize;
                while i < key.len() {
                    let idx = trie.lookup(&key[i..]);
                    // The symbol length is at least 1 (validated), so this
                    // always makes progress.
                    i += sym_len[idx] as usize;
                    unsafe { w.put(entries[idx]) };
                }
            }
        }
        // The last `put` already stored the pending partial byte (and zeros
        // after it) at `p`.
        (w.p as usize - base as usize) as u64 * 8 + w.nbits as u64
    }

    pub(crate) fn memory_usage(&self) -> usize {
        match self {
            Fast::Single(t) => core::mem::size_of_val(&**t),
            Fast::Double(t) => t.len() * 8,
            Fast::Trie {
                trie,
                sym_len,
                entries,
            } => trie.memory_usage() + sym_len.len() + entries.len() * 8,
        }
    }
}
