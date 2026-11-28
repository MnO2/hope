//! The dictionary in its plain, checkable form, plus the reference encoder.
//!
//! Everything in this module is written for clarity, not speed: it mirrors the
//! Lean model in `lean/HopeSpec` line by line. The fast encoder in
//! [`crate::Hope`] is tested to agree with it.

use core::fmt;

use crate::code::{Code, MAX_CODE_LEN};
use crate::layout::{le_prefix_succ, prefix_succ_is_none, Layout, MAX_BOUNDARY_LEN};

/// Why a dictionary was rejected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DictError {
    /// The dictionary has no intervals.
    Empty,
    /// The first boundary is not the one-byte string `00`, so some keys would
    /// fall before the first interval.
    FirstBoundary,
    /// A boundary is empty or longer than 255 bytes.
    BoundaryLength {
        /// Index of the offending interval.
        index: usize,
    },
    /// A symbol length is zero or exceeds its boundary's length.
    SymbolLength {
        /// Index of the offending interval.
        index: usize,
    },
    /// Boundaries `index` and `index + 1` are not strictly increasing.
    BoundaryOrder {
        /// Index of the first interval of the offending pair.
        index: usize,
    },
    /// The symbol of interval `index` is not a prefix of every key in it.
    SymbolNotCommonPrefix {
        /// Index of the offending interval.
        index: usize,
    },
    /// The code of interval `index` is all zeros (it must contain a 1 bit).
    ZeroCode {
        /// Index of the offending interval.
        index: usize,
    },
    /// Codes `index` and `index + 1` are not strictly increasing, or one is a
    /// prefix of the other.
    CodeOrder {
        /// Index of the first interval of the offending pair.
        index: usize,
    },
    /// The serialized form is truncated or inconsistent.
    Malformed(&'static str),
}

impl fmt::Display for DictError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            DictError::Empty => write!(f, "dictionary has no intervals"),
            DictError::FirstBoundary => write!(f, "first boundary must be the single byte 0x00"),
            DictError::BoundaryLength { index } => {
                write!(
                    f,
                    "boundary {index} is empty or longer than {MAX_BOUNDARY_LEN} bytes"
                )
            }
            DictError::SymbolLength { index } => {
                write!(f, "symbol length of interval {index} is out of range")
            }
            DictError::BoundaryOrder { index } => {
                write!(
                    f,
                    "boundaries {index} and {} are not strictly increasing",
                    index + 1
                )
            }
            DictError::SymbolNotCommonPrefix { index } => {
                write!(
                    f,
                    "symbol of interval {index} is not a prefix of every key in the interval"
                )
            }
            DictError::ZeroCode { index } => write!(f, "code of interval {index} has no 1 bit"),
            DictError::CodeOrder { index } => {
                write!(
                    f,
                    "codes {index} and {} are not strictly increasing and prefix-free",
                    index + 1
                )
            }
            DictError::Malformed(what) => write!(f, "malformed dictionary: {what}"),
        }
    }
}

impl std::error::Error for DictError {}

/// One dictionary interval, borrowed from a [`Dictionary`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Interval<'a> {
    /// Left boundary: the smallest key in the interval.
    pub boundary: &'a [u8],
    /// The bytes consumed from a key that falls in this interval; always a
    /// non-empty prefix of `boundary`.
    pub symbol: &'a [u8],
    /// The code emitted for this interval.
    pub code: Code,
}

/// A HOPE dictionary: sorted interval boundaries, the symbol each interval
/// consumes and the code it emits.
///
/// A `Dictionary` obtained from this crate always satisfies
/// [`Dictionary::validate`]; that check is exactly the hypothesis of the Lean
/// theorems, so every such dictionary encodes all byte strings, preserves
/// their order and can be decoded.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dictionary {
    layout: Layout,
    codes: Vec<Code>,
}

const MAGIC: &[u8; 4] = b"HOPE";
const FORMAT_VERSION: u8 = 1;
const HEADER_LEN: usize = 16;

impl Dictionary {
    /// Builds a dictionary from `(boundary, symbol_len, code)` triples listed
    /// in key order, and validates it.
    pub fn from_intervals<B, I>(intervals: I) -> Result<Dictionary, DictError>
    where
        B: AsRef<[u8]>,
        I: IntoIterator<Item = (B, usize, Code)>,
    {
        let mut layout = Layout::with_capacity(0, 0);
        let mut codes = Vec::new();
        for (index, (b, sym_len, code)) in intervals.into_iter().enumerate() {
            let b = b.as_ref();
            if b.is_empty() || b.len() > MAX_BOUNDARY_LEN {
                return Err(DictError::BoundaryLength { index });
            }
            if sym_len == 0 || sym_len > b.len() {
                return Err(DictError::SymbolLength { index });
            }
            if layout.blob.len() + b.len() > u32::MAX as usize {
                return Err(DictError::Malformed("dictionary too large"));
            }
            layout.push(b, sym_len as u8);
            codes.push(code);
        }
        let dict = Dictionary { layout, codes };
        dict.validate()?;
        Ok(dict)
    }

