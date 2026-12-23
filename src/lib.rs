//! # HOPE — High-speed Order-Preserving Encoder
//!
//! HOPE compresses byte-string keys with a small dictionary while keeping
//! their sort order: for every pair of keys,
//!
//! ```text
//! a < b   if and only if   encode(a) < encode(b)
//! ```
//!
//! where both sides are plain lexicographic (`memcmp`-style) comparisons.
//! An index — B+tree, trie, ART, skip list, LSM memtable — can therefore
//! store and compare the encoded keys directly, with point and range queries
//! answered by encoding the query bounds. The scheme is from Zhang et al.,
//! *Order-Preserving Key Compression for In-Memory Search Trees*, SIGMOD 2020.
//!
//! ```
//! use hope_encoder::{Hope, Scheme};
//!
//! let samples = ["com.example/index", "com.example/about", "org.sample/home"];
//! let hope = Hope::builder(Scheme::DoubleChar).build(&samples).unwrap();
//!
//! let a = hope.encode(b"com.example/about");
//! let b = hope.encode(b"com.example/index");
//! assert!(a < b);                                   // order is preserved
//! assert_eq!(hope.decode(&a).unwrap(), b"com.example/about");
//! ```
//!
//! ## Using it
//!
//! Build the dictionary once from a sample of the keys, then encode every key
//! and every query bound with the same [`Hope`]; encodings made with
//! different dictionaries cannot be compared with each other. The hot path is
//! [`Hope::encode_into`], which appends to a buffer owned by the caller and
//! returns the exact length in bits:
//!
//! ```
//! use hope_encoder::{Hope, Scheme};
//!
//! let samples = ["com.example/index", "com.example/about", "org.sample/home"];
//! let hope = Hope::builder(Scheme::ThreeGrams)
//!     .dict_size_limit(4096)
//!     .build(&samples)
//!     .unwrap();
//!
//! let mut buf = Vec::new();
//! for key in ["com.example/a", "com.example/b", "never seen before"] {
//!     buf.clear();
//!     let bits = hope.encode_into(key.as_bytes(), &mut buf);
//!     assert_eq!(buf.len(), bits.div_ceil(8));
//! }
//!
//! // The dictionary can be stored and loaded again; it is checked on load.
//! let restored = Hope::from_bytes(&hope.to_bytes()).unwrap();
//! assert_eq!(restored.encode(b"com.example/a"), hope.encode(b"com.example/a"));
//! ```
//!
//! ## How it works
//!
//! All possible keys are laid out on a line in sorted order and the line is
//! cut into consecutive intervals. Each interval has a *symbol* — a non-empty
//! prefix shared by every key inside it — and a *code*. To encode a key, find
//! the interval it falls in, emit that interval's code, drop the symbol from
//! the front of the key and repeat. Correctness needs only two things:
//!
//! * **completeness** — the intervals cover the whole line, so any key can be
//!   encoded, including bytes never seen while building the dictionary;
//! * **order preservation** — the codes increase from one interval to the
//!   next and none is a prefix of another.
//!
//! Sampling quality affects the compression rate, never correctness.
//!
//! ## Schemes
//!
//! | [`Scheme`] | intervals | codes | lookup |
//! |---|---|---|---|
//! | `SingleChar` | 256, one per byte | Hu-Tucker | array |
//! | `DoubleChar` | 65 792, one per byte pair | Hu-Tucker | array |
//! | `ThreeGrams` | frequent 3-byte strings + gaps | Hu-Tucker | bitmap trie |
//! | `FourGrams` | frequent 4-byte strings + gaps | Hu-Tucker | bitmap trie |
//! | `Alm` | frequent variable-length strings + gaps | fixed length | bitmap trie |
//! | `AlmImproved` | frequent variable-length strings + gaps | Hu-Tucker | bitmap trie |
//!
//! ## What is verified
//!
//! The directory `lean/` holds a Lean 4 model of the encoder and
//! machine-checked proofs that any dictionary accepted by the checker gives a
//! total, strictly order-preserving and decodable encoding — at the level of
//! the zero-padded bytes this crate returns. [`Dictionary::validate`] is the
//! Rust twin of that checker and runs on every dictionary this crate builds
//! or loads. The fast lookup structures and bit packing are not proved; they
//! are tested against the reference encoder ([`Dictionary::encode_reference`])
//! and against the Lean model itself. The [README] describes the three layers
//! in detail.
//!
//! ## Limits
//!
//! * A boundary (and therefore a symbol) is at most 255 bytes, a code at most
//!   [`MAX_CODE_LEN`] bits, a dictionary at most [`MAX_DICT_SIZE`] intervals.
//! * An encoded key is at most four times as long as the key
//!   ([`Hope::max_encoded_len`] gives the bound for a particular dictionary).
//! * [`Hope::decode`] inverts [`Hope::encode`], but it does not tell encoder
//!   output apart from other sequences of code words.
//!
//! [README]: https://github.com/MnO2/hope#readme

