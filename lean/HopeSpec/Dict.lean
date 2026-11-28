/-
  HopeSpec.Dict — the HOPE model: dictionary, lookup, encoder, decoder, checker.

  A dictionary is a list of entries sorted by their left boundary `lo`.  Entry
  `i` owns the interval `[loᵢ, loᵢ₊₁)` of the string axis (the last one is
  unbounded).  Its *symbol* is the prefix `lo.take symLen`; `check` guarantees
  that this symbol is a prefix of every byte string in the interval.

  Encoding repeatedly looks up the interval containing the remaining input,
  emits that interval's code and drops the symbol from the input.
-/
import HopeSpec.Bits

namespace Hope

/-- Source strings are byte strings; a byte is a natural number below 256. -/
def IsBytes (x : List Nat) : Prop := ∀ c ∈ x, c < 256

/-- One dictionary interval. -/
structure Entry where
  /-- left boundary of the interval (inclusive) -/
  lo : List Nat
  /-- length of the symbol, a prefix of `lo` -/
  symLen : Nat
  /-- code word -/
  code : List Bool
  deriving Repr, Inhabited

abbrev Dict := List Entry

/-- The symbol consumed when this interval is hit. -/
def Entry.sym (e : Entry) : List Nat := e.lo.take e.symLen

/-- Linear scan: keep the current candidate while the next boundary is `≤ x`. -/
def lookupFrom (cur : Entry) : List Entry → List Nat → Entry
  | [], _ => cur
  | e :: rest, x => if lexb x e.lo then cur else lookupFrom e rest x

/-- The interval containing `x` (for a checked dictionary and nonempty `x`:
the entry with the greatest `lo ≤ x`, see `lookup_spec`). -/
def lookup (d : Dict) (x : List Nat) : Entry :=
  match d with
  | [] => default
  | e :: rest => lookupFrom e rest x

/-- The encoder, producing a bit string.  It is total for every dictionary:
each step drops at least one input byte (`(symLen - 1) + 1`); for a checked
dictionary `symLen ≥ 1`, so exactly the symbol is dropped (`encode_step`). -/
def encode (d : Dict) : List Nat → List Bool
  | [] => []
  | c :: x =>
    (lookup d (c :: x)).code ++ encode d (x.drop ((lookup d (c :: x)).symLen - 1))
termination_by x => x.length
decreasing_by
  simp only [List.length_drop, List.length_cons]
  omega

/-- The encoder as exposed to users: bits zero-padded and packed into bytes. -/
def encodeBytes (d : Dict) (x : List Nat) : List Nat := toBytes (pad8 (encode d x))

/-- First entry whose code is a prefix of the bit string. -/
def findCode : List Entry → List Bool → Option Entry
  | [], _ => none
  | e :: rest, bs => if isPrefixB e.code bs then some e else findCode rest bs

/-- Fuel-bounded decoder; stops when no code is a prefix of what is left
(which, for a checked dictionary, happens exactly on the zero padding). -/
def decodeFuel (d : Dict) : Nat → List Bool → List Nat
  | 0, _ => []
  | fuel + 1, bs =>
    match findCode d bs with
    | none => []
    | some e => e.sym ++ decodeFuel d fuel (bs.drop e.code.length)

/-- The decoder on bits (one unit of fuel per bit always suffices). -/
def decode (d : Dict) (bs : List Bool) : List Nat := decodeFuel d bs.length bs

/-- The decoder on bytes. -/
def decodeBytes (d : Dict) (bytes : List Nat) : List Nat := decode d (fromBytes bytes)

/-! ### The executable validity checker -/

/-- The least string greater than every string that has `s` as a prefix;
`none` when there is no such string (`s` empty or all `0xFF`). -/
def prefixSucc : List Nat → Option (List Nat)
  | [] => none
  | c :: s =>
    match prefixSucc s with
    | some t => some (c :: t)
    | none => if c < 255 then some [c + 1] else none

/-- Per-entry conditions: nonempty symbol inside `lo`, code containing a `1`. -/
def entryOk (e : Entry) : Bool :=
  decide (1 ≤ e.symLen) && decide (e.symLen ≤ e.lo.length) && e.code.contains true

/-- The next boundary must not exceed `prefixSucc symbol` (`none` = `+∞`). -/
def boundOk (e : Entry) (next : List Nat) : Bool :=
  match prefixSucc e.sym with
  | none => true
  | some t => !lexb t next

/-- Checks entry `e` against its successors. -/
def checkFrom : Entry → List Entry → Bool
  | e, [] => entryOk e && (prefixSucc e.sym).isNone
  | e, e' :: rest =>
    entryOk e && lexb e.lo e'.lo && sltb e.code e'.code && boundOk e e'.lo && checkFrom e' rest

/-- The dictionary validity check.  Conditions:
* the first boundary is `[0]` (the least nonempty byte string);
* every entry: `1 ≤ symLen ≤ lo.length` and the code contains a `1`;
* adjacent entries: boundaries strictly increase, codes are `SLt`-increasing,
  and the next boundary is `≤ prefixSucc symbol` (vacuous when `none`);
* last entry: `prefixSucc symbol = none`. -/
def check : Dict → Bool
  | [] => false
  | e :: rest => decide (e.lo = [0]) && checkFrom e rest

end Hope
