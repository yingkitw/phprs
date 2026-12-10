# phprs Codebase Audit

**Scope:** Rust PHP interpreter workspace (`/Users/yingkitw/Desktop/myproject/phprs`)  
**Audited against:** `SPEC.md`, `ARCHITECTURE.md`, `README.md`, `TODO.md`, `AGENTS.md`, plus automated checks (`cargo build`, `cargo test --workspace`, `cargo clippy --workspace --all-targets`, `cargo fmt -- --check`).  
**Date:** 2026-07-25  
**Commit:** `5ede6a3` on `main` (with two uncommitted worktree changes).  
**Note:** Counts and statuses below are as of the audit date; see `TODO.md` and `README.md` for current numbers. See the **2026-10-31 documentation audit** addendum at the end of this file for which findings remain open.

> **Update after fixes:** The critical/high issues below have been addressed. `cargo build --workspace`, `cargo test --workspace`, and `cargo fmt -- --check` now pass; `cargo clippy --workspace --all-targets` reports no errors and ~50 style warnings (down from ~210).

---

## Executive Summary

The project is now in a **green build/test/format state**. All workspace tests pass, formatting is clean, and `cargo clippy` no longer errors. Documentation drift has been corrected. A number of style warnings remain in clippy, but they do not block correctness.

| Check | Result |
|-------|--------|
| `cargo build --workspace` | ✅ Passes |
| `cargo test --workspace` | ✅ Passes (485+ at audit date; 510+ as of 2026-08-24) |
| `cargo clippy --workspace --all-targets` | ✅ No errors; ~50 style warnings remain |
| `cargo fmt -- --check` | ✅ Clean |
| Documentation sync | ✅ Exception/opcode drift fixed |

**Most critical issues (now fixed):**
1. The failing `function_result_array_access` test has been fixed by applying access-chain parsing after function-call and parenthesized expressions in `src/engine/compile/expression/operators.rs`.
2. The dead duplicate `src/engine/vm/handlers.rs` module has been removed.
3. `TODO.md` and `ARCHITECTURE.md` now correctly reflect implemented exception handling and the opcode count (then 73; **now 77**).

**Overall quality score:** 8/10 — strong test coverage and now clean CI basics; remaining work is to drive down clippy style warnings and resolve the medium/low design notes below.

## Fixes Applied

- Fixed `func()['key']` / `(func())['key']` subscripting in the expression parser.
- Removed 1,390-line dead `src/engine/vm/handlers.rs` duplicate.
- Fixed all `cargo clippy` errors (`approx_constant` literals, `absurd_extreme_comparisons`, missing safety docs).
- Ran `cargo fmt` across the workspace; added formatting check.
- Updated `TODO.md` to mark exception dispatch and func-result array access as completed and removed stale gap notes.
- Updated `ARCHITECTURE.md` opcode count from 67 to 73.
- Updated `README.md` to accurately describe the current CI state.
- Removed `pub use engine::vm;` re-export; standardized all internal imports on `crate::engine::vm`.
- Fixed `bin/phprs` CLI version to derive from `CARGO_PKG_VERSION`.
- Removed stray `.DS_Store` files.
- Fixed `php_is_writable` open-options intent and removed unused imports/dead helpers flagged by clippy.

---

## Detailed Findings

### Critical

#### 1. `cargo test --workspace` fails on a known, documented VM bug
- **Location:** `src/engine/vm/tests.rs:361-367`
- **Severity:** Critical
- **Category:** Correctness / CI
- **Description:** The test `test_compile_and_execute_function_result_array_access` expects `values()["x"]` and `(values())["x"]` to return the indexed element. Instead the VM returns the whole array, so output is `"Array"` rather than `"hellohello"`. This is the exact gap documented in `TODO.md` (“`func()['key']` / `(func())['key']` — subscripting a function-call result directly returns the whole array instead of the element”), but the test was added without a corresponding fix.
- **Impact:** Every full test run fails. The failure masks the otherwise-passing integration suite and violates the `SPEC.md` requirement that `cargo test --workspace` must succeed.
- **Recommendation:** Either (a) fix `FetchDim`/`primary.rs` to correctly dereference a function-call result before indexing, or (b) mark the test `#[ignore = "tracked bug: func()['key'] indexing"]` until it is fixed. The current state of leaving a failing regression test in tree is worse than either option.
- **Suggested command:** `cargo test -p phprs --lib engine::vm::tests::test_compile_and_execute_function_result_array_access -- --nocapture`

#### 2. `src/engine/vm/handlers.rs` is unused dead code
- **Location:** `src/engine/vm/handlers.rs` (1,390 lines)
- **Severity:** Critical
- **Category:** Maintainability / Leanness
- **Description:** The module is declared as `mod handlers;` in `src/engine/vm/mod.rs` but no code path imports from it. The active dispatch table is built from `src/engine/vm/dispatch_handlers.rs` (2,430 lines). The old file contains a near-duplicate set of opcode handlers, many of which are stubbed or marked `#[allow(dead_code)]`.
- **Impact:** It bloats compile times, confuses navigation, and creates a risk that future edits are applied to the wrong copy. It is the source of the stale “exception handlers are dead code” note in `TODO.md`.
- **Recommendation:** Delete `src/engine/vm/handlers.rs` and remove `mod handlers;` from `src/engine/vm/mod.rs`. If any logic in the old file is still valuable, port it to `dispatch_handlers.rs` first.
- **Suggested command:** `git rm src/engine/vm/handlers.rs`

