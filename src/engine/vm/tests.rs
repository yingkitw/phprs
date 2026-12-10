//! Unit tests for virtual machine

use crate::engine::types::{PhpResult, PhpType, PhpValue, Val};
use crate::engine::vm::{
    ExecuteData, Op, OpArray, Opcode, execute_ex, get_opcode_name, temp_var_ref, var_ref,
};

fn run_php_code(code: &str) -> (PhpResult, String) {
    // Output is thread-local, so parallel tests are safe without a global lock
    let (op_array, ft) =
        crate::engine::compile::compile_string_with_functions(code, "test.php").unwrap();
    crate::php::output::php_output_start().unwrap();
    let mut ed = ExecuteData::new();
    ed.function_table = Some(std::sync::Arc::new(ft));
    let result = execute_ex(&mut ed, &std::sync::Arc::new(op_array));
    let output = crate::php::output::php_output_end().unwrap();
    (result, output)
}

#[test]
fn test_compile_is_float_and_is_double_builtins() {
    let (r, out) = run_php_code(
        r#"<?php
echo (is_float(3.14) ? '1' : '0') . (is_double(3.14) ? '1' : '0');
echo (is_float(7) ? '1' : '0');
"#,
    );
    assert!(matches!(r, PhpResult::Success), "out={out:?}");
    assert!(
        out.starts_with("11") && out.contains('0'),
        "expected float=true and int=false, out={out:?}"
    );
}

#[test]
fn test_opcode_enum() {
    // Verify opcode enum values
    assert_eq!(Opcode::Nop as u8, 0);
    assert_eq!(Opcode::Add as u8, 1);
    assert_eq!(Opcode::Sub as u8, 2);
    assert_eq!(Opcode::Mul as u8, 3);
    assert_eq!(Opcode::Div as u8, 4);
    assert_eq!(Opcode::Assign as u8, 24);
}

#[test]
fn test_op_creation() {
    let op = Op::new(
        Opcode::Add,
        Val::new(PhpValue::Long(10), PhpType::Long),
        Val::new(PhpValue::Long(20), PhpType::Long),
        Val::new(PhpValue::Long(0), PhpType::Long),
        0,
    );

    assert_eq!(op.opcode, Opcode::Add);
    assert_eq!(op.extended_value, 0);
}

#[test]
fn test_op_array_new() {
    let op_array = OpArray::new("test.php".to_string());
    assert_eq!(op_array.ops.len(), 0);
    assert_eq!(op_array.filename, Some("test.php".to_string()));
}

#[test]
fn test_get_opcode_name() {
    assert_eq!(get_opcode_name(Opcode::Nop), "NOP");
    assert_eq!(get_opcode_name(Opcode::Add), "ADD");
    assert_eq!(get_opcode_name(Opcode::Sub), "SUB");
    assert_eq!(get_opcode_name(Opcode::Mul), "MUL");
    assert_eq!(get_opcode_name(Opcode::Div), "DIV");
}

#[test]
fn test_execute_empty() {
    let op_array = OpArray::new("test.php".to_string());
    let mut execute_data = ExecuteData::new();

    let result = execute_ex(&mut execute_data, &std::sync::Arc::new(op_array));
    // Empty op array should execute successfully
    assert!(matches!(result, PhpResult::Success));
}

#[test]
fn test_execute_data_creation() {
    let execute_data = ExecuteData::new();
    assert!(execute_data.op_array.is_none());
    assert_eq!(execute_data.current_op, 0);
}

#[test]
fn test_vm_assign_and_resolve_variable() {
    // $x = 42; — then verify $x is in symbol table
    let mut op_array = OpArray::new("test.php".to_string());
    let var_name = crate::engine::string::string_init("x", false);
    op_array.add_op(Op::new(
        Opcode::Assign,
        Val::new(PhpValue::String(Box::new(var_name)), PhpType::String),
        Val::new(PhpValue::Long(42), PhpType::Long),
        Val::new(PhpValue::Long(0), PhpType::Null),
        0,
    ));

    let mut ed = ExecuteData::new();
    let result = execute_ex(&mut ed, &std::sync::Arc::new(op_array));
    assert!(matches!(result, PhpResult::Success));
    // Verify variable is in symbol table
    let val = ed.get_var("x");
    assert_eq!(val.get_type(), PhpType::Long);
    if let PhpValue::Long(v) = val.value {
        assert_eq!(v, 42);
    } else {
        panic!("expected Long");
    }
}

