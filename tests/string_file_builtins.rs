//! Wiring for `str_pad` / `str_shuffle` / `file_put_contents` / `basename`
//! (TODO item 6): the first two were registered but had no dispatch arms;
//! the last two existed as helpers in `src/php/filesystem.rs` but were never
//! exposed as builtins.

use phprs::engine::compile::compile_string_with_functions;
use phprs::engine::types::PhpResult;
use phprs::engine::vm::{ExecuteData, execute_ex};
use std::sync::Arc;

fn run_php(code: &str) -> Result<(PhpResult, String), String> {
    let (op_array, ft) = compile_string_with_functions(code, "string_file_test.php")?;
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

// --- str_pad ---------------------------------------------------------------

#[test]
fn test_str_pad_right_default() {
    let (r, out) = run_php(r#"<?php echo str_pad("ab", 5);"#).expect("compile+run");
    assert_success(&r, &out);
    assert_eq!(out, "ab   ");
}

#[test]
fn test_str_pad_custom_pad_string() {
    let (r, out) = run_php(r#"<?php echo str_pad("ab", 7, "xy");"#).expect("compile+run");
    assert_success(&r, &out);
    assert_eq!(out, "abxyxyx");
}

#[test]
fn test_str_pad_left_and_both() {
    // STR_PAD_LEFT = 0, STR_PAD_RIGHT = 1, STR_PAD_BOTH = 2
    let (r, out) = run_php(
        r#"<?php echo str_pad("ab", 5, "-", 0), "|", str_pad("ab", 6, "-", 2);"#,
    )
    .expect("compile+run");
    assert_success(&r, &out);
    assert_eq!(out, "---ab|--ab--");
}

#[test]
fn test_str_pad_shorter_length_returns_input() {
    let (r, out) = run_php(r#"<?php echo str_pad("abcdef", 3, "x");"#).expect("compile+run");
    assert_success(&r, &out);
    assert_eq!(out, "abcdef");
}

// --- str_shuffle -----------------------------------------------------------

#[test]
fn test_str_shuffle_preserves_chars() {
    let (r, out) = run_php(
        r#"<?php
$s = str_shuffle("abcdef");
echo strlen($s), "|";
$count = 0;
foreach (str_split("abcdef") as $c) {
    if (str_contains($s, $c)) { $count = $count + 1; }
}
echo $count;
"#,
    )
    .expect("compile+run");
    assert_success(&r, &out);
    assert_eq!(out, "6|6");
}

#[test]
fn test_str_shuffle_empty_and_single() {
    let (r, out) = run_php(r#"<?php echo "[", str_shuffle(""), "][", str_shuffle("a"), "]";"#)
        .expect("compile+run");
    assert_success(&r, &out);
    assert_eq!(out, "[][a]");
}

// --- file_put_contents -----------------------------------------------------

#[test]
fn test_file_put_contents_write_and_read_back() {
    let dir = std::env::temp_dir().join(format!("phprs_fpc_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("out.txt");
    let path = file.to_string_lossy().to_string();
    let code = format!(
        r#"<?php
$n = file_put_contents("{path}", "hello");
echo $n, "|", file_get_contents("{path}");
"#
    );
    let (r, out) = run_php(&code).expect("compile+run");
    assert_success(&r, &out);
    assert_eq!(out, "5|hello");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn test_file_put_contents_append_flag() {
    // FILE_APPEND = 8
    let dir = std::env::temp_dir().join(format!("phprs_fpca_{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("out.txt");
    let path = file.to_string_lossy().to_string();
    let code = format!(
        r#"<?php
file_put_contents("{path}", "one");
file_put_contents("{path}", "two", 8);
echo file_get_contents("{path}");
"#
    );
    let (r, out) = run_php(&code).expect("compile+run");
    assert_success(&r, &out);
    assert_eq!(out, "onetwo");
    let _ = std::fs::remove_dir_all(&dir);
}

// --- basename --------------------------------------------------------------

#[test]
fn test_basename_basic_and_suffix() {
    let (r, out) = run_php(
        r#"<?php echo basename("/a/b/c.php"), "|", basename("/a/b/c.php", ".php"), "|", basename("noext");"#,
    )
    .expect("compile+run");
    assert_success(&r, &out);
    assert_eq!(out, "c.php|c|noext");
}