#### 3. `cargo clippy --workspace --all-targets` does not pass
- **Location:** Multiple source/test files
- **Severity:** Critical
- **Category:** Tooling / Quality bar
- **Description:** Clippy reports 12 errors and ~210 warnings. The errors are:
  - 11 × `approx_constant` in tests that use the literal `3.14` instead of `std::f64::consts::PI`.
  - 1 × `absurd_extreme_comparisons` in `src/php/hash.rs:509` (`if length <= 0` where `length` is `usize`).
- **Impact:** A project that cites clippy as a development tool cannot merge code that fails it. These are trivial fixes, but their presence shows the quality gate is not enforced.
- **Recommendation:** Fix the `3.14` literals in tests, change `length <= 0` to `length == 0`, then run `cargo clippy --workspace --all-targets -- -D warnings` until clean. Consider adding a CI job that fails on clippy warnings.

#### 4. `cargo fmt -- --check` reports formatting drift
- **Location:** `bin/phprs/src/main.rs`, `bin/phprs/src/pkg/commands/init.rs`, `bin/phprs/src/pkg/commands/install.rs`
- **Severity:** Critical
- **Category:** Tooling / Consistency
- **Description:** Several CLI files do not match `rustfmt` style. The diff includes import ordering, multi-line method chains, and match arm formatting.
- **Impact:** Formatting drift makes reviews noisy and contradicts the README claim that “the workspace runs clean (no warnings) on `cargo test --workspace` and `cargo build --workspace`” (format is part of the implied quality bar).
- **Recommendation:** Run `cargo fmt` and commit the result. Add a CI formatting check.

---

### High

#### 5. Documentation drift: exception handling
- **Location:** `TODO.md:167-168`
- **Severity:** High
- **Category:** Documentation accuracy
- **Description:** `TODO.md` still states: “Exceptions are not wired into the VM dispatch. `throw`, `try`/`catch`/`finally` opcodes … are **no-ops** in the real dispatch table.” The latest commit (`5ede6a3`) is titled “Implement try-catch exception handling in the PHP interpreter,” and the dispatch table in `src/engine/vm/execute.rs` wires `TryCatchBegin`, `TryCatchEnd`, `CatchBegin`, `CatchEnd`, `FinallyBegin`, `FinallyEnd`, and `Throw` to real handlers in `dispatch_handlers.rs`.
- **Impact:** Contributors will make incorrect assumptions about what works. `README.md` and `SPEC.md` list try/catch/finally as supported, while `TODO.md` claims the opposite.
- **Recommendation:** Update `TODO.md` to move exception handling to **Completed**, remove the stale warning, and note the remaining limitation (cross-function propagation is not yet supported). `exception_dispatch.rs` already documents this limitation accurately.

#### 6. Documentation drift: opcode count inconsistency
- **Location:** `ARCHITECTURE.md:61` (67 opcodes) vs. `README.md:498` / `TODO.md:37` (73 opcodes)
- **Severity:** High
- **Category:** Documentation accuracy
- **Description:** The architecture doc says 67 opcodes; the README and TODO say 73. The enum in `src/engine/vm/opcodes.rs` defines 73 variants (0–72).
- **Impact:** A trivial but visible inconsistency that undermines confidence in the rest of the docs.
- **Recommendation:** Update `ARCHITECTURE.md` to 73 opcodes.

#### 7. Documentation drift: README claims clean workspace tests
- **Location:** `README.md:474`
- **Severity:** High
- **Category:** Documentation accuracy
- **Description:** The README says: “The workspace runs **clean** (no warnings) on `cargo test --workspace` and `cargo build --workspace`.” This is currently false because of the failing test, clippy errors, and formatting drift.
- **Impact:** Misleading new contributors and users.
- **Recommendation:** Restore the green state first, then keep the claim. Until then, rephrase to “`cargo build --workspace` passes; `cargo test` has one tracked regression; clippy/fmt drift is being addressed.”

#### 8. Inconsistent import path: `crate::vm` vs. `crate::engine::vm`
- **Location:** `src/engine/jit.rs`, `src/engine/function_optimizer.rs`, `src/engine/opcode_cache.rs`, `src/engine/benchmark.rs`, `src/engine/array_ops.rs`
- **Severity:** High
- **Category:** Maintainability / Consistency
- **Description:** These files import via `crate::vm::*`. The root `lib.rs` makes this work with `pub use engine::vm;`, but the rest of the crate (and new contributors) will naturally expect `crate::engine::vm`. Having two valid paths to the same module is confusing.
- **Impact:** Increases cognitive load and makes refactor searches harder.
- **Recommendation:** Standardize on `crate::engine::vm` everywhere and remove the `pub use engine::vm;` re-export. If external consumers rely on `phprs::vm`, keep the re-export but document it; otherwise drop it.

#### 9. `unsafe impl Send` / `unsafe impl Sync` for `PhpValue` and `PhpObject`
- **Location:** `src/engine/types.rs:181-182`, `src/engine/types.rs:432-433`
- **Severity:** High
- **Category:** Soundness / Concurrency
- **Description:** The comments explicitly state that the traits are implemented manually and “actual thread safety must be ensured by the caller.” These types contain raw pointers (`*mut` via `PhpString`, `PhpArray`, `PhpObject`), reference-counted cells, and mutex-free GC state.
- **Impact:** If `PhpValue` is ever shared across threads without external synchronization, the program has undefined behavior. This contradicts the marketing claim of “fearless concurrency” for the host code.
- **Recommendation:** Either prove the types are genuinely `Send`/`Sync` and document the invariants, or remove the implementations and force callers to use `Arc<Mutex<…>>` or channel-based designs. The current “caller must ensure” handoff is not sufficient for a soundness claim.

---

### Medium