#![warn(missing_docs)]
#![deny(unsafe_op_in_unsafe_fn)]

/// Compiles and runs the Rust code blocks of the README as doc tests.
#[cfg(doctest)]
#[doc = include_str!("../README.md")]
struct ReadmeDoctests;

mod code;
mod decode;
mod dict;
mod encode;
mod layout;
mod select;
mod trie;

use core::fmt;
use core::mem::MaybeUninit;

pub use code::{fixed_len_codes, hu_tucker_codes, Code, MAX_CODE_LEN};
pub use decode::DecodeError;
pub use dict::{DictError, Dictionary, Interval};

use decode::DecodeTable;
use encode::{pack_entry, Fast, WRITE_SLACK};
use layout::{Layout, DOUBLE_CHAR_INTERVALS};
use trie::Trie;

/// The six dictionary schemes of the HOPE paper.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Scheme {
    /// One interval per byte value, Hu-Tucker codes. Smallest dictionary
    /// (2 KB), fastest to build.
    SingleChar,
    /// One interval per pair of bytes, Hu-Tucker codes. Fastest encoder.
    DoubleChar,
    /// The most frequent 3-byte substrings plus gap intervals, Hu-Tucker codes.
    ThreeGrams,
    /// The most frequent 4-byte substrings plus gap intervals, Hu-Tucker codes.
    FourGrams,
    /// Frequent variable-length substrings, fixed-length codes.
    Alm,
    /// Frequent variable-length substrings, Hu-Tucker codes. Best compression.
    AlmImproved,
}

impl Scheme {
    /// All schemes, in the order of the paper.
    pub const ALL: [Scheme; 6] = [
        Scheme::SingleChar,
        Scheme::DoubleChar,
        Scheme::ThreeGrams,
        Scheme::FourGrams,
        Scheme::Alm,
        Scheme::AlmImproved,
    ];

    /// A short name, e.g. `"3-Grams"`.
    pub fn name(self) -> &'static str {
        match self {
            Scheme::SingleChar => "Single-Char",
            Scheme::DoubleChar => "Double-Char",
            Scheme::ThreeGrams => "3-Grams",
            Scheme::FourGrams => "4-Grams",
            Scheme::Alm => "ALM",
            Scheme::AlmImproved => "ALM-Improved",
        }
    }
}

impl fmt::Display for Scheme {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.name())
    }
}

/// Why a dictionary could not be built.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BuildError {
    /// The dictionary size limit is outside `256..=2^24`.
    SizeLimit {
        /// The rejected limit.
        limit: usize,
    },
    /// The constructed dictionary failed validation. This indicates a bug in
    /// the builder, caught before it could produce a wrong encoding.
    Invalid(DictError),
}

impl fmt::Display for BuildError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BuildError::SizeLimit { limit } => {
                write!(
                    f,
                    "dictionary size limit {limit} is outside 256..={MAX_DICT_SIZE}"
                )
            }
            BuildError::Invalid(e) => write!(f, "built dictionary is invalid: {e}"),
        }
    }
}

impl std::error::Error for BuildError {}

impl From<DictError> for BuildError {
    fn from(e: DictError) -> Self {
        BuildError::Invalid(e)
    }
}

/// Largest dictionary size limit accepted by [`HopeBuilder::dict_size_limit`].
pub const MAX_DICT_SIZE: usize = 1 << 24;

