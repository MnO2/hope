# hope-encoder

[![CI](https://github.com/MnO2/hope/actions/workflows/ci.yml/badge.svg)](https://github.com/MnO2/hope/actions/workflows/ci.yml)
[![crates.io](https://img.shields.io/crates/v/hope-encoder.svg)](https://crates.io/crates/hope-encoder)
[![docs.rs](https://docs.rs/hope-encoder/badge.svg)](https://docs.rs/hope-encoder)

保序的字串 key 壓縮器：以 Rust 實作，正確性由 Lean 4 機器驗證。

[English](README.md)

HOPE（High-speed Order-Preserving Encoder，Zhang 等人，SIGMOD 2020）用一本小字典把任意 byte string 壓短，
而且壓縮後的排序與原本完全相同：

```text
a < b   若且唯若   encode(a) < encode(b)        （兩邊都是 memcmp 式的位元組比較）
```

所以有序索引（B+tree、trie、ART、skip list、LSM memtable）可以直接儲存並比較壓縮後的 key；
點查詢與範圍查詢只要把查詢邊界也編碼即可。

這個 repository 包含：

- 一個**沒有任何相依套件的 Rust library**，實作論文的全部六種方案；
- 一份 **Lean 4 模型**與證明：只要字典通過檢查器，編碼就一定是全域的（任何輸入都編得出來）、嚴格保序、單射、可解碼。
  Rust library 對它建出或載入的每一本字典都做同一項檢查；
- 一套 **benchmark 工具**，讓這個 crate 與論文作者的 C++ 原版在完全相同的輸入上對跑。

這是獨立的實作，沒有使用原版的任何程式碼。

## 快速開始

這個 crate 以 [`hope-encoder`](https://crates.io/crates/hope-encoder) 的名字發佈在 crates.io
（`hope` 這個名字已經被別人使用）：

```toml
[dependencies]
hope-encoder = "0.2"
```

```rust
use hope_encoder::{Hope, Scheme};

// 1. 用抽樣的 key 建字典。抽樣只影響壓縮率，不影響正確性。
let samples = ["com.example/index", "com.example/about", "org.sample/home"];
let hope = Hope::builder(Scheme::ThreeGrams).build(&samples).unwrap();

// 2. 編碼：任何 byte string 都能編，順序不變。
let a = hope.encode(b"com.example/about");
let b = hope.encode(b"com.example/index");
assert!(a < b);

// 3. 熱路徑：重用緩衝區，不配置記憶體；回傳精確的 bit 長度。
let mut buf = Vec::new();
let bits = hope.encode_into(b"com.example/zzz", &mut buf);
assert_eq!(buf.len(), bits.div_ceil(8));

// 4. 解碼，以及字典的儲存與載入（載入時會檢查）。
assert_eq!(hope.decode(&a).unwrap(), b"com.example/about");
let restored = Hope::from_bytes(&hope.to_bytes()).unwrap();
assert_eq!(restored.encode(b"x"), hope.encode(b"x"));
```

[`examples/btree_index.rs`](examples/btree_index.rs) 示範把編碼後的 key 放進 `BTreeMap`，直接在上面做點查詢與範圍查詢：

```bash
cargo run --release --example btree_index
```

API 文件在 [docs.rs](https://docs.rs/hope-encoder)。各版本的差異（包括字典檔的格式）記錄在
[CHANGELOG.md](CHANGELOG.md)（英文）。

## 六種方案

把所有可能的 key 依序排在一條線上，再把這條線切成一段一段的區間。每個區間有一個 *symbol*
（區間內所有 key 共有的非空前綴）和一個*碼*。編碼時找出 key 落在哪個區間、輸出它的碼、
把 symbol 從 key 的開頭拿掉，然後重複。六種方案的差別在於怎麼切、怎麼配碼。

| `Scheme` | 區間 | 碼 | 查表結構 | 特性 |
|---|---|---|---|---|
| `SingleChar` | 256 個，每個 byte 一個 | Hu-Tucker | 陣列 | 編碼器 2 KB，建構最快 |
| `DoubleChar` | 65,792 個，每兩個 byte 一個 | Hu-Tucker | 陣列 | 編碼最快 |
| `ThreeGrams` | 高頻 3-gram ＋ 補洞區間 | Hu-Tucker | bitmap trie | 速度與壓縮率的折衷 |
| `FourGrams` | 高頻 4-gram ＋ 補洞區間 | Hu-Tucker | bitmap trie | |
| `Alm` | 高頻變長片段 ＋ 補洞區間 | 定長碼 | bitmap trie | |
| `AlmImproved` | 高頻變長片段 ＋ 補洞區間 | Hu-Tucker | bitmap trie | 壓縮率最高 |

`HopeBuilder::dict_size_limit(n)` 控制後四種方案的字典大小（預設 65,536 個區間）。
哪一種最適合取決於 key 的內容，請用自己的資料量測：

```bash
cargo run --release --example bench -- <每行一個 key 的檔案> --sample 10
```

## 正確性：證明了什麼、測試了什麼

HOPE 的正確性只靠字典的兩個性質。**完整**：任何輸入都落在某個區間，而且每一步至少吃掉一個 byte。
**保序**：區間的碼遞增，且互不為前綴。這個專案把這件事拆成三層。

### 1. 機器驗證的證明

[`lean/`](lean) 是純 Lean 4：沒有 Mathlib、沒有 `sorry`，除了 Lean 的三條標準公理之外沒有其他公理。

[`lean/HopeSpec/Dict.lean`](lean/HopeSpec/Dict.lean) 定義字典、`lookup`、`encode`、`decode`，以及可執行的檢查器 `check`。
[`lean/HopeSpec/Theorems.lean`](lean/HopeSpec/Theorems.lean) 證明：對任何 `check d = true` 的字典 `d` 與任意 byte string `x`、`y`：

| 定理 | 內容 |
|---|---|
| `lookup_spec` | `lookup` 回傳邊界 `≤ x` 的最後一個區間 |
| `lookup_sym_prefix` | 該區間的 symbol 是 `x` 的非空前綴（完整性：每步至少消耗 1 byte） |
| `encodeBytes_lt_iff` | `encodeBytes d x < encodeBytes d y ↔ x < y`，對象是 library 實際回傳的**補零後位元組** |
| `encodeBytes_injective` | 不同的 key 不會編成相同的位元組 |
| `decodeBytes_encodeBytes` | `decodeBytes d (encodeBytes d x) = x` |
| `…_builtin` | 用 Lean 內建的 `List` 字典序重述保序定理，排除專案自訂的序定義錯誤的可能 |

未補零的 bit string 也有對應的結果（`encode_lt_iff`、`encode_injective`、`decode_encode`）。
建置 Lean 專案時會印出每個主定理依賴的公理：只有 `propext`、`Quot.sound`、`Classical.choice`。
細節見 [`lean/README.md`](lean/README.md)。

### 2. Rust 端的憑證檢查

`Dictionary::validate()` 是 `check` 的 Rust 對應版，檢查相同的條件。
`Hope` 只能由通過它的字典建立，不論字典是剛建好的還是用 `from_bytes` 載入的。
因此抽樣、選 symbol、Hu-Tucker 這些啟發式步驟就算有 bug，也不會產生錯誤的編碼，只會讓建構失敗。

### 3. 測試

定理談的是 Lean 模型，不是 Rust 原始碼。Rust 的快速路徑（trie 查表、bit 封裝、`unsafe` 寫入）
以及 `validate()` 本身，是靠測試與模型對齊的：

- [`scripts/verify.sh`](scripts/verify.sh) 把 Rust 建出的六本字典、12,000 筆 key 與它們的編碼結果匯出，
  交給**已驗證的 Lean 模型**重跑：每本字典都必須通過 `check`，每筆編碼都必須與 `encodeBytes` 逐 byte 相同，
  抽樣的 key 還必須能由 `decodeBytes` 還原。
- [`tests/properties.rs`](tests/properties.rs) 把快速編碼器與參考編碼器（`Dictionary::encode_reference`，
  直接對應 Lean 模型）逐 bit 比對，檢查排序後的 key 編碼嚴格遞增，並檢查解碼能還原。
  解碼器也與一個參考解碼器比對，輸入包含正常、損壞與隨機的編碼，連拒絕哪些輸入、在第幾個 bit 拒絕都必須一致。
  測資包含全是 `0x00`／`0xFF` 的 key、區間邊界前後一格的 key、互為前綴的 key、二進位樣本、空樣本、
  數 KB 長的 key，以及被竄改的序列化字典。
- Garsia–Wachs 的輸出與 O(n³) 動態規劃算出的最佳 alphabetic tree 成本比對（4,000 組隨機權重）。
- Miri 執行 `unsafe` 路徑，沒有發現 undefined behaviour（`cargo +nightly miri test --test miri_smoke`）。
  會讓 32-bit `usize` 溢位的長度，也在 32-bit 目標上用同樣的方式測試。

```bash
scripts/verify.sh
```

這支腳本依序跑 Rust 測試、從零重建 Lean 證明、再做 Rust → Lean 的交叉比對。
需要 `cargo`、`lake`（Lean 4，用 [elan](https://github.com/leanprover/elan) 安裝），以及一個 key 檔，
預設是 `/usr/share/dict/words`。

### 一個刻意與論文不同的地方

編碼結果補零到整數個 byte 之後，只要 `"\0"` 的碼剛好全是 0，`encode("a")` 與 `encode("a\0")`
就可能變成同一串位元組；更一般地說，只差在結尾 `0x00` 的 key 可能失去順序。
這個實作讓**每個碼都至少含一個 1 bit**：Hu-Tucker 樹最左邊放一個權重 0 的哨兵葉子吃掉全 0 碼，
定長碼則從 1 開始編號。`check` 與 `validate()` 會檢查這個條件，位元組層級的定理正是靠它成立，
它也讓解碼器不需要額外的長度資訊就知道 key 在哪裡結束。

原版實作沒有保留全 0 碼，在含有 `0x00` 的 key 上會產生相同或順序顛倒的編碼，
量測結果見 [`benchmarks/README.md`](benchmarks/README.md#order-checks)。
key 裡不含 `0x00` 時（例如論文使用的文字 key）不會發生這個問題。

## 效能

量測環境：Apple M4 Pro、單執行緒。字典由 10% 的 key 抽樣建成，之後以隨機順序把全部 key 編碼到重用的緩衝區。
壓縮率（CPR）＝ 原始位元組數 ÷ 編碼後位元組數。

**本實作**，50 萬筆合成 Email key（平均 26.4 bytes）：

| 方案 | 區間數 | 編碼器記憶體 | 壓縮率 | 編碼 ns/char | 編碼 MB/s | 解碼 ns/char | 建構 |
|---|---:|---:|---:|---:|---:|---:|---:|
| Single-Char | 256 | 2 KB | 1.63 | 1.02 | 982 | 4.1 | 1 ms |
| Double-Char | 65,792 | 514 KB | 1.87 | 0.77 | 1,298 | 2.2 | 4 ms |
| 3-Grams | 19,819 | 549 KB | 2.13 | 4.10 | 244 | 2.4 | 35 ms |
| 4-Grams | 65,536 | 1.6 MB | 2.29 | 5.52 | 181 | 3.3 | 135 ms |
| ALM | 65,535 | 4.4 MB | 2.68 | 8.21 | 122 | 1.0 | 266 ms |
| ALM-Improved | 65,535 | 4.4 MB | 2.93 | 7.70 | 130 | 1.7 | 256 ms |

**與 C++ 原版比較**：同一台機器、同一批 key、同一批樣本、相同的字典大小目標：

| 方案 | 編碼 ns/char（原版） | 編碼 ns/char（本實作） | 速度比 | 壓縮率（原版） | 壓縮率（本實作） | 建構（原版） | 建構（本實作） |
|---|---:|---:|---:|---:|---:|---:|---:|
| Single-Char | 1.35 | 1.02 | 1.3× | 1.627 | 1.627 | 1 ms | 1 ms |
| Double-Char | 0.85 | 0.77 | 1.1× | 1.828 | 1.872 | 3.2 s | 4 ms |
| 3-Grams | 9.10 | 4.10 | 2.2× | 2.085 | 2.132 | 538 ms | 35 ms |
| 4-Grams | 11.03 | 5.52 | 2.0× | 2.278 | 2.285 | 6.3 s | 135 ms |
| ALM | 22.19 | 8.21 | 2.7× | 2.081 | 2.683 | 11.1 s | 266 ms |
| ALM-Improved | 17.47 | 7.70 | 2.3× | 2.406 | 2.934 | 9.3 s | 256 ms |

五組文字資料集合起來看：

- 用 trie 查表的四種方案（3-Grams、4-Grams、ALM、ALM-Improved）編碼比原版快 2.0～2.9 倍；
- 用陣列查表的兩種方案（Single-Char、Double-Char）在四組資料上快 1.1～2.1 倍；
  在第五組資料（0.3 MB 的 Wikipedia 標題樣本）上，Single-Char 兩邊一樣快，原版 Double-Char 較快（0.43 對 0.54 ns/char）；
- Single-Char 的壓縮率在每組資料上都與原版相同到小數第三位；其他方案的壓縮率相同或較高：
  Double-Char 與 n-gram 方案最多高 9%，ALM 系列高 17%～174%（兩邊選 ALM symbol 的演算法不同，差距的原因沒有進一步分析）；
- 字典建構最多 0.4 秒，原版是 0.4～19 秒。

量測方法、全部資料集、原始輸出、量測條件與限制都在 [`benchmarks/README.md`](benchmarks/README.md)（英文）。
最重要的幾點：全部數字只在一台 AArch64 機器上量過，資料集是合成的或很小，x86-64 沒有量測。
選方案之前請用自己的 key 量一次。

如何解讀這些數字：

- Single-Char 與 Double-Char 每個 key byte 花 0.5～1.0 ns；迴圈裡只有查表，加上一條 64-bit 累加器的依賴鏈。
- 用 trie 的四種方案，瓶頸是一連串互相依賴的載入：下一次查表從哪裡開始，取決於這一次查到的 symbol 長度。
- 解碼每個原始 key byte 花 0.5～5 ns。

### 為什麼快

- **每個字典項是一個 `u64`。** 碼（靠左對齊）、碼長與 symbol 長度包在一起，一次載入就拿到一步所需的全部資料。
- **無分支的 bit 寫入。** 碼接進 64-bit 累加器後，每個 symbol 固定做一次 unaligned 8-byte 寫入，沒有與資料相關的分支。
- **查表 trie。** 前兩個 byte 直接查 65,536 項的表；之後每個節點 64 bytes（一條 cache line），
  用 256-bit bitmap ＋ `popcount` 算出子節點序號，同一節點的子節點連續存放；共同前綴做路徑壓縮；
  n-gram 字典的最後一層是「dense 節點」，直接由 rank 算出答案；任何離開 trie 的路徑都有預先算好的答案，不需回溯。
- **symbol 長度獨立成一個 `u8` 陣列。** 下一次查表的位置只依賴這個小表，不必等較大的字典項載入。
- **Hu-Tucker 碼以 Garsia–Wachs 演算法計算。** 得到成本相同的最佳 alphabetic tree；
  對總和為 W 的整數權重，最壞情況是 O(n·√W)，權重會先正規化到總和約 2²⁴；樹深超過 32 時攤平權重後重建。
- **解碼。** 碼既無前綴又遞增，所以「下一個碼」就是靠左對齊後 `≤` 接下來 32 bits 的最大者；
  短碼由前導位元直接查表，其餘走窄範圍的二分搜尋。

## 限制

- **證明的對象是 Lean 模型與它的檢查器，不是 Rust 原始碼。** Rust 快速路徑和 `validate()` 與模型的一致性
  來自測試與 Lean 交叉比對，不是證明。要驗證 Rust 原始碼本身，需要 Aeneas 之類的工具與大幅改寫，這裡沒有做。
- **碼的最佳性沒有被證明。** 正確性不需要它（它只影響壓縮率）；Garsia–Wachs 實作的最佳性只有測試佐證。
- **`decode` 只檢查輸入是不是一串合法的碼**，不檢查它是不是編碼器會產生的那一種切法。
  `decode(encode(k)) == k` 恆成立，但任意位元組可能被解成某個字串而不報錯。
- **字典是靜態的。** 字典由樣本一次建成。key 的分佈改變時編碼仍然正確，只是壓縮率下降；
  要跟上新分佈，得重建字典並重新編碼全部 key。
- **ALM 的 symbol 選擇是經典規則**：取 `長度 × 頻率` 最大的重複子字串（以後綴排序統計，預設最多分析 4 MiB 樣本）。
  試過兩種改良（依實際剖析用量汰換、只留 left-maximal 的重複），在部分資料集上反而變差，所以沒有採用。
  `Alm` 與 `AlmImproved` 因此只差在碼。
- **n-gram 方案比論文多一步。** 樣本裡的 n-gram 全部放進字典後若還有預算，會用較短的 gram（n−1 到 2 bytes）把補洞區間切細。
- 沒有實作論文針對排序後 key 的 pair／batch 編碼。
- 表示法上限：邊界最長 255 bytes、碼最長 32 bits、字典最多 2²⁴ 個區間。
  在 32-bit 目標上，編碼 512 MiB 以上的 key 會 panic。
- **0.2.0 存的字典，0.1.0 讀不了。** 0.1.0 存的字典仍可載入，但沒有 checksum，損壞時可能不會被發現。
- n-gram 方案的編碼器記憶體比原版大（trie 節點固定 64 bytes，換取每層只碰一條 cache line）。
- 速度只在 Apple Silicon 上量過。CI 會在 x86-64 Linux 與 AArch64 macOS 上跑測試。

## 目錄結構

```text
src/
  lib.rs         公開 API：Scheme、HopeBuilder、Hope
  dict.rs        Dictionary、validate()（Lean 檢查器的對應版）、參考編碼器、序列化
  code.rs        Code、Hu-Tucker 碼（Garsia–Wachs）、定長碼
  layout.rs      切割 key 空間：邊界、symbol 長度
  select.rs      各方案的 symbol 選擇與存取頻率統計
  trie.rs        邊界的 predecessor 查詢結構
  encode.rs      bit writer 與編碼熱迴圈
  decode.rs      解碼表
tests/           性質測試、Miri smoke test
examples/        btree_index（用法示範）、bench、gen_data、export_lean
lean/            Lean 4 模型、證明與 hope_check 重跑工具
benchmarks/      C++ 原版的 benchmark driver、原始結果、完整說明
scripts/         verify.sh 與 benchmark 腳本
```

## 開發

```bash
cargo test --release
```

```bash
cargo clippy --all-targets -- -D warnings
```

```bash
scripts/verify.sh
```

```bash
cargo +nightly miri test --test miri_smoke
```

```bash
cargo +nightly miri test --target i686-unknown-linux-gnu --test miri_smoke huge
```

最低支援的 Rust 版本是 1.74。

## 參考文獻

- H. Zhang, X. Liu, D. G. Andersen, M. Kaminsky, K. Keeton, A. Pavlo.
  *Order-Preserving Key Compression for In-Memory Search Trees.* SIGMOD 2020.
  原版實作：<https://github.com/efficient/HOPE>。
- A. M. Garsia, M. L. Wachs. *A New Algorithm for Minimum Cost Binary Trees.*
  SIAM Journal on Computing, 1977.
- T. C. Hu, A. C. Tucker. *Optimal Computer Search Trees and Variable-Length
  Alphabetical Codes.* SIAM Journal on Applied Mathematics, 1971.
- G. Antoshenkov. *Dictionary-Based Order-Preserving String Compression.*
  The VLDB Journal, 1997.

## 授權

可任選以下其中一種授權使用：

- Apache License 2.0（[LICENSE-APACHE](LICENSE-APACHE)）
- MIT license（[LICENSE-MIT](LICENSE-MIT)）

除非另有聲明，任何有意提交並納入本專案的貢獻（定義見 Apache-2.0 授權）都以上述雙授權釋出，不附加其他條款。