#### 10. Uncommitted work in progress on the failing test and parser
- **Location:** `src/engine/vm/tests.rs` and `src/engine/compile/expression/primary.rs`
- **Severity:** Medium
- **Category:** Repository hygiene
- **Description:** `git status` shows two modified files with no commit. The test file adds the failing `function_result_array_access` test; the parser file has a 6-line change attempting to fix it.
- **Impact:** It is unclear whether the fix is expected to land with the test or whether this is accidental WIP on `main`.
- **Recommendation:** Finish the fix in a branch, ensure tests pass, and commit. Do not leave partially-fixed bugs on the default branch.

#### 11. `random_int`/`random_bytes` has subtle correctness issues
- **Location:** `src/php/hash.rs:502-547`
- **Severity:** Medium
- **Category:** Correctness / Security
- **Description:**
  - `length <= 0` is a clippy error and is logically redundant for `usize`.
  - `i64::from_ne_bytes(bytes).abs()` can panic in debug on `i64::MIN` and does not improve uniformity.
  - Modulo reduction `random_val as u64 % range` introduces measurable bias for non-power-of-two ranges.
- **Impact:** A biased or panicking random-int implementation is a problem for a function used for tokens and security-sensitive values.
- **Recommendation:** Use `rand::Rng::gen_range` or the `getrandom` crate with rejection sampling. At minimum, remove the `.abs()` and handle `i64::MIN`; better, generate a `u64` directly and reject values above `u64::MAX - (u64::MAX % range)`.

#### 12. Approximate `PI` literals in math tests
- **Location:** `src/php/math.rs`, `src/engine/types/tests.rs`, `src/engine/vm/builtin_capability_tests.rs`
- **Severity:** Medium
- **Category:** Test quality
- **Description:** Literal `3.14` and `3.14159` trigger `clippy::approx_constant`. They also make the tests slightly less precise than intended.
- **Impact:** Blocks clippy and gives the impression that tests were written without attention to floating-point constants.
- **Recommendation:** Replace with `std::f64::consts::PI` and format precision as needed.

#### 13. `file_get_contents` HTTP support makes external requests
- **Location:** `src/php/http_stream.rs`
- **Severity:** Medium
- **Category:** Security / Sandboxing
- **Description:** `file_get_contents('http://...')` and `file_get_contents('https://...')` are supported. There is no evidence of allowlists, timeouts, request size limits, or sandboxing in the host.
- **Impact:** Running untrusted PHP code could lead to SSRF, unexpected egress traffic, or resource exhaustion.
- **Recommendation:** Document the behavior and add runtime limits: request timeout, max response size, and optionally an allowlist of URL schemes/hosts. Consider a `--no-network` CLI flag.

#### 14. `file_put_contents` may not truncate existing files
- **Location:** `src/php/filesystem.rs:164`
- **Severity:** Medium
- **Category:** Correctness
- **Description:** Clippy warns that the file is opened with `.create(true)` but without `.truncate(true)` or `.append(true)`. The intent is unclear from the code.
- **Impact:** `file_put_contents` may overwrite only the prefix of an existing file, leaving stale trailing bytes — a PHP semantic mismatch.
- **Recommendation:** Add `.truncate(true)` if mimicking PHP `file_put_contents`, or `.append(true)` if append mode is intended. Add a regression test.

#### 15. Large number of clippy style warnings
- **Location:** Across the workspace (collapsible `if`, needless `?`, manual strip, `get(0)` instead of `first`, redundant closures, etc.)
- **Severity:** Medium
- **Category:** Code style / Maintainability
- **Description:** ~210 warnings, many duplicated across test modules. While not errors, they indicate the code was not run through clippy before commit.
- **Impact:** Noise hides real issues; reviews are slower.
- **Recommendation:** After fixing the 12 errors, run clippy and address warnings category-by-category (or suppress intentionally unhelpful lints in `Cargo.toml` / `clippy.toml`).

#### 16. `TODO.md` still lists “in progress” items that appear completed
- **Location:** `TODO.md` Planned/Standard Library section
- **Severity:** Medium
- **Category:** Documentation accuracy
- **Description:** Many standard-library items are checked `[x]` under “Planned” rather than moved to “Completed.” The checkboxes are also used under both sections, which makes progress hard to read.
- **Impact:** Makes backlog triage difficult.
- **Recommendation:** Reorganize `TODO.md` so completed work lives under **Completed** and only unfinished work remains under **Planned**. Align with `AGENTS.md` step 1.

---

### Low

#### 17. `.DS_Store` file present in working tree
- **Location:** `/Users/yingkitw/Desktop/myproject/phprs/.DS_Store`
- **Severity:** Low
- **Category:** Repository hygiene
- **Description:** macOS metadata file exists at repo root. It is already covered by `.gitignore`, so it is not tracked, but it is visible in the working tree.
- **Impact:** Minor clutter.
- **Recommendation:** `rm .DS_Store && git status`.

#### 18. README feature table shows WordPress as “✅” in one place and “🚧” in another
- **Location:** `README.md:57` vs. `README.md:297-301`
- **Severity:** Low
- **Category:** Documentation consistency
- **Description:** The feature grid marks WordPress as under construction, while the later section says it is “partial / `examples/` focus.” These are not contradictory but inconsistent in tone.
- **Impact:** Minor confusion.
- **Recommendation:** Use one status symbol consistently.

#### 19. Version badge on CLI says `0.1.0`, library is `0.1.14`
- **Location:** `bin/phprs/src/main.rs:16`
- **Severity:** Low
- **Category:** Consistency
- **Description:** `#[command(version = "0.1.0")]` while `Cargo.toml` has `version = "0.1.14"`.
- **Impact:** `phprs --version` will report the wrong version.
- **Recommendation:** Derive the version from `env!("CARGO_PKG_VERSION")` or update the literal to `0.1.14`.

