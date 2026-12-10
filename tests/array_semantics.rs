//! PHP array value semantics and the hash-table invariants behind them.
//!
//! phprs mutates a variable's array **in place** (no copy-out/copy-back),
//! which is what makes `for (...) { $a[$k] = $v; }` linear instead of
//! quadratic. PHP arrays are value types, so assignment must still copy —
//! these tests pin both halves of that contract.

use phprs::engine::compile::compile_string_with_functions;
use phprs::engine::types::PhpResult;
use phprs::engine::vm::{ExecuteData, execute_ex};
use std::sync::Arc;

fn run_php(code: &str) -> Result<(PhpResult, String), String> {
    let (op_array, ft) = compile_string_with_functions(code, "test.php")?;
    phprs::php::output::php_output_start().map_err(|e| e.to_string())?;
    let mut ed = ExecuteData::new();
    ed.function_table = Some(Arc::new(ft));
    let result = execute_ex(&mut ed, &Arc::new(op_array));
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

// ---------------------------------------------------------------------------
// Value semantics
// ---------------------------------------------------------------------------

#[test]
fn test_assignment_copies_the_array() {
    assert_output(
        r#"<?php
        $a = [1, 2, 3];
        $b = $a;
        $a[] = 4;
        echo count($a), "|", count($b);
        "#,
        "4|3",
    );
}

#[test]
fn test_nested_assignment_copies() {
    assert_output(
        r#"<?php
        $c = ["x" => [1, 2]];
        $d = $c;
        $c["x"][] = 3;
        echo count($c["x"]), "|", count($d["x"]);
        "#,
        "3|2",
    );
}

#[test]
fn test_string_keyed_assignment_copies() {
    assert_output(
        r#"<?php
        $f = [];
        $f["k"] = "v";
        $g = $f;
        $f["k2"] = "v2";
        echo count($f), "|", count($g), "|", $f["k"], "|", $g["k"];
        "#,
        "2|1|v|v",
    );
}

#[test]
fn test_by_reference_sees_the_mutation() {
    assert_output(
        r#"<?php
        function bump(&$arr) { $arr[] = 99; }
        $e = [1];
        bump($e);
        echo count($e);
        "#,
        "2",
    );
}

// ---------------------------------------------------------------------------
// Hash-table behaviour
// ---------------------------------------------------------------------------

#[test]
fn test_lookup_after_deletion() {
    assert_output(
        r#"<?php
        $a = ["x" => 1, "y" => 2, "z" => 3];
        unset($a["y"]);
        echo $a["x"], $a["z"], isset($a["y"]) ? "set" : "gone";
        "#,
        "13gone",
    );
}

#[test]
fn test_delete_then_reinsert() {
    assert_output(
        r#"<?php
        $a = ["x" => 1];
        unset($a["x"]);
        $a["x"] = 42;
        echo $a["x"], "|", count($a);
        "#,
        "42|1",
    );
}

#[test]
fn test_many_keys_round_trip() {
    // Exercises the open-addressed index across several resize steps.
    let mut code = String::from("<?php\n$a = [];\n");
    for i in 0..500 {
        code.push_str(&format!("$a[\"k{i}\"] = {i};\n"));
    }
    code.push_str("$t = 0;\nfor ($i = 0; $i < 500; $i++) { $t += $a[\"k$i\"]; }\n");
    code.push_str("echo $t, \"|\", count($a);\n");
    let expected = format!("{}|500", (0..500).sum::<i64>());
    assert_output(&code, &expected);
}

#[test]
fn test_mixed_int_and_string_keys() {
    assert_output(
        r#"<?php
        $a = [];
        $a[0] = "zero";
        $a["k"] = "key";
        $a[2] = "two";
        echo $a[0], $a["k"], $a[2], "|", count($a);
        "#,
        "zerokeytwo|3",
    );
}

#[test]
fn test_int_and_string_key_do_not_collide() {
    // "5" and 5 are the same slot in PHP; "five" is not.
    assert_output(
        r#"<?php
        $a = [];
        $a[5] = "int";
        echo $a["5"], "|", isset($a["five"]) ? "set" : "gone";
        "#,
        "int|gone",
    );
}

#[test]
fn test_packed_list_append_and_read() {
    assert_output(
        r#"<?php
        $a = [];
        for ($i = 0; $i < 100; $i++) { $a[] = $i * 2; }
        $t = 0;
        foreach ($a as $v) { $t += $v; }
        echo $t, "|", count($a), "|", $a[50];
        "#,
        "9900|100|100",
    );
}

#[test]
fn test_unset_keeps_other_keys_addressable() {
    assert_output(
        r#"<?php
        $a = ["a" => 1, "b" => 2, "c" => 3, "d" => 4];
        unset($a["b"]);
        unset($a["d"]);
        echo $a["a"], $a["c"], "|", count($a);
        "#,
        "13|2",
    );
}

#[test]
fn test_foreach_over_string_keyed_array_keeps_order() {
    assert_output(
        r#"<?php
        $a = [];
        $a["z"] = 1;
        $a["a"] = 2;
        $a["m"] = 3;
        $out = "";
        foreach ($a as $k => $v) { $out .= $k; }
        echo $out;
        "#,
        "zam",
    );
}
