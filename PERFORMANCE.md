# phprs performance notes

This document describes **optimization techniques used in phprs** and **how to measure** behavior. It does **not** claim that phprs is faster than PHP unless you have **reproducible, documented** experiments for your workload.

## Evidence policy

- **Do not** treat language-level or design arguments as proof that phprs beats stock PHP. Those are *hypotheses* until measured.
- **Do** report numbers only when you can point to: PHP and phprs versions, exact commands or scripts, hardware/OS, iteration counts, and (for memory) how usage was measured.
- The in-tree benchmark suite reports **phprs-only** throughput and writes it to `benchmark_results.json` at runtime (the file is generated, not checked in; no bundled stock-PHP baseline).

## What phprs implements (implementation facts)

These are features that exist in the codebase; they are **not** automatic proof of end-to-end speedup versus PHP.

### VM and execution

- **Dispatch**: Computed-style opcode dispatch (vs a large `match` on hot paths) to reduce branch overhead.
- **Memory for execution**: Pre-sized buffers where the code path expects known capacity.
- **Hot paths**: Some paths use `unsafe` only where invariants are documented and checked elsewhere—this is a tradeoff, not a guarantee of winning vs PHP.
- **Shared op arrays**: compiled op arrays live behind an `Arc` (`FunctionTable` → `OpArray`), so entering a frame installs the op array with a refcount bump instead of deep-copying every operand.
- **In-place container writes**: array element writes and reads go through a borrow of the scope slot (`ExecuteData::scope_value_mut` / `scope_value_ref`) instead of copying the whole array out of the scope and back.

### Data representation

- **Compact values**: `Val` is 24 bytes, `Op` 80 bytes, `Bucket` 40 bytes (see *Value representation footprint* below).
- **Shared string bytes**: `PhpString` owns its bytes through an `Arc<[u8]>`. PHP strings are immutable, so cloning one is a refcount bump instead of a `memcpy` — every value copy in the engine is O(1) for strings.
- **O(1) array lookup**: PHP arrays are ordered hash tables. `PhpArray::ar_data` holds the elements in insertion order; `PhpArray::ar_index` is an open-addressed index (linear probing) that maps a key hash to a bucket position. Arrays that stay a packed list of `0..n-1` integer keys need no index at all and are read by direct position.

### JIT, opcode cache, and function optimizer

- **JIT**: Hot-function detection (e.g. threshold around 100 invocations), limited native-style compilation paths for small/hot regions. ⚠️ **Scaffolding only** — not wired into the compile or VM execution path; reachable today from `src/engine/benchmark.rs`.
- **Post-compile optimization passes** (`src/engine/opt.rs`): constant folding (pure ops over literal operands, reusing the real dispatch handlers on a scratch `ExecuteData`) and dead code elimination (reachability + `extended_value` target renumbering). Applied once per compilation inside `compile_string_with_functions`. Behavioral parity is enforced by the full test suite plus `tests/opt_passes.rs`.
- **Opcode cache** (`src/engine/opcode_cache.rs`): LRU-style caching; its `OptimizationHints` metadata is advisory only — the real op-stream transformation lives in `opt.rs`. The cache is **not** wired into the compile or VM execution path.
- **Function optimizer**: Call-frequency tracking, complexity heuristics, selective inlining. ⚠️ **Scaffolding only** — not wired into the compile or VM execution path.

### Memory and strings

- **Pools / builders**: Small-object pooling and string builders aimed at reducing allocator churn for typical patterns.
- **String ops**: Interning, hashing, and concatenation paths tuned for the interpreter’s representation—not necessarily identical to PHP’s C implementation.

### Arrays

- **Ordered hash tables**: iteration follows insertion order (PHP semantics), lookup is O(1) through the side index.

## Value representation footprint

`Val` is embedded three times in every `Op` and once in every hash bucket, so its size multiplies across the whole op stream. The numbers below are asserted by `src/engine/types/tests.rs::test_value_representation_footprint` — adding a field back to `Val`/`Op`/`Bucket` fails the test suite.

| Type   | Before (bytes) | After (bytes) | Note                                        |
| ------ | -------------- | ------------- | ------------------------------------------- |
| `Val`  | 64             | 24            | the dead `ValU2` payload (40 B) was removed |
| `Op`   | 200            | 80            | 3 × `Val` + opcode + extended value         |
| `Bucket` | 80           | 40            | `Val` + hash + optional key                 |

`PhpString` grew by 8 bytes (the `Arc<[u8]>` fat pointer) but made every string copy O(1) instead of O(len).


## Why Rust *can* help (theory, not a phprs scorecard)

Rust’s toolchain and language model **can** enable optimizations (LLVM pipeline, monomorphization, ownership-based layout, fearless concurrency in **Rust** code). Whether that translates into **faster PHP programs in phprs** is **workload- and implementation-dependent** and must be measured.

Avoid comparing Rust’s LLVM backend to “GCC vs Clang” or other engines in this doc unless you cite **specific, controlled** measurements relevant to phprs.

## How to run what we have today

