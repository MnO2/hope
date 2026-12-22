#!/usr/bin/env python3
"""Turns the raw output stored by scripts/run_benchmarks.sh into Markdown
tables: the summary tables of benchmarks/README.md and one table per dataset.

usage: scripts/bench_report.py <results-dir> > <results-dir>/REPORT.md

Every number in the tables is copied from the raw files; the only derived
value is the speed-up (C++ ns/char divided by Rust ns/char).
"""
import pathlib
import sys

SCHEMES = ["Single-Char", "Double-Char", "3-Grams", "4-Grams", "ALM", "ALM-Improved"]
ORDER = ["email", "url", "paths", "paper_wikis", "paper_urls", "binary_nul"]


def parse(path):
    """Returns (description line, {"cpp": rows, "rust": rows}); a row is a
    dict, or None for a scheme that did not finish in time. A scheme that failed
    or is missing is an error: it must not end up in a table as a timeout."""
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
        if fields[1] == "failed":
            sys.exit(f"{path}: {line}")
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
    for name, rows in sections.items():
        missing = [s for s in SCHEMES if s not in rows]
        if missing:
            sys.exit(f"{path}: no {name} result for {', '.join(missing)}")
    return info, sections


def load(directory):
    """Parses every dataset file of a results directory, in display order."""
    directory = pathlib.Path(directory)
    names = [p.stem for p in directory.glob("*.txt") if p.stem != "environment"]
    names.sort(key=lambda n: (ORDER.index(n) if n in ORDER else len(ORDER), n))
    return {name: parse(directory / f"{name}.txt") for name in names}


def speedup(cpp, rust):
    if cpp is None or rust is None:
        return "–"
    return f"{float(cpp['ns']) / float(rust['ns']):.1f}×"


def matrix(results, cell):
    """One row per scheme, one column per dataset."""
    names = list(results)
    lines = ["| Scheme | " + " | ".join(f"`{n}`" for n in names) + " |", "|---|" + "---:|" * len(names)]
    for s in SCHEMES:
        cells = [cell(results[n][1]["cpp"].get(s), results[n][1]["rust"].get(s)) for n in names]
        lines.append(f"| {s} | " + " | ".join(cells) + " |")
    return "\n".join(lines)


def speedup_matrix(results):
    return matrix(results, speedup)


def cpr_matrix(results):
    return matrix(results, lambda cpp, rust: f"{cpp['cpr'] if cpp else '–'} → {rust['cpr']}")


def dataset_table(sections):
    lines = [
        "| Scheme | Entries C++ | Entries Rust | Encode ns/char C++ | Encode ns/char Rust | Speed-up "
        "| CPR C++ | CPR Rust | Build ms C++ | Build ms Rust | Decode ns/char C++ | Decode ns/char Rust "
        "| Memory C++ | Memory Rust |",
        "|---|" + "---:|" * 13,
    ]
    for s in SCHEMES:
        cpp, rust = sections["cpp"].get(s), sections["rust"].get(s)
        if cpp is None:
            c = ["did not finish"] + ["–"] * 5
        else:
            c = [str(cpp["entries"]), cpp["ns"], cpp["cpr"], cpp["build"], cpp["dec"], cpp["mem"]]
        lines.append(
            f"| {s} | {c[0]} | {rust['entries']} | {c[1]} | {rust['ns']} | {speedup(cpp, rust)} "
            f"| {c[2]} | {rust['cpr']} | {c[3]} | {rust['build']} | {c[4]} | {rust['dec']} "
            f"| {c[5]} | {rust['mem']} |"
        )
    return "\n".join(lines)


def order_table(results):
    lines = [
        "| Dataset | Scheme | C++: adjacent sorted keys not strictly increasing "
        "| C++: `k`, `k+NUL` not strictly increasing (identical) | Rust: both checks |",
        "|---|---|---:|---:|---:|",
    ]
    clean = 0
    for n, (_, sections) in results.items():
        for s in SCHEMES:
            cpp, rust = sections["cpp"].get(s), sections["rust"].get(s)
            rust_cell = f"{rust['sorted_bad']} / {rust['nul_bad']}"
            if cpp is None:
                lines.append(f"| `{n}` | {s} | did not finish | did not finish | {rust_cell} |")
            elif cpp["sorted_bad"] or cpp["nul_bad"] or rust["sorted_bad"] or rust["nul_bad"]:
                lines.append(
                    f"| `{n}` | {s} | {cpp['sorted_bad']} | {cpp['nul_bad']} ({cpp['nul_same']}) | {rust_cell} |"
                )
            else:
                clean += 1
    lines.append("")
    lines.append(f"The other {clean} dataset/scheme combinations have no violation in either implementation.")
    return "\n".join(lines)


def main():
    if len(sys.argv) != 2:
        sys.exit(__doc__)
    directory = pathlib.Path(sys.argv[1])
    results = load(directory)
    print(f"# Benchmark report: {directory.name}\n")
    print("Generated by `scripts/bench_report.py` from the raw files in this directory.")
    print("\"C++\" is the original implementation, \"Rust\" is this crate.\n")
    env = directory / "environment.txt"
    if env.exists():
        print("```text")
        print(env.read_text().rstrip())
        print("```\n")
    print("## Encoding speed-up over the original (C++ ns/char ÷ Rust ns/char)\n")
    print(speedup_matrix(results))
    print("\n## Compression rate (original → this crate)\n")
    print(cpr_matrix(results))
    for n, (info, sections) in results.items():
        print(f"\n## `{n}`\n")
        print(f"`{info}`\n")
        print(dataset_table(sections))
    print("\n## Order checks\n")
    print(order_table(results))


if __name__ == "__main__":
    main()
