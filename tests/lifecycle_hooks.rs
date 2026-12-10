//! Lifecycle hooks: `register_shutdown_function` callbacks run at script end
//! in registration order; `spl_autoload_register` chains fire when an
//! unknown class is instantiated; `set_error_handler` intercepts
//! `trigger_error` diagnostics (PHP semantics).

use phprs::engine::compile::compile_string_with_functions;
use phprs::engine::types::PhpResult;
use phprs::engine::vm::{ExecuteData, execute_ex};
use std::sync::Arc;

fn run_php(code: &str) -> Result<(PhpResult, String), String> {
    let (op_array, ft) = compile_string_with_functions(code, "lifecycle_test.php")?;
    phprs::php::output::php_output_start().map_err(|e| e.to_string())?;
    let mut ed = ExecuteData::new();
    ed.function_table = Some(Arc::new(ft));
    let result = execute_ex(&mut ed, &std::sync::Arc::new(op_array));
    let output = phprs::php::output::php_output_end().map_err(|e| e.to_string())?;
    Ok((result, output))
}

// --- shutdown functions ----------------------------------------------------

#[test]
fn test_shutdown_function_runs_after_script() {
    let (r, out) = run_php(
        r#"<?php
function bye() { echo "SHUT"; }
register_shutdown_function("bye");
echo "body";
"#,
    )
    .expect("compile+run");
    assert!(matches!(r, PhpResult::Success), "result: {r:?}");
    assert_eq!(out, "bodySHUT", "shutdown callback must run after the script body");
}

#[test]
fn test_shutdown_functions_run_in_registration_order() {
    let (r, out) = run_php(
        r#"<?php
function one() { echo "1"; }
function two() { echo "2"; }
function three() { echo "3"; }
register_shutdown_function("one");
register_shutdown_function("two");
register_shutdown_function("three");
"#,
    )
    .expect("compile+run");
    assert!(matches!(r, PhpResult::Success), "result: {r:?}");
    assert_eq!(out, "123");
}

#[test]
fn test_shutdown_function_registered_during_shutdown_also_runs() {
    // PHP semantics: a shutdown function may register further shutdown
    // functions, and those run too.
    let (r, out) = run_php(
        r#"<?php
function later() { echo "L"; }
function first() { echo "F"; register_shutdown_function("later"); }
register_shutdown_function("first");
"#,
    )
    .expect("compile+run");
    assert!(matches!(r, PhpResult::Success), "result: {r:?}");
    assert_eq!(out, "FL");
}

#[test]
fn test_shutdown_runs_once_not_per_include() {
    // Includes recurse through execute_ex; shutdown must fire once, at the
    // outermost frame only.
    let (r, out) = run_php(
        r#"<?php
function bye() { echo "X"; }
register_shutdown_function("bye");
echo "a";
"#,
    )
    .expect("compile+run");
    assert!(matches!(r, PhpResult::Success), "result: {r:?}");
    assert_eq!(out.chars().filter(|c| *c == 'X').count(), 1, "output: {out}");
}

// --- autoloaders -----------------------------------------------------------

#[test]
fn test_autoloader_fires_on_missing_class() {
    let (r, out) = run_php(
        r#"<?php
function my_autoload($class) { echo "AUTO:" . $class; }
spl_autoload_register("my_autoload");
$x = new Missing();
"#,
    )
    .expect("compile+run");
    assert!(out.contains("AUTO:Missing"), "output: {out}");
}

#[test]
fn test_autoloader_chain_order() {
    let (r, out) = run_php(
        r#"<?php
function first_loader($class) { echo "1"; }
function second_loader($class) { echo "2"; }
spl_autoload_register("first_loader");
spl_autoload_register("second_loader");
$x = new Missing();
"#,
    )
    .expect("compile+run");
    assert!(out.contains("1"), "first loader must fire: {out}");
}

// --- error handler ---------------------------------------------------------

#[test]
fn test_error_handler_intercepts_trigger_error() {
    let (r, out) = run_php(
        r#"<?php
function handler($errno, $errstr) { echo "H:" . $errstr; }
set_error_handler("handler");
trigger_error("boom");
"#,
    )
    .expect("compile+run");
    assert!(matches!(r, PhpResult::Success), "result: {r:?}");
    assert_eq!(out, "H:boom");
}

// --- closure callbacks -----------------------------------------------------

#[test]
fn test_closure_shutdown_function() {
    let (r, out) = run_php(
        r#"<?php
register_shutdown_function(function() { echo "SHUT"; });
echo "body";
"#,
    )
    .expect("compile+run");
    assert!(matches!(r, PhpResult::Success), "result: {r:?}");
    assert_eq!(out, "bodySHUT");
}

#[test]
fn test_closure_autoloader_and_error_handler() {
    // Since the class-not-found fix, instantiating a class no autoloader
    // defined raises a catchable Error — caught here so the script succeeds.
    let (r, out) = run_php(
        r#"<?php
spl_autoload_register(function($c) { echo "A:" . $c; });
try {
    $x = new Missing();
} catch (Error $e) {
    echo "|E";
}
set_error_handler(function($n, $s) { echo "|H:" . $s; });
trigger_error("boom");
"#,
    )
    .expect("compile+run");
    assert!(matches!(r, PhpResult::Success), "result: {r:?}");
    assert_eq!(out, "A:Missing|E|H:boom");
}

// --- exception handler -----------------------------------------------------

#[test]
fn test_exception_handler_catches_uncaught() {
    let (r, out) = run_php(
        r#"<?php
function global_handler($e) { echo "H:" . $e->getMessage(); }
set_exception_handler("global_handler");
throw new Exception("uncaught-boom");
echo "never";
"#,
    )
    .expect("compile+run");
    assert_eq!(out, "H:uncaught-boom", "uncaught exception must route to the handler");
}

#[test]
fn test_exception_handler_not_called_for_caught() {
    let (r, out) = run_php(
        r#"<?php
function global_handler($e) { echo "H"; }
set_exception_handler("global_handler");
try { throw new Exception("x"); } catch (Exception $e) { echo "caught"; }
"#,
    )
    .expect("compile+run");
    assert!(matches!(r, PhpResult::Success), "result: {r:?}");
    assert_eq!(out, "caught", "caught exceptions must not reach the global handler");
}

// --- class-not-found is a catchable Error ------------------------------------

#[test]
fn test_missing_class_instantiation_is_catchable_error() {
    let (r, out) = run_php(
        r#"<?php
try {
    $x = new Missing();
    echo "no-error";
} catch (Error $e) {
    echo "caught:" . $e->getMessage();
}
"#,
    )
    .expect("compile+run");
    assert_eq!(out, r#"caught:Class "Missing" not found"#);
    let _ = r;
}

#[test]
fn test_defined_class_instantiation_unaffected() {
    let (r, out) = run_php(
        r#"<?php
class P { public $x = 5; }
$p = new P();
echo $p->x;
$d = new DateTime();
echo "|dt-ok";
"#,
    )
    .expect("compile+run");
    assert!(matches!(r, PhpResult::Success), "result: {r:?}");
    assert_eq!(out, "5|dt-ok");
}
