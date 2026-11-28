/-
  HopeSpec.Bits — relations on code words (bit strings) and packing into bytes.

  * `SLt u v`  : `u` and `v` first differ at a position where `u` has `0` and
                 `v` has `1`.  For a sorted code book this single relation gives
                 both monotonicity and prefix-freeness.
  * `Lt1 u v`  : `SLt u v`, or `u` is a proper prefix of `v` and the remainder
                 of `v` contains a `1`.  This is exactly the strength needed to
                 survive zero-padding to a byte boundary.
  * `pad8`, `toBytes`, `fromBytes` : MSB-first packing with zero padding.
-/
import HopeSpec.Order

namespace Hope

/-! ### `SLt` -/

/-- `sltb u v = true` iff `u = p ++ false :: s` and `v = p ++ true :: t` for some `p s t`. -/
def sltb : List Bool → List Bool → Bool
  | a :: s, b :: t => (!a && b) || (a == b && sltb s t)
  | _, _ => false

/-- Strictly smaller *and* neither word is a prefix of the other. -/
def SLt (u v : List Bool) : Prop := sltb u v = true

instance (u v : List Bool) : Decidable (SLt u v) :=
  inferInstanceAs (Decidable (sltb u v = true))

@[simp] theorem not_SLt_nil_left (v : List Bool) : ¬ SLt [] v := by
  simp [SLt, sltb]

@[simp] theorem not_SLt_nil_right (u : List Bool) : ¬ SLt u [] := by
  cases u <;> simp [SLt, sltb]

