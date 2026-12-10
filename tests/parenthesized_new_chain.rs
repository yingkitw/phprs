//! Regression coverage for `(new X())->method()` — long believed broken
//! ("Call to undefined function"), verified working 2026-12-10. The parse
//! path: parenthesized expressions route through `parse_access_chain` in
//! `src/engine/compile/expression/primary.rs`, so access chains on a
//! parenthesized `new` compile like any object expression.

use phprs::engine::compile::compile_string_with_functions;
use phprs::engine::types::PhpResult;
use phprs::engine::vm::{ExecuteData, execute_ex};
use std::sync::Arc;

fn run_php(code: &str) -> Result<(PhpResult, String), String> {
    let (op_array, ft) = compile_string_with_functions(code, "paren_new_test.php")?;
    phprs::php::output::php_output_start().map_err(|e| e.to_string())?;
    let mut ed = ExecuteData::new();
    ed.function_table = Some(Arc::new(ft));
    let result = execute_ex(&mut ed, &std::sync::Arc::new(op_array));
    let output = phprs::php::output::php_output_end().map_err(|e| e.to_string())?;
    Ok((result, output))
}

fn assert_success(r: &PhpResult, out: &str) {
    assert!(
        matches!(r, PhpResult::Success),
        "vm result: {r:?}, output: {out:?}"
    );
}

#[test]
fn test_method_call_on_parenthesized_new() {
    let (r, out) = run_php(
        r#"<?php
class A { public function bump() { return "bumped"; } }
echo (new A())->bump();
"#,
    )
    .expect("compile+run");
    assert_success(&r, &out);
    assert_eq!(out, "bumped");
}

#[test]
fn test_method_call_with_args_on_parenthesized_new() {
    let (r, out) = run_php(
        r#"<?php
class A { public function add($x, $y) { return $x + $y; } }
echo (new A())->add(2, 3);
"#,
    )
    .expect("compile+run");
    assert_success(&r, &out);
    assert_eq!(out, "5");
}

#[test]
fn test_constructor_args_then_method() {
    let (r, out) = run_php(
        r#"<?php
class B {
    public function __construct($v) { $this->v = $v; }
    public function get() { return $this->v; }
}
echo (new B("ctor"))->get();
"#,
    )
    .expect("compile+run");
    assert_success(&r, &out);
    assert_eq!(out, "ctor");
}

#[test]
fn test_chained_method_calls_on_parenthesized_new() {
    let (r, out) = run_php(
        r#"<?php
class A {
    public function selfRet() { return $this; }
    public function end() { return "end"; }
}
echo (new A())->selfRet()->selfRet()->end();
"#,
    )
    .expect("compile+run");
    assert_success(&r, &out);
    assert_eq!(out, "end");
}

#[test]
fn test_property_access_on_parenthesized_new() {
    let (r, out) = run_php(
        r#"<?php
class A { public $prop = "pval"; }
echo (new A())->prop;
"#,
    )
    .expect("compile+run");
    assert_success(&r, &out);
    assert_eq!(out, "pval");
}

#[test]
fn test_parenthesized_new_in_assignment_and_function_call() {
    let (r, out) = run_php(
        r#"<?php
class A { public function bump() { return "bumped"; } }
$x = (new A())->bump();
echo $x, "|", strlen((new A())->bump());
"#,
    )
    .expect("compile+run");
    assert_success(&r, &out);
    assert_eq!(out, "bumped|6");
}

#[test]
fn test_non_parenthesized_new_still_works() {
    // Regression: plain `new` assignment must be unaffected.
    let (r, out) = run_php(
        r#"<?php
class A { public function bump() { return "bumped"; } }
$a = new A();
echo $a->bump();
"#,
    )
    .expect("compile+run");
    assert_success(&r, &out);
    assert_eq!(out, "bumped");
}

#[test]
fn test_parenthesized_new_in_expression() {
    let (r, out) = run_php(
        r#"<?php
class N { public function five() { return 5; } }
echo (new N())->five() + 1, "|", (new N())->five() * 2;
"#,
    )
    .expect("compile+run");
    assert_success(&r, &out);
    assert_eq!(out, "6|10");
}
