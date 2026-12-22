/-
  hope_check — replay a dictionary + test vectors exported by the Rust library
  through the verified Lean model.

    hope_check FILE...

  For each file it
    1. runs the verified checker `Hope.check` on the dictionary,
    2. recomputes `Hope.encodeBytes` for every key and compares with the bytes
       produced by Rust,
    3. checks `Hope.decodeBytes (Hope.encodeBytes key) = key` on the first 50 keys,
  and prints one summary line.

  The exit status says why a file failed (see `Verdict`), so that a caller can
  tell a rejected dictionary from a file that was never checked. With several
  files it is the status of the first one that failed.

  File format (text):
    hope-export v1
    scheme <name>
    entries <n>
    <lo_hex> <sym_len> <code as 0/1 string>      (n lines)
    keys <m>
    <key_hex or -> <enc_hex or ->                (m lines; "-" is the empty string)
-/
import HopeSpec

open Hope

def hexDigit (c : Char) : Option Nat :=
  if '0' ≤ c ∧ c ≤ '9' then some (c.toNat - '0'.toNat)
  else if 'a' ≤ c ∧ c ≤ 'f' then some (c.toNat - 'a'.toNat + 10)
  else if 'A' ≤ c ∧ c ≤ 'F' then some (c.toNat - 'A'.toNat + 10)
  else none

def parseHexChars : List Char → List Nat → Option (List Nat)
  | [], acc => some acc.reverse
  | [_], _ => none
  | h :: l :: rest, acc =>
    match hexDigit h, hexDigit l with
    | some a, some b => parseHexChars rest ((a * 16 + b) :: acc)
    | _, _ => none

/-- Parse a hex string (`-` denotes the empty byte string). -/
def parseHex (s : String) : Option (List Nat) :=
  if s == "-" then some [] else parseHexChars s.toList []

def parseBitChars : List Char → List Bool → Option (List Bool)
  | [], acc => some acc.reverse
  | '0' :: rest, acc => parseBitChars rest (false :: acc)
  | '1' :: rest, acc => parseBitChars rest (true :: acc)
  | _ :: _, _ => none

def parseBits (s : String) : Option (List Bool) := parseBitChars s.toList []

structure Export where
  scheme : String
  dict : Dict
  keys : Array (List Nat × List Nat)

def fields (line : String) : List String :=
  (line.splitOn " ").filter (fun s => !s.isEmpty)

def stripCR (s : String) : String :=
  String.ofList (s.toList.filter (fun c => c != '\r'))

def parseCount (line : String) (tag : String) : Except String Nat :=
  match fields line with
  | [t, n] =>
    if t == tag then
      match n.toNat? with
      | some v => pure v
      | none => throw s!"bad count in '{line}'"
    else throw s!"expected '{tag} <n>', got '{line}'"
  | _ => throw s!"expected '{tag} <n>', got '{line}'"

def parseExport (content : String) : Except String Export := do
  let lines := ((content.splitOn "\n").map stripCR).toArray
  if lines.size < 3 then throw "file too short"
  if lines[0]! != "hope-export v1" then throw s!"bad header '{lines[0]!}'"
  let scheme ←
    match fields lines[1]! with
    | ["scheme", name] => pure name
    | _ => throw s!"expected 'scheme <name>', got '{lines[1]!}'"
  let n ← parseCount lines[2]! "entries"
  if lines.size < 3 + n + 1 then throw "truncated entries section"
  let mut entries : Array Entry := Array.mkEmpty n
  for i in [0:n] do
    let line := lines[3 + i]!
    match fields line with
    | [loHex, symLen, code] =>
      match parseHex loHex, symLen.toNat?, parseBits code with
      | some lo, some sl, some c => entries := entries.push { lo := lo, symLen := sl, code := c }
      | _, _, _ => throw s!"bad entry line {4 + i}: '{line}'"
    | _ => throw s!"bad entry line {4 + i}: '{line}'"
  let m ← parseCount lines[3 + n]! "keys"
  if lines.size < 4 + n + m then throw "truncated keys section"
  let mut keys : Array (List Nat × List Nat) := Array.mkEmpty m
  for i in [0:m] do
    let line := lines[4 + n + i]!
    match fields line with
    | [keyHex, encHex] =>
      match parseHex keyHex, parseHex encHex with
      | some k, some e => keys := keys.push (k, e)
      | _, _ => throw s!"bad key line {5 + n + i}: '{line}'"
    | _ => throw s!"bad key line {5 + n + i}: '{line}'"
  return { scheme := scheme, dict := entries.toList, keys := keys }

/-- Outcome of checking one file. -/
inductive Verdict where
  /-- everything holds -/
  | ok
  /-- `check` rejected the dictionary -/
  | dictRejected
  /-- an encoding differs from the model's, or a round trip fails -/
  | encodingWrong
  /-- the file is missing or malformed: nothing was checked -/
  | unreadable
  deriving BEq

/-- Status 1 is left out on purpose: `lake exe` uses it for its own errors. -/
def Verdict.exitCode : Verdict → UInt32
  | .ok => 0
  | .dictRejected => 10
  | .encodingWrong => 11
  | .unreadable => 12

def checkFile (path : String) : IO Verdict := do
  let t0 ← IO.monoMsNow
  let content ← IO.FS.readFile path
  match parseExport content with
  | .error e =>
    IO.println s!"FAIL {path}: parse error: {e}"
    return .unreadable
  | .ok ex =>
    let dictOk := check ex.dict
    let mut mismatches := 0
    let mut firstBad : Option Nat := none
    for i in [0:ex.keys.size] do
      let (k, expected) := ex.keys[i]!
      if encodeBytes ex.dict k != expected then
        mismatches := mismatches + 1
        if firstBad.isNone then firstBad := some i
    let mut roundtripFails := 0
    for i in [0:min 50 ex.keys.size] do
      let (k, _) := ex.keys[i]!
      if decodeBytes ex.dict (encodeBytes ex.dict k) != k then
        roundtripFails := roundtripFails + 1
    let t1 ← IO.monoMsNow
    let verdict : Verdict :=
      if !dictOk then .dictRejected
      else if mismatches != 0 || roundtripFails != 0 then .encodingWrong
      else .ok
    let status := if verdict == .ok then "OK  " else "FAIL"
    let bad := match firstBad with
      | some i => s!" first_mismatch_key_index={i}"
      | none => ""
    IO.println s!"{status} {path}: scheme={ex.scheme} entries={ex.dict.length} check={if dictOk then "pass" else "REJECTED"} keys={ex.keys.size} encode_mismatches={mismatches} decode_roundtrip_failures={roundtripFails}/{min 50 ex.keys.size}{bad} ({t1 - t0} ms)"
    return verdict

def main (args : List String) : IO UInt32 := do
  if args.isEmpty then
    IO.eprintln "usage: hope_check FILE..."
    return 2
  let mut result := Verdict.ok
  for path in args do
    let verdict ← try checkFile path catch e => do
      IO.println s!"FAIL {path}: {e}"
      pure .unreadable
    if result == .ok then result := verdict
  return result.exitCode
