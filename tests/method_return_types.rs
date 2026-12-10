//! Class-method return types and bare `new` expression statements
//!
//! TODO.md's competitive-intelligence item 0: `public function greet(): string {}`
//! on a *class method* used to fail with "Expected '{' after method parameters"
//! while the identical return type on a plain `function` worked, and a bare
//! `new U();` statement was misparsed as a function call `u()`. Both paths now
//! route through `skip_return_type` / the `T_NEW` statement arm — this suite
//! pins the behaviour.

use phprs::engine::compile::compile_string_with_functions;
use phprs::engine::types::PhpResult;
use phprs::engine::vm::{ExecuteData, execute_ex};
use std::sync::Arc;

/// Compile and run a PHP code string, returning (result, output)
fn run_php(code: &str) -> Result<(PhpResult, String), String> {
    let (op_array, ft) = compile_string_with_functions(code, "method_return_types_test.php")?;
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
fn test_class_method_return_type_string() {
    // The exact case from TODO.md item 0 / the README example.
    let (r, out) = run_php(
        r#"<?php
class Greeter {
    public function greet(): string {
        return "hello";
    }
}
$g = new Greeter();
echo $g->greet();
"#,
    )
    .expect("run");
    assert_success(&r, &out);
    assert_eq!(out, "hello");
}

#[test]
fn test_class_method_return_types_visibility_variants() {
    let (r, out) = run_php(
        r#"<?php
class C {
    public function pub(): int { return 1; }
    protected function prot(): int { return 2; }
    private function priv(): int { return 3; }
    public function all(): string {
        return $this->pub() . $this->prot() . $this->priv();
    }
}
echo (new C())->all();
"#,
    )
    .expect("run");
    assert_success(&r, &out);
    assert_eq!(out, "123");
}

#[test]
fn test_static_method_return_type() {
    let (r, out) = run_php(
        r#"<?php
class C {
    public static function make(): string { return "static"; }
}
echo C::make();
"#,
    )
    .expect("run");
    assert_success(&r, &out);
    assert_eq!(out, "static");
}

#[test]
fn test_class_method_nullable_return_type() {
    let (r, out) = run_php(
        r#"<?php
class C {
    public function find(bool $hit): ?int {
        if ($hit) { return 7; }
        return null;
    }
}
$c = new C();
echo $c->find(true);
var_dump($c->find(false));
"#,
    )
    .expect("run");
    assert_success(&r, &out);
    assert!(out.starts_with("7"), "output: {out:?}");
}

#[test]
fn test_class_method_union_return_type() {
    let (r, out) = run_php(
        r#"<?php
class C {
    public function pick(int $i): int|string {
        if ($i === 0) { return "zero"; }
        return $i;
    }
}
$c = new C();
echo $c->pick(0) . "," . $c->pick(5);
"#,
    )
    .expect("run");
    assert_success(&r, &out);
    assert_eq!(out, "zero,5");
}

#[test]
fn test_class_method_class_name_return_type() {
    let (r, out) = run_php(
        r#"<?php
class Inner {
    public function tag(): string { return "inner"; }
}
class Outer {
    public function spawn(): Inner {
        return new Inner();
    }
}
$o = new Outer();
echo $o->spawn()->tag();
"#,
    )
    .expect("run");
    assert_success(&r, &out);
    assert_eq!(out, "inner");
}

#[test]
fn test_bare_new_statement_constructor_runs() {
    // `new U();` as an expression statement: the object is discarded but the
    // constructor must run. Previously misparsed as a call to `u()`.
    let (r, out) = run_php(
        r#"<?php
class U {
    public static $built = 0;
    public function __construct() {
        self::$built++;
    }
}
new U();
new U();
echo U::$built;
"#,
    )
    .expect("run");
    assert_success(&r, &out);
    assert_eq!(out, "2");
}

#[test]
fn test_interface_method_return_type() {
    let (r, out) = run_php(
        r#"<?php
interface Contract {
    public function value(): int;
}
class Impl implements Contract {
    public function value(): int { return 42; }
}
echo (new Impl())->value();
"#,
    )
    .expect("run");
    assert_success(&r, &out);
    assert_eq!(out, "42");
}

#[test]
fn test_trait_method_return_type() {
    let (r, out) = run_php(
        r#"<?php
trait T {
    public function label(): string { return "trait"; }
}
class C {
    use T;
}
echo (new C())->label();
"#,
    )
    .expect("run");
    assert_success(&r, &out);
    assert_eq!(out, "trait");
}

#[test]
fn test_class_method_parent_return_type() {
    // `parent` was missing from is_type_hint — `): parent` failed to skip.
    let (r, out) = run_php(
        r#"<?php
class Base {
    public function who(): string { return "base"; }
}
class Child extends Base {
    public function make(): parent {
        return new Base();
    }
}
$c = new Child();
echo $c->make()->who();
"#,
    )
    .expect("run");
    assert_success(&r, &out);
    assert_eq!(out, "base");
}

#[test]
fn test_plain_function_return_type_regression() {
    // The path that already worked — keep it green.
    let (r, out) = run_php(
        r#"<?php
function greet(): string {
    return "plain";
}
echo greet();
"#,
    )
    .expect("run");
    assert_success(&r, &out);
    assert_eq!(out, "plain");
}