/// Configures and builds a [`Hope`] encoder from sample keys.
#[derive(Clone, Debug)]
pub struct HopeBuilder {
    scheme: Scheme,
    limit: usize,
    max_symbol_len: usize,
    max_stat_bytes: usize,
}

impl HopeBuilder {
    /// A builder for `scheme` with default settings (at most 65 536 intervals
    /// for the variable-interval schemes).
    pub fn new(scheme: Scheme) -> HopeBuilder {
        HopeBuilder {
            scheme,
            limit: 1 << 16,
            max_symbol_len: 32,
            max_stat_bytes: 4 << 20,
        }
    }

    /// Maximum number of dictionary intervals for `ThreeGrams`, `FourGrams`,
    /// `Alm` and `AlmImproved`. Larger dictionaries compress better and encode
    /// a little slower. Ignored by `SingleChar` and `DoubleChar`, whose size is
    /// fixed. Must be within `256..=2^24`.
    ///
    /// The codes of `Alm` all have the same length, `k` bits for up to
    /// `2^k - 1` intervals (the all-zero code is reserved), so for this scheme
    /// one interval too many costs a bit in every code. A limit of `2^k` is
    /// therefore taken as `2^k - 1`; a limit slightly above `2^k` can compress
    /// worse than `2^k` does.
    pub fn dict_size_limit(mut self, limit: usize) -> HopeBuilder {
        self.limit = limit;
        self
    }

    /// Longest symbol the ALM schemes may select, in bytes (default 32,
    /// clamped to `2..=255`).
    pub fn max_symbol_len(mut self, len: usize) -> HopeBuilder {
        self.max_symbol_len = len;
        self
    }

    /// At most how many bytes of sample text the ALM schemes analyse for
    /// substring statistics (default 4 MiB). If there is more, an evenly
    /// spaced part of it is used. More text gives better symbols and a slower
    /// build.
    pub fn alm_stat_bytes(mut self, bytes: usize) -> HopeBuilder {
        self.max_stat_bytes = bytes;
        self
    }

    /// Builds the encoder from sample keys.
    ///
    /// The samples only steer compression: the result encodes *every* byte
    /// string, whether or not anything like it was sampled. An empty sample
    /// is allowed and yields a valid, uninformed dictionary.
    pub fn build<K: AsRef<[u8]>>(&self, samples: &[K]) -> Result<Hope, BuildError> {
        if !(256..=MAX_DICT_SIZE).contains(&self.limit) {
            return Err(BuildError::SizeLimit { limit: self.limit });
        }
        let limit = self.interval_budget();
        let (layout, counts, trie) = match self.scheme {
            Scheme::SingleChar => (Layout::single_char(), select::count_single(samples), None),
            Scheme::DoubleChar => (Layout::double_char(), select::count_double(samples), None),
            Scheme::ThreeGrams | Scheme::FourGrams | Scheme::Alm | Scheme::AlmImproved => {
                let symbols = match self.scheme {
                    Scheme::ThreeGrams => select::select_ngrams(samples, 3, limit),
                    Scheme::FourGrams => select::select_ngrams(samples, 4, limit),
                    _ => {
                        select::select_alm(samples, limit, self.max_symbol_len, self.max_stat_bytes)
                    }
                };
                let layout = Layout::from_symbols(&symbols);
                let trie = Trie::build(&layout);
                let counts = select::count_usage(&trie, &layout, samples);
                (layout, counts, Some(trie))
            }
        };
        let codes = match self.scheme {
            Scheme::Alm => fixed_len_codes(layout.len()),
            _ => hu_tucker_codes(&code::weights_from_counts(&counts)),
        };
        let dict = Dictionary::from_layout(layout, codes);
        // Certificate check: whatever the selection heuristics did, the result
        // is only used if it satisfies the conditions the Lean proofs assume.
        dict.validate()?;
        Ok(Hope::assemble(dict, trie))
    }

    /// The number of intervals to aim for: the limit, less one where the last
    /// interval would make every fixed-length code of `Alm` a bit longer. (The
    /// 256 one-byte intervals are always there, so 256 cannot be lowered.)
    fn interval_budget(&self) -> usize {
        if self.scheme == Scheme::Alm && self.limit > 256 && self.limit.is_power_of_two() {
            self.limit - 1
        } else {
            self.limit
        }
    }
}

