# hope — 保序的字串 key 壓縮器（Rust 實作 + Lean 4 驗證）

HOPE（High-speed Order-Preserving Encoder，Zhang 等人，SIGMOD 2020）用一本小字典把任意 byte string 壓短，
而且壓縮後的位元組序與原本完全相同：

```text
a < b   若且唯若   encode(a) < encode(b)        （兩邊都是 memcmp 式的字典序比較）
```

所以 B+tree、trie、ART、LSM memtable 等索引可以直接儲存並比較壓縮後的 key；
點查詢與範圍查詢只要把查詢邊界也編碼即可。

這個 crate 沒有任何相依套件，可以直接當獨立 library 使用。

```rust
use hope::{Hope, Scheme};

// 1. 用抽樣的 key 建字典（抽樣只影響壓縮率，不影響正確性）
let samples = ["com.example/index", "com.example/about", "org.sample/home"];
let hope = Hope::builder(Scheme::ThreeGrams).build(&samples).unwrap();

// 2. 編碼：任何 byte string 都能編，順序不變
let a = hope.encode(b"com.example/about");
let b = hope.encode(b"com.example/index");
assert!(a < b);

// 3. 熱路徑：重用緩衝區，零配置
let mut buf = Vec::new();
let bits = hope.encode_into(b"com.example/zzz", &mut buf); // 回傳精確 bit 長度

// 4. 解碼、序列化
assert_eq!(hope.decode(&a).unwrap(), b"com.example/about");
let restored = Hope::from_bytes(&hope.to_bytes()).unwrap();   // 載入時會重新驗證字典
assert_eq!(restored.encode(b"x"), hope.encode(b"x"));
```

## 六種方案

| `Scheme` | 區間 | 編碼 | 查表結構 | 特性 |
|---|---|---|---|---|
| `SingleChar` | 256 個，每個 byte 一個 | Hu-Tucker | 陣列 | 字典 2 KB，建構最快 |
| `DoubleChar` | 65,792 個，每兩個 byte 一個 | Hu-Tucker | 陣列 | 編碼最快 |
| `ThreeGrams` | 高頻 3-gram ＋ 補洞區間 | Hu-Tucker | bitmap trie | 速度與壓縮率的折衷 |
| `FourGrams` | 高頻 4-gram ＋ 補洞區間 | Hu-Tucker | bitmap trie | |
| `Alm` | 高頻變長片段 ＋ 補洞區間 | 定長碼 | bitmap trie | |
| `AlmImproved` | 高頻變長片段 ＋ 補洞區間 | Hu-Tucker | bitmap trie | 壓縮率最高 |

`HopeBuilder::dict_size_limit(n)` 控制後四種方案的字典大小（預設 65,536 個區間）。

## 正確性：證明了什麼、測試了什麼

HOPE 的正確性只靠兩個性質：**字典完整**（任何輸入都落在某個區間，而且每一步至少吃掉一個 byte）
與**保序**（區間的碼遞增且互不為前綴）。這個專案把這件事拆成三層：

**1. Lean 4 機器驗證（`lean/`，純 Lean core，無 Mathlib、無 `sorry`、無自訂公理）**

`lean/HopeSpec/Dict.lean` 定義了字典、`lookup`、`encode`、`decode`，以及一個可執行的檢查器 `check`。
`lean/HopeSpec/Theorems.lean` 證明：對任何通過 `check` 的字典 `d` 與任意 byte string `x`、`y`：

| 定理 | 內容 |
|---|---|
| `lookup_spec` | `lookup` 回傳邊界 `≤ x` 的最後一個區間 |
| `lookup_sym_prefix` | 該區間的 symbol 是 `x` 的非空前綴（完整性；每步至少消耗 1 byte） |
| `encodeBytes_lt_iff` | `encodeBytes d x < encodeBytes d y ↔ x < y`，對象是**補零後的位元組輸出** |
| `encodeBytes_injective` | 編碼是單射 |
| `decodeBytes_encodeBytes` | `decodeBytes d (encodeBytes d x) = x` |
| `…_builtin` 版本 | 同樣的敘述改用 Lean 內建的 `List` 字典序，確保自訂的序沒有定義錯 |

