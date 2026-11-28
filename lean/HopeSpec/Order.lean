/-
  HopeSpec.Order — lexicographic order on lists over a decidable strict total order.

  The order is the usual dictionary order in which a proper prefix is smaller
  (`"ab" < "abc"`).  It is defined by a `Bool`-valued, tail-recursive function so
  that the very same definition is used by the proofs and by the executable
  checker.  `LexLt_iff_lt` at the end bridges it to Lean's builtin `<` on lists.
-/

namespace Hope

/-- A decidable strict total order. -/
class LinOrd (α : Type) where
  lt : α → α → Prop
  dec : ∀ a b, Decidable (lt a b)
  irrefl : ∀ a, ¬ lt a a
  trans : ∀ {a b c}, lt a b → lt b c → lt a c
  tri : ∀ a b, lt a b ∨ a = b ∨ lt b a

instance {α : Type} [LinOrd α] (a b : α) : Decidable (LinOrd.lt a b) := LinOrd.dec a b

instance instLinOrdNat : LinOrd Nat where
  lt a b := a < b
  dec a b := Nat.decLt a b
  irrefl := Nat.lt_irrefl
  trans := Nat.lt_trans
  tri a b := by omega

instance instLinOrdBool : LinOrd Bool where
  lt a b := a = false ∧ b = true
  dec _ _ := inferInstance
  irrefl := by
    intro a ⟨h1, h2⟩
    rw [h1] at h2
    exact Bool.noConfusion h2
  trans := by
    intro a b c h1 h2
    exact ⟨h1.1, h2.2⟩
  tri := by
    intro a b
    cases a <;> cases b
    · exact Or.inr (Or.inl rfl)
    · exact Or.inl ⟨rfl, rfl⟩
    · exact Or.inr (Or.inr ⟨rfl, rfl⟩)
    · exact Or.inr (Or.inl rfl)

theorem nat_lt_iff {a b : Nat} : LinOrd.lt a b ↔ a < b := Iff.rfl
theorem bool_lt_iff {a b : Bool} : LinOrd.lt a b ↔ (a = false ∧ b = true) := Iff.rfl

section
variable {α : Type} [LinOrd α]

theorem LinOrd.asymm {a b : α} (h : LinOrd.lt a b) : ¬ LinOrd.lt b a :=
  fun h' => LinOrd.irrefl a (LinOrd.trans h h')

/-- Boolean lexicographic comparison: `lexb x y = true` iff `x` is strictly below `y`. -/
def lexb : List α → List α → Bool
  | [], [] => false
  | [], _ :: _ => true
  | _ :: _, [] => false
  | a :: x, b :: y => decide (LinOrd.lt a b) || (!decide (LinOrd.lt b a) && lexb x y)

/-- Strict lexicographic order (a proper prefix is smaller). -/
def LexLt (x y : List α) : Prop := lexb x y = true

/-- Non-strict lexicographic order, defined as `¬ y < x`. -/
def LexLe (x y : List α) : Prop := lexb y x = false

instance (x y : List α) : Decidable (LexLt x y) :=
  inferInstanceAs (Decidable (lexb x y = true))
instance (x y : List α) : Decidable (LexLe x y) :=
  inferInstanceAs (Decidable (lexb y x = false))

@[simp] theorem not_LexLt_nil (x : List α) : ¬ LexLt x [] := by
  cases x <;> simp [LexLt, lexb]

@[simp] theorem LexLt_nil_cons (b : α) (y : List α) : LexLt [] (b :: y) := by
  simp [LexLt, lexb]

