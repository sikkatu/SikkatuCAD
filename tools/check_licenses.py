#!/usr/bin/env python3
# SPDX-License-Identifier: AGPL-3.0-or-later
# SPDX-FileCopyrightText: 2026 Sikkatu
"""Free-software licence gate for the Rust crates that are compiled into libcadbridge.so.

F-Droid only accepts FLOSS. Many crates in the openbim/axiolid family are dual licensed
"... OR LicenseRef-Commercial"; that is fine as long as a free alternative exists, because we
take the free one. This script evaluates every SPDX expression of the *actual* compile graph
(`cargo tree`, not `cargo metadata`, which also lists inactive optional crates) and fails when
some crate has no free alternative, e.g. only "LicenseRef-Commercial" or any "CC-BY-ND-4.0" part.

Usage:  python3 tools/check_licenses.py [--manifest rust-bridge/Cargo.toml]
                                        [--target aarch64-linux-android] [--offline]
"""
import argparse
import re
import subprocess
import sys

ALLOWED = {
    "MIT", "Apache-2.0", "MPL-2.0", "AGPL-3.0-or-later", "LGPL-2.1-or-later",
    "BSD-2-Clause", "BSD-3-Clause", "ISC", "Zlib", "Unlicense", "0BSD", "BSL-1.0",
    "CC0-1.0", "Unicode-3.0", "Unicode-DFS-2016", "LLVM-exception",
}


def tokenize(expr):
    expr = expr.replace("/", " OR ")
    return re.findall(r"\(|\)|[^\s()]+", expr)


def parse_or(tokens, pos):
    ok, pos = parse_and(tokens, pos)
    while pos < len(tokens) and tokens[pos] == "OR":
        rhs, pos = parse_and(tokens, pos + 1)
        ok = ok or rhs
    return ok, pos


def parse_and(tokens, pos):
    ok, pos = parse_atom(tokens, pos)
    while pos < len(tokens) and tokens[pos] == "AND":
        rhs, pos = parse_atom(tokens, pos + 1)
        ok = ok and rhs
    return ok, pos


def parse_atom(tokens, pos):
    if pos >= len(tokens):
        raise ValueError("unexpected end of expression")
    if tokens[pos] == "(":
        ok, pos = parse_or(tokens, pos + 1)
        if pos >= len(tokens) or tokens[pos] != ")":
            raise ValueError("missing )")
        return ok, pos + 1
    ident = tokens[pos]
    pos += 1
    if pos < len(tokens) and tokens[pos] == "WITH":  # "Apache-2.0 WITH LLVM-exception"
        pos += 2
    return ident in ALLOWED, pos


def is_free(expr):
    tokens = tokenize(expr)
    ok, pos = parse_or(tokens, 0)
    if pos != len(tokens):
        raise ValueError("trailing tokens")
    return ok


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument("--manifest", default="rust-bridge/Cargo.toml")
    ap.add_argument("--target", default="aarch64-linux-android")
    ap.add_argument("--offline", action="store_true")
    args = ap.parse_args()
    cmd = ["cargo", "tree", "--manifest-path", args.manifest, "--locked", "--target", args.target,
           "-e", "normal,build", "--prefix", "none", "--format", "{p}|{l}"]
    if args.offline:
        cmd.append("--offline")
    out = subprocess.run(cmd, check=True, capture_output=True, text=True).stdout
    crates = {}
    for line in out.splitlines():
        line = line.replace(" (*)", "").replace(" (proc-macro)", "")
        if "|" not in line:
            continue
        pkg, lic = line.split("|", 1)
        crates[pkg.split(" (")[0]] = lic.strip()  # "name vX.Y.Z" -> licence
    bad = []
    for pkg, lic in sorted(crates.items()):
        try:
            free = bool(lic) and is_free(lic)
        except ValueError as e:
            print(f"cannot parse licence of {pkg}: {lic!r} ({e})", file=sys.stderr)
            free = False
        if not free:
            bad.append((pkg, lic))
    print(f"{len(crates)} crates in the {args.target} build graph")
    if bad:
        for pkg, lic in bad:
            print(f"NOT FREE / UNKNOWN: {pkg}: {lic!r}", file=sys.stderr)
        return 1
    print("all crates have a free licence alternative")
    return 0


if __name__ == "__main__":
    sys.exit(main())