theorem SLt_cons_cons {a b : Bool} {s t : List Bool} :
    SLt (a :: s) (b :: t) ↔ (a = false ∧ b = true) ∨ (a = b ∧ SLt s t) := by
  simp only [SLt, sltb, Bool.or_eq_true, Bool.and_eq_true, Bool.not_eq_true', beq_iff_eq]

/-- The defining characterisation of `SLt`. -/
theorem SLt_iff {u v : List Bool} :
    SLt u v ↔ ∃ p s t, u = p ++ false :: s ∧ v = p ++ true :: t := by
  constructor
  · intro h
    induction u generalizing v with
    | nil => exact absurd h (not_SLt_nil_left v)
    | cons a u ih =>
      cases v with
      | nil => exact absurd h (not_SLt_nil_right _)
      | cons b v =>
        rcases SLt_cons_cons.mp h with ⟨rfl, rfl⟩ | ⟨rfl, h'⟩
        · exact ⟨[], u, v, rfl, rfl⟩
        · obtain ⟨p, s, t, rfl, rfl⟩ := ih h'
          exact ⟨a :: p, s, t, rfl, rfl⟩
  · rintro ⟨p, s, t, rfl, rfl⟩
    induction p with
    | nil => exact SLt_cons_cons.mpr (Or.inl ⟨rfl, rfl⟩)
    | cons a p ih => exact SLt_cons_cons.mpr (Or.inr ⟨rfl, ih⟩)

theorem SLt.trans {u v w : List Bool} (h1 : SLt u v) (h2 : SLt v w) : SLt u w := by
  induction u generalizing v w with
  | nil => exact absurd h1 (not_SLt_nil_left v)
  | cons a u ih =>
    cases v with
    | nil => exact absurd h1 (not_SLt_nil_right _)
    | cons b v =>
      cases w with
      | nil => exact absurd h2 (not_SLt_nil_right _)
      | cons c w =>
        rw [SLt_cons_cons] at h1 h2 ⊢
        rcases h1 with ⟨ha, hb⟩ | ⟨rfl, h1⟩
        · rcases h2 with ⟨hb', _⟩ | ⟨rfl, _⟩
          · rw [hb] at hb'; exact Bool.noConfusion hb'
          · exact Or.inl ⟨ha, hb⟩
        · rcases h2 with h2 | ⟨rfl, h2⟩
          · exact Or.inl h2
          · exact Or.inr ⟨rfl, ih h1 h2⟩

/-- `SLt` is insensitive to whatever follows the two words. -/
theorem SLt.append {c c' : List Bool} (h : SLt c c') (s t : List Bool) :
    SLt (c ++ s) (c' ++ t) := by
  induction c generalizing c' with
  | nil => exact absurd h (not_SLt_nil_left c')
  | cons a c ih =>
    cases c' with
    | nil => exact absurd h (not_SLt_nil_right _)
    | cons b c' =>
      rw [List.cons_append, List.cons_append, SLt_cons_cons]
      rcases SLt_cons_cons.mp h with h1 | ⟨rfl, h1⟩
      · exact Or.inl h1
      · exact Or.inr ⟨rfl, ih h1⟩

/-! ### `Lt1` -/

/-- Boolean form of `Lt1`. -/
def lt1b : List Bool → List Bool → Bool
  | [], v => v.contains true
  | _ :: _, [] => false
  | a :: s, b :: t => (!a && b) || (a == b && lt1b s t)

/-- `u` is below `v` in a way that zero padding cannot blur: either they first
differ with `0` in `u` and `1` in `v`, or `v` extends `u` by bits containing a `1`. -/
def Lt1 (u v : List Bool) : Prop := lt1b u v = true

theorem Lt1_nil_iff {v : List Bool} : Lt1 [] v ↔ true ∈ v := by
  simp [Lt1, lt1b]

@[simp] theorem not_Lt1_cons_nil (a : Bool) (s : List Bool) : ¬ Lt1 (a :: s) [] := by
  simp [Lt1, lt1b]

theorem Lt1_cons_cons {a b : Bool} {s t : List Bool} :
    Lt1 (a :: s) (b :: t) ↔ (a = false ∧ b = true) ∨ (a = b ∧ Lt1 s t) := by
  simp only [Lt1, lt1b, Bool.or_eq_true, Bool.and_eq_true, Bool.not_eq_true', beq_iff_eq]

theorem SLt.lt1 {u v : List Bool} (h : SLt u v) : Lt1 u v := by
  induction u generalizing v with
  | nil => exact absurd h (not_SLt_nil_left v)
  | cons a u ih =>
    cases v with
    | nil => exact absurd h (not_SLt_nil_right _)
    | cons b v =>
      rw [Lt1_cons_cons]
      rcases SLt_cons_cons.mp h with h1 | ⟨rfl, h1⟩
      · exact Or.inl h1
      · exact Or.inr ⟨rfl, ih h1⟩

theorem Lt1_append_left (c : List Bool) {s t : List Bool} (h : Lt1 s t) :
    Lt1 (c ++ s) (c ++ t) := by
  induction c with
  | nil => exact h
  | cons a c ih =>
    rw [List.cons_append, List.cons_append, Lt1_cons_cons]
    exact Or.inr ⟨rfl, ih⟩

theorem Lt1_zeros_of_mem {v : List Bool} (h : true ∈ v) (k : Nat) (w : List Bool) :
    Lt1 (List.replicate k false) (v ++ w) := by
  induction v generalizing k with
  | nil => simp at h
  | cons b v ih =>
    cases k with
    | zero =>
      rw [List.replicate_zero, Lt1_nil_iff]
      exact List.mem_append_left w h
    | succ k =>
      rw [List.replicate_succ, List.cons_append, Lt1_cons_cons]
      cases b with
      | true => exact Or.inl ⟨rfl, rfl⟩
      | false =>
        have h' : true ∈ v := by simpa using h
        exact Or.inr ⟨rfl, ih h' k⟩

/-- `Lt1` survives appending zeros (of any, possibly different, lengths) to both sides. -/
theorem Lt1.pad {u v : List Bool} (h : Lt1 u v) (k m : Nat) :
    Lt1 (u ++ List.replicate k false) (v ++ List.replicate m false) := by
  induction u generalizing v with
  | nil =>
    rw [List.nil_append]
    exact Lt1_zeros_of_mem (Lt1_nil_iff.mp h) k _
  | cons a u ih =>
    cases v with
    | nil => exact absurd h (not_Lt1_cons_nil a u)
    | cons b v =>
      rw [List.cons_append, List.cons_append, Lt1_cons_cons]
      rcases Lt1_cons_cons.mp h with h1 | ⟨rfl, h1⟩
      · exact Or.inl h1
      · exact Or.inr ⟨rfl, ih h1⟩

/-- `Lt1` refines the plain lexicographic order on bit strings. -/
theorem Lt1.lexLt {u v : List Bool} (h : Lt1 u v) : LexLt u v := by
  induction u generalizing v with
  | nil =>
    have hm := Lt1_nil_iff.mp h
    cases v with
    | nil => simp at hm
    | cons b v => exact LexLt_nil_cons b v
  | cons a u ih =>
    cases v with
    | nil => exact absurd h (not_Lt1_cons_nil a u)
    | cons b v =>
      rw [LexLt_cons_cons]
      rcases Lt1_cons_cons.mp h with h1 | ⟨rfl, h1⟩
      · exact Or.inl h1
      · exact Or.inr ⟨rfl, ih h1⟩

/-! ### Prefix test (used by the decoder) -/

/-- `isPrefixB c bs = true` iff `c` is a prefix of `bs`. -/
def isPrefixB : List Bool → List Bool → Bool
  | [], _ => true
  | _ :: _, [] => false
  | a :: s, b :: t => a == b && isPrefixB s t

theorem isPrefixB_iff {c bs : List Bool} : isPrefixB c bs = true ↔ c <+: bs := by
  induction c generalizing bs with
  | nil => simp [isPrefixB]
  | cons a c ih =>
    cases bs with
    | nil => simp [isPrefixB]
    | cons b bs =>
      simp only [isPrefixB, Bool.and_eq_true, beq_iff_eq, ih, List.cons_prefix_cons]

theorem isPrefixB_append (c r : List Bool) : isPrefixB c (c ++ r) = true :=
  isPrefixB_iff.mpr (List.prefix_append c r)

theorem SLt.not_prefix_left {a b : List Bool} (h : SLt a b) (r : List Bool) :
    isPrefixB a (b ++ r) = false := by
  induction a generalizing b with
  | nil => exact absurd h (not_SLt_nil_left b)
  | cons x a ih =>
    cases b with
    | nil => exact absurd h (not_SLt_nil_right _)
    | cons y b =>
      rw [List.cons_append]
      rcases SLt_cons_cons.mp h with ⟨rfl, rfl⟩ | ⟨rfl, h1⟩
      · simp [isPrefixB]
      · simp [isPrefixB, ih h1]

theorem SLt.not_prefix_right {a b : List Bool} (h : SLt a b) (r : List Bool) :
    isPrefixB b (a ++ r) = false := by
  induction a generalizing b with
  | nil => exact absurd h (not_SLt_nil_left b)
  | cons x a ih =>
    cases b with
    | nil => exact absurd h (not_SLt_nil_right _)
    | cons y b =>
      rw [List.cons_append]
      rcases SLt_cons_cons.mp h with ⟨rfl, rfl⟩ | ⟨rfl, h1⟩
      · simp [isPrefixB]
      · simp [isPrefixB, ih h1]

theorem isPrefixB_zeros {c : List Bool} (h : true ∈ c) (k : Nat) :
    isPrefixB c (List.replicate k false) = false := by
  induction c generalizing k with
  | nil => simp at h
  | cons a c ih =>
    cases k with
    | zero => simp [isPrefixB]
    | succ k =>
      rw [List.replicate_succ]
      cases a with
      | true => simp [isPrefixB]
      | false =>
        have h' : true ∈ c := by simpa using h
        simp [isPrefixB, ih h' k]

/-! ### Packing bits into bytes -/

/-- Value of a bit string read MSB-first. -/
def bitsVal : List Bool → Nat
  | [] => 0
  | b :: t => b.toNat * 2 ^ t.length + bitsVal t

theorem bitsVal_lt (u : List Bool) : bitsVal u < 2 ^ u.length := by
  induction u with
  | nil => simp [bitsVal]
  | cons b t ih =>
    simp only [bitsVal, List.length_cons, Nat.pow_succ]
    cases b <;> simp <;> omega

/-- On equal-length bit strings the lexicographic order is the numeric order. -/
theorem bitsVal_lt_iff {u v : List Bool} (h : u.length = v.length) :
    LexLt u v ↔ bitsVal u < bitsVal v := by
  induction u generalizing v with
  | nil =>
    cases v with
    | nil => simp [bitsVal]
    | cons b v => simp at h
  | cons a s ih =>
    cases v with
    | nil => simp at h
    | cons b t =>
      have h' : s.length = t.length := by simpa using h
      have hs := bitsVal_lt s
      have ht := bitsVal_lt t
      rw [h'] at hs
      rw [LexLt_cons_cons, bool_lt_iff, ih h']
      simp only [bitsVal, h']
      cases a <;> cases b <;> simp <;> omega

theorem bitsVal_inj {u v : List Bool} (h : u.length = v.length)
    (hv : bitsVal u = bitsVal v) : u = v := by
  induction u generalizing v with
  | nil =>
    cases v with
    | nil => rfl
    | cons b v => simp at h
  | cons a s ih =>
    cases v with
    | nil => simp at h
    | cons b t =>
      have h' : s.length = t.length := by simpa using h
      have hs := bitsVal_lt s
      have ht := bitsVal_lt t
      rw [h'] at hs
      simp only [bitsVal, h'] at hv
      have hab : a = b ∧ bitsVal s = bitsVal t := by
        cases a <;> cases b <;> simp at hv ⊢ <;> omega
      rw [hab.1, ih h' hab.2]

/-- Zero-pad a bit string to a multiple of 8 bits. -/
def pad8 (u : List Bool) : List Bool :=
  u ++ List.replicate ((8 - u.length % 8) % 8) false

theorem pad8_length (u : List Bool) : (pad8 u).length % 8 = 0 := by
  simp only [pad8, List.length_append, List.length_replicate]
  omega

/-- Pack bits into bytes, 8 at a time, MSB first. -/
def toBytes (bs : List Bool) : List Nat :=
  match bs with
  | [] => []
  | b :: rest => bitsVal ((b :: rest).take 8) :: toBytes ((b :: rest).drop 8)
termination_by bs.length
decreasing_by
  simp only [List.length_drop, List.length_cons]
  omega

theorem toBytes_nil : toBytes [] = [] := by
  rw [toBytes]

theorem toBytes_cons (b : Bool) (rest : List Bool) :
    toBytes (b :: rest) = bitsVal ((b :: rest).take 8) :: toBytes ((b :: rest).drop 8) := by
  rw [toBytes]

/-- Packing whole bytes preserves the lexicographic order. -/
theorem toBytes_lt : ∀ (a b : List Bool), a.length % 8 = 0 → b.length % 8 = 0 →
    LexLt a b → LexLt (toBytes a) (toBytes b)
  | [], b, _, _, h => by
    cases b with
    | nil => exact absurd h (not_LexLt_nil _)
    | cons c t =>
      rw [toBytes_nil, toBytes_cons]
      exact LexLt_nil_cons _ _
  | a0 :: a', b, ha, hb, h => by
    cases b with
    | nil => exact absurd h (not_LexLt_nil _)
    | cons b0 b' =>
      have hla : 8 ≤ (a0 :: a').length := by
        simp only [List.length_cons] at ha ⊢; omega
      have hlb : 8 ≤ (b0 :: b').length := by
        simp only [List.length_cons] at hb ⊢; omega
      have hta : ((a0 :: a').take 8).length = 8 := by
        rw [List.length_take]; omega
      have htb : ((b0 :: b').take 8).length = 8 := by
        rw [List.length_take]; omega
      have hda : ((a0 :: a').drop 8).length % 8 = 0 := by
        rw [List.length_drop]; omega
      have hdb : ((b0 :: b').drop 8).length % 8 = 0 := by
        rw [List.length_drop]; omega
      have hdec : ((a0 :: a').drop 8).length < (a0 :: a').length := by
        rw [List.length_drop]; omega
      have h' : LexLt ((a0 :: a').take 8 ++ (a0 :: a').drop 8)
          ((b0 :: b').take 8 ++ (b0 :: b').drop 8) := by
        rw [List.take_append_drop, List.take_append_drop]; exact h
      rw [toBytes_cons, toBytes_cons, LexLt_cons_cons, nat_lt_iff]
      rcases (LexLt_append_of_length_eq _ _ (hta.trans htb.symm)).mp h' with h1 | ⟨heq, h2⟩
      · exact Or.inl ((bitsVal_lt_iff (hta.trans htb.symm)).mp h1)
      · exact Or.inr ⟨by rw [heq], toBytes_lt _ _ hda hdb h2⟩
termination_by a => a.length

/-- The byte-level consequence of `Lt1`: after zero padding and packing, the
byte strings are strictly ordered. -/
theorem Lt1.toBytes_pad8 {u v : List Bool} (h : Lt1 u v) :
    LexLt (toBytes (pad8 u)) (toBytes (pad8 v)) :=
  toBytes_lt _ _ (pad8_length u) (pad8_length v) (h.pad _ _).lexLt

/-! ### Unpacking -/

/-- The `w` low bits of `v`, MSB first. -/
def natToBits : Nat → Nat → List Bool
  | 0, _ => []
  | w + 1, v => (v / 2 ^ w % 2 == 1) :: natToBits w (v % 2 ^ w)

/-- Unpack bytes into bits, MSB first. -/
def fromBytes : List Nat → List Bool
  | [] => []
  | v :: rest => natToBits 8 v ++ fromBytes rest

theorem natToBits_bitsVal (u : List Bool) : natToBits u.length (bitsVal u) = u := by
  induction u with
  | nil => rfl
  | cons b t ih =>
    have ht := bitsVal_lt t
    have hpos : 0 < 2 ^ t.length := Nat.pos_of_ne_zero (by simp)
    have hdiv : (b.toNat * 2 ^ t.length + bitsVal t) / 2 ^ t.length = b.toNat := by
      rw [Nat.add_comm, Nat.add_mul_div_right _ _ hpos, Nat.div_eq_of_lt ht, Nat.zero_add]
    have hmod : (b.toNat * 2 ^ t.length + bitsVal t) % 2 ^ t.length = bitsVal t := by
      rw [Nat.add_comm, Nat.add_mul_mod_self_right, Nat.mod_eq_of_lt ht]
    simp only [List.length_cons, natToBits, bitsVal, hdiv, hmod, ih]
    cases b <;> simp

theorem fromBytes_toBytes : ∀ (a : List Bool), a.length % 8 = 0 → fromBytes (toBytes a) = a
  | [], _ => by rw [toBytes_nil]; rfl
  | a0 :: a', ha => by
    have hla : 8 ≤ (a0 :: a').length := by
      simp only [List.length_cons] at ha ⊢; omega
    have hta : ((a0 :: a').take 8).length = 8 := by
      rw [List.length_take]; omega
    have hda : ((a0 :: a').drop 8).length % 8 = 0 := by
      rw [List.length_drop]; omega
    have hdec : ((a0 :: a').drop 8).length < (a0 :: a').length := by
      rw [List.length_drop]; omega
    have h8 := natToBits_bitsVal ((a0 :: a').take 8)
    rw [hta] at h8
    rw [toBytes_cons, fromBytes, h8, fromBytes_toBytes _ hda, List.take_append_drop]
termination_by a => a.length

end Hope
