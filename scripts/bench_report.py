#!/usr/bin/env python3
"""Turns the raw output stored by scripts/run_benchmarks.sh into the Markdown
tables of benchmarks/README.md.

usage: scripts/bench_report.py <results-dir>

Every number in the tables is copied from the raw files; the only derived
value is the speed-up (C++ ns/char divided by Rust ns/char).
"""
import pathlib
import sys

SCHEMES = ["Single-Char", "Double-Char", "3-Grams", "4-Grams", "ALM", "ALM-Improved"]
ORDER = ["email", "email_sample1", "url", "paths", "paper_words", "paper_wikis", "paper_urls", "binary_nul"]


def parse(path):
    """Returns (description line, {"cpp": rows, "rust": rows}); a row is a
    dict, or None for a scheme that did not finish."""
    sections = {"cpp": {}, "rust": {}}
    current = None
    info = ""
    for line in path.read_text().splitlines():
        if line.startswith("### original"):
            current = sections["cpp"]
            continue
        if line.startswith("### this crate"):
            current = sections["rust"]
            continue
        if current is None:
            continue
        fields = line.split()
        if not fields:
            continue
        if fields[0] not in SCHEMES:
            if " keys, " in line:
                info = line
            continue
        if "did not finish" in line:
            current[fields[0]] = None
            continue
        sorted_bad, nul_bad = fields[9].split("/")
        current[fields[0]] = {
            "entries": int(fields[1]),
            "mem": fields[2],
            "cpr": fields[3],
            "ns": fields[5],
            "dec": fields[7],
            "build": fields[8],
            "sorted_bad": int(sorted_bad),
            "nul_bad": int(nul_bad),
            # Only the C++ driver prints how many of the pairs are identical.
            "nul_same": int(fields[10].lstrip("(")) if len(fields) > 10 else 0,
        }
    return info, sections


def cell(row, key):
    return "did not finish" if row is None else str(row[key])


def speedup(cpp, rust):
    if cpp is None or rust is None:
        return "–"
    return f"{float(cpp['ns']) / float(rust['ns']):.1f}×"


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    directory = pathlib.Path(sys.argv[1])
    names = [p.stem for p in directory.glob("*.txt") if p.stem != "environment"]
    names.sort(key=lambda n: (ORDER.index(n) if n in ORDER else len(ORDER), n))
    results = {name: parse(directory / f"{name}.txt") for name in names}

    print("## Encoding speed-up over the original (C++ ns/char ÷ Rust ns/char)\n")
    print("| Scheme | " + " | ".join(names) + " |")
    print("|---|" + "---:|" * len(names))
    for s in SCHEMES:
        cells = [speedup(results[n][1]["cpp"].get(s), results[n][1]["rust"].get(s)) for n in names]
        print(f"| {s} | " + " | ".join(cells) + " |")

    print("\n## Compression rate (original → this crate)\n")
    print("| Scheme | " + " | ".join(names) + " |")
    print("|---|" + "---:|" * len(names))
    for s in SCHEMES:
        cells = []
        for n in names:
            cpp, rust = results[n][1]["cpp"].get(s), results[n][1]["rust"].get(s)
            cells.append(f"{cell(cpp, 'cpr') if cpp else '–'} → {cell(rust, 'cpr')}")
        print(f"| {s} | " + " | ".join(cells) + " |")

    for n in names:
        info, sections = results[n]
        print(f"\n## {n}\n")
        print(f"`{info}`\n")
        print(
            "| Scheme | Entries C++ | Entries Rust | Encode ns/char C++ | Encode ns/char Rust | Speed-up "
            "| CPR C++ | CPR Rust | Build ms C++ | Build ms Rust | Decode ns/char C++ | Decode ns/char Rust "
            "| Memory C++ | Memory Rust |"
        )
        print("|---|" + "---:|" * 13)
        for s in SCHEMES:
            cpp, rust = sections["cpp"].get(s), sections["rust"].get(s)
            if cpp is None:
                cpp_cells = ["did not finish"] + ["–"] * 5
            else:
                cpp_cells = [str(cpp["entries"]), cpp["ns"], cpp["cpr"], cpp["build"], cpp["dec"], cpp["mem"]]
            print(
                f"| {s} | {cpp_cells[0]} | {rust['entries']} | {cpp_cells[1]} | {rust['ns']} | {speedup(cpp, rust)} "
                f"| {cpp_cells[2]} | {rust['cpr']} | {cpp_cells[3]} | {rust['build']} | {cpp_cells[4]} | {rust['dec']} "
                f"| {cpp_cells[5]} | {rust['mem']} |"
            )

    print("\n## Order checks\n")
    print(
        "| Dataset | Scheme | C++: adjacent sorted keys not strictly increasing "
        "| C++: `k`, `k+NUL` not strictly increasing (identical) | Rust: both checks |"
    )
    print("|---|---|---:|---:|---:|")
    clean = 0
    for n in names:
        _, sections = results[n]
        for s in SCHEMES:
            cpp, rust = sections["cpp"].get(s), sections["rust"].get(s)
            rust_cell = f"{rust['sorted_bad']} / {rust['nul_bad']}"
            if cpp is None:
                print(f"| {n} | {s} | did not finish | did not finish | {rust_cell} |")
            elif cpp["sorted_bad"] or cpp["nul_bad"] or rust["sorted_bad"] or rust["nul_bad"]:
                print(f"| {n} | {s} | {cpp['sorted_bad']} | {cpp['nul_bad']} ({cpp['nul_same']}) | {rust_cell} |")
            else:
                clean += 1
    print(f"\nThe other {clean} dataset/scheme combinations have no violation in either implementation.")


if __name__ == "__main__":
    main()
