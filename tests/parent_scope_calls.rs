//! `self::` / `parent::` / `static::` scope-resolution test suite
//!
//! Inside a class body the compiler knows the defining class and its declared
//! parent, so `self::X` resolves to the defining class and `parent::X` to its
//! parent at compile time (`CompileContext::resolve_class_ref`). `static::`
//! stays runtime-resolved for late static binding. Closures compiled inside a
//! method inherit the class scope.

use phprs::engine::compile::compile_string_with_functions;
use phprs::engine::types::PhpResult;
use phprs::engine::vm::{ExecuteData, execute_ex};
use std::sync::Arc;

/// Compile and run a PHP code string, returning (result, output)
fn run_php(code: &str) -> Result<(PhpResult, String), String> {
    let (op_array, ft) = compile_string_with_functions(code, "parent_scope_test.php")?;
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

#[test]
fn test_parent_method_call_delegation() {
    // The classic override-delegates-to-parent pattern.
    assert_output(
        r#"<?php
class Base {
    public function hello(): string { return "base"; }
}
class Child extends Base {
    public function hello(): string { return "child+" . parent::hello(); }
}
echo (new Child())->hello();
"#,
        "child+base",
    );
}

#[test]
fn test_self_method_call_and_constant() {
    assert_output(
        r#"<?php
class C {
    const TAG = "T";
    public static function make(): string { return "made"; }
    public function label(): string { return self::TAG . ":" . self::make(); }
}
echo (new C())->label();
"#,
        "T:made",
    );
}

#[test]
fn test_static_method_call_late_binding() {
    // static:: resolves at runtime — the override wins.
    assert_output(
        r#"<?php
class Base {
    public static function who(): string { return "base"; }
    public static function greet(): string { return "hi " . static::who(); }
}
class Child extends Base {
    public static function who(): string { return "child"; }
}
echo Base::greet(), "|", Child::greet();
"#,
        "hi base|hi child",
    );
}

#[test]
fn test_parent_constant_and_static_property() {
    assert_output(
        r#"<?php
class Base {
    const VERSION = "1.0";
    public static $count = 5;
}
class Child extends Base {
    public function info(): string {
        parent::$count++;
        return parent::VERSION . "/" . parent::$count;
    }
}
$c = new Child();
echo $c->info(), "|", $c->info();
"#,
        "1.0/6|1.0/7",
    );
}

#[test]
fn test_parent_chain_multi_level() {
    // C::f() → parent::g() (defined in B) → parent::h() (defined in A).
    // Each hop resolves against the *defining* class of the method.
    assert_output(
        r#"<?php
class A {
    protected function h(): string { return "A"; }
}
class B extends A {
    protected function g(): string { return "B>" . parent::h(); }
}
class C extends B {
    public function f(): string { return "C>" . parent::g(); }
}
echo (new C())->f();
"#,
        "C>B>A",
    );
}

#[test]
fn test_parent_call_with_arguments() {
    assert_output(
        r#"<?php
class Base {
    protected function combine(string $a, string $b): string { return $a . $b; }
}
class Child extends Base {
    public function run(): string { return parent::combine("x", "y"); }
}
echo (new Child())->run();
"#,
        "xy",
    );
}

#[test]
fn test_self_and_parent_inside_static_methods() {
    assert_output(
        r#"<?php
class Base {
    public static function base(): string { return "B"; }
}
class Child extends Base {
    public static function viaSelf(): string { return self::base(); }
    public static function viaParent(): string { return parent::base(); }
}
echo Child::viaSelf(), "|", Child::viaParent();
"#,
        "B|B",
    );
}

#[test]
fn test_closure_inside_method_keeps_class_scope() {
    assert_output(
        r#"<?php
class C {
    const K = 9;
    public function run(): string {
        $f = function () { return "k" . self::K; };
        return $f();
    }
}
echo (new C())->run();
"#,
        "k9",
    );
}

#[test]
fn test_parent_constructor_call() {
    // parent::__construct() delegation.
    assert_output(
        r#"<?php
class Base {
    public string $tag;
    public function __construct(string $tag) { $this->tag = $tag; }
}
class Child extends Base {
    public string $extra;
    public function __construct(string $tag, string $extra) {
        parent::__construct($tag);
        $this->extra = $extra;
    }
}
$c = new Child("t", "e");
echo $c->tag, "|", $c->extra;
"#,
        "t|e",
    );
}

#[test]
fn test_self_static_prop_access() {
    assert_output(
        r#"<?php
class Counter {
    public static $n = 0;
    public function bump(): int {
        self::$n++;
        return self::$n;
    }
}
$c = new Counter();
echo $c->bump(), "|", $c->bump(), "|", Counter::$n;
"#,
        "1|2|2",
    );
}
