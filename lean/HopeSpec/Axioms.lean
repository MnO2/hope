/-
  HopeSpec.Axioms — audit: which axioms do the main theorems depend on?
  (Expected: only Lean's standard `propext`, `Quot.sound`, possibly `Classical.choice`;
  no `sorryAx`, no project-specific axioms.)
-/
import HopeSpec.Theorems

open Hope

#print axioms lookup_spec
#print axioms lookup_sym_prefix
#print axioms encode_lt
#print axioms encode_lt_iff
#print axioms encode_injective
#print axioms encodeBytes_lt
#print axioms encodeBytes_lt_iff
#print axioms encodeBytes_injective
#print axioms decode_encode
#print axioms decodeBytes_encodeBytes
#print axioms encodeBytes_lt_iff_builtin
#print axioms encode_lt_iff_builtin
