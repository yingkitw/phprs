//! Constructor property promotion (PHP 8.0) test suite
//!
//! `public function __construct(private string $name)` declares a property
//! from the parameter: the property is registered on the class (with the
//! parameter default, if any) and `$this->name = $name` is emitted ahead of
//! the constructor body. Promotion is only valid in `__construct`; plain
//! functions, closures, interface methods, and other methods reject it.

use phprs::engine::compile::compile_string_with_functions;
use phprs::engine::types::PhpResult;
use phprs::engine::vm::{ExecuteData, execute_ex};
use std::sync::Arc;

/// Compile and run a PHP code string, returning (result, output)
fn run_php(code: &str) -> Result<(PhpResult, String), String> {
    let (op_array, ft) = compile_string_with_functions(code, "constructor_promotion_test.php")?;
    phprs::php::output::php_output_start().map_err(|e| e.to_string())?;
    let mut ed = ExecuteData::new();
    ed.function_table = Some(Arc::new(ft));
    let result = execute_ex(&mut ed, &std::sync::Arc::new(op_array));
    let output = phprs::php::output::php_output_end().map_err(|e| e.to_string())?;
    Ok((result, output))
}

fn assert_output(code: &str, expected: &str) {
    let (r, out) = run_php(code).expect("run");
    assert!(
        matches!(r, PhpResult::Success),
        "vm result: {r:?}, output: {out:?}"
    );
    assert_eq!(out.trim(), expected, "output mismatch");
}

fn assert_compile_error(code: &str, fragment: &str) {
    let err = run_php(code).expect_err("expected compile error");
    assert!(
        err.contains(fragment),
        "expected error containing {fragment:?}, got: {err}"
    );
}

#[test]
fn test_promotion_basic() {
    assert_output(
        r#"<?php
class Point {
    public function __construct(public float $x, public float $y) {}
}
$p = new Point(3.0, 4.0);
echo $p->x, "|", $p->y;
"#,
        "3|4",
    );
}

#[test]
fn test_promotion_with_defaults_and_trailing_comma() {
    assert_output(
        r#"<?php
class User {
    public function __construct(
        public string $name,
        private int $age = 0,
        protected readonly string $tag = "none",
    ) {}
    public function describe(): string {
        return $this->name . "/" . $this->age . "/" . $this->tag;
    }
}
$u = new User("ada", 36);
echo $u->describe(), "|", $u->name;
$v = new User("bob");
echo "|", $v->describe();
"#,
        "ada/36/none|ada|bob/0/none",
    );
}

#[test]
fn test_promotion_visibility_variants_via_this() {
    assert_output(
        r#"<?php
class C {
    public function __construct(
        public string $pub,
        protected string $prot,
        private string $priv,
    ) {}
    public function all(): string {
        return $this->pub . $this->prot . $this->priv;
    }
}
echo (function () { $c = new C("a", "b", "c"); return $c->all(); })();
"#,
        "abc",
    );
}

#[test]
fn test_promotion_mixed_with_regular_params() {
    assert_output(
        r#"<?php
class Cart {
    public array $items = [];
    public function __construct(public string $owner, array $items = [], private int $limit = 10) {
        $this->items = $items;
    }
    public function label(): string {
        return $this->owner . ":" . count($this->items) . ":" . $this->limit;
    }
}
$c = new Cart("ada", ["x", "y"]);
echo $c->label(), "|", $c->owner;
"#,
        "ada:2:10|ada",
    );
}

#[test]
fn test_promotion_body_can_reassign() {
    // The body runs after the promoted assignments and may override them.
    assert_output(
        r#"<?php
class C {
    public function __construct(public string $name) {
        if ($name === "") { $name = "anon"; }
        $this->name = strtoupper($name);
    }
}
echo (new C(""))->name, "|", (new C("ada"))->name;
"#,
        "ANON|ADA",
    );
}

#[test]
fn test_promotion_readonly_modifier_parses() {
    // readonly is recorded on the property flags (runtime enforcement is a
    // separate tracked gap) — here we only pin that it parses and assigns.
    assert_output(
        r#"<?php
class C {
    public function __construct(public readonly string $v) {}
}
echo (new C("r"))->v;
"#,
        "r",
    );
}

#[test]
fn test_promotion_rejected_in_plain_function() {
    assert_compile_error(
        r#"<?php
function f(public string $name) {}
"#,
        "Cannot declare promoted property",
    );
}

#[test]
fn test_promotion_rejected_in_other_methods() {
    assert_compile_error(
        r#"<?php
class C {
    public function greet(private string $name) { return $name; }
}
"#,
        "promotion is only allowed in __construct",
    );
}

#[test]
fn test_promotion_rejected_in_closure() {
    assert_compile_error(
        r#"<?php
$f = function (private string $x) { return $x; };
"#,
        "Cannot declare promoted property",
    );
}

#[test]
fn test_promotion_rejected_in_interface() {
    assert_compile_error(
        r#"<?php
interface I {
    public function make(private string $x);
}
"#,
        "Cannot declare promoted property",
    );
}

#[test]
fn test_promotion_rejected_on_variadic() {
    assert_compile_error(
        r#"<?php
class C {
    public function __construct(public string ...$rest) {}
}
"#,
        "variadic",
    );
}

#[test]
fn test_readonly_without_visibility_rejected() {
    assert_compile_error(
        r#"<?php
class C {
    public function __construct(readonly string $x) {}
}
"#,
        "readonly",
    );
}