位元層級（未補零的 bit string）也有對應的 `encode_lt_iff`、`encode_injective`、`decode_encode`。
`lake build` 會印出每個主定理的公理稽核（只有 `propext`、`Quot.sound`、`Classical.choice`）。

**2. Rust 端的憑證檢查**

`Dictionary::validate()` 是 Lean `check` 的 Rust 對應版，條件一模一樣。
`Hope` 只能由通過 `validate()` 的字典建立：不論是 builder 剛建好的、還是 `from_bytes` 載入的。
因此抽樣、選 symbol、Hu-Tucker 這些啟發式步驟就算有 bug，也只會讓建構失敗，不會產生錯誤的編碼。

**3. 測試（Rust 的快速路徑沒有被證明，只有被測試）**

Lean 證明的是模型，不是 Rust 原始碼。Rust 的 bitmap trie、bit 封裝、`unsafe` 寫入是靠下列方式對齊模型：

- `scripts/verify.sh`：把 Rust 建出的六種字典與 12,000 筆 key 的編碼結果匯出，
  交給**已驗證的 Lean 模型**重跑一次（`check` ＋ `encodeBytes` ＋ `decode`），結果必須逐 byte 相同。
- `tests/properties.rs`：快速編碼器與參考編碼器（`Dictionary::encode_reference`，逐行對應 Lean 模型）逐 bit 比對；
  排序後的 key 編碼必須嚴格遞增；解碼必須還原。測資含全 `0x00`／`0xFF`、區間邊界前後一格、互為前綴的 key、
  二進位樣本、空樣本、5 KB 長 key、被竄改的序列化字典。
- Garsia–Wachs 的輸出與 O(n³) 動態規劃的最佳 alphabetic tree 成本比對（4,000 組隨機權重）。
- `cargo +nightly miri test --test miri_smoke`：`unsafe` 路徑沒有 undefined behaviour。

```bash
scripts/verify.sh
```

這支腳本依序跑 `cargo test`、從零重建 Lean 證明、再做 Rust → Lean 的交叉比對。

### 一個與論文不同、而且必要的細節

編碼結果補零到整數個 byte 之後，`enc("a")` 與 `enc("a\0")` 可能變成同一串位元組，
只要 `"\0"` 的碼剛好全是 0。這個實作讓**每個碼都至少含一個 1 bit**
（Hu-Tucker 樹最左邊放一個權重 0 的哨兵葉子吃掉全 0 碼；定長碼從 1 開始編號）。
`check`／`validate()` 會檢查這個條件，Lean 的位元組層級定理正是靠它成立；
它同時讓解碼器不需要額外的長度資訊就知道在哪裡停。

## 效能

Apple M4 Pro、單執行緒、`cargo run --release --example bench`。字典由 10% 的 key 抽樣建成，
之後以隨機順序編碼全部 key 到重用的緩衝區。CPR ＝ 原始位元組數 ÷ 編碼後位元組數。

**Email**（50 萬筆、平均 26.4 bytes，`com.gmail@john.smith42` 形式）

| 方案 | 區間數 | 編碼器記憶體 | CPR | 編碼 ns/char | 編碼 MB/s | 解碼 ns/char | 建構 |
|---|---:|---:|---:|---:|---:|---:|---:|
| Single-Char | 256 | 2 KB | 1.63 | 1.08 | 927 | 4.1 | 3 ms |
| Double-Char | 65,792 | 514 KB | 1.87 | 0.77 | 1,301 | 2.2 | 11 ms |
| 3-Grams | 19,819 | 549 KB | 2.13 | 3.89 | 257 | 2.4 | 31 ms |
| 4-Grams | 65,536 | 1.6 MB | 2.29 | 5.60 | 178 | 3.2 | 128 ms |
| ALM | 65,535 | 4.5 MB | 2.68 | 7.52 | 133 | 1.0 | 249 ms |
| ALM-Improved | 65,535 | 4.5 MB | 2.93 | 7.87 | 127 | 1.7 | 255 ms |

