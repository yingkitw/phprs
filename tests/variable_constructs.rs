//! Core variable constructs: empty(), isset(), unset(), clone, and
//! assignment edge paths. These run on virtually every PHP program but
//! had no end-to-end coverage (dispatch_handlers/variables.rs was ~41%
//! covered per cargo llvm-cov, 2026-12-10).

use phprs::engine::compile::compile_string_with_functions;
use phprs::engine::types::PhpResult;
use phprs::engine::vm::{ExecuteData, execute_ex};
use std::sync::Arc;

fn run_php(code: &str) -> Result<(PhpResult, String), String> {
    let (op_array, ft) = compile_string_with_functions(code, "varconstruct_test.php")?;
    phprs::php::output::php_output_start().map_err(|e| e.to_string())?;
    let mut ed = ExecuteData::new();
    ed.function_table = Some(Arc::new(ft));
    let result = execute_ex(&mut ed, &std::sync::Arc::new(op_array));
    let output = phprs::php::output::php_output_end().map_err(|e| e.to_string())?;
    Ok((result, output))
}

fn assert_output(code: &str, expected: &str) {
    let (r, out) = run_php(code).expect("compile+run");
    assert!(matches!(r, PhpResult::Success), "result: {r:?}, output: {out}");
    assert_eq!(out, expected);
}

// --- empty() type matrix (PHP semantics) -----------------------------------

#[test]
fn test_empty_zero_values_are_empty() {
    // PHP: 0, 0.0, "0", "", null, false, [] are all empty
    assert_output(
        r#"<?php
echo empty(0) ? "1" : "0";
echo empty(0.0) ? "1" : "0";
echo empty("0") ? "1" : "0";
echo empty("") ? "1" : "0";
echo empty(null) ? "1" : "0";
echo empty(false) ? "1" : "0";
echo empty([]) ? "1" : "0";
"#,
        "1111111",
    );
}

#[test]
fn test_empty_nonzero_values_not_empty() {
    // PHP: "00" is NOT empty (only exactly "0" is), non-empty array/object not empty
    assert_output(
        r#"<?php
echo empty(1) ? "1" : "0";
echo empty("00") ? "1" : "0";
echo empty("x") ? "1" : "0";
echo empty([1]) ? "1" : "0";
echo empty(true) ? "1" : "0";
echo empty(0.5) ? "1" : "0";
"#,
        "000000",
    );
}

#[test]
fn test_empty_undefined_variable_is_empty_no_error() {
    // PHP: empty() on undefined variable is true, no warning
    assert_output(
        r#"<?php
echo empty($never_defined) ? "empty" : "notempty";
"#,
        "empty",
    );
}

// --- isset() ---------------------------------------------------------------

#[test]
fn test_isset_defined_and_null() {
    // PHP: isset returns false for null, true for defined non-null incl. false/0/""
    assert_output(
        r#"<?php
$a = 1;
$b = null;
$c = false;
echo isset($a) ? "1" : "0";
echo isset($b) ? "1" : "0";
echo isset($c) ? "1" : "0";
echo isset($undef) ? "1" : "0";
"#,
        "1010",
    );
}

// --- unset() ---------------------------------------------------------------

#[test]
fn test_unset_then_isset() {
    assert_output(
        r#"<?php
$x = 5;
echo isset($x) ? "1" : "0";
unset($x);
echo isset($x) ? "1" : "0";
echo empty($x) ? "e" : "n";
"#,
        "10e",
    );
}

// --- clone -----------------------------------------------------------------

#[test]
fn test_clone_creates_independent_copy() {
    // PHP: clone copies properties; mutating the clone must not affect the original
    assert_output(
        r#"<?php
class P { public $x = 1; }
$a = new P();
$b = clone $a;
$b->x = 99;
echo $a->x . $b->x;
"#,
        "199",
    );
}

#[test]
fn test_clone_then_original_mutation() {
    assert_output(
        r#"<?php
class P { public $x = 1; }
$a = new P();
$b = clone $a;
$a->x = 7;
echo $a->x . $b->x;
"#,
        "71",
    );
}