theorem LexLt_cons_cons {a b : α} {x y : List α} :
    LexLt (a :: x) (b :: y) ↔ LinOrd.lt a b ∨ (a = b ∧ LexLt x y) := by
  simp only [LexLt, lexb, Bool.or_eq_true, Bool.and_eq_true, decide_eq_true_eq,
    Bool.not_eq_true', decide_eq_false_iff_not]
  constructor
  · rintro (h | ⟨h1, h2⟩)
    · exact Or.inl h
    · rcases LinOrd.tri a b with h | h | h
      · exact Or.inl h
      · exact Or.inr ⟨h, h2⟩
      · exact absurd h h1
  · rintro (h | ⟨rfl, h2⟩)
    · exact Or.inl h
    · exact Or.inr ⟨LinOrd.irrefl a, h2⟩

theorem LexLt_nil_iff {y : List α} : LexLt [] y ↔ y ≠ [] := by
  cases y <;> simp

theorem LexLe_iff_not_lt {x y : List α} : LexLe x y ↔ ¬ LexLt y x := by
  simp [LexLe, LexLt]

theorem LexLt.irrefl (x : List α) : ¬ LexLt x x := by
  induction x with
  | nil => simp
  | cons a x ih =>
    rw [LexLt_cons_cons]
    rintro (h | ⟨_, h⟩)
    · exact LinOrd.irrefl a h
    · exact ih h

theorem LexLt.trans {x y z : List α} (h1 : LexLt x y) (h2 : LexLt y z) : LexLt x z := by
  induction x generalizing y z with
  | nil =>
    cases z with
    | nil => exact absurd h2 (not_LexLt_nil y)
    | cons c z => simp
  | cons a x ih =>
    cases y with
    | nil => exact absurd h1 (not_LexLt_nil _)
    | cons b y =>
      cases z with
      | nil => exact absurd h2 (not_LexLt_nil _)
      | cons c z =>
        rw [LexLt_cons_cons] at h1 h2 ⊢
        rcases h1 with h1 | ⟨rfl, h1⟩
        · rcases h2 with h2 | ⟨rfl, _⟩
          · exact Or.inl (LinOrd.trans h1 h2)
          · exact Or.inl h1
        · rcases h2 with h2 | ⟨rfl, h2⟩
          · exact Or.inl h2
          · exact Or.inr ⟨rfl, ih h1 h2⟩

theorem LexLt.asymm {x y : List α} (h : LexLt x y) : ¬ LexLt y x :=
  fun h' => LexLt.irrefl x (LexLt.trans h h')

theorem LexLt.ne {x y : List α} (h : LexLt x y) : x ≠ y := by
  rintro rfl
  exact LexLt.irrefl x h

theorem LexLt.tri (x y : List α) : LexLt x y ∨ x = y ∨ LexLt y x := by
  induction x generalizing y with
  | nil =>
    cases y with
    | nil => exact Or.inr (Or.inl rfl)
    | cons b y => exact Or.inl (LexLt_nil_cons b y)
  | cons a x ih =>
    cases y with
    | nil => exact Or.inr (Or.inr (LexLt_nil_cons a x))
    | cons b y =>
      rw [LexLt_cons_cons, LexLt_cons_cons]
      rcases LinOrd.tri a b with h | rfl | h
      · exact Or.inl (Or.inl h)
      · rcases ih y with h | rfl | h
        · exact Or.inl (Or.inr ⟨rfl, h⟩)
        · exact Or.inr (Or.inl rfl)
        · exact Or.inr (Or.inr (Or.inr ⟨rfl, h⟩))
      · exact Or.inr (Or.inr (Or.inl h))

theorem LexLe_iff {x y : List α} : LexLe x y ↔ LexLt x y ∨ x = y := by
  rw [LexLe_iff_not_lt]
  constructor
  · intro h
    rcases LexLt.tri x y with h' | h' | h'
    · exact Or.inl h'
    · exact Or.inr h'
    · exact absurd h' h
  · rintro (h | rfl)
    · exact LexLt.asymm h
    · exact LexLt.irrefl x

theorem LexLe.refl (x : List α) : LexLe x x := LexLe_iff.mpr (Or.inr rfl)

theorem LexLt.le {x y : List α} (h : LexLt x y) : LexLe x y := LexLe_iff.mpr (Or.inl h)

theorem LexLt.of_lt_of_le {x y z : List α} (h1 : LexLt x y) (h2 : LexLe y z) : LexLt x z := by
  rcases LexLe_iff.mp h2 with h | rfl
  · exact LexLt.trans h1 h
  · exact h1

theorem LexLt.of_le_of_lt {x y z : List α} (h1 : LexLe x y) (h2 : LexLt y z) : LexLt x z := by
  rcases LexLe_iff.mp h1 with h | rfl
  · exact LexLt.trans h h2
  · exact h2

