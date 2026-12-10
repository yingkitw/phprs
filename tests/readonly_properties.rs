//! Readonly property enforcement (PHP 8.1): a readonly property may be
//! initialized exactly once, and only from a class scope related to the
//! declaring class. Reassignment (or initialization from outside) is a
//! fatal error in PHP; in phprs it surfaces as `PhpResult::Failure`.

use phprs::engine::compile::compile_string_with_functions;
use phprs::engine::types::PhpResult;
use phprs::engine::vm::{ExecuteData, execute_ex};
use std::sync::Arc;

fn run_php(code: &str) -> Result<(PhpResult, String), String> {
    let (op_array, ft) = compile_string_with_functions(code, "readonly_test.php")?;
    phprs::php::output::php_output_start().map_err(|e| e.to_string())?;
    let mut ed = ExecuteData::new();
    ed.function_table = Some(Arc::new(ft));
    let result = execute_ex(&mut ed, &std::sync::Arc::new(op_array));
    let output = phprs::php::output::php_output_end().map_err(|e| e.to_string())?;
    Ok((result, output))
}

// --- happy paths -----------------------------------------------------------

#[test]
fn test_readonly_initialized_once_in_constructor() {
    let (r, out) = run_php(
        r#"<?php
class User {
    public readonly string $name;
    public function __construct(string $name) {
        $this->name = $name;
    }
}
$u = new User("ada");
echo $u->name;
"#,
    )
    .expect("compile+run");
    assert!(matches!(r, PhpResult::Success), "result: {r:?}");
    assert_eq!(out, "ada");
}

#[test]
fn test_readonly_promoted_constructor_property() {
    let (r, out) = run_php(
        r#"<?php
class Point {
    public function __construct(
        public readonly int $x,
        public readonly int $y,
    ) {}
}
$p = new Point(3, 4);
echo $p->x, ",", $p->y;
"#,
    )
    .expect("compile+run");
    assert!(matches!(r, PhpResult::Success), "result: {r:?}");
    assert_eq!(out, "3,4");
}

#[test]
fn test_non_readonly_property_unaffected() {
    let (r, out) = run_php(
        r#"<?php
class C {
    public readonly int $r;
    public int $plain = 0;
    public function __construct() { $this->r = 1; }
    public function bump() { $this->plain = $this->plain + 1; }
}
$c = new C();
$c->bump();
$c->bump();
echo $c->plain, $c->r;
"#,
    )
    .expect("compile+run");
    assert!(matches!(r, PhpResult::Success), "result: {r:?}");
    assert_eq!(out, "21");
}

#[test]
fn test_readonly_inherited_write_from_parent_constructor() {
    // Property declared in parent, initialized in parent constructor,
    // object instantiated as the child class.
    let (r, out) = run_php(
        r#"<?php
class Base {
    public readonly string $id;
    public function __construct() { $this->id = "base-id"; }
}
class Child extends Base {}
$c = new Child();
echo $c->id;
"#,
    )
    .expect("compile+run");
    assert!(matches!(r, PhpResult::Success), "result: {r:?}");
    assert_eq!(out, "base-id");
}

// --- runtime failures ------------------------------------------------------

#[test]
fn test_reassignment_after_init_fails() {
    let (r, _out) = run_php(
        r#"<?php
class C {
    public readonly int $x;
    public function __construct() { $this->x = 1; }
    public function mutate() { $this->x = 2; }
}
$c = new C();
$c->mutate();
echo "unreachable";
"#,
    )
    .expect("compile+run");
    assert!(
        matches!(r, PhpResult::Failure),
        "reassigning a readonly property must fail, got {r:?}"
    );
}

#[test]
fn test_reassignment_even_same_value_fails() {
    let (r, _out) = run_php(
        r#"<?php
class C {
    public readonly int $x;
    public function __construct() { $this->x = 1; $this->x = 1; }
}
new C();
"#,
    )
    .expect("compile+run");
    assert!(
        matches!(r, PhpResult::Failure),
        "double initialization must fail even inside the constructor, got {r:?}"
    );
}

#[test]
fn test_initialization_from_global_scope_fails() {
    let (r, _out) = run_php(
        r#"<?php
class C {
    public readonly int $x;
}
$c = new C();
$c->x = 5;
"#,
    )
    .expect("compile+run");
    assert!(
        matches!(r, PhpResult::Failure),
        "initializing readonly from global scope must fail, got {r:?}"
    );
}

#[test]
fn test_initialization_from_unrelated_class_fails() {
    let (r, _out) = run_php(
        r#"<?php
class C {
    public readonly int $x;
}
class Intruder {
    public function poke(C $c) { $c->x = 9; }
}
$c = new C();
$i = new Intruder();
$i->poke($c);
"#,
    )
    .expect("compile+run");
    assert!(
        matches!(r, PhpResult::Failure),
        "initializing readonly from an unrelated class must fail, got {r:?}"
    );
}

// --- compile errors --------------------------------------------------------

#[test]
fn test_readonly_with_default_value_is_compile_error() {
    let err = run_php(
        r#"<?php
class C {
    public readonly int $x = 5;
}
"#,
    )
    .expect_err("readonly with default must be a compile error");
    assert!(err.contains("Readonly"), "unexpected message: {err}");
}

#[test]
fn test_static_readonly_is_compile_error() {
    let err = run_php(
        r#"<?php
class C {
    public readonly static int $x;
}
"#,
    )
    .expect_err("static readonly must be a compile error");
    assert!(err.contains("Readonly"), "unexpected message: {err}");
}

#[test]
fn test_readonly_violation_is_catchable_error() {
    // PHP surfaces readonly violations as catchable Error exceptions.
    let (r, out) = run_php(
        r#"<?php
class C {
    public readonly int $x;
    public function __construct() { $this->x = 1; }
    public function mutate() { $this->x = 2; }
}
$c = new C();
try {
    $c->mutate();
    echo "no-throw";
} catch (Error $e) {
    echo "caught:", $e->getMessage();
}
echo "|after";
"#,
    )
    .expect("compile+run");
    assert!(matches!(r, PhpResult::Success), "result: {r:?}");
    assert_eq!(out, "caught:Cannot modify readonly property C::$x|after");
}
