// Benchmark driver for the original C++ HOPE (github.com/efficient/HOPE),
// mirroring examples/bench.rs so both implementations see the same keys in
// the same order and build their dictionaries from the same samples.
//
// usage: hope_cpp_bench <keys-file> [--sample PCT] [--limit N] [--reps N]
//                       [--min-secs S] [--scheme 1..6] [--alm-w W]
//                       [--no-decode] [--tune]
//
// Timing follows the paper's own microbenchmark (bench/microbench.cpp):
// encode every key into one reused buffer, report ns per source byte. The
// paper reports a single pass; here, as in bench.rs, the result is the
// fastest pass out of at least `reps` passes (default 7) and at least `S`
// seconds (default 2) of measurement.

#include <algorithm>
#include <chrono>
#include <cmath>
#include <cstdint>
#include <cstdio>
#include <cstdlib>
#include <cstring>
#include <fstream>
#include <sstream>
#include <string>
#include <vector>

#include "encoder_factory.hpp"

struct Rng {
  uint64_t s;
  uint64_t next() {
    s ^= s << 13;
    s ^= s >> 7;
    s ^= s << 17;
    return s;
  }
};

static double now() {
  return std::chrono::duration<double>(std::chrono::steady_clock::now().time_since_epoch()).count();
}

static const char *kNames[7] = {"", "Single-Char", "Double-Char", "3-Grams", "4-Grams", "ALM", "ALM-Improved"};

[[noreturn]] static void usage_error(const std::string &message) {
  fprintf(stderr, "%s\nusage: hope_cpp_bench <keys-file> [--sample PCT] [--limit N] [--reps N] [--min-secs S] "
                  "[--scheme 1..6] [--alm-w W] [--no-decode] [--tune]\n", message.c_str());
  exit(2);
}

// The value of option `name` as a number within [lo, hi]; anything else,
// including NaN and trailing characters, ends the program.
static double number(const std::string &name, const char *value, double lo, double hi) {
  char *end;
  double x = strtod(value, &end);
  if (end == value || *end != '\0' || !(x >= lo && x <= hi))
    usage_error("bad value '" + std::string(value) + "' for " + name);
  return x;
}

static int64_t integer(const std::string &name, const char *value, int64_t lo, int64_t hi) {
  double x = number(name, value, (double)lo, (double)hi);
  if (x != std::floor(x)) usage_error("bad value '" + std::string(value) + "' for " + name);
  return (int64_t)x;
}