/// An order-preserving key encoder.
///
/// Built once from sample keys ([`Hope::builder`]) or loaded from bytes
/// ([`Hope::from_bytes`]), then shared freely: encoding and decoding take
/// `&self` and the type is `Send + Sync`.
pub struct Hope {
    dict: Dictionary,
    fast: Fast,
    dec: DecodeTable,
    max_code_len: usize,
}

impl fmt::Debug for Hope {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Hope")
            .field("intervals", &self.dict.len())
            .field("max_code_len", &self.max_code_len)
            .finish()
    }
}

/// Keys up to this many bytes are encoded on the stack by [`Hope::encode`].
const STACK_KEY_LEN: usize = 256;

impl Hope {
    /// Starts building an encoder for `scheme`.
    pub fn builder(scheme: Scheme) -> HopeBuilder {
        HopeBuilder::new(scheme)
    }

    /// Wraps a dictionary, validating it first. This is the way to use a
    /// dictionary assembled by hand with [`Dictionary::from_intervals`].
    pub fn from_dictionary(dict: Dictionary) -> Result<Hope, DictError> {
        dict.validate()?;
        Ok(Hope::assemble(dict, None))
    }

    /// Loads an encoder saved with [`Hope::to_bytes`], by this release or by
    /// 0.1.0. A checksum detects accidental damage (except in files written by
    /// 0.1.0, which have none) and the dictionary is validated, so hostile
    /// input can at worst describe a different valid dictionary. See
    /// [`Dictionary::from_bytes`].
    pub fn from_bytes(bytes: &[u8]) -> Result<Hope, DictError> {
        Ok(Hope::assemble(Dictionary::from_bytes(bytes)?, None))
    }

    /// Serializes the dictionary; the lookup structures are rebuilt on load.
    /// The format is described at [`Dictionary::to_bytes`].
    pub fn to_bytes(&self) -> Vec<u8> {
        self.dict.to_bytes()
    }

    /// Builds the fast structures for a dictionary that has passed validation.
    fn assemble(dict: Dictionary, trie: Option<Trie>) -> Hope {
        let n = dict.len();
        let layout = dict.layout();
        let entry = |i: usize| pack_entry(dict.code(i), layout.sym_len[i]);
        let is_single = n == 256 && (0..n).all(|i| dict.boundary(i).len() == 1);
        let is_double = n == DOUBLE_CHAR_INTERVALS && *layout == Layout::double_char();
        let fast = if is_single {
            let mut table = Box::new([0u64; 256]);
            for (i, slot) in table.iter_mut().enumerate() {
                *slot = entry(i);
            }
            Fast::Single(table)
        } else if is_double {
            Fast::Double((0..n).map(entry).collect())
        } else {
            let trie = trie.unwrap_or_else(|| Trie::build(layout));
            Fast::Trie {
                trie,
                sym_len: layout.sym_len.clone().into_boxed_slice(),
                entries: (0..n).map(entry).collect(),
            }
        };
        let dec = DecodeTable::build(&dict);
        let max_code_len = dict.max_code_len() as usize;
        Hope {
            dict,
            fast,
            dec,
            max_code_len,
        }
    }

    /// The dictionary behind this encoder.
    pub fn dictionary(&self) -> &Dictionary {
        &self.dict
    }

    /// Worst-case encoded size, in bytes, of a key of `key_len` bytes
    /// (`usize::MAX` if it does not fit in a `usize`).
    #[inline]
    pub fn max_encoded_len(&self, key_len: usize) -> usize {
        let bits = key_len as u128 * self.max_code_len as u128;
        usize::try_from(bits.div_ceil(8)).unwrap_or(usize::MAX)
    }

