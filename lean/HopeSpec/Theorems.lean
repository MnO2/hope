/-
  HopeSpec.Theorems — correctness of HOPE for every dictionary accepted by `check`.

  Main results (all for `check d = true` and byte strings `x`, `y`):

  * `lookup_spec`              lookup returns the entry with the greatest boundary `≤ x`
  * `lookup_sym_prefix`        its symbol is a nonempty prefix of `x` (completeness / progress)
  * `encode_lt`                `x < y → encode d x < encode d y`            (bits)
  * `encodeBytes_lt_iff`       `encodeBytes d x < encodeBytes d y ↔ x < y`  (padded bytes)
  * `encodeBytes_injective`
  * `decode_encode`            `decode d (encode d x ++ zeros) = x`
  * `decodeBytes_encodeBytes`  `decodeBytes d (encodeBytes d x) = x`
-/
import HopeSpec.Dict

namespace Hope

/-! ### Byte strings -/

theorem IsBytes.tail {a : Nat} {x : List Nat} (h : IsBytes (a :: x)) : IsBytes x :=
  fun b hb => h b (List.mem_cons_of_mem _ hb)

theorem IsBytes.drop {x : List Nat} (h : IsBytes x) (n : Nat) : IsBytes (x.drop n) :=
  fun b hb => h b (List.mem_of_mem_drop hb)

/-- `[0]` is the least nonempty string. -/
theorem zero_le_of_ne_nil {x : List Nat} (h : x ≠ []) : LexLe [0] x := by
  cases x with
  | nil => exact absurd rfl h
  | cons a x =>
    rw [LexLe_iff_not_lt, LexLt_cons_cons, nat_lt_iff]
    rintro (h1 | ⟨_, h2⟩)
    · omega
    · exact not_LexLt_nil x h2

/-! ### `prefixSucc` characterises "has prefix `s`" as an interval -/