#[test]
fn test_vm_add_with_temp_vars() {
    // temp[0] = 10 + 20 → echo temp[0]
    let mut op_array = OpArray::new("test.php".to_string());
    op_array.add_op(Op::new(
        Opcode::Add,
        Val::new(PhpValue::Long(10), PhpType::Long),
        Val::new(PhpValue::Long(20), PhpType::Long),
        temp_var_ref(0),
        0,
    ));
    op_array.add_op(Op::new(
        Opcode::Echo,
        temp_var_ref(0),
        Val::new(PhpValue::Long(0), PhpType::Null),
        Val::new(PhpValue::Long(0), PhpType::Null),
        0,
    ));

    crate::php::output::php_output_start().unwrap();
    let mut ed = ExecuteData::new();
    let result = execute_ex(&mut ed, &std::sync::Arc::new(op_array));
    let output = crate::php::output::php_output_end().unwrap();
    assert!(matches!(result, PhpResult::Success));
    assert_eq!(output, "30");
}

#[test]
fn test_vm_variable_in_expression() {
    // Test: $a = 5; $b = 3; echo $a + $b;
    let mut op_array = OpArray::new("test.php".to_string());
    let var_a = crate::engine::string::string_init("a", false);
    let var_b = crate::engine::string::string_init("b", false);
    // ASSIGN $a = 5
    op_array.add_op(Op::new(
        Opcode::Assign,
        Val::new(PhpValue::String(Box::new(var_a)), PhpType::String),
        Val::new(PhpValue::Long(5), PhpType::Long),
        Val::new(PhpValue::Long(0), PhpType::Null),
        0,
    ));
    // ASSIGN $b = 3
    op_array.add_op(Op::new(
        Opcode::Assign,
        Val::new(PhpValue::String(Box::new(var_b)), PhpType::String),
        Val::new(PhpValue::Long(3), PhpType::Long),
        Val::new(PhpValue::Long(0), PhpType::Null),
        0,
    ));
    // ADD var_ref("a") + var_ref("b") → temp[0]
    op_array.add_op(Op::new(
        Opcode::Add,
        var_ref("a"),
        var_ref("b"),
        temp_var_ref(0),
        0,
    ));
    // ECHO temp[0]
    op_array.add_op(Op::new(
        Opcode::Echo,
        temp_var_ref(0),
        Val::new(PhpValue::Long(0), PhpType::Null),
        Val::new(PhpValue::Long(0), PhpType::Null),
        0,
    ));

    crate::php::output::php_output_start().unwrap();
    let mut ed = ExecuteData::new();
    let result = execute_ex(&mut ed, &std::sync::Arc::new(op_array));
    let output = crate::php::output::php_output_end().unwrap();
    assert!(matches!(result, PhpResult::Success));
    assert_eq!(output, "8");
}

#[test]
fn test_vm_builtin_strlen() {
    // InitFCall; SendVal "hello"; DoFCall strlen → temp[0]; Echo temp[0]
    let mut op_array = OpArray::new("test.php".to_string());
    let zero = || Val::new(PhpValue::Long(0), PhpType::Null);
    // InitFCall
    op_array.add_op(Op::new(Opcode::InitFCall, zero(), zero(), zero(), 0));
    // SendVal "hello"
    let hello = crate::engine::string::string_init("hello", false);
    op_array.add_op(Op::new(
        Opcode::SendVal,
        Val::new(PhpValue::String(Box::new(hello)), PhpType::String),
        zero(),
        zero(),
        0,
    ));
    // DoFCall strlen → temp[0]
    let fname = crate::engine::string::string_init("strlen", false);
    op_array.add_op(Op::new(
        Opcode::DoFCall,
        Val::new(PhpValue::String(Box::new(fname)), PhpType::String),
        zero(),
        temp_var_ref(0),
        0,
    ));
    // Echo temp[0]
    op_array.add_op(Op::new(Opcode::Echo, temp_var_ref(0), zero(), zero(), 0));

    crate::php::output::php_output_start().unwrap();
    let mut ed = ExecuteData::new();
    let result = execute_ex(&mut ed, &std::sync::Arc::new(op_array));
    let output = crate::php::output::php_output_end().unwrap();
    assert!(matches!(result, PhpResult::Success));
    assert_eq!(output, "5");
}