    /// Encodes `key`, returning the zero-padded code bytes.
    ///
    /// Encoded keys compare (as byte strings) exactly like the original keys.
    /// The empty key encodes to the empty string.
    ///
    /// # Panics
    ///
    /// Panics if a buffer of four times the key length would exceed
    /// `isize::MAX` bytes, the largest allocation Rust allows. Only 32-bit
    /// targets can hold such a key (512 MiB or more).
    pub fn encode(&self, key: &[u8]) -> Vec<u8> {
        if key.len() <= STACK_KEY_LEN {
            let mut buf = [MaybeUninit::<u8>::uninit(); STACK_KEY_LEN * 4 + WRITE_SLACK];
            // SAFETY: the buffer holds `key.len() * 4 + WRITE_SLACK` bytes, and
            // `Fast::encode` initialises the first `ceil(bits / 8)` of them.
            unsafe {
                let base = buf.as_mut_ptr() as *mut u8;
                let bits = self.fast.encode(key, base);
                core::slice::from_raw_parts(base, bits.div_ceil(8) as usize).to_vec()
            }
        } else {
            let mut out = Vec::new();
            self.append_encoded(key, &mut out);
            out.shrink_to_fit();
            out
        }
    }

    /// Encodes `key`, appending the code bytes to `out`, and returns the exact
    /// length of the encoding in **bits** (the final byte is zero-padded).
    ///
    /// Reusing `out` across calls avoids all allocation.
    ///
    /// # Panics
    ///
    /// As for [`Hope::encode`]; also, on 32-bit targets, if the encoding is
    /// 512 MiB or longer, because its length in bits does not fit in a `usize`.
    #[inline]
    pub fn encode_into(&self, key: &[u8], out: &mut Vec<u8>) -> usize {
        let bits = self.append_encoded(key, out);
        usize::try_from(bits).expect("length in bits does not fit in usize")
    }

    /// Appends the encoding of `key` to `out` and returns its length in bits.
    #[inline]
    fn append_encoded(&self, key: &[u8], out: &mut Vec<u8>) -> u64 {
        let start = out.len();
        // Saturating: were the product to wrap, too little would be reserved
        // and the encoder would write out of bounds. `reserve` panics on
        // anything above `isize::MAX`.
        out.reserve(key.len().saturating_mul(4).saturating_add(WRITE_SLACK));
        // SAFETY: `reserve` returned, so the sum above did not saturate and
        // `key.len() * 4 + WRITE_SLACK` bytes are writable past `start`;
        // `Fast::encode` initialises `ceil(bits / 8)` of them.
        unsafe {
            let base = out.as_mut_ptr().add(start);
            let bits = self.fast.encode(key, base);
            out.set_len(start + bits.div_ceil(8) as usize);
            bits
        }
    }

    /// Decodes a key produced by [`Hope::encode`] (or [`Hope::encode_into`]):
    /// `decode(&encode(key))` is always `Ok(key)`.
    ///
    /// # Errors
    ///
    /// Fails when `encoded` is not a sequence of code words of this
    /// dictionary followed by fewer than eight zero bits. Input that passes
    /// this test decodes to *some* key even if the encoder would have split
    /// that key differently, so this is not an integrity check.
    pub fn decode(&self, encoded: &[u8]) -> Result<Vec<u8>, DecodeError> {
        let mut out = Vec::with_capacity(encoded.len() * 2);
        self.decode_into(encoded, &mut out)?;
        Ok(out)
    }

    /// Decodes `encoded`, appending the original key to `out`. Reusing `out`
    /// across calls avoids allocation.
    ///
    /// # Errors
    ///
    /// As for [`Hope::decode`]. On error `out` may hold a partial result.
    pub fn decode_into(&self, encoded: &[u8], out: &mut Vec<u8>) -> Result<(), DecodeError> {
        self.dec.decode(encoded, out)
    }

    /// Bytes of memory held by the encoder (dictionary, lookup and decode
    /// tables).
    pub fn memory_usage(&self) -> usize {
        let layout = self.dict.layout();
        let dict =
            layout.blob.len() + layout.offs.len() * 4 + layout.sym_len.len() + self.dict.len() * 8;
        dict + self.fast.memory_usage() + self.dec.memory_usage()
    }

    /// Bytes of memory the encoder touches while encoding (lookup structure
    /// and entry table only).
    pub fn encoder_memory_usage(&self) -> usize {
        self.fast.memory_usage()
    }
}
