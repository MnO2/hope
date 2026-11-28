#!/bin/sh
# Builds the key files used by the benchmarks into data/ (not tracked by git).
#
#   data/paper/words.txt   the three key files shipped with the original C++
#   data/paper/wikis.txt   HOPE (English words, Wikipedia titles, URLs)
#   data/paper/urls.txt
#   data/email.txt         500,000 synthetic host-reversed e-mail addresses and
#   data/url.txt           500,000 synthetic URLs, made from data/paper/words.txt
#                          by examples/gen_data.rs
#   data/binary_nul.txt    30,000 binary keys in which 0x00 is the most frequent
#                          byte (scripts/gen_binary_keys.py)
#   data/paths.txt         paths of files installed on this machine
#
# Everything except data/paths.txt is a deterministic function of the original
# repository at the commit pinned in scripts/build_cpp_bench.sh, so it is the
# same on every machine. data/paths.txt is not: it lists whatever is installed
# locally, and is left alone if it already exists.
#
# usage: scripts/prepare_data.sh
set -eu
cd "$(dirname "$0")/.."
H="${HOPE_CPP_DIR:-target/third_party/HOPE}"
[ -d "$H/datasets" ] || scripts/build_cpp_bench.sh

mkdir -p data/paper
cp "$H/datasets/words.txt" "$H/datasets/wikis.txt" "$H/datasets/urls.txt" data/paper/
cargo run --release --quiet --example gen_data -- data/paper/words.txt data 500000
python3 scripts/gen_binary_keys.py data/binary_nul.txt
if [ ! -f data/paths.txt ]; then
  # Missing roots are skipped; on Linux only /usr/share exists.
  find /usr/share /System/Library/Frameworks /System/Library/PrivateFrameworks \
    -type f 2>/dev/null | head -600000 > data/paths.txt || true
fi
wc -l data/*.txt data/paper/*.txt
