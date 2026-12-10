#!/usr/bin/env python3
"""Report cross-module coupling in the phprs source tree.

Counts how many times each module's public path is referenced from other
modules, so the "god file" and "leaky interface" hotspots are visible.
"""
import collections
import pathlib
import re
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent
SRC = ROOT / "src"

# crate::engine::types::X  ->  module "engine::types"
PATH_RE = re.compile(r"(?:crate|phprs)::(engine|php)::([a-z_0-9]+)")


def module_of(path: pathlib.Path) -> str:
    parts = path.relative_to(SRC).parts
    if len(parts) == 1:
        return "src"
    return f"{parts[0]}::{parts[1]}" if len(parts) > 2 else f"{parts[0]}"


def main() -> int:
    files = sorted(p for p in SRC.rglob("*.rs"))
    # module -> Counter(module referenced)
    edges: dict[str, collections.Counter] = collections.defaultdict(collections.Counter)
    # module -> Counter(symbol referenced)
    symbols: dict[str, collections.Counter] = collections.defaultdict(collections.Counter)

    for path in files:
        src = path.read_text()
        src_mod = module_of(path)
        for m in PATH_RE.finditer(src):
            top, sub = m.group(1), m.group(2)
            target = f"{top}::{sub}"
            # Skip self-references within the same module.
            if target != src_mod:
                edges[src_mod][target] += 1
            # Record the first symbol after the module path.
            rest = src[m.end():]
            sym = re.match(r"::([a-zA-Z_0-9]+)", rest)
            if sym:
                symbols[src_mod][f"{target}::{sym.group(1)}"] += 1

    print("=== module -> module reference counts (cross-module only) ===")
    for mod in sorted(edges, key=lambda m: -sum(edges[m].values())):
        targets = edges[mod].most_common(6)
        total = sum(edges[mod].values())
        pretty = ", ".join(f"{t}×{n}" for t, n in targets)
        print(f"  {mod:<28} total={total:<5} {pretty}")

    print("\n=== most-referenced engine symbols ===")
    all_syms = collections.Counter()
    for c in symbols.values():
        for k, v in c.items():
            all_syms[k] += v
    for k, v in all_syms.most_common(25):
        print(f"  {v:4d}  {k}")

    print("\n=== engine::vm internals reached from outside engine::vm ===")
    leak = collections.Counter()
    for mod, c in symbols.items():
        if mod.startswith("engine::vm"):
            continue
        for k, v in c.items():
            if k.startswith("engine::vm::"):
                leak[k] += v
    for k, v in leak.most_common(25):
        print(f"  {v:4d}  {k}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