    /// Joins a layout with its codes. The caller must validate the result.
    pub(crate) fn from_layout(layout: Layout, codes: Vec<Code>) -> Dictionary {
        assert_eq!(layout.len(), codes.len());
        Dictionary { layout, codes }
    }

    pub(crate) fn layout(&self) -> &Layout {
        &self.layout
    }

    /// Number of intervals (never zero).
    #[allow(clippy::len_without_is_empty)]
    #[inline]
    pub fn len(&self) -> usize {
        self.codes.len()
    }

    /// Left boundary of interval `i`. Panics if `i >= self.len()`.
    #[inline]
    pub fn boundary(&self, i: usize) -> &[u8] {
        self.layout.boundary(i)
    }

    /// Symbol of interval `i`: the bytes a key in that interval gives up.
    /// Panics if `i >= self.len()`.
    #[inline]
    pub fn symbol(&self, i: usize) -> &[u8] {
        &self.layout.boundary(i)[..self.layout.sym_len[i] as usize]
    }

    /// Code of interval `i`. Panics if `i >= self.len()`.
    #[inline]
    pub fn code(&self, i: usize) -> Code {
        self.codes[i]
    }

    /// Interval `i`. Panics if `i >= self.len()`.
    pub fn interval(&self, i: usize) -> Interval<'_> {
        Interval {
            boundary: self.boundary(i),
            symbol: self.symbol(i),
            code: self.code(i),
        }
    }

    /// All intervals in key order.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = Interval<'_>> + '_ {
        (0..self.len()).map(move |i| self.interval(i))
    }

    /// Longest code in the dictionary, in bits.
    pub fn max_code_len(&self) -> u32 {
        self.codes.iter().map(|c| c.len()).max().unwrap_or(0)
    }

    /// Checks the conditions under which encoding is total, strictly
    /// order-preserving and decodable. This is the Rust twin of `Hope.check`
    /// in `lean/HopeSpec`, whose soundness is proved there:
    ///
    /// 1. the first boundary is the single byte `00`;
    /// 2. every symbol is a non-empty prefix of its boundary and every code
    ///    contains a 1 bit;
    /// 3. boundaries are strictly increasing;
    /// 4. adjacent codes are strictly increasing with neither a prefix of the
    ///    other;
    /// 5. each interval ends no later than the last key that still has its
    ///    symbol as a prefix (and the final interval's symbol is all `FF`).
    ///
    /// On top of the Lean conditions it enforces the representation limits of
    /// this crate (boundaries of at most 255 bytes, codes of at most 32 bits).
    pub fn validate(&self) -> Result<(), DictError> {
        let n = self.len();
        if n == 0 {
            return Err(DictError::Empty);
        }
        if self.layout.offs.len() != n + 1 || self.layout.sym_len.len() != n {
            return Err(DictError::Malformed("inconsistent table lengths"));
        }
        if self.boundary(0) != [0u8] {
            return Err(DictError::FirstBoundary);
        }
        for index in 0..n {
            let b = self.boundary(index);
            if b.is_empty() || b.len() > MAX_BOUNDARY_LEN {
                return Err(DictError::BoundaryLength { index });
            }
            let sym_len = self.layout.sym_len[index] as usize;
            if sym_len == 0 || sym_len > b.len() {
                return Err(DictError::SymbolLength { index });
            }
            let code = self.codes[index];
            debug_assert!(code.len() >= 1 && code.len() <= MAX_CODE_LEN);
            if code.bits() == 0 {
                return Err(DictError::ZeroCode { index });
            }
            let sym = &b[..sym_len];
            if index + 1 < n {
                let next = self.boundary(index + 1);
                if b >= next {
                    return Err(DictError::BoundaryOrder { index });
                }
                if !code.strictly_precedes(self.codes[index + 1]) {
                    return Err(DictError::CodeOrder { index });
                }
                if !le_prefix_succ(next, sym) {
                    return Err(DictError::SymbolNotCommonPrefix { index });
                }
            } else if !prefix_succ_is_none(sym) {
                return Err(DictError::SymbolNotCommonPrefix { index });
            }
        }
        Ok(())
    }

    /// Index of the interval that contains `key`: the last boundary that is
    /// `<= key`. Binary search over the boundaries.
    ///
    /// # Panics
    ///
    /// Panics if `key` is empty (the empty key has no interval; it encodes to
    /// the empty string).
    pub fn lookup(&self, key: &[u8]) -> usize {
        assert!(!key.is_empty(), "the empty key has no interval");
        self.layout.lookup(key)
    }

    /// Reference encoder: returns the code bits of `key`, one `bool` per bit.
    ///
    /// Repeatedly finds the interval of the remaining key, emits its code and
    /// drops its symbol. Slow and simple by design.
    pub fn encode_bits(&self, key: &[u8]) -> Vec<bool> {
        let mut bits = Vec::new();
        let mut rest = key;
        while !rest.is_empty() {
            let i = self.lookup(rest);
            let code = self.codes[i];
            for b in 0..code.len() {
                bits.push(code.bit(b));
            }
            let sym_len = self.layout.sym_len[i] as usize;
            debug_assert!(rest.starts_with(self.symbol(i)));
            rest = &rest[sym_len..];
        }
        bits
    }

    /// Reference encoder: [`Dictionary::encode_bits`] zero-padded to whole
    /// bytes, most significant bit first.
    pub fn encode_reference(&self, key: &[u8]) -> Vec<u8> {
        let bits = self.encode_bits(key);
        let mut out = vec![0u8; bits.len().div_ceil(8)];
        for (i, &b) in bits.iter().enumerate() {
            if b {
                out[i / 8] |= 0x80 >> (i % 8);
            }
        }
        out
    }

    /// Serializes the dictionary into a self-contained, versioned format that
    /// [`Dictionary::from_bytes`] reads back.
    ///
    /// Layout, for `n` intervals whose boundaries total `m` bytes (integers
    /// are little-endian):
    ///
    /// ```text
    /// "HOPE"  version: u8 = 1  reserved: [u8; 3]  n: u32  m: u32
    /// n × u8    boundary lengths
    /// n × u8    symbol lengths
    /// n × u8    code lengths in bits
    /// n × u32   code bits, right-aligned
    /// m bytes   the boundaries, concatenated in key order
    /// ```
    pub fn to_bytes(&self) -> Vec<u8> {
        let n = self.len();
        let mut out = Vec::with_capacity(HEADER_LEN + n * 7 + self.layout.blob.len());
        out.extend_from_slice(MAGIC);
        out.push(FORMAT_VERSION);
        out.extend_from_slice(&[0, 0, 0]);
        out.extend_from_slice(&(n as u32).to_le_bytes());
        out.extend_from_slice(&(self.layout.blob.len() as u32).to_le_bytes());
        for i in 0..n {
            out.push(self.boundary(i).len() as u8);
        }
        out.extend_from_slice(&self.layout.sym_len);
        out.extend(self.codes.iter().map(|c| c.len() as u8));
        for c in &self.codes {
            out.extend_from_slice(&c.bits().to_le_bytes());
        }
        out.extend_from_slice(&self.layout.blob);
        out
    }

    /// Parses and **validates** a dictionary written by
    /// [`Dictionary::to_bytes`]. Untrusted input is safe: anything that does
    /// not describe a valid dictionary is rejected.
    pub fn from_bytes(bytes: &[u8]) -> Result<Dictionary, DictError> {
        if bytes.len() < HEADER_LEN || &bytes[..4] != MAGIC {
            return Err(DictError::Malformed("missing header"));
        }
        if bytes[4] != FORMAT_VERSION {
            return Err(DictError::Malformed("unsupported format version"));
        }
        let n = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
        let blob_len = u32::from_le_bytes(bytes[12..16].try_into().unwrap()) as usize;
        let expected = (n as u64) * 7 + blob_len as u64 + HEADER_LEN as u64;
        if bytes.len() as u64 != expected {
            return Err(DictError::Malformed("length does not match header"));
        }
        if n == 0 {
            return Err(DictError::Empty);
        }
        let (blens, rest) = bytes[HEADER_LEN..].split_at(n);
        let (sym_len, rest) = rest.split_at(n);
        let (code_len, rest) = rest.split_at(n);
        let (code_bits, blob) = rest.split_at(4 * n);

        let mut offs = Vec::with_capacity(n + 1);
        let mut total = 0u64;
        offs.push(0u32);
        for &l in blens {
            total += l as u64;
            if total > blob_len as u64 {
                return Err(DictError::Malformed("boundary lengths exceed the data"));
            }
            offs.push(total as u32);
        }
        if total != blob_len as u64 {
            return Err(DictError::Malformed(
                "boundary lengths do not cover the data",
            ));
        }
        let mut codes = Vec::with_capacity(n);
        for i in 0..n {
            let bits = u32::from_le_bytes(code_bits[4 * i..4 * i + 4].try_into().unwrap());
            let code = Code::new(bits, code_len[i] as u32)
                .ok_or(DictError::Malformed("invalid code word"))?;
            codes.push(code);
        }
        let dict = Dictionary {
            layout: Layout {
                blob: blob.to_vec(),
                offs,
                sym_len: sym_len.to_vec(),
            },
            codes,
        };
        dict.validate()?;
        Ok(dict)
    }
}
