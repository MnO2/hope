#!/bin/sh
# Builds benchmarks/cpp/hope_cpp_bench.cpp against the original C++ HOPE
# (https://github.com/efficient/HOPE, the code released with the SIGMOD 2020
# paper). The checkout is taken from $HOPE_CPP_DIR, or cloned at the pinned
# commit into target/third_party/HOPE.
#
# No file of the original repository is modified. Two things differ from its
# CMake build: x86-only flags (-march=native -mavx) are replaced by
# -mcpu=native on AArch64, and <emmintrin.h> is satisfied by an empty shim
# (the original only mentions SSE intrinsics in comments). -DNDEBUG is added,
# which the original Release flags leave out; it can only help the C++ side.
#
# usage: scripts/build_cpp_bench.sh
set -eu
cd "$(dirname "$0")/.."
COMMIT=aa9a71f848675d23b0d1fb6b0044890157d8a691
H="${HOPE_CPP_DIR:-target/third_party/HOPE}"
if [ ! -d "$H/include" ]; then
  mkdir -p "$(dirname "$H")"
  git clone https://github.com/efficient/HOPE.git "$H"
  git -C "$H" checkout --quiet "$COMMIT"
fi
case "$(uname -m)" in
  arm64|aarch64) ARCH="-mcpu=native -I benchmarks/cpp/shim" ;;
  *) ARCH="-march=native" ;;
esac
mkdir -p target/cpp
# shellcheck disable=SC2086  # $ARCH is a list of flags
${CXX:-c++} -O3 -std=c++14 $ARCH -DNDEBUG -w \
  -I "$H/include" -I "$H/include/symbol_selectors" -I "$H/include/code_assigners" \
  -I "$H/include/dictionaries" -I "$H/include/encoders" -I "$H/include/art_dic" \
  -I "$H/include/succinct_binary_trie" -I "$H/SuRF/include" \
  benchmarks/cpp/hope_cpp_bench.cpp -o target/cpp/hope_cpp_bench
echo "built target/cpp/hope_cpp_bench from $H ($(git -C "$H" rev-parse --short HEAD))"
