//! Interface signature/visibility compatibility checks (PHP fatal-error
//! semantics): an implementing method must be public, match the interface
//! method's staticness, and accept a compatible number of arguments.

use phprs::engine::compile::compile_string_with_functions;
use phprs::engine::types::PhpResult;
use phprs::engine::vm::{ExecuteData, execute_ex};
use std::sync::Arc;

fn run_php(code: &str) -> Result<(PhpResult, String), String> {
    let (op_array, ft) = compile_string_with_functions(code, "iface_sig_test.php")?;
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

// --- happy paths -----------------------------------------------------------

#[test]
fn test_compatible_signatures_accepted() {
    let (r, out) = run_php(
        r#"<?php
interface I {
    public function a($x);
    public function b($x, $y);
    public function c($x, $y = 1);
}
class C implements I {
    public function a($x) { return "a$x"; }
    public function b($x, $y) { return "b$x$y"; }
    public function c($x, $y = 1) { return "c$x$y"; }
}
$c = new C();
echo $c->a(1), $c->b(2, 3), $c->c(4);
"#,
    )
    .expect("compile+run");
    assert_success(&r, &out);
    assert_eq!(out, "a1b23c41");
}

#[test]
fn test_fewer_required_params_is_compatible() {
    // PHP allows the implementation to make parameters optional (contravariance
    // on required-ness): the iface requires $y, the impl defaults it.
    let (r, out) = run_php(
        r#"<?php
interface I { public function f($x, $y); }
class C implements I {
    public function f($x, $y = 9) { return "$x$y"; }
}
$c = new C();
echo $c->f(1, 2), $c->f(1);
"#,
    )
    .expect("compile+run");
    assert_success(&r, &out);
    assert_eq!(out, "1219");
}

#[test]
fn test_variadic_impl_accepts_anything() {
    let (r, out) = run_php(
        r#"<?php
interface I { public function f($x, $y); }
class C implements I {
    public function f(...$args) { return count($args); }
}
$c = new C();
echo $c->f(1, 2), $c->f(1, 2, 3);
"#,
    )
    .expect("compile+run");
    assert_success(&r, &out);
    assert_eq!(out, "23");
}

#[test]
fn test_static_interface_method_implemented_static() {
    let (r, out) = run_php(
        r#"<?php
interface I { public static function make(); }
class C implements I {
    public static function make() { return "made"; }
}
echo C::make();
"#,
    )
    .expect("compile+run");
    assert_success(&r, &out);
    assert_eq!(out, "made");
}

#[test]
fn test_constructor_is_exempt() {
    // PHP exempts constructors from signature checks even for interfaces.
    let (r, out) = run_php(
        r#"<?php
interface I { public function __construct($a, $b); }
class C implements I {
    public function __construct($a) { echo "c$a"; }
}
new C(1);
"#,
    )
    .expect("compile+run");
    assert_success(&r, &out);
    assert_eq!(out, "c1");
}

#[test]
fn test_compat_check_applies_to_inherited_implementation() {
    // Contract satisfied via the parent class — and the parent's method is
    // compatible, so no error.
    let (r, out) = run_php(
        r#"<?php
interface I { public function f($x); }
class P { public function f($x, $y = 0) { return "p$x$y"; } }
class C extends P implements I {}
$c = new C();
echo $c->f(5);
"#,
    )
    .expect("compile+run");
    assert_success(&r, &out);
    assert_eq!(out, "p50");
}

// --- compile errors --------------------------------------------------------

#[test]
fn test_private_implementation_is_compile_error() {
    let err = run_php(
        r#"<?php
interface I { public function f($x); }
class C implements I {
    private function f($x) { return 1; }
}
"#,
    )
    .expect_err("private implementation must be a compile error");
    assert!(
        err.contains("must be public"),
        "unexpected error message: {err}"
    );
}

#[test]
fn test_protected_implementation_is_compile_error() {
    let err = run_php(
        r#"<?php
interface I { public function f($x); }
class C implements I {
    protected function f($x) { return 1; }
}
"#,
    )
    .expect_err("protected implementation must be a compile error");
    assert!(
        err.contains("must be public"),
        "unexpected error message: {err}"
    );
}

#[test]
fn test_more_required_params_is_compile_error() {
    // iface: f($x); impl: f($x, $y) with $y required — callers of the iface
    // signature would break.
    let err = run_php(
        r#"<?php
interface I { public function f($x); }
class C implements I {
    public function f($x, $y) { return 1; }
}
"#,
    )
    .expect_err("extra required param must be a compile error");
    assert!(
        err.contains("must be compatible"),
        "unexpected error message: {err}"
    );
}

#[test]
fn test_too_few_total_params_is_compile_error() {
    // iface: f($x, $y); impl: f($x) — cannot satisfy a two-arg call.
    let err = run_php(
        r#"<?php
interface I { public function f($x, $y); }
class C implements I {
    public function f($x) { return 1; }
}
"#,
    )
    .expect_err("missing param must be a compile error");
    assert!(
        err.contains("must be compatible"),
        "unexpected error message: {err}"
    );
}

#[test]
fn test_static_mismatch_impl_static_iface_instance() {
    let err = run_php(
        r#"<?php
interface I { public function f(); }
class C implements I {
    public static function f() { return 1; }
}
"#,
    )
    .expect_err("static impl of instance method must be a compile error");
    assert!(
        err.contains("static"),
        "unexpected error message: {err}"
    );
}

#[test]
fn test_static_mismatch_impl_instance_iface_static() {
    let err = run_php(
        r#"<?php
interface I { public static function f(); }
class C implements I {
    public function f() { return 1; }
}
"#,
    )
    .expect_err("instance impl of static method must be a compile error");
    assert!(
        err.contains("static"),
        "unexpected error message: {err}"
    );
}

#[test]
fn test_non_variadic_impl_of_variadic_iface_is_compile_error() {
    let err = run_php(
        r#"<?php
interface I { public function f(...$args); }
class C implements I {
    public function f($x) { return 1; }
}
"#,
    )
    .expect_err("non-variadic impl of variadic iface must be a compile error");
    assert!(
        err.contains("must be compatible"),
        "unexpected error message: {err}"
    );
}

#[test]
fn test_missing_method_error_still_fires() {
    // Regression: the presence check must still fire before compat checks.
    let err = run_php(
        r#"<?php
interface I { public function missing($x); }
class C implements I {}
"#,
    )
    .expect_err("missing method must remain a compile error");
    assert!(
        err.contains("abstract method"),
        "unexpected error message: {err}"
    );
}
