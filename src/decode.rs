//! Decoding.
//!
//! Because the codes are prefix-free *and* increasing, the left-aligned code
//! words form a sorted list and the next code in the stream is simply the
//! largest one that is `<=` the next 32 bits. Short codes are resolved by one
//! lookup in a table indexed by the leading bits; the rest fall back to a
//! narrow binary search.

use core::fmt;

use crate::dict::Dictionary;

/// The input is not a valid encoding for this dictionary.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DecodeError {
    /// Bit offset at which decoding failed (`usize::MAX` if it does not fit in
    /// a `usize`, which takes a 32-bit target and 512 MiB of input).
    pub bit_offset: usize,
}

impl DecodeError {
    fn at(bit: u64) -> DecodeError {
        DecodeError {
            bit_offset: usize::try_from(bit).unwrap_or(usize::MAX),
        }
    }
}

impl fmt::Display for DecodeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "invalid encoded key at bit {}", self.bit_offset)
    }
}

impl std::error::Error for DecodeError {}

/// Symbols are copied with one fixed-size move of this many bytes; only
/// longer symbols take a second, exact copy.
const COPY: usize = 16;

pub(crate) struct DecodeTable {
    /// Left-aligned codes, strictly increasing.
    la: Box<[u32]>,
    /// Per interval: `symbol offset << 32 | symbol length << 8 | code length`.
    info: Box<[u64]>,
    /// `fast[p]` is the `info` word of the code that every window starting
    /// with the `fast_bits`-bit pattern `p` decodes to, or 0 if those bits do
    /// not settle it.
    fast: Box<[u64]>,
    fast_bits: u32,
    /// `first[p]`: index of the last code `<=` the smallest window starting
    /// with the `index_bits`-bit pattern `p` (0 when there is none).
    first: Box<[u32]>,
    index_bits: u32,
    /// All symbols back to back, followed by `COPY` bytes of padding.
    syms: Box<[u8]>,
}

impl DecodeTable {
    pub(crate) fn build(dict: &Dictionary) -> DecodeTable {
        let n = dict.len();
        let la: Box<[u32]> = (0..n).map(|i| dict.code(i).left_aligned()).collect();

        let mut syms: Vec<u8> = Vec::new();
        let mut info: Vec<u64> = Vec::with_capacity(n);
        for i in 0..n {
            let sym = dict.symbol(i);
            info.push(
                ((syms.len() as u64) << 32) | ((sym.len() as u64) << 8) | dict.code(i).len() as u64,
            );
            syms.extend_from_slice(sym);
        }
        assert!(syms.len() <= u32::MAX as usize);
        syms.resize(syms.len() + COPY, 0);

        // Fast table width: a code of length L is hit with probability about
        // 2^-L, so the Kraft mass of the codes that fit tells how often the
        // table settles a symbol. Take the narrowest table (at least 2^10
        // entries) that covers 95% of it, capped at 2^16 entries (512 KiB).
        let max_len = dict.max_code_len();
        let mut fast_bits = max_len.min(16);
        for bits in 10..fast_bits {
            let mass: f64 = (0..n)
                .map(|i| dict.code(i).len())
                .filter(|&l| l <= bits)
                .map(|l| 0.5f64.powi(l as i32))
                .sum();
            if mass >= 0.95 {
                fast_bits = bits;
                break;
            }
        }
        let mut fast = vec![0u64; 1usize << fast_bits].into_boxed_slice();
        for i in 0..n {
            let len = dict.code(i).len();
            if len <= fast_bits {
                let start = (la[i] >> (32 - fast_bits)) as usize;
                for slot in &mut fast[start..start + (1usize << (fast_bits - len))] {
                    *slot = info[i];
                }
            }
        }

        let index_bits = (usize::BITS - n.leading_zeros()).clamp(8, 16);
        let buckets = 1usize << index_bits;
        let mut first = vec![0u32; buckets + 1].into_boxed_slice();
        let mut i = 0usize;
        for (p, slot) in first.iter_mut().enumerate().take(buckets) {
            let start = (p as u32) << (32 - index_bits);
            while i + 1 < n && la[i + 1] <= start {
                i += 1;
            }
            *slot = i as u32;
        }
        first[buckets] = (n - 1) as u32;
        DecodeTable {
            la,
            info: info.into_boxed_slice(),
            fast,
            fast_bits,
            first,
            index_bits,
            syms: syms.into_boxed_slice(),
        }
    }

