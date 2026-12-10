//! Arrow function (fn) regression tests — PHP 7.4+ `fn($x) => expr` sugar.
//! Pins both the desugaring and the implicit by-value capture semantics.

use phprs::engine::compile::compile_string_with_functions;
use phprs::engine::vm::{ExecuteData, execute_ex};
use std::sync::Arc;

fn run_php_code(code: &str) -> String {
    let (op_array, ft) = compile_string_with_functions(code, "arrow_test.php").expect("compile");
    phprs::php::output::php_output_start().unwrap();
    let mut ed = ExecuteData::new();
    ed.function_table = Some(Arc::new(ft));
    execute_ex(&mut ed, &Arc::new(op_array));
    phprs::php::output::php_output_end().unwrap()
}

#[test]
fn test_arrow_basic() {
    let output = run_php_code(r#"<?php
$double = fn($x) => $x * 2;
echo $double(21) . "\n";
"#);
    assert_eq!(output, "42\n");
}

#[test]
fn test_arrow_implicit_capture() {
    let output = run_php_code(r#"<?php
$factor = 3;
$mul = fn($x) => $x * $factor;
echo $mul(7) . "\n";
"#);
    assert_eq!(output, "21\n");
}

#[test]
fn test_arrow_in_array_map() {
    let output = run_php_code(r#"<?php
$nums = [1, 2, 3];
$out = array_map(fn($n) => $n + 10, $nums);
echo implode(",", $out) . "\n";
"#);
    assert_eq!(output, "11,12,13\n");
}

#[test]
fn test_arrow_capture_is_by_value_at_creation() {
    let output = run_php_code(r#"<?php
$a = 1;
$f = fn() => $a;
$a = 99;
echo $f() . "\n";
"#);
    assert_eq!(output, "1\n");
}

#[test]
fn test_arrow_multiple_captures_and_params() {
    let output = run_php_code(r#"<?php
$x = 10;
$y = 20;
$f = fn($a, $b) => $a + $b + $x + $y;
echo $f(1, 2) . "\n";
"#);
    assert_eq!(output, "33\n");
}

#[test]
fn test_arrow_nested() {
    let output = run_php_code(r#"<?php
$add = fn($x) => fn($y) => $x + $y;
$add5 = $add(5);
echo $add5(3) . "\n";
"#);
    assert_eq!(output, "8\n");
}

#[test]
fn test_closure_use_captures() {
    // The underlying capture machinery arrow fns depend on.
    let output = run_php_code(r#"<?php
$x = 42;
$f = function() use ($x) { echo "cap:$x\n"; };
$f();
$g = function($n) use ($x) { return $n + $x; };
echo $g(8) . "\n";
"#);
    assert_eq!(output, "cap:42\n50\n");
}

#[test]
fn test_arrow_string_expression_body() {
    let output = run_php_code(r#"<?php
$name = "world";
$greet = fn() => "hello " . $name;
echo $greet() . "\n";
"#);
    assert_eq!(output, "hello world\n");
}