#[test]
fn test_compile_and_execute_variable_arithmetic() {
    let code = r#"<?php
$x = 10;
$y = 20;
echo $x + $y;
"#;
    let (result, output) = run_php_code(code);
    assert!(matches!(result, PhpResult::Success));
    assert_eq!(output, "30");
}

#[test]
fn test_compile_and_execute_function_call() {
    let code = r#"<?php
echo strlen("hello world");
"#;
    let (result, output) = run_php_code(code);
    assert!(matches!(result, PhpResult::Success));
    assert_eq!(output, "11");
}

#[test]
fn test_pass_by_reference_parameter() {
    let code = r#"<?php
function inc(&$n) {
    $n = $n + 1;
}
$x = 5;
inc($x);
echo $x;
"#;
    let (result, output) = run_php_code(code);
    assert!(matches!(result, PhpResult::Success), "output={output:?}");
    assert_eq!(output, "6");
}

#[test]
fn test_compile_and_execute_strtoupper() {
    let code = r#"<?php
echo strtoupper("php-rs");
"#;
    let (result, output) = run_php_code(code);
    assert!(matches!(result, PhpResult::Success));
    assert_eq!(output, "PHP-RS");
}

#[test]
fn test_compile_and_execute_complex_expression() {
    let code = r#"<?php
$a = 5;
$b = 3;
$c = $a * $b + 2;
echo $c;
"#;
    let (result, output) = run_php_code(code);
    assert!(matches!(result, PhpResult::Success));
    assert_eq!(output, "17");
}

#[test]
fn test_compile_and_execute_string_interpolation() {
    let code = "<?php\n$name = \"World\";\necho \"Hello $name!\";\n";
    let (result, output) = run_php_code(code);
    assert!(matches!(result, PhpResult::Success));
    assert_eq!(output, "Hello World!");
}

#[test]
fn test_compile_and_execute_concat_operator() {
    let code = "<?php\necho \"a\" . \" \" . \"b\";\n";
    let (result, output) = run_php_code(code);
    assert!(matches!(result, PhpResult::Success));
    assert_eq!(output, "a b");
}

#[test]
fn test_compile_and_execute_parenthesized_expr() {
    let code = "<?php\n$x = 2;\n$y = 3;\necho ($x + $y) * 4;\n";
    let (result, output) = run_php_code(code);
    assert!(matches!(result, PhpResult::Success));
    assert_eq!(output, "20");
}

#[test]
fn test_compile_and_execute_function_call_statement() {
    let code = "<?php\n$x = 42;\nvar_dump($x);\n";
    let (result, output) = run_php_code(code);
    assert!(matches!(result, PhpResult::Success));
    assert_eq!(output, "int(42)\n");
}

#[test]
fn test_compile_and_execute_concat_with_function() {
    let code = "<?php\necho strlen(\"hello\") . \" chars\";\n";
    let (result, output) = run_php_code(code);
    assert!(matches!(result, PhpResult::Success));
    assert_eq!(output, "5 chars");
}

#[test]
fn test_compile_and_execute_indexed_array() {
    let code = "<?php\n$arr = [10, 20, 30];\necho count($arr);\n";
    let (result, output) = run_php_code(code);
    assert!(matches!(result, PhpResult::Success));
    assert_eq!(output, "3");
}

#[test]
fn test_compile_and_execute_assoc_array() {
    let code = "<?php\n$m = [\"a\" => \"hello\", \"b\" => \"world\"];\necho count($m);\n";
    let (result, output) = run_php_code(code);
    assert!(matches!(result, PhpResult::Success));
    assert_eq!(output, "2");
}

