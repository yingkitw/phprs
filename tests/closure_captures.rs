//! Closure captures: `use` bindings and arrow-function auto-capture.
//! The capture variables were listed in the closure's op_array vars but
//! nothing ever bound them — they read as null inside the closure
//! (pre-existing bug found while probing arrow functions, 2026-12-10).

use phprs::engine::compile::compile_string_with_functions;
use phprs::engine::types::PhpResult;
use phprs::engine::vm::{ExecuteData, execute_ex};
use std::sync::Arc;

fn run_php(code: &str) -> Result<(PhpResult, String), String> {
    let (op_array, ft) = compile_string_with_functions(code, "capture_test.php")?;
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

#[test]
fn test_use_capture_single() {
    assert_output(
        r#"<?php
$x = 10;
$f = function() use ($x) { echo $x; };
$f();
"#,
        "10",
    );
}

#[test]
fn test_use_capture_multiple() {
    assert_output(
        r#"<?php
$a = 1;
$b = 2;
$f = function() use ($a, $b) { echo $a + $b; };
$f();
"#,
        "3",
    );
}

#[test]
fn test_capture_is_by_value_at_creation() {
    // PHP: captures copy at creation time; later mutation must not affect the closure
    assert_output(
        r#"<?php
$x = 1;
$f = function() use ($x) { echo $x; };
$x = 99;
$f();
"#,
        "1",
    );
}

#[test]
fn test_capture_with_params() {
    assert_output(
        r#"<?php
$mul = 3;
$f = function($n) use ($mul) { echo $n * $mul; };
$f(7);
"#,
        "21",
    );
}

// --- arrow functions (PHP 7.4) ---------------------------------------------

#[test]
fn test_arrow_fn_basic() {
    assert_output(
        r#"<?php
$f = fn($x) => $x * 2;
echo $f(21);
"#,
        "42",
    );
}

#[test]
fn test_arrow_fn_auto_capture() {
    assert_output(
        r#"<?php
$y = 5;
$f = fn($x) => $x + $y;
echo $f(3);
"#,
        "8",
    );
}

#[test]
fn test_arrow_fn_in_array_map() {
    assert_output(
        r#"<?php
echo implode(",", array_map(fn($n) => $n * $n, [1, 2, 3]));
"#,
        "1,4,9",
    );
}

#[test]
fn test_arrow_fn_capture_by_value() {
    assert_output(
        r#"<?php
$y = 1;
$f = fn() => $y;
$y = 99;
echo $f();
"#,
        "1",
    );
}