**URL**（50 萬筆、平均 49.5 bytes）

| 方案 | CPR | 編碼 ns/char | 編碼 MB/s | 解碼 ns/char |
|---|---:|---:|---:|---:|
| Single-Char | 1.66 | 0.91 | 1,094 | 3.8 |
| Double-Char | 1.96 | 0.68 | 1,466 | 2.1 |
| 3-Grams | 2.31 | 3.38 | 296 | 2.2 |
| 4-Grams | 2.56 | 5.45 | 184 | 2.7 |
| ALM | 3.04 | 8.52 | 117 | 1.1 |
| ALM-Improved | 3.47 | 8.59 | 116 | 1.7 |

**檔案路徑**（14.4 萬筆真實的 macOS 系統檔案路徑、平均 129.5 bytes）

| 方案 | CPR | 編碼 ns/char | 編碼 MB/s | 解碼 ns/char |
|---|---:|---:|---:|---:|
| Single-Char | 1.60 | 0.83 | 1,202 | 4.0 |
| Double-Char | 1.96 | 0.63 | 1,596 | 2.3 |
| 3-Grams | 2.52 | 3.68 | 272 | 2.2 |
| 4-Grams | 3.09 | 5.20 | 192 | 2.1 |
| ALM | 5.36 | 4.55 | 220 | 0.6 |
| ALM-Improved | 7.20 | 4.51 | 222 | 0.8 |

如何解讀這些數字：

- Email 與 URL 是用 `/usr/share/dict/words` **合成**的（`examples/gen_data.rs`），不是論文用的資料集，
  壓縮率不能直接與論文裡的數字對照（與原版程式在相同資料上的直接比較見下一節）；請用自己的 key 跑 `examples/bench.rs` 再選方案。
  只抽 1% 時（5,000 筆 key）Email 的 CPR 是 1.63／1.87／2.11／2.30／2.59／2.75。
- Single-Char 與 Double-Char 每個字元 0.6～1.1 ns，以這顆 CPU 的時脈估算約 3～5 個 cycle；迴圈裡只剩一條 64-bit 累加器的依賴鏈。
- 用 trie 的四種方案，瓶頸是變長剖析造成的相依載入鏈：下一次查表的位置取決於這一次查到的 symbol 長度。
  實測 3-Grams 平均每個 symbol 走訪 0.95～0.98 個 trie 節點、4-Grams 1.85～1.94 個；ALM 的 symbol 較長，走訪的節點更多。
- 這些數字只在 Apple Silicon 上量過。每次節點走訪都要做一次 `popcount`，在 AArch64 上需經 NEON 暫存器，
  我推測這是走訪成本的主要來源之一（沒有用效能計數器確認）；x86-64 沒有實測。

## 與論文原始實作的比較