    /// Decodes code words from `buf` starting at bit `pos` until `pos`
    /// reaches `stop` or only padding is left, and returns the new position
    /// (`total` when the padding was reached).
    ///
    /// `buf` must hold at least 8 bytes from the byte of every position below
    /// `stop`; `total` is the number of meaningful bits in `buf`; `base` is
    /// added to positions reported in errors. Positions count bits, so they
    /// are `u64`: on 32-bit targets a `usize` could overflow.
    #[inline(always)]
    fn run(
        &self,
        buf: &[u8],
        base: u64,
        mut pos: u64,
        stop: u64,
        total: u64,
        out: &mut Vec<u8>,
    ) -> Result<u64, DecodeError> {
        let fast_shift = 32 - self.fast_bits;
        while pos < stop {
            let byte = (pos >> 3) as usize;
            let v = u64::from_be_bytes(buf[byte..byte + 8].try_into().unwrap());
            let win = ((v << (pos & 7)) >> 32) as u32;
            let mut e = self.fast[(win >> fast_shift) as usize];
            if e == 0 {
                if win < self.la[0] {
                    // Only zero padding (fewer than 8 bits) may remain.
                    if win != 0 || total - pos >= 8 {
                        return Err(DecodeError::at(base + pos));
                    }
                    return Ok(total);
                }
                let p = (win >> (32 - self.index_bits)) as usize;
                let lo = self.first[p] as usize;
                let hi = self.first[p + 1] as usize;
                // Last code in la[lo..=hi] that is <= win. la[lo] <= win holds
                // because win >= la[0] and lo is 0 or the predecessor of the
                // bucket start.
                let i = lo + self.la[lo..=hi].partition_point(|&c| c <= win) - 1;
                e = self.info[i];
                // The window may lie in a hole of the code space.
                if (win ^ self.la[i]) >> (32 - (e & 0xff)) != 0 {
                    return Err(DecodeError::at(base + pos));
                }
            }
            let code_len = e & 0xff;
            if pos + code_len > total {
                return Err(DecodeError::at(base + pos));
            }
            let sym_len = ((e >> 8) & 0xff) as usize;
            let off = (e >> 32) as usize;
            if out.capacity() - out.len() < sym_len + COPY {
                out.reserve(sym_len + COPY);
            }
            // SAFETY: `off + sym_len <= syms.len() - COPY` by construction, so
            // both reads stay inside `syms`; the capacity check above leaves
            // room for `max(sym_len, COPY)` bytes after `out.len()`; the two
            // buffers are distinct allocations.
            unsafe {
                let src = self.syms.as_ptr().add(off);
                let dst = out.as_mut_ptr().add(out.len());
                core::ptr::copy_nonoverlapping(src, dst, COPY);
                if sym_len > COPY {
                    core::ptr::copy_nonoverlapping(src, dst, sym_len);
                }
                out.set_len(out.len() + sym_len);
            }
            pos += code_len;
        }
        Ok(pos)
    }

    pub(crate) fn decode(&self, enc: &[u8], out: &mut Vec<u8>) -> Result<(), DecodeError> {
        let total = enc.len() as u64 * 8;
        let mut pos = 0u64;
        if enc.len() >= 8 {
            // Positions whose 8-byte window lies entirely inside `enc`.
            let stop = (enc.len() as u64 - 8) * 8 + 1;
            pos = self.run(enc, 0, 0, stop, total, out)?;
        }
        if pos < total {
            // The last few bytes: decode from a zero-padded copy.
            let b0 = pos >> 3;
            let rest = &enc[b0 as usize..];
            let mut tail = [0u8; 16];
            tail[..rest.len()].copy_from_slice(rest);
            let tail_bits = rest.len() as u64 * 8;
            self.run(&tail, b0 * 8, pos - b0 * 8, tail_bits, tail_bits, out)?;
        }
        Ok(())
    }

    pub(crate) fn memory_usage(&self) -> usize {
        self.la.len() * 4
            + self.info.len() * 8
            + self.fast.len() * 8
            + self.first.len() * 4
            + self.syms.len()
    }
}