#[test]
fn test_compile_and_execute_array_access() {
    let code = "<?php\n$arr = [10, 20, 30];\necho $arr[0] . \" \" . $arr[2];\n";
    let (result, output) = run_php_code(code);
    assert!(matches!(result, PhpResult::Success));
    assert_eq!(output, "10 30");
}

#[test]
fn test_compile_and_execute_assoc_array_access() {
    let code = "<?php\n$m = [\"x\" => \"hello\"];\necho $m[\"x\"];\n";
    let (result, output) = run_php_code(code);
    assert!(matches!(result, PhpResult::Success));
    assert_eq!(output, "hello");
}

#[test]
fn test_compile_and_execute_function_result_array_access() {
    let code = "<?php\nfunction values() { return [\"x\" => \"hello\"]; }\necho values()[\"x\"] . (values())[\"x\"];\n";
    let (result, output) = run_php_code(code);
    assert!(matches!(result, PhpResult::Success));
    assert_eq!(output, "hellohello");
}

#[test]
fn test_compile_and_execute_long_array_empty() {
    let code = "<?php\n$a = array();\necho count($a);\n";
    let (result, output) = run_php_code(code);
    assert!(matches!(result, PhpResult::Success));
    assert_eq!(output, "0");
}

#[test]
fn test_compile_and_execute_long_array_indexed() {
    let code = "<?php\n$a = array(10, 20);\necho $a[0] + $a[1];\n";
    let (result, output) = run_php_code(code);
    assert!(matches!(result, PhpResult::Success));
    assert_eq!(output, "30");
}

#[test]
fn test_compile_and_execute_long_array_assoc() {
    let code = "<?php\n$m = array(\"a\" => \"x\", \"b\" => \"y\");\necho $m[\"a\"] . $m[\"b\"];\n";
    let (result, output) = run_php_code(code);
    assert!(matches!(result, PhpResult::Success));
    assert_eq!(output, "xy");
}

#[test]
fn test_compile_and_execute_ternary() {
    let code = "<?php\n$x = 10;\n$y = $x > 5 ? 'big' : 'small';\necho $y;\n";
    let (result, output) = run_php_code(code);
    assert!(matches!(result, PhpResult::Success));
    assert_eq!(output, "big");
}

#[test]
fn test_compile_and_execute_ternary_false() {
    let code = "<?php\n$x = 2;\n$y = $x > 5 ? 'big' : 'small';\necho $y;\n";
    let (result, output) = run_php_code(code);
    assert!(matches!(result, PhpResult::Success));
    assert_eq!(output, "small");
}

#[test]
fn test_compile_and_execute_null_coalesce() {
    let code = "<?php\n$x = null;\n$y = $x ?? 'default';\necho $y;\n";
    let (result, output) = run_php_code(code);
    assert!(matches!(result, PhpResult::Success));
    assert_eq!(output, "default");
}

#[test]
fn test_compile_and_execute_null_coalesce_non_null() {
    let code = "<?php\n$x = 'hello';\n$y = $x ?? 'default';\necho $y;\n";
    let (result, output) = run_php_code(code);
    assert!(matches!(result, PhpResult::Success));
    assert_eq!(output, "hello");
}

#[test]
fn test_compile_and_execute_closure_basic() {
    let code = "<?php\n$greet = function() { echo 'hi'; };\n$greet();\n";
    let (result, output) = run_php_code(code);
    assert!(matches!(result, PhpResult::Success));
    assert_eq!(output, "hi");
}

#[test]
fn test_compile_and_execute_closure_with_args() {
    let code = "<?php\n$add = function($a, $b) { echo $a + $b; };\n$add(3, 4);\n";
    let (result, output) = run_php_code(code);
    assert!(matches!(result, PhpResult::Success));
    assert_eq!(output, "7");
}

#[test]
fn test_compile_and_execute_function_return() {
    let code = "<?php\nfunction double($x) { return $x * 2; }\necho double(5);\n";
    let (result, output) = run_php_code(code);
    assert!(matches!(result, PhpResult::Success));
    assert_eq!(output, "10");
}

