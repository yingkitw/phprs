#!/usr/bin/env python3
"""A/B compare two phprs binaries on the bench/ suite.

Runs the two binaries interleaved (A, B, A, B, …) so that machine load
affects both equally, and reports the best CPU time of each.

Usage:
    bench/compare.py <binary-a> <binary-b> [reps]
"""

import os
import pathlib
import resource
import subprocess
import sys
import time

ROOT = pathlib.Path(__file__).resolve().parent.parent
BENCH_DIR = ROOT / "bench"


def run_once(binary: pathlib.Path, script: pathlib.Path) -> float:
    before = resource.getrusage(resource.RUSAGE_CHILDREN)
    proc = subprocess.run(
        [str(binary), "run", str(script)],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    after = resource.getrusage(resource.RUSAGE_CHILDREN)
    if proc.returncode != 0:
        raise SystemExit(f"{binary} failed on {script.name} ({proc.returncode})")
    return (after.ru_utime - before.ru_utime) + (after.ru_stime - before.ru_stime)


def main() -> int:
    a = pathlib.Path(sys.argv[1])
    b = pathlib.Path(sys.argv[2])
    reps = int(sys.argv[3]) if len(sys.argv) > 3 else int(os.environ.get("PHPRS_BENCH_REPS", "9"))

    scripts = sorted(BENCH_DIR.glob("*.php"))
    best_a: dict[str, float] = {}
    best_b: dict[str, float] = {}

    for script in scripts:
        best_a[script.stem] = float("inf")
        best_b[script.stem] = float("inf")

    # Interleave so both binaries see the same machine conditions.
    for _ in range(reps):
        for script in scripts:
            best_a[script.stem] = min(best_a[script.stem], run_once(a, script))
            best_b[script.stem] = min(best_b[script.stem], run_once(b, script))

    print(f"A: {a}")
    print(f"B: {b}")
    print(f"reps: {reps} (interleaved, best-of CPU time)")
    print(f"{'benchmark':<12} {'A (ms)':>10} {'B (ms)':>10} {'B vs A':>9}")
    print("-" * 46)
    for name in best_a:
        x, y = best_a[name] * 1000, best_b[name] * 1000
        print(f"{name:<12} {x:>10.2f} {y:>10.2f} {y / x:>8.2f}x")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