---

## Positive Findings

- **Broad test coverage:** 485+ tests at audit date (510+ as of 2026-08-24), including 15 integration tests for root `examples/*.php` and framework stubs. The integration suite (`tests/examples_runtime.rs`) is a strong pattern and should be maintained.
- **Honest performance claims:** `PERFORMANCE.md` and the README avoid fabricated speedup numbers and clearly state that PHP comparisons require reproducible benchmarks.
- **Documentation-first culture:** `SPEC.md`, `ARCHITECTURE.md`, `TODO.md`, and `AGENTS.md` exist and are detailed. With the drift items fixed, they form a solid foundation.
- **Incremental compatibility strategy:** The project correctly scopes framework support as demos and warns against treating them as production parity.
- **String interning:** `src/engine/string_intern.rs` is a clean, tested, and well-documented utility.

---

## Recommendations by Priority

### Immediate (this session)
1. Fix or ignore the `function_result_array_access` failing test.
2. Run `cargo fmt` and commit.
3. Fix the 12 clippy errors (replace `3.14` literals with `PI`, fix `length <= 0`).
4. Delete `src/engine/vm/handlers.rs` (dead duplicate code).
5. Update `TODO.md` exception note and `ARCHITECTURE.md` opcode count.

### Short-term (next sprint)
6. Add a CI workflow that runs `cargo fmt -- --check`, `cargo clippy --workspace --all-targets -- -D warnings`, and `cargo test --workspace --no-fail-fast`.
7. Standardize imports on `crate::engine::vm` and remove the `vm` re-export.
8. Review `unsafe impl Send/Sync` for `PhpValue` / `PhpObject` and either justify or remove them.
9. Fix `random_int` bias and potential `abs()` overflow.

### Medium-term
10. Resolve the remaining clippy warnings systematically.
11. Add SSRF/network limits to `file_get_contents` HTTP support.
12. Reorganize `TODO.md` so completed items are clearly separated from backlog.

---

## Verification Commands

```bash
# Build
cargo build --workspace

# Test (will fail until the array-access test is addressed)
cargo test --workspace --no-fail-fast

# Lint (will fail until clippy errors are fixed)
cargo clippy --workspace --all-targets -- -D warnings

# Format check
cargo fmt -- --check

# Inspect the failing test specifically
cargo test -p phprs --lib engine::vm::tests::test_compile_and_execute_function_result_array_access -- --nocapture
```

---

## Audit addendum — 2026-09-13

**Scope:** Post-2026-07-25 WIP work (cross-function exception propagation, complex string interpolation, `__unset` magic method, final class constants). The earlier audit's findings remain valid for that snapshot; this entry records what was incomplete or broken in the WIP branch and what was fixed vs. rolled back.

**Commit:** pending (working tree).

### Issues found in the WIP and their disposition

| # | WIP issue | Severity | Disposition |
|---|-----------|----------|-------------|
| A1 | `tests/exception_propagation.rs` (13 cases for cross-frame throw/catch) failed end-to-end because of three latent bugs: (i) `execute_new_obj` tried to read constructor args from `call_args` before `SendVal` pushed them; (ii) `execute_do_method_call` drained `call_args` in the `__call` lookup path even when no `__call` existed, so the Throwable constructor never saw its args; (iii) `try_stack` was a flat `Vec<usize>`, so an outer try entry could resolve to an inner op_array's `TryCatchBegin` opcode and incorrectly match its own catch. | Critical | **Fixed**: built-in Throwable constructor now stores message/code in `execute_do_method_call` (the proper call site), `__call` lookup drains lazily, and `try_stack` is now `Vec<(usize, Option<String>)>` so `dispatch_exception` skips entries whose op_array filename does not match the current frame. Added `propagate_after_call` and wired the call sites. All 13 cases pass. |
| A2 | `execute_ex_returning` returned `PhpResult::Failure` when `pending_exception` was set at `ExecResult::Return`, bypassing `propagate_after_call`. Symptom: cross-frame tests returned Failure even when an outer `try` should have caught. | Critical | **Fixed**: removed the early Failure on pending exception in the Return arm; restored the `pending_exception` check at the **end** of the loop so an uncaught exception still surfaces as `PhpResult::Failure` at the top level. |
| A3 | `compile_unset_stmt` (`src/engine/compile/statement/mod.rs`) initially handled only `unset($obj->prop)` and `unset($var)`, rejecting `unset($var[$key])` with `"Unsupported unset() argument form"` — broke the WordPress example (`examples/wordpress/wp-includes/plugin.php` uses `unset($wp_filter[$hook_name][$priority][$key])`). | High | **Fixed**: `unset($var[$key])` now emits `UnsetDim` (dispatch arm removes the element via `hash_del`); chained subscripts emit FetchDim → UnsetDim → reverse-order AssignDim write-back. A follow-up bug where the intermediate write-back used the **parent's** key (silently discarding the removal for 3+ levels) was caught by functional testing and fixed to use the current level's key. `execute_unset_obj_prop` invokes `__unset` when defined. |
| A4 | `MEMORY.md` and `TODO.md` had been updated ahead of features landing — claimed cross-function propagation was already complete and `__unset` was implemented. | Medium | **Fixed**: updated both to match reality (cross-function propagation now actually implemented; `__unset` is also working for `$obj->prop`). |
| A5 | `tests/string_interpolation.rs` (16 cases for `"$arr[key]"` / `"{$expr}"`) — verified against the WIP `compile_interpolated_string` rewrite. | — | **No issue found**: all 16 pass. |
| A6 | `tests/php8x_features.rs` added 5 final-class-constant cases + 3 `__unset` cases. | Medium | **No issue found**: all 8 pass. |
| A7 | Clippy warnings — 23 `manual_strip_prefix`, 5 `cloned_ref_to_slice_refs`, 2 `no_effect_replace` (genuine no-op `replace('/', "/")` in `bin/phprs/src/pkg/commands/install.rs`), 1 `unsafe_fn_missing_safety_doc`. | Medium | **Fixed**: 18 manual-strip and 4 clone-into-slice occurrences converted to `strip_prefix` / `std::slice::from_ref`; the two `no_effect_replace` calls removed (they were dead `package.name.replace('/', "/")`); remaining warnings are stylistic (`explicit_counter_loop`, `type_complexity`, `collapsible_match_if`, `unnecessary_cast`, etc.) that don't affect correctness. |