#[test]
fn test_compile_and_execute_typed_function() {
    let code = "<?php\nfunction add(int $a, int $b): int { return $a + $b; }\necho add(3, 4);\n";
    let (result, output) = run_php_code(code);
    assert!(matches!(result, PhpResult::Success));
    assert_eq!(output, "7");
}

#[test]
fn test_compile_and_execute_typed_closure() {
    let code = "<?php\n$fn = function(string $s): string { return $s; };\necho $fn('hello');\n";
    let (result, output) = run_php_code(code);
    assert!(matches!(result, PhpResult::Success));
    assert_eq!(output, "hello");
}

#[test]
fn test_compile_namespace_and_use() {
    let code = "<?php\nnamespace App\\Models;\nuse App\\Services\\Logger as Log;\necho 'ok';\n";
    let (result, output) = run_php_code(code);
    assert!(matches!(result, PhpResult::Success));
    assert_eq!(output, "ok");
}

#[test]
fn test_compile_trait_definition() {
    // Trait definition should parse without error
    let code =
        "<?php\ntrait Greetable {\n  public function greet() { echo 'hello'; }\n}\necho 'ok';\n";
    let (result, output) = run_php_code(code);
    assert!(matches!(result, PhpResult::Success));
    assert_eq!(output, "ok");
}

#[test]
fn test_compile_trait_use_in_class() {
    let code = "<?php\ntrait Greetable {\n  public function greet() { echo 'hi'; }\n}\nclass Person {\n  use Greetable;\n}\n$p = new Person();\n$p->greet();\n";
    let (result, output) = run_php_code(code);
    assert!(matches!(result, PhpResult::Success));
    assert_eq!(output, "hi");
}

#[test]
fn test_compile_match_expression() {
    let code = "<?php\n$val = 2;\n$result = match($val) { 1 => 'one', 2 => 'two', default => 'other', };\necho $result;\n";
    let (result, output) = run_php_code(code);
    assert!(matches!(result, PhpResult::Success));
    assert_eq!(output, "two");
}

#[test]
fn test_compile_attributes() {
    let code = "<?php\n#[Example]\nfunction demo() { return 'ok'; }\necho demo();\n";
    let (result, output) = run_php_code(code);
    assert!(matches!(result, PhpResult::Success));
    assert_eq!(output, "ok");
}

#[test]
fn test_compile_yield_statement() {
    let code =
        "<?php\nfunction gen() { yield 3; }\n$g = gen();\n$g->rewind();\necho $g->current();\n";
    let (result, output) = run_php_code(code);
    assert!(matches!(result, PhpResult::Success));
    assert_eq!(output, "3");
}

#[test]
fn test_compile_match_expression_complex() {
    let code = "<?php\n$val = 5;\n$base = 2;\n$result = match($val + 1) { 3 => 'low', 6 => 'ok', default => 'high', };\necho $result;\n";
    let (result, output) = run_php_code(code);
    assert!(matches!(result, PhpResult::Success));
    assert_eq!(output, "ok");
}

#[test]
fn test_compile_attributes_on_class_and_method() {
    let code = "<?php\n#[Entity]\nclass User {\n  #[Column]\n  public function name() { return 'alice'; }\n}\n$u = new User();\necho $u->name();\n";
    let (result, output) = run_php_code(code);
    assert!(matches!(result, PhpResult::Success));
    assert_eq!(output, "alice");
}

#[test]
fn test_compile_generator_multiple_yields() {
    let code = "<?php\nfunction gen() { yield 1; yield 2; yield 3; }\n$g = gen();\n$g->rewind();\n$g->next();\necho $g->current();\n";
    let (result, output) = run_php_code(code);
    assert!(matches!(result, PhpResult::Success));
    assert_eq!(output, "2");
}

#[test]
fn test_builtin_call_inside_user_function() {
    let code = "<?php\nfunction test() { return strlen('hi'); }\necho test();\n";
    let (result, output) = run_php_code(code);
    assert!(matches!(result, PhpResult::Success));
    assert_eq!(output, "2");
}

