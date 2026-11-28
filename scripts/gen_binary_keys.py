#!/usr/bin/env python3
"""Writes 30,000 distinct binary keys (1-8 bytes) in which 0x00 is the most
frequent byte, one per line, to the path given as the first argument.

Such keys (zero-padded or integer-like, of varying length) are where an
all-zero code word lets zero padding blur the order of encoded keys.
0x0A never occurs, because key files are newline-separated.
"""
import random
import sys

random.seed(7)
alphabet = [0] * 12 + [1, 2, 3, 0x41, 0x42, 0x61, 0x62, 0xFE, 0xFF]
keys = set()
while len(keys) < 30000:
    n = random.randint(1, 8)
    keys.add(bytes(random.choice(alphabet) for _ in range(n)))
with open(sys.argv[1], "wb") as f:
    for k in sorted(keys):
        f.write(k + b"\n")
