#!/usr/bin/env python3
"""phprs benchmark runner.

Runs every ``bench/*.php`` script several times against a phprs binary and
reports the best (minimum) **CPU time** per run.

CPU time (user + sys of the child process) is used rather than wall clock
because the host is often heavily loaded; wall-clock numbers swing by 30%+
under contention, while the child's own CPU time stays meaningful.

Usage:
    bench/run.py [binary] [reps]

Environment:
    PHPRS_BENCH_REPS   override the repetition count (default 7)
"""

import os
import pathlib
import resource
import subprocess
import sys
import time

ROOT = pathlib.Path(__file__).resolve().parent.parent
BENCH_DIR = ROOT / "bench"


def run_once(binary: pathlib.Path, script: pathlib.Path) -> tuple[float, float]:
    """Return (cpu_seconds, wall_seconds) for one child run."""
    before = resource.getrusage(resource.RUSAGE_CHILDREN)
    start = time.perf_counter()
    proc = subprocess.run(
        [str(binary), "run", str(script)],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    wall = time.perf_counter() - start
    after = resource.getrusage(resource.RUSAGE_CHILDREN)
    cpu = (after.ru_utime - before.ru_utime) + (after.ru_stime - before.ru_stime)
    if proc.returncode != 0:
        raise SystemExit(f"benchmark {script.name} failed with {proc.returncode}")
    return cpu, wall


def main() -> int:
    binary = pathlib.Path(sys.argv[1]) if len(sys.argv) > 1 else ROOT / "target/release/phprs"
    reps = int(sys.argv[2]) if len(sys.argv) > 2 else int(os.environ.get("PHPRS_BENCH_REPS", "7"))

    if not binary.exists():
        print(f"phprs binary not found: {binary}", file=sys.stderr)
        print("build it first: cargo build --release", file=sys.stderr)
        return 1

    scripts = sorted(BENCH_DIR.glob("*.php"))
    if not scripts:
        print(f"no benchmarks found in {BENCH_DIR}", file=sys.stderr)
        return 1

    print(f"binary: {binary}   reps: {reps}")
    print(f"{'benchmark':<12} {'cpu (ms)':>10} {'wall (ms)':>10} {'vs base':>9}")
    print("-" * 46)

    results = {}
    for script in scripts:
        best_cpu = best_wall = float("inf")
        for _ in range(reps):
            cpu, wall = run_once(binary, script)
            best_cpu = min(best_cpu, cpu)
            best_wall = min(best_wall, wall)
        results[script.stem] = best_cpu

    base = results.get("arith") or min(results.values())
    for name, cpu in results.items():
        ratio = cpu / base if base else 0.0
        wall = ""
        print(f"{name:<12} {cpu * 1000:>10.2f} {wall:>10} {ratio:>8.2f}x")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