### Verification (post-fix)

| Check | Result |
|-------|--------|
| `cargo build --workspace` | ✅ Clean |
| `cargo test --workspace` | ✅ 563 passed, 0 failed, 1 `#[ignore]` (network-dependent packagist metadata test) |
| `cargo fmt -- --check` | ✅ Clean |
| `cargo clippy --workspace --all-targets` | ✅ No errors; ~18 style warnings (down from ~50) |

### Documentation drift found

- `ARCHITECTURE.md` listed 74 opcodes; the enum has 75 (added `UnsetObjProp`). **Fixed**.
- `README.md`/WIP-internal notes referenced "exception dispatch with cross-function propagation" as if it were already shipped; now matches the test results.
- `TODO.md` "Brainstormed" section had PHP 8.x items listed as completed but no tests existed for them; tests are now in `tests/php8x_features.rs` (final-class-constant cases) or `tests/exception_propagation.rs` (cross-function cases).

### Carry-forward (medium-term)

- The `unset()` builtin is still a no-op stub, so `unset($var)` on plain variables does not actually null them. Implementing it (or wiring `UnsetDim` for array elements) is independent of the cross-frame `throw`/`catch` work this audit covered.
- The `__serialize` / `__unserialize` magic methods are still pending (not started in this audit pass).
- Clippy cleanup continues to be a low-priority, mechanical task.

---

## Audit addendum — 2026-09-15

**Scope:** Post-2026-09-13 WIP (Fibers, DST-aware timezone offsets, additional SPL classes, `__serialize`/`__unserialize`, `finally` blocks during unwinding, `ArrayIterator`).

### Carry-forward items now resolved

| Item | Status |
|------|--------|
| `__serialize` / `__unserialize` magic methods | **Implemented** via `invoke_magic_method`/`invoke_magic_method_with_this` helpers in `callable.rs` |
| `finally` blocks during exception unwinding | **Implemented** — `finally` runs on normal completion, after catch, and during unwinding; pending exceptions re-dispatched after `FinallyEnd` |
| `ArrayIterator` SPL class | **Implemented** — construction, iterator methods, `count`, ArrayAccess |
| Fibers (PHP 8.1) | **Implemented** — `Fiber` built-in class with `start`/`suspend`/`resume`/`getReturn`/state queries via `execute_ex_resume` |
| DST-aware timezone offsets | **Implemented** — `timezone_offset_at(name, timestamp)` for US/EU/Australia zones |
| Additional SPL classes | **Implemented** — `SplStack`, `SplQueue`, `SplHeap`/`SplMaxHeap`/`SplMinHeap`, `SplPriorityQueue`, `DirectoryIterator`, `SplFileInfo`, `SplFileObject`, SPL exception hierarchy |

### Current verification

| Check | Result |
|-------|--------|
| `cargo test --workspace` | ✅ 610 passed, 0 failed, 1 `#[ignore]` |
| `cargo clippy --lib` | ✅ No errors; 0 warnings |
| Opcode count | 77 |
| Built-in function count | 210+ |
| Test count | 610+ |

## Audit addendum — 2026-09-16

### No-op opcodes wired up
All eight previously no-op opcodes now have dispatch handlers:
- `AssignObj`, `TypeCheck`, `IsSet`, `Empty`, `Count`, `Keys`, `Values`, `ArrayDiff`
- The dispatch-table coverage test no longer exempts any opcode.

### Generators implemented
- New `Yield` opcode (76) suspends generator execution.
- `Generator` built-in class with `rewind`, `valid`, `current`, `key`, `next`, `send`, `getReturn`.
- Generator functions return a `Generator` object instead of executing the body.
- Reuses the `FiberFrame` infrastructure for saving/restoring VM state.
- `foreach` over generators is not yet supported (requires VM re-entry from `FeFetch`); use `while ($g->valid()) { ... $g->next(); }`.
- 4 new tests in `tests/php8x_features.rs`.

## Audit addendum — 2026-09-17

### High-value stdlib functions
- **ctype functions**: `ctype_alnum`, `ctype_alpha`, `ctype_digit`, `ctype_lower`, `ctype_upper`, `ctype_space`, `ctype_xdigit`, `ctype_punct`, `ctype_print`, `ctype_graph`, `ctype_cntrl` — all implemented as pure-Rust builtins.
- **filter functions**: `filter_var` with `FILTER_VALIDATE_INT/FLOAT/BOOL/URL/EMAIL/IP/REGEXP` and `FILTER_SANITIZE_STRING/NUMBER_INT/NUMBER_FLOAT/ENCODED` — implemented with a helper function in `builtins.rs`.
- **Additional string/array functions**: `array_key_first`, `array_key_last`, `array_is_list`, `str_word_count`, `strcoll`, `quoted_printable_decode`, `levenshtein`, `similar_text`.