/-- If `s ≤ x` and `x` is below `prefixSucc s` (when that exists), then `s` is a prefix of `x`. -/
theorem prefix_of_between {s x : List Nat} (hx : IsBytes x) (hle : LexLe s x)
    (hub : ∀ t, prefixSucc s = some t → LexLt x t) : s <+: x := by
  induction s generalizing x with
  | nil => exact List.nil_prefix
  | cons c s ih =>
    cases x with
    | nil => exact absurd (LexLt_nil_cons c s) (LexLe_iff_not_lt.mp hle)
    | cons a x =>
      have ha : a < 256 := hx a List.mem_cons_self
      have hx' : IsBytes x := hx.tail
      have hle' := LexLe_iff_not_lt.mp hle
      rw [LexLt_cons_cons, nat_lt_iff] at hle'
      have hca : ¬ a < c := fun h => hle' (Or.inl h)
      have hsx : a = c → LexLe s x :=
        fun h => LexLe_iff_not_lt.mpr (fun h' => hle' (Or.inr ⟨h, h'⟩))
      cases hps : prefixSucc s with
      | some t' =>
        have hsucc : prefixSucc (c :: s) = some (c :: t') := by simp [prefixSucc, hps]
        have hlt := hub _ hsucc
        rw [LexLt_cons_cons, nat_lt_iff] at hlt
        rcases hlt with h | ⟨hac, hlt⟩
        · exact absurd h hca
        · refine List.cons_prefix_cons.mpr ⟨hac.symm, ih hx' (hsx hac) ?_⟩
          intro t ht
          rw [hps] at ht
          cases ht
          exact hlt
      | none =>
        have hnone : ∀ t, prefixSucc s = some t → LexLt x t := by
          intro t ht
          rw [hps] at ht
          cases ht
        by_cases hc : c < 255
        · have hsucc : prefixSucc (c :: s) = some [c + 1] := by simp [prefixSucc, hps, hc]
          have hlt := hub _ hsucc
          rw [LexLt_cons_cons, nat_lt_iff] at hlt
          have hac : a = c := by
            rcases hlt with h | ⟨_, h'⟩
            · omega
            · exact absurd h' (not_LexLt_nil x)
          exact List.cons_prefix_cons.mpr ⟨hac.symm, ih hx' (hsx hac) hnone⟩
        · have hac : a = c := by omega
          exact List.cons_prefix_cons.mpr ⟨hac.symm, ih hx' (hsx hac) hnone⟩

/-! ### Unpacking the checker -/

theorem entryOk_iff {e : Entry} :
    entryOk e = true ↔ 1 ≤ e.symLen ∧ e.symLen ≤ e.lo.length ∧ true ∈ e.code := by
  simp [entryOk, and_assoc]

theorem checkFrom_nil {e : Entry} :
    checkFrom e [] = true ↔ entryOk e = true ∧ prefixSucc e.sym = none := by
  simp [checkFrom]

theorem checkFrom_cons {e e' : Entry} {rest : List Entry} :
    checkFrom e (e' :: rest) = true ↔
      entryOk e = true ∧ LexLt e.lo e'.lo ∧ SLt e.code e'.code ∧
        boundOk e e'.lo = true ∧ checkFrom e' rest = true := by
  simp [checkFrom, LexLt, SLt, and_assoc]

theorem boundOk_spec {e : Entry} {next : List Nat} (h : boundOk e next = true) :
    ∀ t, prefixSucc e.sym = some t → LexLe next t := by
  intro t ht
  simp only [boundOk, ht, Bool.not_eq_true'] at h
  exact h

theorem checkFrom_head_ok {e : Entry} {rest : List Entry} (h : checkFrom e rest = true) :
    entryOk e = true := by
  cases rest with
  | nil => exact (checkFrom_nil.mp h).1
  | cons e' rest => exact (checkFrom_cons.mp h).1

theorem checkFrom_all_ok {cur : Entry} {rest : List Entry} (h : checkFrom cur rest = true) :
    ∀ e ∈ cur :: rest, entryOk e = true := by
  induction rest generalizing cur with
  | nil =>
    intro e he
    have : e = cur := by simpa using he
    rw [this]; exact checkFrom_head_ok h
  | cons e' rest ih =>
    intro e he
    rcases List.mem_cons.mp he with rfl | he'
    · exact checkFrom_head_ok h
    · exact ih (checkFrom_cons.mp h).2.2.2.2 e he'

/-- Codes increase (in the `SLt` sense) along a checked dictionary. -/
theorem checkFrom_code_slt {cur : Entry} {rest : List Entry} (h : checkFrom cur rest = true) :
    ∀ e ∈ rest, SLt cur.code e.code := by
  induction rest generalizing cur with
  | nil => intro e he; simp at he
  | cons e' rest ih =>
    intro e he
    obtain ⟨_, _, hs, _, hrest⟩ := checkFrom_cons.mp h
    rcases List.mem_cons.mp he with rfl | he'
    · exact hs
    · exact hs.trans (ih hrest e he')

/-- Boundaries increase along a checked dictionary. -/
theorem checkFrom_lo_lt {cur : Entry} {rest : List Entry} (h : checkFrom cur rest = true) :
    ∀ e ∈ rest, LexLt cur.lo e.lo := by
  induction rest generalizing cur with
  | nil => intro e he; simp at he
  | cons e' rest ih =>
    intro e he
    obtain ⟨_, hl, _, _, hrest⟩ := checkFrom_cons.mp h
    rcases List.mem_cons.mp he with rfl | he'
    · exact hl
    · exact hl.trans (ih hrest e he')

theorem sym_length {e : Entry} (h : entryOk e = true) : e.sym.length = e.symLen := by
  have := (entryOk_iff.mp h).2.1
  simp only [Entry.sym, List.length_take]
  omega

theorem sym_le_lo (e : Entry) : LexLe e.sym e.lo := by
  have h := LexLe_append_right (e.lo.take e.symLen) (e.lo.drop e.symLen)
  rw [List.take_append_drop] at h
  exact h

/-! ### Lookup -/

theorem lookupFrom_cons_lt {cur e : Entry} {rest : List Entry} {x : List Nat}
    (h : LexLt x e.lo) : lookupFrom cur (e :: rest) x = cur := by
  have h' : lexb x e.lo = true := h
  simp [lookupFrom, h']

theorem lookupFrom_cons_ge {cur e : Entry} {rest : List Entry} {x : List Nat}
    (h : LexLe e.lo x) : lookupFrom cur (e :: rest) x = lookupFrom e rest x := by
  have h' : lexb x e.lo = false := h
  simp [lookupFrom, h']

theorem lt_or_ge (x y : List Nat) : LexLt x y ∨ LexLe y x := by
  cases h : lexb x y with
  | true => exact Or.inl h
  | false => exact Or.inr h

theorem lookupFrom_mem (cur : Entry) (rest : List Entry) (x : List Nat) :
    lookupFrom cur rest x ∈ cur :: rest := by
  induction rest generalizing cur with
  | nil => simp [lookupFrom]
  | cons e rest ih =>
    rcases lt_or_ge x e.lo with h | h
    · rw [lookupFrom_cons_lt h]; exact List.mem_cons_self
    · rw [lookupFrom_cons_ge h]; exact List.mem_cons_of_mem _ (ih e)

/-- Specification of the scan: it returns the entry with the greatest boundary `≤ x`. -/
theorem lookupFrom_spec {cur : Entry} {rest : List Entry} {x : List Nat}
    (h : checkFrom cur rest = true) (hle : LexLe cur.lo x) :
    LexLe (lookupFrom cur rest x).lo x ∧
      ∀ e ∈ cur :: rest, LexLe e.lo x → LexLe e.lo (lookupFrom cur rest x).lo := by
  induction rest generalizing cur with
  | nil =>
    refine ⟨hle, ?_⟩
    intro e he _
    have : e = cur := by simpa using he
    rw [this]; exact LexLe.refl _
  | cons e₁ rest ih =>
    obtain ⟨_, hl, _, _, hrest⟩ := checkFrom_cons.mp h
    rcases lt_or_ge x e₁.lo with hx | hx
    · rw [lookupFrom_cons_lt hx]
      refine ⟨hle, ?_⟩
      intro e he hex
      rcases List.mem_cons.mp he with rfl | he'
      · exact LexLe.refl _
      · have hlt : LexLt x e.lo := by
          rcases List.mem_cons.mp he' with rfl | he''
          · exact hx
          · exact hx.trans (checkFrom_lo_lt hrest e he'')
        exact absurd hlt (LexLe_iff_not_lt.mp hex)
    · rw [lookupFrom_cons_ge hx]
      obtain ⟨h1, h2⟩ := ih hrest hx
      refine ⟨h1, ?_⟩
      intro e he hex
      rcases List.mem_cons.mp he with rfl | he'
      · exact hl.le.trans (h2 e₁ List.mem_cons_self hx)
      · exact h2 e he' hex

/-- The symbol of the interval that `x` falls into is a prefix of `x`. -/
theorem lookupFrom_sym_prefix {cur : Entry} {rest : List Entry} {x : List Nat}
    (h : checkFrom cur rest = true) (hx : IsBytes x) (hle : LexLe cur.lo x) :
    (lookupFrom cur rest x).sym <+: x := by
  induction rest generalizing cur with
  | nil =>
    obtain ⟨_, hnone⟩ := checkFrom_nil.mp h
    refine prefix_of_between hx ((sym_le_lo cur).trans hle) ?_
    intro t ht
    simp only [lookupFrom] at ht
    rw [hnone] at ht
    cases ht
  | cons e₁ rest ih =>
    obtain ⟨_, _, _, hb, hrest⟩ := checkFrom_cons.mp h
    rcases lt_or_ge x e₁.lo with hlt | hge
    · rw [lookupFrom_cons_lt hlt]
      refine prefix_of_between hx ((sym_le_lo cur).trans hle) ?_
      intro t ht
      exact hlt.of_lt_of_le (boundOk_spec hb t ht)
    · rw [lookupFrom_cons_ge hge]
      exact ih hrest hge

/-- Lookup is monotone: a larger key hits the same interval or one with an
`SLt`-larger code. -/
theorem lookupFrom_mono {cur : Entry} {rest : List Entry} {x y : List Nat}
    (h : checkFrom cur rest = true) (hxy : LexLe x y) :
    lookupFrom cur rest x = lookupFrom cur rest y ∨
      SLt (lookupFrom cur rest x).code (lookupFrom cur rest y).code := by
  induction rest generalizing cur with
  | nil => exact Or.inl rfl
  | cons e₁ rest ih =>
    obtain ⟨_, _, _, _, hrest⟩ := checkFrom_cons.mp h
    rcases lt_or_ge x e₁.lo with hx | hx
    · rw [lookupFrom_cons_lt hx]
      rcases lt_or_ge y e₁.lo with hy | hy
      · rw [lookupFrom_cons_lt hy]; exact Or.inl rfl
      · rw [lookupFrom_cons_ge hy]
        exact Or.inr (checkFrom_code_slt h _ (lookupFrom_mem e₁ rest y))
    · rw [lookupFrom_cons_ge hx, lookupFrom_cons_ge (hx.trans hxy)]
      exact ih hrest

/-! ### From `check` to facts about `lookup` -/

theorem check_cons {d : Dict} (h : check d = true) :
    ∃ e rest, d = e :: rest ∧ e.lo = [0] ∧ checkFrom e rest = true := by
  cases d with
  | nil => simp [check] at h
  | cons e rest =>
    simp only [check, Bool.and_eq_true, decide_eq_true_eq] at h
    exact ⟨e, rest, rfl, h.1, h.2⟩

/-- **Lookup specification.**  For a checked dictionary and a nonempty key,
`lookup` returns a dictionary entry whose boundary is the greatest one `≤ x`. -/
theorem lookup_spec {d : Dict} (h : check d = true) {x : List Nat} (hne : x ≠ []) :
    lookup d x ∈ d ∧ LexLe (lookup d x).lo x ∧
      ∀ e ∈ d, LexLe e.lo x → LexLe e.lo (lookup d x).lo := by
  obtain ⟨e₀, rest, rfl, h0, hc⟩ := check_cons h
  have hle : LexLe e₀.lo x := by rw [h0]; exact zero_le_of_ne_nil hne
  obtain ⟨h1, h2⟩ := lookupFrom_spec (x := x) hc hle
  exact ⟨lookupFrom_mem e₀ rest x, h1, h2⟩

theorem lookup_entryOk {d : Dict} (h : check d = true) (x : List Nat) :
    entryOk (lookup d x) = true := by
  obtain ⟨e₀, rest, rfl, _, hc⟩ := check_cons h
  exact checkFrom_all_ok hc _ (lookupFrom_mem e₀ rest x)

/-- **Completeness / progress.**  For a checked dictionary every nonempty byte
string falls into an interval whose symbol is a nonempty prefix of it, so each
encoder step consumes at least one byte. -/
theorem lookup_sym_prefix {d : Dict} (h : check d = true) {x : List Nat}
    (hx : IsBytes x) (hne : x ≠ []) :
    (lookup d x).sym <+: x ∧ 1 ≤ (lookup d x).sym.length ∧
      (lookup d x).sym.length = (lookup d x).symLen := by
  have hok := lookup_entryOk h x
  have hlen := sym_length hok
  have hpos := (entryOk_iff.mp hok).1
  obtain ⟨e₀, rest, rfl, h0, hc⟩ := check_cons h
  have hle : LexLe e₀.lo x := by rw [h0]; exact zero_le_of_ne_nil hne
  exact ⟨lookupFrom_sym_prefix hc hx hle, by omega, hlen⟩

theorem lookup_mono {d : Dict} (h : check d = true) {x y : List Nat} (hxy : LexLe x y) :
    lookup d x = lookup d y ∨ SLt (lookup d x).code (lookup d y).code := by
  obtain ⟨e₀, rest, rfl, _, hc⟩ := check_cons h
  exact lookupFrom_mono hc hxy

/-! ### The encoder -/

theorem encode_nil (d : Dict) : encode d [] = [] := by
  rw [encode]

theorem encode_cons (d : Dict) (c : Nat) (x : List Nat) :
    encode d (c :: x) =
      (lookup d (c :: x)).code ++ encode d (x.drop ((lookup d (c :: x)).symLen - 1)) := by
  rw [encode]

/-- One encoder step for a checked dictionary: emit the code of the interval
containing `x`, then continue after its symbol. -/
theorem encode_step {d : Dict} (h : check d = true) {x : List Nat} (hne : x ≠ []) :
    encode d x = (lookup d x).code ++ encode d (x.drop (lookup d x).symLen) := by
  cases x with
  | nil => exact absurd rfl hne
  | cons c x =>
    have hpos := (entryOk_iff.mp (lookup_entryOk h (c :: x))).1
    rw [encode_cons]
    obtain ⟨k, hk⟩ : ∃ k, (lookup d (c :: x)).symLen = k + 1 := ⟨_, (Nat.sub_add_cancel hpos).symm⟩
    rw [hk, List.drop_succ_cons, Nat.add_sub_cancel]

/-- A key is its lookup symbol followed by the rest. -/
theorem sym_append_drop {d : Dict} (h : check d = true) {x : List Nat}
    (hx : IsBytes x) (hne : x ≠ []) :
    (lookup d x).sym ++ x.drop (lookup d x).symLen = x := by
  obtain ⟨hp, _, hlen⟩ := lookup_sym_prefix h hx hne
  have := List.prefix_iff_eq_append.mp hp
  rw [hlen] at this
  exact this

theorem drop_length_lt {d : Dict} (h : check d = true) {x : List Nat} (hne : x ≠ []) :
    (x.drop (lookup d x).symLen).length < x.length := by
  have hpos := (entryOk_iff.mp (lookup_entryOk h x)).1
  have : 0 < x.length := List.length_pos_iff.mpr hne
  rw [List.length_drop]
  omega

theorem encode_nil_lt1 {d : Dict} (h : check d = true) {y : List Nat} (hne : y ≠ []) :
    Lt1 (encode d []) (encode d y) := by
  rw [encode_nil, encode_step h hne, Lt1_nil_iff]
  exact List.mem_append_left _ (entryOk_iff.mp (lookup_entryOk h y)).2.2

theorem encode_lt1_aux {d : Dict} (h : check d = true) :
    ∀ (n : Nat) (x y : List Nat), x.length ≤ n → IsBytes x → IsBytes y → LexLt x y →
      Lt1 (encode d x) (encode d y) := by
  intro n
  induction n with
  | zero =>
    intro x y hn _ _ hlt
    cases x with
    | nil => exact encode_nil_lt1 h (LexLt_nil_iff.mp hlt)
    | cons a x => simp at hn
  | succ n ih =>
    intro x y hn hx hy hlt
    cases x with
    | nil => exact encode_nil_lt1 h (LexLt_nil_iff.mp hlt)
    | cons a x =>
      have hxne : a :: x ≠ [] := List.cons_ne_nil a x
      have hyne : y ≠ [] := by
        rintro rfl
        exact not_LexLt_nil _ hlt
      rw [encode_step h hxne, encode_step h hyne]
      rcases lookup_mono h hlt.le with heq | hs
      · -- same interval: strip the common symbol and recurse
        have hsx := sym_append_drop h hx hxne
        have hsy := sym_append_drop h hy hyne
        have hlt' : LexLt ((lookup d (a :: x)).sym ++ (a :: x).drop (lookup d (a :: x)).symLen)
            ((lookup d (a :: x)).sym ++ y.drop (lookup d (a :: x)).symLen) := by
          rw [hsx]
          have : (lookup d (a :: x)).sym ++ y.drop (lookup d (a :: x)).symLen = y := by
            rw [heq]; exact hsy
          rw [this]
          exact hlt
        have hrec := (LexLt_append_left _).mp hlt'
        have hlen := drop_length_lt h hxne
        rw [← heq]
        refine Lt1_append_left _ (ih _ _ ?_ (hx.drop _) (hy.drop _) hrec)
        have : (a :: x).length ≤ n + 1 := hn
        omega
      · exact (hs.append _ _).lt1

/-- Core lemma: the encoder is strictly monotone in the padding-robust sense. -/
theorem encode_lt1 {d : Dict} (h : check d = true) {x y : List Nat}
    (hx : IsBytes x) (hy : IsBytes y) (hlt : LexLt x y) : Lt1 (encode d x) (encode d y) :=
  encode_lt1_aux h x.length x y (Nat.le_refl _) hx hy hlt

/-! ### Order preservation -/

/-- **Order preservation, bit level.** -/
theorem encode_lt {d : Dict} (h : check d = true) {x y : List Nat}
    (hx : IsBytes x) (hy : IsBytes y) (hlt : LexLt x y) :
    LexLt (encode d x) (encode d y) :=
  (encode_lt1 h hx hy hlt).lexLt

/-- **Order preservation, byte level** (zero-padded, MSB-first packed output). -/
theorem encodeBytes_lt {d : Dict} (h : check d = true) {x y : List Nat}
    (hx : IsBytes x) (hy : IsBytes y) (hlt : LexLt x y) :
    LexLt (encodeBytes d x) (encodeBytes d y) :=
  (encode_lt1 h hx hy hlt).toBytes_pad8

theorem encode_lt_iff {d : Dict} (h : check d = true) {x y : List Nat}
    (hx : IsBytes x) (hy : IsBytes y) :
    LexLt (encode d x) (encode d y) ↔ LexLt x y := by
  constructor
  · intro he
    rcases LexLt.tri x y with hlt | heq | hgt
    · exact hlt
    · rw [heq] at he; exact absurd he (LexLt.irrefl _)
    · exact absurd (encode_lt h hy hx hgt) he.asymm
  · exact encode_lt h hx hy

/-- **`a < b` iff `enc a < enc b`**, on the padded byte output. -/
theorem encodeBytes_lt_iff {d : Dict} (h : check d = true) {x y : List Nat}
    (hx : IsBytes x) (hy : IsBytes y) :
    LexLt (encodeBytes d x) (encodeBytes d y) ↔ LexLt x y := by
  constructor
  · intro he
    rcases LexLt.tri x y with hlt | heq | hgt
    · exact hlt
    · rw [heq] at he; exact absurd he (LexLt.irrefl _)
    · exact absurd (encodeBytes_lt h hy hx hgt) he.asymm
  · exact encodeBytes_lt h hx hy

theorem encode_injective {d : Dict} (h : check d = true) {x y : List Nat}
    (hx : IsBytes x) (hy : IsBytes y) (he : encode d x = encode d y) : x = y := by
  rcases LexLt.tri x y with hlt | heq | hgt
  · exact absurd he (encode_lt h hx hy hlt).ne
  · exact heq
  · exact absurd he.symm (encode_lt h hy hx hgt).ne

/-- **Injectivity** of the byte-level encoder. -/
theorem encodeBytes_injective {d : Dict} (h : check d = true) {x y : List Nat}
    (hx : IsBytes x) (hy : IsBytes y) (he : encodeBytes d x = encodeBytes d y) : x = y := by
  rcases LexLt.tri x y with hlt | heq | hgt
  · exact absurd he (encodeBytes_lt h hx hy hlt).ne
  · exact heq
  · exact absurd he.symm (encodeBytes_lt h hy hx hgt).ne

/-! ### Decoding -/

theorem findCode_of_mem {cur : Entry} {rest : List Entry} (h : checkFrom cur rest = true)
    (r : List Bool) : ∀ e ∈ cur :: rest, findCode (cur :: rest) (e.code ++ r) = some e := by
  induction rest generalizing cur with
  | nil =>
    intro e he
    have : e = cur := by simpa using he
    rw [this]
    simp [findCode, isPrefixB_append]
  | cons e₁ rest ih =>
    intro e he
    by_cases hcur : e = cur
    · rw [hcur]
      simp [findCode, isPrefixB_append]
    · have he' : e ∈ e₁ :: rest := by
        rcases List.mem_cons.mp he with h1 | h1
        · exact absurd h1 hcur
        · exact h1
      have hs := checkFrom_code_slt h e he'
      have hnp := hs.not_prefix_left r
      have hrest := (checkFrom_cons.mp h).2.2.2.2
      have := ih hrest e he'
      rw [findCode, hnp]
      simpa using this

theorem findCode_zeros {d : List Entry} (h : ∀ e ∈ d, true ∈ e.code) (k : Nat) :
    findCode d (List.replicate k false) = none := by
  induction d with
  | nil => rfl
  | cons e d ih =>
    have h1 := isPrefixB_zeros (h e List.mem_cons_self) k
    rw [findCode, h1]
    simpa using ih (fun e' he' => h e' (List.mem_cons_of_mem _ he'))

theorem findCode_lookup {d : Dict} (h : check d = true) (x : List Nat) (r : List Bool) :
    findCode d ((lookup d x).code ++ r) = some (lookup d x) := by
  obtain ⟨e₀, rest, rfl, _, hc⟩ := check_cons h
  exact findCode_of_mem hc r _ (lookupFrom_mem e₀ rest x)

theorem findCode_zeros_of_check {d : Dict} (h : check d = true) (k : Nat) :
    findCode d (List.replicate k false) = none := by
  obtain ⟨e₀, rest, rfl, _, hc⟩ := check_cons h
  exact findCode_zeros (fun e he => (entryOk_iff.mp (checkFrom_all_ok hc e he)).2.2) k

theorem decodeFuel_encode {d : Dict} (h : check d = true) :
    ∀ (n : Nat) (x : List Nat) (fuel k : Nat), x.length ≤ n → IsBytes x →
      (encode d x).length ≤ fuel →
      decodeFuel d fuel (encode d x ++ List.replicate k false) = x := by
  intro n
  induction n with
  | zero =>
    intro x fuel k hn _ _
    cases x with
    | nil =>
      rw [encode_nil, List.nil_append]
      cases fuel with
      | zero => rfl
      | succ f => simp [decodeFuel, findCode_zeros_of_check h k]
    | cons a x => simp at hn
  | succ n ih =>
    intro x fuel k hn hx hfuel
    cases x with
    | nil =>
      rw [encode_nil, List.nil_append]
      cases fuel with
      | zero => rfl
      | succ f => simp [decodeFuel, findCode_zeros_of_check h k]
    | cons a x =>
      have hxne : a :: x ≠ [] := List.cons_ne_nil a x
      have hone := (entryOk_iff.mp (lookup_entryOk h (a :: x))).2.2
      have hcpos : 0 < (lookup d (a :: x)).code.length := List.length_pos_of_mem hone
      rw [encode_step h hxne] at hfuel ⊢
      rw [List.length_append] at hfuel
      cases fuel with
      | zero => omega
      | succ f =>
        have hlen := drop_length_lt h hxne
        have hrec := ih ((a :: x).drop (lookup d (a :: x)).symLen) f k
          (by have : (a :: x).length ≤ n + 1 := hn; omega) (hx.drop _) (by omega)
        rw [List.append_assoc, decodeFuel, findCode_lookup h]
        simp only [List.drop_left, hrec]
        exact sym_append_drop h hx hxne

/-- **Decoding inverts encoding**, for any amount of trailing zero padding. -/
theorem decode_encode {d : Dict} (h : check d = true) {x : List Nat} (hx : IsBytes x)
    (k : Nat) : decode d (encode d x ++ List.replicate k false) = x := by
  unfold decode
  exact decodeFuel_encode h x.length x _ k (Nat.le_refl _) hx (by rw [List.length_append]; omega)

/-- **Byte-level round trip.** -/
theorem decodeBytes_encodeBytes {d : Dict} (h : check d = true) {x : List Nat}
    (hx : IsBytes x) : decodeBytes d (encodeBytes d x) = x := by
  unfold decodeBytes encodeBytes
  rw [fromBytes_toBytes _ (pad8_length _)]
  exact decode_encode h hx _

/-! ### The same statements with Lean's builtin order on lists -/

/-- `x < y ↔ encodeBytes d x < encodeBytes d y` with the builtin `<` on `List Nat`. -/
theorem encodeBytes_lt_iff_builtin {d : Dict} (h : check d = true) {x y : List Nat}
    (hx : IsBytes x) (hy : IsBytes y) :
    encodeBytes d x < encodeBytes d y ↔ x < y := by
  rw [← LexLt_iff_lt_nat, ← LexLt_iff_lt_nat]
  exact encodeBytes_lt_iff h hx hy

/-- `x < y ↔ encode d x < encode d y` with the builtin `<` on `List Nat` / `List Bool`. -/
theorem encode_lt_iff_builtin {d : Dict} (h : check d = true) {x y : List Nat}
    (hx : IsBytes x) (hy : IsBytes y) :
    encode d x < encode d y ↔ x < y := by
  rw [← LexLt_iff_lt_nat, ← LexLt_iff_lt_bool]
  exact encode_lt_iff h hx hy

end Hope
