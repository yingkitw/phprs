//! `instanceof` operator test suite
//!
//! `$subject instanceof Target` compiles to the `InstanceOf` opcode at the
//! comparison-precedence level (`parse_comparison_expr_with_token`); the
//! dispatch handler resolves the relation via `class_hierarchy::is_a`.
//! Interfaces are stored under the `__interface_` key, so `is_a` matches
//! both the display name and the keyed form of a target.

use phprs::engine::compile::compile_string_with_functions;
use phprs::engine::types::PhpResult;
use phprs::engine::vm::{ExecuteData, execute_ex};
use std::sync::Arc;

/// Compile and run a PHP code string, returning (result, output)
fn run_php(code: &str) -> Result<(PhpResult, String), String> {
    let (op_array, ft) = compile_string_with_functions(code, "instanceof_test.php")?;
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
fn test_instanceof_identity_and_interface() {
    assert_output(
        r#"<?php
interface Animal {}
class Dog implements Animal {}
class Cat {}
$d = new Dog();
var_dump($d instanceof Dog);
var_dump($d instanceof Animal);
var_dump($d instanceof Cat);
"#,
        "bool(true)\nbool(true)\nbool(false)",
    );
}

#[test]
fn test_instanceof_through_inheritance_chain() {
    assert_output(
        r#"<?php
class Base {}
class Mid extends Base {}
class Leaf extends Mid {}
class Unrelated {}
$l = new Leaf();
var_dump($l instanceof Leaf);
var_dump($l instanceof Mid);
var_dump($l instanceof Base);
var_dump($l instanceof Unrelated);
$b = new Base();
var_dump($b instanceof Leaf);
"#,
        "bool(true)\nbool(true)\nbool(true)\nbool(false)\nbool(false)",
    );
}

#[test]
fn test_instanceof_via_extended_interface() {
    // interface P {}; interface Q extends P; class C implements Q
    // — C must be an instance of both Q and P.
    assert_output(
        r#"<?php
interface P {}
interface Q extends P {}
class C implements Q {}
$c = new C();
var_dump($c instanceof Q);
var_dump($c instanceof P);
"#,
        "bool(true)\nbool(true)",
    );
}

#[test]
fn test_instanceof_non_object_subject_is_false() {
    // PHP: instanceof with a non-object subject returns false, no error.
    assert_output(
        r#"<?php
class Dog {}
var_dump(null instanceof Dog);
var_dump(42 instanceof Dog);
var_dump("Dog" instanceof Dog);
var_dump(1.5 instanceof Dog);
$a = [1];
var_dump($a instanceof Dog);
var_dump(true instanceof Dog);
"#,
        "bool(false)\nbool(false)\nbool(false)\nbool(false)\nbool(false)\nbool(false)",
    );
}

#[test]
fn test_instanceof_variable_class_name() {
    assert_output(
        r#"<?php
class Dog {}
class Cat {}
$d = new Dog();
$cls = "Dog";
var_dump($d instanceof $cls);
$cls = "Cat";
var_dump($d instanceof $cls);
$cls = "NoSuchClass";
var_dump($d instanceof $cls);
"#,
        "bool(true)\nbool(false)\nbool(false)",
    );
}

#[test]
fn test_instanceof_object_as_target() {
    // `$a instanceof $b` with an object $b checks against $b's class.
    assert_output(
        r#"<?php
class Dog {}
class Cat {}
$d = new Dog();
$c = new Cat();
var_dump($d instanceof $c);
$d2 = new Dog();
var_dump($d instanceof $d2);
"#,
        "bool(false)\nbool(true)",
    );
}

#[test]
fn test_instanceof_self_static_parent_keywords() {
    // self/static resolve to the current method's class (called_class);
    // parent resolves to its parent class.
    assert_output(
        r#"<?php
class Base {}
class Child extends Base {
    public function check($x): string {
        return ($x instanceof self ? "S" : "s")
             . ($x instanceof static ? "T" : "t")
             . ($x instanceof parent ? "P" : "p");
    }
}
$c = new Child();
echo $c->check($c), "|", $c->check(new Base());
"#,
        "STP|stP",
    );
}

#[test]
fn test_instanceof_in_conditions_and_negation() {
    assert_output(
        r#"<?php
interface Speaker { }
class Dog implements Speaker { }
class Cat { }
$d = new Dog();
if ($d instanceof Speaker) { echo "woof,"; }
if (!($d instanceof Cat)) { echo "notcat,"; }
echo $d instanceof Dog ? "yes" : "no";
"#,
        "woof,notcat,yes",
    );
}

#[test]
fn test_instanceof_mixed_with_other_comparisons() {
    // instanceof binds at comparison level: ($d instanceof Dog) == true
    assert_output(
        r#"<?php
class Dog {}
$d = new Dog();
var_dump(($d instanceof Dog) == true);
var_dump(($d instanceof Dog) === true);
"#,
        "bool(true)\nbool(true)",
    );
}

#[test]
fn test_instanceof_in_function_and_loop() {
    assert_output(
        r#"<?php
class A {}
class B {}
function kind($x): string {
    return $x instanceof A ? "A" : ($x instanceof B ? "B" : "?");
}
$items = [new A(), new B(), null];
$out = "";
foreach ($items as $i) { $out .= kind($i); }
echo $out;
"#,
        "AB?",
    );
}