### cURL functions
- `curl_init`, `curl_setopt`, `curl_setopt_array`, `curl_exec`, `curl_getinfo`, `curl_close`, `curl_version`, `curl_strerror` — compatibility surface in `src/php/curl.rs`.
- cURL handles represented as PHP objects with `__url` and `__options` properties.

### OpenSSL functions
- `openssl_digest`, `openssl_get_md_methods`, `openssl_cipher_iv_length`, `openssl_error_string`, `openssl_random_pseudo_bytes`, `openssl_encrypt`, `openssl_decrypt` — in `src/php/openssl.rs`.
- Uses `sha2` for digests and `getrandom` for random bytes.

### SimpleXML support
- `src/php/xml.rs` — lightweight recursive-descent XML parser (no external dependency).
- `simplexml_load_string`, `simplexml_load_file` builtins.
- `SimpleXMLElement` class with `__name`, `__text`, `@attr` properties and `asXML`, `getName`, `__toString`, `count` methods.
- Attribute access via `$xml["attr"]` handled in `execute_fetch_dim`.
- JIT `try_inline_operation` for `Concat` fixed to return `None` for objects so `call_magic_tostring` is invoked.

### SQLite PDO driver
- `src/php/sqlite.rs` — real SQLite via `rusqlite` (bundled feature).
- Global connection registry with atomic ID counter (avoids race conditions in parallel tests).
- PDO class dispatch: `__construct`, `query`, `exec`, `prepare`, `lastInsertId`, `beginTransaction`, `commit`, `rollBack`, `errorCode`, `errorInfo`.
- PDOStatement dispatch: `execute` (with bound params), `fetch`, `fetchAll`, `rowCount`, `columnCount`, `bindParam`/`bindValue`.

### Updated metrics
| Metric | Value |
|--------|-------|
| `cargo test --workspace` | ✅ 628 passed, 0 failed, 1 `#[ignore]` (see the 2026-10-31 addendum for the current count) |
| `cargo clippy --workspace --all-targets` | ✅ 0 warnings |
| Opcode count | 77 |
| Built-in function count | 279+ |
| Test count | 628+ (see the 2026-10-31 addendum for the current count) |
| New dependencies | `rusqlite` (bundled) |

---

## Addendum: Documentation Audit (2026-10-31)