The in-tree benchmark suite lives in `bench/` and measures **phprs only** (no
bundled stock-PHP baseline).

```bash
cargo build --release

# One binary: best-of-N CPU time per script
python3 bench/run.py

# Two binaries, interleaved A/B (the reliable way to compare revisions)
python3 bench/compare.py /path/to/old/phprs /path/to/new/phprs
```

`bench/run.py` and `bench/compare.py` report **child-process CPU time**
(user + sys) rather than wall clock. On a shared or loaded host the wall
clock swings by 30 %+ while the child's own CPU time stays meaningful; the
A/B script additionally interleaves the two binaries so both see the same
machine conditions.

> The VM has a hard 1 000 000-instruction safety cap per frame, so benchmark
> scripts must stay well below that or they are truncated mid-run. The
> scripts in `bench/` are sized accordingly.

For optimization introspection (API surface may change—refer to source):

```rust
use phprs::engine::{jit, opcode_cache, function_optimizer};

// jit and function_optimizer are behind RwLock; the opcode cache is not
let jit_stats = jit::get_jit_compiler().read().unwrap().get_stats();
let cache_stats = opcode_cache::get_opcode_cache().get_stats();
let func_stats = function_optimizer::get_function_optimizer().read().unwrap().get_stats();
```

## Publishing a real phprs vs PHP comparison

When you have measured data, add a subsection under **Measured results** with:

1. **Versions**: `php -v`, phprs commit or release tag, Rust toolchain (`rustc --version`).
2. **Hardware/OS**: CPU model, RAM, OS build.
3. **Workload**: Minimal script or app under test; warm-up policy; iteration count.
4. **Metrics**: Wall time, CPU time if available, peak RSS (define tool: `time`, `perf`, `/usr/bin/time -l`, etc.).
5. **Raw output**: Logs or JSON paths (e.g. `benchmark_results.json`) committed or linked.

Until that exists, **do not** fill in speedup tables from estimates.

## Measured results

### phprs revision A → B (internal A/B, 2026-12-10)

These numbers compare **two phprs builds** — they say nothing about phprs
versus stock PHP. They are recorded here because they are reproducible with
the commands below.

1. **Versions**: `rustc 1.96.1 (31fca3adb 2026-06-26)`; A = commit `7fadced`,
   B = the working tree that became this change set. Both `--release`
   (`opt-level = 3`, `lto = true`, `codegen-units = 1`, `strip = true`).
2. **Hardware/OS**: Apple M1 Pro, 8 cores, macOS 27.2.1 (arm64).
3. **Workload**: the scripts in `bench/` — `arith` (integer loop), `arrays`
   (4 000-element string-keyed array, build + read back), `calls` (20 000
   user-function calls), `strings` (repeated concatenation), `vars`
   (symbol-table reads/writes in a loop). Best of 15 runs, interleaved.
4. **Metrics**: child-process CPU time (user + sys), `bench/compare.py`.
5. **Raw output**: reproducible with
   `python3 bench/compare.py <bin-a> <bin-b> 15`.

| Benchmark | A (ms) | B (ms) | B vs A  | Why it moved |
| --------- | ------ | ------ | ------- | ------------ |
| `arith`   | 25.20  | 20.63  | 1.22×   | smaller `Val`/`Op`, no key `String` allocation per variable read |
| `arrays`  | 1178.06 | 9.99  | **117.9×** | O(1) hash lookup + in-place array writes (was O(n²)) |
| `calls`   | 51.56  | 38.92  | 1.32×   | shared op array, borrowed parameter names, no builtin match scan |
| `strings` | 10.63  | 8.37   | 1.27×   | shared string bytes (no memcpy per conversion) |
| `vars`    | 26.92  | 21.31  | 1.26×   | smaller `Val`/`Op`, allocation-free variable lookup |

Binary size: 8 030 880 B (A) → 7 948 016 B (B).

The `arrays` row is the important one: it was **quadratic** because every
array read and write copied the whole array out of the scope and back, and
because the hash table was a linear scan. Both are fixed, so the benchmark
is now linear in the number of elements.

### phprs versus stock PHP

**Not measured.** No stock-PHP baseline is bundled, and none of the numbers
above may be read as a claim about PHP. Run
`python3 bench/compare.py <phprs> <php-wrapper>`-style experiments yourself
if you want that comparison, and record versions, hardware, warm-up policy
and iteration count as described above.

## Operational tips (release builds)

1. Use **`cargo build --release`** for meaningful timing.
2. If JIT is relevant, allow enough iterations for hot functions to cross the compile threshold before timing steady state.
3. Treat cache and optimizer statistics as **diagnostics**, not as proof of superiority over PHP.
4. Measure **CPU time, not wall clock**, on a shared host — and interleave
   the two binaries when comparing revisions.

## Future work

Possible directions (each needs measurement): PGO, explicit SIMD for hot kernels, parallel array ops, broader async I/O integration, WASM target, etc.

---

**Summary:** phprs includes many performance-oriented implementations; **claims relative to PHP require experiments**. This file should stay aligned with what is measured, not what sounds plausible.