對照組是論文作者釋出的 C++ 程式（[efficient/HOPE](https://github.com/efficient/HOPE)，commit `aa9a71f`）。
兩邊在同一台機器（Apple M4 Pro）上先後執行，讀同一個 key 檔、用同一個亂數種子洗牌、取同一批樣本建字典、
字典大小目標都是 65,536；計時方式照論文自己的 microbenchmark（把所有 key 編進一個重用的緩衝區，算每個來源 byte 的時間），
各取 7 輪中最快的一輪。壓縮率以補零後的位元組數計算。

**編碼速度（ns/char，越小越好）與壓縮率**

| 資料集 | 方案 | 原版 ns/char | 本實作 ns/char | 速度比 | 原版壓縮率 | 本實作壓縮率 |
|---|---|---:|---:|---:|---:|---:|
| Email（合成，50 萬筆） | Single-Char | 1.33 | 1.05 | 1.3× | 1.627 | 1.627 |
| | Double-Char | 0.87 | 0.81 | 1.1× | 1.828 | 1.872 |
| | 3-Grams | 9.02 | 4.04 | 2.2× | 2.085 | 2.132 |
| | 4-Grams | 11.03 | 5.62 | 2.0× | 2.278 | 2.285 |
| | ALM | 21.43 | 7.90 | 2.7× | 2.081 | 2.683 |
| | ALM-Improved | 17.91 | 7.76 | 2.3× | 2.406 | 2.934 |
| URL（合成，50 萬筆） | Single-Char | 1.82 | 0.88 | 2.1× | 1.661 | 1.661 |
| | Double-Char | 1.41 | 0.67 | 2.1× | 1.929 | 1.963 |
| | 3-Grams | 10.85 | 3.64 | 3.0× | 2.267 | 2.305 |
| | 4-Grams | 11.76 | 5.20 | 2.3× | 2.549 | 2.557 |
| | ALM | 18.33 | 7.76 | 2.4× | 2.461 | 3.041 |
| | ALM-Improved | 15.97 | 7.85 | 2.0× | 2.933 | 3.473 |
| 檔案路徑（真實，14.4 萬筆） | Single-Char | 1.09 | 0.73 | 1.5× | 1.598 | 1.598 |
| | Double-Char | 0.80 | 0.52 | 1.5× | 1.914 | 1.956 |
| | 3-Grams | 8.96 | 3.35 | 2.7× | 2.492 | 2.520 |
| | 4-Grams | 9.65 | 4.75 | 2.0× | 3.068 | 3.086 |
| | ALM | 11.63 | 4.07 | 2.9× | 2.377 | 5.364 |
| | ALM-Improved | 10.69 | 4.10 | 2.6× | 2.627 | 7.196 |
| Wiki 標題（論文 repo 附的樣本，1.4 萬筆） | Single-Char | 1.08 | 0.94 | 1.1× | 1.463 | 1.463 |
| | Double-Char | 0.56 | 0.68 | 0.8× | 1.456 | 1.588 |
| | 3-Grams | 10.05 | 4.71 | 2.1× | 1.577 | 1.661 |
| | 4-Grams | 15.18 | 7.24 | 2.1× | 1.542 | 1.685 |
| | ALM | 22.12 | 9.11 | 2.4× | 1.497 | 1.744 |
| | ALM-Improved | 23.41 | 8.84 | 2.6× | 1.510 | 1.835 |
| URL（論文 repo 附的樣本，5 千筆） | Single-Char | 1.10 | 0.77 | 1.4× | 1.404 | 1.404 |
| | Double-Char | 0.65 | 0.52 | 1.3× | 1.479 | 1.581 |
| | 3-Grams | 12.43 | 4.51 | 2.8× | 1.600 | 1.695 |
| | 4-Grams | 15.10 | 7.13 | 2.1× | 1.583 | 1.602 |
| | ALM | 19.46 | 8.05 | 2.4× | 1.446 | 1.903 |
| | ALM-Improved | 18.84 | 8.29 | 2.3× | 1.472 | 2.103 |

前三組取 10% 的 key 當樣本，後兩組因為檔案很小取 20%。

- **Single-Char 的壓縮率在五組資料上都與原版相同到小數第三位**：兩邊各自實作的最佳保序碼（原版 Hu-Tucker、這裡 Garsia–Wachs）互相印證。
- **需要查 trie 的四種方案，本實作快 2～3 倍**；陣列查表的兩種方案快 1.1～2.1 倍，
  唯一的例外是最小的 Wiki 樣本上原版 Double-Char 較快（0.56 對 0.68 ns/char）。
- **ALM 系列的壓縮率差距最大**（檔案路徑上 7.20 對 2.63）。兩邊的 symbol 選擇演算法不同，我沒有進一步分析原因。
- **建構時間**（Email，10% 樣本）：Double-Char 3.3 秒對 4 毫秒、4-Grams 6.5 秒對 133 毫秒、ALM 11.2 秒對 255 毫秒。
- **解碼**：原版只有 Single-Char 與 Double-Char 的解碼能在我的 driver 裡還原出原 key
  （原版測試也只涵蓋這兩種，程式註解稱 decoder 是實驗性的），在 Email 上是 27～30 ns/char，本實作 2.2～4.2 ns/char。
- 每個實作回報的字典記憶體定義不同，沒有列入比較。n-gram 方案原版較小（Email 4-Grams 875 KB 對 1.6 MB），
  Double-Char 與 ALM 原版較大（1.06 MB 對 514 KB、7.3～8.2 MB 對 4.5 MB）。

**保序檢查（以補零後的位元組比較，與原版 `example.cpp` 的比法相同）**

| 檢查 | 原版 C++ | 本實作 |
|---|---|---|
| 五組資料：排序後相鄰的 key，編碼是否嚴格遞增 | 全部通過 | 全部通過 |
| 五組資料：`k` 與 `k + "\0"` 的編碼是否不同 | Double-Char 對每個奇數長度的 `k` 都編成相同位元組（Email 抽查 20,000 筆中 9,994 筆） | 全部不同 |
| `0x00` 是最常見 byte 的二進位 key（3 萬筆，`scripts/gen_binary_keys.py`）：排序後相鄰的 key | Single-Char 5,233 對、Double-Char 4,675 對、3-Grams 3,084 對、4-Grams 5,001 對不是嚴格遞增 | 0 對 |
| 同上：`k` 與 `k + "\0"` | 20,000 筆中 12,313～17,431 筆編成相同位元組 | 0 筆 |
| 同上：ALM、ALM-Improved | 建構在 40 秒內沒有結束（另一次連續執行至少等了 9 分鐘） | 正常完成，0 筆 |

這正是前面「每個碼都至少含一個 1 bit」那一節要避免的情況：原版把全 0 的碼分給最小的 symbol，
所以只差在結尾 `0x00` 的兩把 key 補零後可能相同；原版 Double-Char 另外把落單的最後一個 byte 與 `(c, 0x00)` 共用同一個字典項。
key 裡不含 `0x00` 時（例如論文用的 Email、Wiki、URL 這類文字 key）這兩件事都不會發生。
反過來，保留全 0 碼是有代價的：在那組 `0x00` 佔多數的 key 上，本實作 Single-Char 的壓縮率是 2.08，原版是 2.36。

比較的限制：

- 只在 AArch64 上量過。原版是為 x86-64 寫的，這裡用 `-O3 -mcpu=native -DNDEBUG` 編譯，
  並以一個空的 `emmintrin.h` 取代 x86 標頭（原版只在註解裡提到 SSE 指令）；沒有修改原版任何檔案。x86-64 上的結果可能不同。
- 原版 n-gram 的「輸入字典大小」不等於實際項數（論文的 `bench/parameters.h` 是手動調的對照表），
  driver 以二分搜尋找出最接近但不超過 65,536 項的輸入值；原版 ALM 用它自己的門檻搜尋。
- 沒有比較論文的 pair／batch 編碼（本實作沒有這個功能）。
- 論文 repo 附的兩個資料集只是小樣本；完整的 Wiki、URL 資料集與不公開的 Email 資料集沒有測。

重現方式（第一支腳本會從 GitHub 下載原版程式碼到 `target/third_party/HOPE`）：

```bash
scripts/build_cpp_bench.sh
```

```bash
scripts/compare_cpp.sh data/email.txt 10
```

### 效能相關的實作重點

- **單一 `u64` 字典項**：碼（靠左對齊）、碼長、symbol 長度包在一起，一次載入拿到一步所需的全部資料。
- **無分支 bit 寫入**：碼接進 64-bit 累加器後，每個 symbol 固定做一次 unaligned 8-byte 寫入，沒有與資料相關的分支。
- **查表 trie**：前兩個 byte 直接查 65,536 項的表；之後每個節點 64 bytes（一條 cache line），
  用 256-bit bitmap ＋ popcount 算出子節點序號，子節點連續存放；共同前綴做路徑壓縮；
  n-gram 字典的最後一層是「dense 節點」，直接由 rank 算出答案；任何離開 trie 的路徑都有預先算好的答案，不需回溯。
- **symbol 長度獨立成 `u8` 陣列**：下一次查表的位置只依賴這個常駐 L1 的小表，不必等較大的字典項載入。
- **Hu-Tucker 用 Garsia–Wachs 實作**：成本與 Hu-Tucker 相同的最佳 alphabetic tree；
  權重正規化到總和約 2²⁴，最壞情況 O(n·√W)，65,792 個符號約 10 ms；樹深超過 32 時會攤平權重重建。
- **解碼**：碼既無前綴又遞增，所以「下一個碼」就是靠左對齊後 `≤` 接下來 32 bits 的最大者；
  短碼由前導位元直接查表，其餘走窄範圍二分搜尋。

## 限制與已知取捨

- **Lean 證明的是模型與檢查器，不是 Rust 原始碼。** Rust 快速路徑與模型的一致性來自測試與 Lean 交叉比對，不是證明。
  要做到原始碼層級的驗證，需要 Aeneas 之類的工具與大幅改寫，這裡沒有做。
- **碼的最佳性沒有被證明**（也不需要：它只影響壓縮率）。Garsia–Wachs 的最佳性只有測試佐證。
- **ALM 的 symbol 選擇是經典規則**：取 `長度 × 頻率` 最大的重複子字串（用後綴排序統計，預設最多分析 4 MiB 樣本）。
  試過兩種改良（依實際剖析用量汰換、只留 left-maximal 重複），在部分資料集上反而變差，所以沒有採用。
  `Alm` 與 `AlmImproved` 因此只差在定長碼與 Hu-Tucker 碼。
- **n-gram 方案比論文多一步**：樣本裡的 n-gram 全部放進字典後若還有預算，會用較短的 gram（n-1、…、2）把補洞區間切細。
- **`decode` 只檢查輸入是不是一串合法的碼**，不檢查它是不是編碼器會產生的那一種切法；
  `decode(encode(k)) == k` 恆成立，但任意位元組可能被解成某個字串而不報錯。
- 沒有實作論文中針對排序後批次 key 的 pair／batch 編碼最佳化。
- 表示法上限：邊界最長 255 bytes、碼最長 32 bits、字典最多 2²⁴ 個區間。
- 編碼器記憶體大於論文的數字（trie 節點固定 64 bytes，換取每層只碰一條 cache line）。

## 目錄

```text
src/
  lib.rs      公開 API：Scheme、HopeBuilder、Hope
  dict.rs     Dictionary、validate()（Lean check 的對應版）、參考編碼器、序列化
  code.rs     Code、Garsia–Wachs／Hu-Tucker、定長碼
  layout.rs   區間切割：邊界、symbol 長度、prefix successor
  select.rs   各方案的 symbol 選擇與存取頻率統計
  trie.rs     邊界的 predecessor 查詢結構
  encode.rs   bit writer 與編碼熱迴圈
  decode.rs   解碼表
tests/        性質測試、Miri smoke test
examples/     bench、gen_data、export_lean
bench_cpp/    原版 C++ HOPE 的對照 benchmark driver
lean/         Lean 4 模型、證明與 hope_check（見 lean/README.md）
scripts/      verify.sh、build_cpp_bench.sh、compare_cpp.sh
```

## 常用指令

```bash
cargo test --release
```

```bash
cargo run --release --example gen_data -- /usr/share/dict/words data 500000
```

```bash
cargo run --release --example bench -- data/email.txt --sample 10
```

```bash
scripts/verify.sh
```

## 參考

- H. Zhang, X. Liu, D. G. Andersen, M. Kaminsky, K. Keeton, A. Pavlo.
  *Order-Preserving Key Compression for In-Memory Search Trees.* SIGMOD 2020.
- A. M. Garsia, M. L. Wachs. *A New Algorithm for Minimum Cost Binary Trees.* SIAM J. Comput., 1977.
- G. Antoshenkov. *Dictionary-based order-preserving string compression.* VLDB Journal, 1997.