**Scope:** All 20 markdown files in the repository (`README.md`, `SPEC.md`, `ARCHITECTURE.md`, `TODO.md`, `PERFORMANCE.md`, `QUICKSTART.md`, `MEMORY.md`, `AGENTS.md`, `tests/README.md`, `examples/*.md`).
**Method:** Every countable/verifiable claim was re-measured against the source, and runtime-behaviour claims were executed through `phprs run`. No source behaviour was changed except the CLI version field (finding #19), which is noted below.
**Baseline:** `cargo test --workspace` → **688 passed, 0 failed, 1 ignored**; `cargo clippy --workspace` → 0 warnings.

### Metrics corrected

| Metric | Previously stated | Actual |
|--------|-------------------|--------|
| Workspace tests | 628+ / 610+ / 680+ (684) | **688** passing, 1 ignored |
| Library unit tests | 380 | **393** |
| `src/php/` runtime modules | 21 | **25** |
| Root `examples/*.php` | 24 | **26** |
| Opcodes | 76 / 77 | **77** (76 wired — `AssignOp` is a reserved, never-emitted slot) |
| Built-in functions | 195+ / 210+ | **279** (allowlist in `builtins.rs`) |

### False claims corrected

| Claim | Reality |
|-------|---------|
| "All 77 opcodes now have dispatch handlers" | `AssignOp` (28) has no handler and is never emitted |
| "PDO is a stub / no real database drivers" | SQLite is a **real** driver (`src/php/sqlite.rs`, bundled `rusqlite`); MySQL/PostgreSQL DSNs parse-only |
| "FTP stream wrapper (stub)" | No FTP code exists anywhere in the tree |
| "Custom stream contexts (basic)" | `stream_context_create()` does not exist |
| `set_error_handler` / `set_exception_handler` / `register_shutdown_function` | Callbacks are **recorded but never invoked** |
| "`finally` blocks only run on the normal path" (MEMORY.md) | `finally` runs during unwinding too (`tests/exception_propagation.rs`, 18 cases) |
| "`var_dump(1 < 2)` is a compile error" (MEMORY.md) | Fixed — call args parse through ternary (`tests/call_arg_expressions.rs`) |
| "New in initializers (PHP 8.1)" | Constructor is **not invoked** in property/param defaults |
| `phprs pkg require <pkg>` | Subcommand does not exist (`init`/`install`/`update`/`build`/`run`/`publish`) |
| "`phprs serve` runs PHP pages locally" | It is a JSON playground/API; `.php` files are **not** served from disk |
| "`file_put_contents`, `basename`" | **Undefined functions** at runtime (helpers exist but are only bound to `SplFileObject::fwrite` / `SplFileInfo::getFilename`) |
| "`str_pad`" | Registered but **not implemented** (returns `null`) |
| "HTTP streams: timeout protection, size limits on responses" | `src/php/http_stream.rs` has **no** timeout, URL allowlist, or size cap |
| "`bindParam`/`bindValue`" | **No-ops** — named parameters return zero rows; use positional `execute([...])` |
| "Attributes (PHP 8.0)" | Parse-and-discard — no storage or reflection |
| "Readonly properties" | Parsed but **not enforced** at runtime |
| "CodeIgniter routing / controllers", "Drupal DrupalKernel / module system" | All **implemented** in `examples/` — checkboxes were stale |

### Partial-feature claims now qualified in place

`filter_var` needs integer filter ids (the `FILTER_*` constants are undefined); `array_walk` cannot mutate by reference; `match` rejects comma-separated conditions; enums are class constants (no `->name`/`->value`); `class C implements I {}` fails to compile; `foreach` over a `PDOStatement` yields nothing; `ob_start` callbacks only resolve builtins; `spl_autoload_register` never fires; the JIT, function optimizer and opcode cache are **not wired** into the compile or VM path; `string_intern.rs` is unreferenced by the engine.

### Code change made during this audit

- `bin/phprs/Cargo.toml`: `version = "0.1.0"` → `"0.1.19"`, so `phprs --version` no longer reports a stale version (AUDIT finding #19).

### Still-open findings from the 2026-07-25 audit

| # | Finding | Status |
|---|---------|--------|
| 4 | `cargo fmt -- --check` drift | **Still open** — ~350 hunks across ~24 files, including committed ones |
| 9 | `unsafe impl Send/Sync` at `types.rs:181-182`, `432-433` | **Still open** |
| 11 | `random_int` bias via `i64::from_ne_bytes(...).abs() % range` | **Still open** (`hash.rs:~526`) |
| 13 | `file_get_contents` HTTP: no allowlist/timeout/size limit | **Still open** (`src/php/http_stream.rs`) |
| 18 | README WordPress status wording | **Partially open** — status symbol is now consistent; the demo/partial framing remains |
| 19 | CLI version | **Fixed** in this addendum |

---

## Addendum: Full Codebase Audit (2026-12-09)

**Scope:** Whole workspace after the 2026-12-09 loop iterations (instanceof, class-method return types, static/obj-prop compound-assign fixes, `parent::`/`self::` scope resolution, closure-in-method fix, constructor promotion, zip 9 bump, dual install path).
**Baseline:** `cargo build --workspace` ✅ (2 warnings); `cargo test --workspace` ✅ **760 passed, 0 failed, 1 ignored** (28 suites); `cargo clippy --workspace --all-targets` ✅ **1 warning** (pre-existing `bind_call_args` too-many-arguments, `dispatch_handlers.rs:5598`); `cargo fmt -- --check` ❌ drift (still open, e.g. `src/engine/array_ops.rs:168`).
**Toolchain:** rustc 1.96.1; root deps on zip 9.9.0 (member `phprs-cli` still on zip 0.6.x).

### Findings

| # | Finding | Severity | Evidence / Location |
|---|---------|----------|---------------------|
| 1 | **README metric drift**: badge + two claims say "706 workspace tests" — actual **760**; feature list says "77 opcodes" — actual **78** (77 wired + reserved `AssignOp`; `InstanceOf` added 2026-12-09) | High | `README.md:10,39,58,68` |
| 2 | **Dead dependencies**: `anyrepair` and `pulldown-cmark` declared in root `Cargo.toml`, **zero uses** in `src/` and `bin/phprs/src/` (verified by `use X::` / `X::` grep) | High | root `Cargo.toml` |
| 3 | **`dispatch_handlers.rs` = 6,106 lines with zero inline tests** — 2.5× growth since the 2026-07-25 audit (2,430 lines); the VM's core dispatch has no in-file unit surface (coverage is indirect via integration tests). Highest-CRAP concentration in the tree | High | `src/engine/vm/dispatch_handlers.rs` |
| 4 | **Bin filename collision**: root `[[bin]] phprs` (added for `cargo install --path .`) and the `phprs-cli` member bin share the output filename — cargo warns "may become a hard error in the future" (issue 6313). Both build targets duplicate the same sources | High | `Cargo.toml` `[[bin]]` + `bin/phprs/Cargo.toml` `[[bin]]` |
| 5 | **Carry-forwards still open** (verified today): `unsafe impl Send/Sync` for `PhpValue`/`PhpObject` (`types.rs:181-182,432-433`); `random_int` bias via `i64::from_ne_bytes(...).abs()` (`hash.rs:543`); `http_stream.rs` has no timeout/allowlist/size cap; `cargo fmt` drift; `set_error_handler`/`set_exception_handler`/`register_shutdown_function` callbacks recorded but **never invoked**; `spl_autoload_register` never fired by class resolution; `string_intern.rs` unreferenced by the engine; JIT / function optimizer / opcode cache not wired into compile or VM path | Medium | as listed |
| 6 | **Registered-but-hollow builtins**: `str_pad`, `str_shuffle` are in the builtin allowlist but have no dispatch implementation (return null); `file_put_contents` / `basename` helpers exist in `filesystem.rs` but are still not exposed as global builtins | Medium | `builtins.rs:354-355`, TODO item 6 |
| 7 | **Silent-failure pattern in static dispatch**: `DoStaticCall` / `FetchStaticProp` return an empty result for unknown classes instead of erroring (observed: `self::`/`parent::` silently returned empty before the 2026-12-09 fix; PHP raises a fatal). The generic "read as statement" else-branch in `compile_string_stmt` still silently swallows unmatched statement forms | Medium | `dispatch_handlers.rs:~5175`, `statement/mod.rs:~757` |
| 8 | **`(new X())->method()` still broken** — a method call on a parenthesized `new` resolves as a function call ("Call to undefined function"); re-confirmed 2026-12-09 | Medium | TODO competitive-intelligence list |
| 9 | **Dual zip major versions in one workspace**: root on zip 9.9.0, member on 0.6.x — compiles fine (the single usage `ZipArchive::new`+`extract` is API-stable) but doubles the dep graph for one call site | Low | lockfile |
| 10 | Thin-use deps (1-2 call sites each): `thiserror`, `toml`, `semver`, `tar`, `dirs`, `unicode-segmentation` — acceptable, listed for footprint awareness | Low | root `Cargo.toml` |

### Fixed during the 2026-12-09 loop iterations (pre-audit)

- `instanceof` operator (new `InstanceOf` opcode 77; `is_a` now matches interface display names)
- Class-method return types verified + `parent` added to `is_type_hint`; stale TODO/MEMORY claims corrected
- Statement-level `ClassName::$prop op= x` / `++` / `$obj->prop++` silent no-ops → real compile arms
- `self::`/`parent::` compile-time resolution + closures-in-methods reachable again (function-table merge)
- Constructor property promotion + PHP 8.0 trailing commas in parameter lists
- Dual install path (`cargo install --path .` and `--path bin/phprs`) — the cause of finding #4

### Doc changes made during this audit

- `README.md`: test badge and claims 706 → **760**; opcode count 77 → **78** (77 wired).

### Recommendations by priority

1. **Consolidate the CLI targets** (finding #4): keep the root `[[bin]]` and drop the `phprs-cli` member (or vice versa) before cargo makes the collision a hard error.
2. **Drop or use the dead deps** (finding #2): remove `anyrepair` and `pulldown-cmark` from root `Cargo.toml`.
3. **Run `cargo fmt`** and commit (carry-forward, still ~open).
4. **Split `dispatch_handlers.rs`** by domain (property ops, call ops, exception ops, array ops) and add inline unit tests for the pure helpers — the file is the change-risk center of the engine.
5. Wire or remove the unwired scaffolding (JIT, function optimizer, opcode cache, string interner) — each is advertised in `ARCHITECTURE.md` but unreachable.
6. Invoke or stop recording the error/exception/shutdown handler callbacks; fire registered autoloaders on class-miss.
7. Expose `file_put_contents`/`basename`; implement or de-register `str_pad`/`str_shuffle`.
8. Add timeout + size cap to `file_get_contents` HTTP; fix `random_int` bias; revisit `unsafe impl Send/Sync` with documented invariants.

### Positive findings

- Test suite grew 688 → 760 since the 2026-10-31 audit with zero failures; every new feature landed with a dedicated test file + runnable example.
- Clippy is down to **1 warning** (from ~210 at the 2026-07-25 audit).
- TODO.md's ⚠️ honesty markers (scaffolding-only JIT, parse-only attributes, no-op handlers) are accurate as of this audit.
- MEMORY.md is current and was consulted/updated in every loop iteration this week.

### Fixes applied after this audit (same day, 2026-12-09)

| Finding | Disposition |
|---------|-------------|
| #2 dead deps (`anyrepair`, `pulldown-cmark`) | **Fixed** — removed from root `Cargo.toml` |
| #4 bin filename collision | **Fixed** — `bin/phprs` excluded from the workspace and made its own `[workspace]` root; the CLI compiles once via the root `[[bin]]`. Both install paths verified (`cargo install --path .` → 0.2.1; `cargo install --path bin/phprs` → standalone build OK). Build now at **0 warnings** |
| #9 dual zip majors | **Fixed** — `bin/phprs` bumped to `zip = "9"` |
| `cargo fmt` drift (carry-forward) | **Fixed** — `cargo fmt` applied; `cargo fmt -- --check` clean; full suite re-verified (760 passed) |
| new `redundant_closure` surfaced by fmt | **Fixed** (`dispatch_handlers.rs:143`) |

Post-fix verification: `cargo build --workspace` 0 warnings; `cargo test --workspace` 760 passed / 1 ignored / 0 failed (27 suites); `cargo clippy --workspace --all-targets` 1 pre-existing warning (`bind_call_args`); `cargo fmt -- --check` clean. Findings #1 (README metrics) were corrected during the audit itself. Remaining open: #3 (dispatch_handlers split), #5 carry-forwards, #6 hollow builtins, #7 silent static dispatch, #8 `(new X())->method()`.

### Update — 2026-12-10: dispatch_handlers split + builtins modularization

Finding #3 (the 6,106-line `dispatch_handlers.rs`) has been substantially addressed
in a user-driven refactor completed this session:

- `dispatch_handlers.rs` is down to **~3,620 lines** (-41%).
- Built-in class method dispatch extracted to `src/engine/vm/class_methods/` —
  12 per-class modules behind a registry interface (`MethodCall` in, `None`/
  `Some(Ok(ExecResult))` out).
- `bind_call_args` extracted to `src/engine/vm/args.rs`.
- `builtins.rs` split into `builtins/` domain modules (arrays, strings, io,
  math, crypto, variables, integrations, wordpress) with `builtins/table.rs`
  as the canonical sorted, binary-searched registry.
- Behavior-preserving: full suite green at **818 passed / 0 failed** after the
  refactor; clippy clean except the pre-existing `bind_call_args` arity warning.

Remaining from finding #3: inline `#[cfg(test)]` coverage in the remaining
dispatch_handlers.rs code is still thin; the file is still the largest single
module but no longer critically so.

## 2026-12-10 — Dead opcode handlers discovered during coverage work

Coverage analysis of `dispatch_handlers/variables.rs` (persistently ~49% despite direct tests) revealed the cause: the `IsSet` (55) and `Empty` (56) opcodes exist in the enum and dispatch table but **the compiler never emits them** — `isset()`/`empty()` are implemented as builtins (`builtins/variables.rs`, Domain::Variables) reached through the function-call path. `execute_is_set`/`execute_empty` are dead-in-practice handlers. Same class as the previously documented no-op opcodes. Options (future): emit the opcodes as fast paths in the compiler, or remove handlers and document as no-op opcodes. Not churned now per mature-module policy.