#[test]
fn test_builtin_call_inside_user_function_via_compile_file() {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/udf_strlen.php");
    let (op_array, ft) = crate::engine::compile::compile_file_with_functions(path).unwrap();
    crate::php::output::php_output_start().unwrap();
    let mut ed = ExecuteData::new();
    ed.function_table = Some(std::sync::Arc::new(ft));
    let result = execute_ex(&mut ed, &std::sync::Arc::new(op_array));
    let output = crate::php::output::php_output_end().unwrap();
    assert!(matches!(result, crate::engine::types::PhpResult::Success));
    assert_eq!(output, "1\ndone\n");
}

#[test]
fn test_global_statement_in_user_function() {
    let code = "<?php\n$count = 0;\nfunction bump() {\n  global $count;\n  $count = $count + 1;\n}\nbump();\nbump();\necho $count;\n";
    let (result, output) = run_php_code(code);
    assert!(matches!(result, PhpResult::Success));
    assert_eq!(output, "2");
}

#[test]
fn test_foreach_key_value() {
    let code = "<?php\n$items = array('a' => 1, 'b' => 2);\n$out = '';\nforeach ($items as $k => $v) {\n  $out = $out . $k . ':' . $v . ',';\n}\necho $out;\n";
    let (result, output) = run_php_code(code);
    assert!(matches!(result, PhpResult::Success));
    assert_eq!(output, "a:1,b:2,");
}

#[test]
fn test_chained_array_assign_dim() {
    let code =
        "<?php\n$root = array();\n$root['outer']['inner'] = 'ok';\necho $root['outer']['inner'];\n";
    let (result, output) = run_php_code(code);
    assert!(matches!(result, PhpResult::Success));
    assert_eq!(output, "ok");
}

#[test]
fn test_obj_prop_chained_assign_dim() {
    let code = r#"<?php
class Box {
    public $data;
}
$b = new Box();
$b->data = array();
$b->data['outer']['inner'] = 'ok';
echo $b->data['outer']['inner'];
"#;
    let (result, output) = run_php_code(code);
    assert!(matches!(result, PhpResult::Success));
    assert_eq!(output, "ok");
}

#[test]
fn test_this_prop_assign_in_method() {
    let code = r#"<?php
class Box {
    public $x;
    function set() {
        $this->x = 'v';
    }
}
$b = new Box();
$b->set();
echo $b->x;
"#;
    let (result, output) = run_php_code(code);
    assert!(matches!(result, PhpResult::Success));
    assert_eq!(output, "v");
}

#[test]
fn test_class_property_default_array() {
    let code = r#"<?php
class Box {
    public $data = array();
}
$b = new Box();
$b->data['k'] = 'v';
echo $b->data['k'];
"#;
    let (result, output) = run_php_code(code);
    assert!(matches!(result, PhpResult::Success));
    assert_eq!(output, "v");
}

#[test]
fn test_this_prop_assign_dim_in_method() {
    let code = r#"<?php
class Box {
    public $data = array();
    function set() {
        $this->data['k'] = 'v';
    }
}
$b = new Box();
$b->set();
echo $b->data['k'];
"#;
    let (result, output) = run_php_code(code);
    assert!(matches!(result, PhpResult::Success));
    assert_eq!(output, "v");
}

#[test]
fn test_array_append_assign() {
    let code = "<?php\n$list = array();\n$list[] = 'first';\n$list[] = 'second';\necho $list[0] . $list[1];\n";
    let (result, output) = run_php_code(code);
    assert!(matches!(result, PhpResult::Success));
    assert_eq!(output, "firstsecond");
}

#[test]
fn test_assign_after_nested_user_function_calls() {
    let code = r#"<?php
function f() { return "OK"; }
function outer() { g(); }
function g() { h(); }
function h() { return 1; }
outer();
$x = f();
echo $x;
"#;
    let (result, output) = run_php_code(code);
    assert!(matches!(result, PhpResult::Success), "output={output:?}");
    assert_eq!(output, "OK");
}