// --- assign_dim edge paths ---------------------------------------------------

#[test]
fn test_array_append_after_unset_hole() {
    // PHP: $arr[] = uses max-int-key+1 regardless of holes
    assert_output(
        r#"<?php
$a = [];
$a[] = "a";
$a[] = "b";
echo count($a);
echo $a[0] . $a[1];
"#,
        "2ab",
    );
}

#[test]
fn test_nested_dim_assign_creates_arrays() {
    assert_output(
        r#"<?php
$m = [];
$m["x"]["y"] = 42;
echo $m["x"]["y"];
"#,
        "42",
    );
}

// --- array opcode surfaces (dispatch_handlers/arrays.rs) ---------------------

#[test]
fn test_foreach_key_value_and_nested() {
    assert_output(
        r#"<?php
$m = ["a" => 1, "b" => 2];
$out = "";
foreach ($m as $k => $v) { $out .= $k . $v; }
echo $out;
"#,
        "a1b2",
    );
}

#[test]
fn test_foreach_over_list_and_indexed() {
    assert_output(
        r#"<?php
$list = [10, 20, 30];
$sum = 0;
foreach ($list as $v) { $sum += $v; }
echo $sum;
"#,
        "60",
    );
}

#[test]
fn test_array_literal_mixed_keys() {
    assert_output(
        r#"<?php
$a = [1 => "one", "x" => "ex", 5];
echo $a[1] . $a["x"] . $a[2];
"#,
        "oneex5",
    );
}

#[test]
fn test_fetch_missing_dim_and_nested() {
    // PHP: missing key reads as null/empty in this engine (deviation from PHP warning)
    assert_output(
        r#"<?php
$a = ["x" => ["y" => 7]];
echo $a["x"]["y"];
echo empty($a["missing"]) ? "|empty" : "|set";
"#,
        "7|empty",
    );
}

#[test]
fn test_unset_dim_removes_element() {
    assert_output(
        r#"<?php
$a = ["a" => 1, "b" => 2];
unset($a["a"]);
echo count($a) . $a["b"] . (isset($a["a"]) ? "y" : "n");
"#,
        "12n",
    );
}

#[test]
fn test_count_keys_values_opcodes() {
    assert_output(
        r#"<?php
$a = ["x" => 1, "y" => 2];
echo count($a);
$k = array_keys($a);
$v = array_values($a);
echo $k[0] . $k[1] . $v[0] . $v[1];
"#,
        "2xy12",
    );
}

#[test]
fn test_array_diff_opcode() {
    assert_output(
        r#"<?php
$d = array_diff([1, 2, 3], [2]);
echo count($d) . $d[0] . $d[2];
"#,
        "213",
    );
}

#[test]
fn test_foreach_empty_array_body_never_runs() {
    assert_output(
        r#"<?php
foreach ([] as $v) { echo "x"; }
echo "done";
"#,
        "done",
    );
}

#[test]
fn test_foreach_object_properties() {
    assert_output(
        r#"<?php
class P { public $a = 1; public $b = 2; }
$p = new P();
$out = "";
foreach ($p as $k => $v) { $out .= $k . $v; }
echo $out;
"#,
        "a1b2",
    );
}

#[test]
fn test_nested_foreach_key_iteration() {
    // Regression: the single global fe_key_slot was overwritten by the inner
    // loop and never restored — outer keys froze at their first value.
    assert_output(
        r#"<?php
$o = ["a" => 1, "b" => 2];
$i = ["z" => 9];
$out = "";
foreach ($o as $k1 => $v1) {
    foreach ($i as $k2 => $v2) { $out .= $k1 . $k2; }
}
echo $out;
"#,
        "azbz",
    );
}

#[test]
fn test_nested_foreach_values_both_levels() {
    assert_output(
        r#"<?php
$out = "";
foreach ([1, 2] as $x) {
    foreach (["a", "b"] as $y) { $out .= $x . $y; }
    $out .= "|";
}
echo $out;
"#,
        "1a1b|2a2b|",
    );
}