theorem LexLe.trans {x y z : List α} (h1 : LexLe x y) (h2 : LexLe y z) : LexLe x z := by
  rcases LexLe_iff.mp h1 with h | rfl
  · exact (LexLt.of_lt_of_le h h2).le
  · exact h2

theorem LexLe.antisymm {x y : List α} (h1 : LexLe x y) (h2 : LexLe y x) : x = y := by
  rcases LexLe_iff.mp h1 with h | h
  · exact absurd h (LexLe_iff_not_lt.mp h2)
  · exact h

/-- A common prefix can be cancelled. -/
theorem LexLt_append_left (p : List α) {x y : List α} :
    LexLt (p ++ x) (p ++ y) ↔ LexLt x y := by
  induction p with
  | nil => simp
  | cons a p ih =>
    rw [List.cons_append, List.cons_append, LexLt_cons_cons, ih]
    constructor
    · rintro (h | ⟨_, h⟩)
      · exact absurd h (LinOrd.irrefl a)
      · exact h
    · intro h
      exact Or.inr ⟨rfl, h⟩

/-- A list is below-or-equal each of its extensions. -/
theorem LexLe_append_right (p t : List α) : LexLe p (p ++ t) := by
  rw [LexLe_iff_not_lt]
  intro h
  have h' : LexLt (p ++ t) (p ++ []) := by simpa using h
  exact not_LexLt_nil t ((LexLt_append_left p).mp h')

/-- A list is strictly below each of its proper extensions. -/
theorem LexLt_append_cons (p : List α) (c : α) (t : List α) : LexLt p (p ++ c :: t) := by
  have h : LexLt (p ++ []) (p ++ c :: t) := (LexLt_append_left p).mpr (LexLt_nil_cons c t)
  simpa using h

/-- Comparing concatenations whose first blocks have equal length is block-wise. -/
theorem LexLt_append_of_length_eq {u₁ v₁ : List α} (u₂ v₂ : List α)
    (h : u₁.length = v₁.length) :
    LexLt (u₁ ++ u₂) (v₁ ++ v₂) ↔ LexLt u₁ v₁ ∨ (u₁ = v₁ ∧ LexLt u₂ v₂) := by
  induction u₁ generalizing v₁ with
  | nil =>
    cases v₁ with
    | nil => simp
    | cons b v₁ => simp at h
  | cons a u₁ ih =>
    cases v₁ with
    | nil => simp at h
    | cons b v₁ =>
      have h' : u₁.length = v₁.length := by simpa using h
      rw [List.cons_append, List.cons_append, LexLt_cons_cons, LexLt_cons_cons, ih h']
      constructor
      · rintro (h1 | ⟨rfl, h2 | ⟨rfl, h3⟩⟩)
        · exact Or.inl (Or.inl h1)
        · exact Or.inl (Or.inr ⟨rfl, h2⟩)
        · exact Or.inr ⟨rfl, h3⟩
      · rintro ((h1 | ⟨rfl, h2⟩) | ⟨heq, h3⟩)
        · exact Or.inl h1
        · exact Or.inr ⟨rfl, Or.inl h2⟩
        · cases heq
          exact Or.inr ⟨rfl, Or.inr ⟨rfl, h3⟩⟩

end

/-! ### Bridges to Lean's builtin `<` on lists -/

theorem LexLt_iff_lt_nat (x y : List Nat) : LexLt x y ↔ x < y := by
  induction x generalizing y with
  | nil => cases y <;> simp
  | cons a x ih =>
    cases y with
    | nil => simp
    | cons b y => rw [LexLt_cons_cons, List.cons_lt_cons_iff, ih, nat_lt_iff]

theorem LexLt_iff_lt_bool (x y : List Bool) : LexLt x y ↔ x < y := by
  induction x generalizing y with
  | nil => cases y <;> simp
  | cons a x ih =>
    cases y with
    | nil => simp
    | cons b y =>
      rw [LexLt_cons_cons, List.cons_lt_cons_iff, ih, bool_lt_iff]
      cases a <;> cases b <;> simp <;> decide

end Hope