int main(int argc, char **argv) {
  if (argc < 2) usage_error("no keys file given");
  double sample_pct = 1.0;
  int64_t limit = 65536;
  int reps = 7;
  double min_secs = 2.0;
  int only = 0;
  int alm_w = 1 << 20;
  bool do_decode = true;
  bool tune = false;
  for (int i = 2; i < argc; i++) {
    std::string a = argv[i];
    if (a == "--no-decode") {
      do_decode = false;
    } else if (a == "--tune") {
      tune = true;
    } else if (a != "--sample" && a != "--limit" && a != "--reps" && a != "--min-secs" && a != "--scheme" &&
               a != "--alm-w") {
      usage_error("unknown option " + a);
    } else if (i + 1 == argc) {
      usage_error(a + " needs a value");
    } else {
      const char *value = argv[++i];
      if (a == "--sample") {
        sample_pct = number(a, value, 0, 100);
        if (sample_pct == 0) usage_error("bad value '" + std::string(value) + "' for " + a);
      } else if (a == "--limit") limit = integer(a, value, 256, 1 << 24);
      else if (a == "--reps") reps = (int)integer(a, value, 1, 1 << 30);
      else if (a == "--min-secs") min_secs = number(a, value, 0, 1e9);
      else if (a == "--scheme") only = (int)integer(a, value, 1, 6);
      else alm_w = (int)integer(a, value, 1, 1 << 30);
    }
  }

  // Load newline-separated keys, skipping empty lines (same as bench.rs).
  std::ifstream in(argv[1], std::ios::binary);
  std::stringstream ss;
  ss << in.rdbuf();
  std::string data = ss.str();
  std::vector<std::string> keys;
  size_t start = 0;
  while (start <= data.size()) {
    size_t end = data.find('\n', start);
    if (end == std::string::npos) end = data.size();
    if (end > start) keys.emplace_back(data, start, end - start);
    start = end + 1;
  }
  if (keys.empty()) {
    fprintf(stderr, "%s: no keys\n", argv[1]);
    return 1;
  }
  // Same Fisher-Yates shuffle and seed as bench.rs.
  Rng rng{0x123456789ABCDEF1ull};
  for (size_t i = keys.size() - 1; i >= 1; i--) {
    std::swap(keys[i], keys[rng.next() % (uint64_t)(i + 1)]);
  }
  int64_t raw_bytes = 0;
  for (auto &k : keys) raw_bytes += k.size();
  // Same positions as `sample_positions` in bench.rs.
  std::vector<std::string> samples;
  for (size_t i = 0; i < keys.size(); i++) {
    size_t p = (size_t)((double)i * 100.0 / sample_pct);
    if (p >= keys.size()) break;
    samples.push_back(keys[p]);
  }

  // Sorted distinct keys, for the order check.
  std::vector<std::string> sorted = keys;
  std::sort(sorted.begin(), sorted.end());
  sorted.erase(std::unique(sorted.begin(), sorted.end()), sorted.end());

  printf("%s: %zu keys, %.1f bytes/key, %.1f MB; dictionary from %zu sampled keys (%g%%)\n", argv[1], keys.size(),
         (double)raw_bytes / keys.size(), raw_bytes / 1e6, samples.size(), sample_pct);
  printf("%-13s %9s %9s %7s %7s %9s %9s %9s %9s %s\n", "scheme", "entries", "dict mem", "CPR", "CPRbit", "enc ns/ch",
         "enc MB/s", "dec ns/ch", "build ms", "order-violations (sorted keys / key vs key+NUL)");

  // 8-byte aligned and generous: the encoders write whole 64-bit words.
  std::vector<int64_t> storage(1 << 17);
  uint8_t *buf = (uint8_t *)storage.data();
  std::vector<uint8_t> dec_buf(1 << 20);

  for (int type = 1; type <= 6; type++) {
    if (only && type != only) continue;
    // The n-gram selectors take an *input* size that is not the resulting
    // number of entries (the paper's bench/parameters.h lists hand-tuned
    // inputs per target size). With --tune we search for the input that gets
    // closest to `limit` entries without exceeding it.
    int64_t input = limit;
    if (tune && (type == 3 || type == 4)) {
      int64_t lo = limit, hi = limit * 4;
      while (hi - lo > limit / 64) {
        int64_t mid = (lo + hi) / 2;
        hope::Encoder *probe = hope::EncoderFactory::createEncoder(type, alm_w);
        probe->build(samples, mid);
        bool fits = probe->numEntries() <= limit;
        delete probe;
        if (fits) lo = mid; else hi = mid;
      }
      input = lo;
    }
    hope::Encoder *enc = hope::EncoderFactory::createEncoder(type, alm_w);
    double t0 = now();
    enc->build(samples, input);
    double build_ms = (now() - t0) * 1e3;

    int64_t total_bits = 0, total_bytes = 0;
    for (auto &k : keys) {
      int bits = enc->encode(k, buf);
      total_bits += bits;
      total_bytes += (bits + 7) / 8;
    }

    // Fastest pass out of at least `reps` passes and `min_secs` seconds.
    double best = 1e30;
    int64_t sink = 0;
    double enc_start = now();
    for (int r = 0; r < reps || now() - enc_start < min_secs; r++) {
      double t = now();
      for (auto &k : keys) sink += enc->encode(k, buf);
      best = std::min(best, now() - t);
    }

    // Order check on the zero-padded byte strings, as in the repo's example.cpp.
    int64_t violations = 0;
    {
      std::string prev;
      bool have_prev = false;
      for (auto &k : sorted) {
        int bits = enc->encode(k, buf);
        std::string cur((const char *)buf, (bits + 7) / 8);
        if (have_prev && !(prev < cur)) violations++;
        prev.swap(cur);
        have_prev = true;
      }
    }

    // Prefix check: k < k + '\0' must survive encoding. (Keys that differ
    // only by trailing zero bytes are where zero padding can blur the order.)
    int64_t nul_violations = 0, nul_ties = 0;
    {
      size_t n = std::min<size_t>(sorted.size(), 20000);
      for (size_t i = 0; i < n; i++) {
        int bits = enc->encode(sorted[i], buf);
        std::string a((const char *)buf, (bits + 7) / 8);
        std::string longer = sorted[i];
        longer.push_back('\0');
        bits = enc->encode(longer, buf);
        std::string b((const char *)buf, (bits + 7) / 8);
        if (!(a < b)) nul_violations++;
        if (a == b) nul_ties++;
      }
    }

    // Decode: the repo marks its decoder "experimental and less optimized".
    double dec_best = -1;
    int64_t dec_bad = 0;
    if (do_decode) {
      std::vector<std::string> encs;
      std::vector<int> lens;
      encs.reserve(keys.size());
      for (auto &k : keys) {
        int bits = enc->encode(k, buf);
        // Keep the padding word the encoder wrote so the decoder may read whole words.
        encs.emplace_back((const char *)buf, ((bits + 63) / 64) * 8 + 8);
        lens.push_back(bits);
      }
      for (size_t i = 0; i < keys.size() && i < 20000; i++) {
        int n = enc->decode(encs[i], lens[i], dec_buf.data());
        // The repo's own Double-Char test tolerates one trailing zero byte.
        if (n == (int)keys[i].size() + 1 && dec_buf[n - 1] == 0) n--;
        if (n != (int)keys[i].size() || memcmp(dec_buf.data(), keys[i].data(), n) != 0) dec_bad++;
      }
      dec_best = 1e30;
      double dec_start = now();
      for (int r = 0; r < std::min(reps, 3) || now() - dec_start < min_secs / 2; r++) {
        double t = now();
        for (size_t i = 0; i < keys.size(); i++) sink += enc->decode(encs[i], lens[i], dec_buf.data());
        dec_best = std::min(dec_best, now() - t);
      }
    }

    char dec_col[32];
    if (!do_decode) snprintf(dec_col, sizeof dec_col, "-");
    else if (dec_bad) snprintf(dec_col, sizeof dec_col, "n/a");
    else snprintf(dec_col, sizeof dec_col, "%.2f", dec_best * 1e9 / raw_bytes);

    printf("%-13s %9d %7lldKB %7.3f %7.3f %9.2f %9.0f %9s %9.0f %lld/%lld (%lld identical)\n", kNames[type],
           enc->numEntries(), (long long)(enc->memoryUse() / 1024), (double)raw_bytes / total_bytes,
           raw_bytes * 8.0 / total_bits, best * 1e9 / raw_bytes, raw_bytes / 1e6 / best, dec_col, build_ms,
           (long long)violations, (long long)nul_violations, (long long)nul_ties);
    fflush(stdout);
    if (sink == 42) printf(" ");
    delete enc;
  }
  return 0;
}
