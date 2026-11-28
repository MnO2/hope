#!/bin/sh
# Builds the key files used by the benchmarks into data/ (not tracked by git).
#
#   data/paper/wikis.txt   two of the key files shipped with the original C++
#   data/paper/urls.txt    HOPE (Wikipedia titles, URLs)
#   data/email.txt         500,000 synthetic host-reversed e-mail addresses and
#   data/url.txt           500,000 synthetic URLs, made from a word list by
#                          examples/gen_data.rs
#   data/binary_nul.txt    30,000 binary keys in which 0x00 is the most frequent
#                          byte (scripts/gen_binary_keys.py)
#   data/paths.txt         paths of files installed on this machine
#
# usage: scripts/prepare_data.sh [words-file]
#
# The word list defaults to /usr/share/dict/words, and to the word list of the
# original repository where that file does not exist. The published results
# used the macOS list (235,976 lines); with another list the synthetic keys
# have the same shape but are not the same keys. data/paths.txt depends on
# what is installed locally and is left alone if it already exists. The other
# files are identical on every machine.
set -eu
cd "$(dirname "$0")/.."
H="${HOPE_CPP_DIR:-target/third_party/HOPE}"
[ -d "$H/datasets" ] || scripts/build_cpp_bench.sh

mkdir -p data/paper
cp "$H/datasets/wikis.txt" "$H/datasets/urls.txt" data/paper/
WORDS="${1:-/usr/share/dict/words}"
[ -f "$WORDS" ] || WORDS="$H/datasets/words.txt"
echo "word list: $WORDS"
cargo run --release --quiet --example gen_data -- "$WORDS" data 500000
python3 scripts/gen_binary_keys.py data/binary_nul.txt
if [ ! -f data/paths.txt ]; then
  # Missing roots are skipped; on Linux only /usr/share exists.
  find /usr/share /System/Library/Frameworks /System/Library/PrivateFrameworks \
    -type f 2>/dev/null | head -600000 > data/paths.txt || true
fi
wc -l data/email.txt data/url.txt data/paths.txt data/binary_nul.txt data/paper/*.txt
