//! `calls` opcode handlers.!//! Opcode handlers for one family of the VM's instruction set.
//!
//! Part of `super::dispatch_handlers` — the dispatch table in
//! `crate::engine::vm::execute` calls these through that module, so each
//! family only needs to export its `execute_*` functions.
#![allow(unused_imports)]

use crate::engine::hash::{
    hash_add_or_update, hash_del, hash_del_index, hash_find, hash_find_str, hash_index_find,
};
use crate::engine::operators::{zval_get_bool, zval_get_double, zval_get_long, zval_get_string};
use crate::engine::string::string_init;
use crate::engine::types::{PhpArray, PhpObject, PhpType, PhpValue, Val};
use crate::engine::vm::args::make_bool;
use crate::engine::vm::class_methods;
use crate::engine::vm::execute_data::{
    clone_val, is_temp_ref, is_var_ref, resolve_operand, result_slot, ExecResult, ExecuteData,
};
use crate::engine::vm::opcodes::{Op, OpArray, Opcode};
/// Serialize a SimpleXMLElement PHP object back to XML string.
pub(super) fn call_magic_tostring(
    val: &Val,
    execute_data: &mut ExecuteData,
) -> Option<crate::engine::types::PhpString> {
    // Built-in classes with __toString handled directly
    if let PhpValue::Object(ref obj) = val.value
        && obj.class_name == "SimpleXMLElement"
    {
        return obj
            .properties
            .get("__text")
            .map(crate::engine::operators::zval_get_string);
    }
    if let PhpValue::Object(ref obj) = val.value
        && let Some(ce) = execute_data.class_table.get(&obj.class_name)
        && let Some(magic) = ce.methods.get("__toString")
    {
        let ops: Vec<Op> = magic
            .op_array
            .ops
            .iter()
            .map(|op| {
                Op::new(
                    op.opcode,
                    clone_val(&op.op1),
                    clone_val(&op.op2),
                    clone_val(&op.result),
                    op.extended_value,
                )
            })
            .collect();

        let saved_current_op = execute_data.current_op;
        let saved_op_array = execute_data.op_array.take();
        let saved_called_class = execute_data.called_class.clone();
        execute_data.called_class = Some(obj.class_name.clone());
        execute_data.set_var("this", clone_val(val));

        let mut method_op_array = OpArray::new(format!("{}::__toString", obj.class_name));
        method_op_array.ops = ops;
        let saved_try_depth = execute_data.try_stack.len();
        let (_status, return_val) =
            crate::engine::vm::execute::execute_ex_returning(execute_data, &std::sync::Arc::new(method_op_array));
        execute_data.op_array = saved_op_array;
        execute_data.current_op = saved_current_op;
        execute_data.called_class = saved_called_class;
        execute_data.try_stack.truncate(saved_try_depth);

        if let Some(ret) = return_val {
            return Some(crate::engine::operators::zval_get_string(&ret));
        }
    }
    None
}

fn resolve_include_path(path_str: &str, script_dir: Option<&str>) -> String {
    use std::path::Path;
    if path_str.starts_with('/') || (path_str.len() >= 2 && path_str.get(1..2) == Some(":")) {
        return path_str.to_string();
    }
    if let Ok(cwd) = std::env::current_dir() {
        let p = cwd.join(path_str);
        if p.is_file() {
            return p.to_string_lossy().into_owned();
        }
    }
    if let Some(dir) = script_dir {
        return Path::new(dir).join(path_str).to_string_lossy().into_owned();
    }
    path_str.to_string()
}

fn fcc_array_string_field(arr: &crate::engine::types::PhpArray, key: &str) -> Option<String> {
    let k = string_init(key, false);
    hash_find(arr, &k).map(|v| {
        crate::engine::operators::zval_get_string(v)
            .as_str()
            .to_string()
    })
}

fn try_invoke_first_class_callable(
    callable: &Val,
    args: Vec<Val>,
    arg_names: Vec<Option<String>>,
    arg_by_ref: Vec<bool>,
    execute_data: &mut ExecuteData,
) -> Result<Option<Val>, String> {
    if let PhpValue::Array(ref arr) = callable.value {
        let Some(kind) = fcc_array_string_field(arr, "type") else {
            return Ok(None);
        };
        return match kind.as_str() {
            "method" => {
                let method = fcc_array_string_field(arr, "method")
                    .ok_or_else(|| "Invalid method first-class callable".to_string())?;
                let k = string_init("object", false);
                let obj = hash_find(arr, &k).ok_or_else(|| {
                    "Invalid method first-class callable: missing object".to_string()
                })?;
                fcc_invoke_instance_method(
                    execute_data,
                    clone_val(obj),
                    &method,
                    args,
                    arg_names,
                    arg_by_ref,
                )
            }
            "static" => {
                let class = fcc_array_string_field(arr, "class")
                    .ok_or_else(|| "Invalid static first-class callable".to_string())?;
                let method = fcc_array_string_field(arr, "method")
                    .ok_or_else(|| "Invalid static first-class callable".to_string())?;
                fcc_invoke_static_method(execute_data, &class, &method, args, arg_names, arg_by_ref)
            }
            _ => Ok(None),
        };
    }

    if callable.get_type() != PhpType::Callable {
        return Ok(None);
    }

    let PhpValue::String(ref name) = callable.value else {
        return Ok(None);
    };
    let target = name.as_str();

    if let Some((class_name, method_name)) = target.split_once("::") {
        return fcc_invoke_static_method(
            execute_data,
            class_name,
            method_name,
            args,
            arg_names,
            arg_by_ref,
        );
    }

    let func_name = target.to_ascii_lowercase();
    if let Some(result) = crate::engine::vm::builtins::execute_builtin_function(&func_name, &args, execute_data)? {
        return Ok(Some(result));
    }

    Err(format!("Call to undefined function {target}()"))
}

fn fcc_invoke_static_method(
    execute_data: &mut ExecuteData,
    class_name: &str,
    method_name: &str,
    args: Vec<Val>,
    arg_names: Vec<Option<String>>,
    arg_by_ref: Vec<bool>,
) -> Result<Option<Val>, String> {
    let resolved_class = class_name.to_string();
    let method_info = crate::engine::vm::class_hierarchy::resolve_method(
        &execute_data.class_table,
        &resolved_class,
        method_name,
    );

    let Some(info) = method_info else {
        return Err(format!(
            "Call to undefined static method {resolved_class}::{method_name}()"
        ));
    };
    let params = info.params;
    let ops = info.ops;
    let oparray_filename = info.file_label;
    let variadic = info.variadic_param.clone();
    let ref_params = info.ref_params.clone();
    let param_defaults = info.param_defaults.clone();

    let saved_current_op = execute_data.current_op;
    let saved_op_array = execute_data.op_array.take();
    let saved_script_dir = execute_data.current_script_dir.clone();
    let saved_called_class = execute_data.called_class.clone();
    execute_data.called_class = Some(resolved_class);

    crate::engine::vm::args::bind_call_args(
        execute_data,
        &params,
        &args,
        &arg_names,
        variadic.as_deref(),
        &ref_params,
        &arg_by_ref,
        &param_defaults,
    );

    let saved_try_depth = execute_data.try_stack.len();
    let mut method_op_array = OpArray::with_capacity(ops.len(), oparray_filename);
    method_op_array.ops = ops;
    let (_status, return_val) =
        crate::engine::vm::execute::execute_ex_returning(execute_data, &std::sync::Arc::new(method_op_array));

    execute_data.op_array = saved_op_array;
    execute_data.current_op = saved_current_op;
    execute_data.current_script_dir = saved_script_dir;
    execute_data.called_class = saved_called_class;
    // An uncaught throw in the callable's frame: drop its try frames and
    // leave the exception pending — DoFCall re-dispatches it against this
    // frame via propagate_after_call.
    execute_data.try_stack.truncate(saved_try_depth);

    Ok(return_val.or_else(|| Some(Val::new(PhpValue::Long(0), PhpType::Null))))
}

fn fcc_invoke_instance_method(
    execute_data: &mut ExecuteData,
    obj_val: Val,
    method_name: &str,
    args: Vec<Val>,
    arg_names: Vec<Option<String>>,
    arg_by_ref: Vec<bool>,
) -> Result<Option<Val>, String> {
    let PhpValue::Object(ref obj) = obj_val.value else {
        return Err("First-class method callable requires an object".to_string());
    };
    let class_name = obj.class_name.clone();

    let method_info = crate::engine::vm::class_hierarchy::resolve_method(
        &execute_data.class_table,
        &class_name,
        method_name,
    );

    let Some(info) = method_info else {
        return Err(format!(
            "Call to undefined method {class_name}::{method_name}()"
        ));
    };
    let params = info.params;
    let ops = info.ops;
    let oparray_filename = info.file_label;
    let variadic = info.variadic_param.clone();
    let ref_params = info.ref_params.clone();
    let param_defaults = info.param_defaults.clone();

    let saved_current_op = execute_data.current_op;
    let saved_op_array = execute_data.op_array.take();
    let saved_script_dir = execute_data.current_script_dir.clone();
    let saved_called_class = execute_data.called_class.clone();
    execute_data.called_class = Some(class_name.clone());
    execute_data.set_var("this", clone_val(&obj_val));

    crate::engine::vm::args::bind_call_args(
        execute_data,
        &params,
        &args,
        &arg_names,
        variadic.as_deref(),
        &ref_params,
        &arg_by_ref,
        &param_defaults,
    );

    let saved_try_depth = execute_data.try_stack.len();
    let mut method_op_array = OpArray::with_capacity(ops.len(), oparray_filename);
    method_op_array.ops = ops;
    let (_status, return_val) =
        crate::engine::vm::execute::execute_ex_returning(execute_data, &std::sync::Arc::new(method_op_array));

    execute_data.op_array = saved_op_array;
    execute_data.current_op = saved_current_op;
    execute_data.current_script_dir = saved_script_dir;
    execute_data.called_class = saved_called_class;
    // An uncaught throw in the callable's frame: drop its try frames and
    // leave the exception pending — DoFCall re-dispatches it against this
    // frame via propagate_after_call.
    execute_data.try_stack.truncate(saved_try_depth);

    Ok(return_val.or_else(|| Some(Val::new(PhpValue::Long(0), PhpType::Null))))
}

pub fn execute_do_fcall(op: &Op, execute_data: &mut ExecuteData) -> Result<ExecResult, String> {
    let resolved_op1 = if is_var_ref(&op.op1) || is_temp_ref(&op.op1) {
        resolve_operand(&op.op1, execute_data)
    } else {
        clone_val(&op.op1)
    };
    let fcall_try_depth = execute_data.try_stack.len();

    // Magic method: __invoke for callable objects
    if let PhpValue::Object(ref obj) = resolved_op1.value
        && let Some(ce) = execute_data.class_table.get(&obj.class_name)
        && let Some(magic) = ce.methods.get("__invoke")
    {
        let params = magic.params.clone();
        let ops: Vec<Op> = magic
            .op_array
            .ops
            .iter()
            .map(|op| {
                Op::new(
                    op.opcode,
                    clone_val(&op.op1),
                    clone_val(&op.op2),
                    clone_val(&op.result),
                    op.extended_value,
                )
            })
            .collect();

        let saved_current_op = execute_data.current_op;
        let saved_op_array = execute_data.op_array.take();
        let saved_script_dir = execute_data.current_script_dir.clone();
        let saved_called_class = execute_data.called_class.clone();
        execute_data.called_class = Some(obj.class_name.clone());
        execute_data.set_var("this", clone_val(&resolved_op1));

        let (base, _names_base) = execute_data.call_arg_stack.pop().unwrap_or((0, 0));
        let args: Vec<Val> = execute_data.call_args.drain(base..).collect();
        for (i, param_name) in params.iter().enumerate() {
            if let Some(arg) = args.get(i) {
                execute_data.set_var(param_name, clone_val(arg));
            }
        }

        let mut method_op_array = OpArray::new(format!("{}::__invoke", obj.class_name));
        method_op_array.ops = ops;
        let saved_try_depth = execute_data.try_stack.len();
        let (_status, return_val) =
            crate::engine::vm::execute::execute_ex_returning(execute_data, &std::sync::Arc::new(method_op_array));
        execute_data.op_array = saved_op_array;
        execute_data.current_op = saved_current_op;
        execute_data.current_script_dir = saved_script_dir;
        execute_data.called_class = saved_called_class;
        if let Some(er) = crate::engine::vm::exception_dispatch::propagate_after_call(
            execute_data,
            saved_try_depth,
        ) {
            return Ok(er);
        }

        if let Some(slot) = result_slot(op) {
            if let Some(ret) = return_val {
                execute_data.set_temp(slot, ret);
            } else {
                execute_data.set_temp(slot, Val::new(PhpValue::Long(0), PhpType::Null));
            }
        }
        return Ok(ExecResult::Continue);
    }

    let (base, names_base) = execute_data.call_arg_stack.pop().unwrap_or((0, 0));
    let args: Vec<Val> = execute_data.call_args.drain(base..).collect();
    let arg_names: Vec<Option<String>> = execute_data.call_arg_names.drain(names_base..).collect();
    let arg_by_ref: Vec<bool> = execute_data.call_arg_by_ref.drain(base..).collect();

    // A first-class callable is an array or a `Callable`-typed value. Check
    // that *before* handing the arguments over: the helper takes them by
    // value, and cloning three vectors on every ordinary call was pure
    // overhead.
    let is_first_class_callable = matches!(resolved_op1.value, PhpValue::Array(_))
        || resolved_op1.get_type() == PhpType::Callable;
    if is_first_class_callable
        && let Some(result) = try_invoke_first_class_callable(
            &resolved_op1,
            args.clone(),
            arg_names.clone(),
            arg_by_ref.clone(),
            execute_data,
        )?
    {
        // A first-class callable (method string, closure, …) may have thrown.
        if let Some(er) = crate::engine::vm::exception_dispatch::propagate_after_call(
            execute_data,
            fcall_try_depth,
        ) {
            return Ok(er);
        }
        if let Some(slot) = result_slot(op) {
            execute_data.set_temp(slot, result);
        }
        return Ok(ExecResult::Continue);
    }

    let raw_name = crate::engine::operators::zval_get_string(&resolved_op1);
    let name_str = raw_name.as_str();
    // Function names are case-insensitive, but they are almost always
    // already lowercase — avoid allocating a lowercased copy for that case.
    let func_name: std::borrow::Cow<'_, str> = if name_str
        .bytes()
        .any(|b| b.is_ascii_uppercase())
    {
        std::borrow::Cow::Owned(name_str.to_ascii_lowercase())
    } else {
        std::borrow::Cow::Borrowed(name_str)
    };

    crate::engine::jit::increment_execution_counter(&func_name);

    // Builtins may re-enter the VM for user callbacks (call_user_func,
    // array_map, …). If such a callback threw uncaught, re-dispatch the
    // pending exception against this frame.
    //
    // The builtin dispatch is a ~290-arm string match, so skip it entirely
    // for user-defined functions — the membership test is a binary search.
    let builtin_try_depth = execute_data.try_stack.len();
    let fcall_result = if crate::engine::vm::builtins::is_builtin_function(&func_name) {
        crate::engine::vm::builtins::execute_builtin_function(&func_name, &args, execute_data)
    } else {
        Ok(None)
    };
    if let Some(er) =
        crate::engine::vm::exception_dispatch::propagate_after_call(execute_data, builtin_try_depth)
    {
        return Ok(er);
    }
    match fcall_result? {
        Some(result) => {
            if let Some(slot) = result_slot(op) {
                execute_data.set_temp(slot, result);
            }
            Ok(ExecResult::Continue)
        }
        None => {
            // A known builtin returning None is a void builtin (e.g. var_dump,
            // echo, unset) whose side effects already ran. Don't treat it as
            // "undefined" or fall through to user-function lookup.
            if crate::engine::vm::builtins::is_builtin_function(&func_name) {
                if let Some(slot) = result_slot(op) {
                    execute_data.set_temp(slot, Val::new(PhpValue::Long(0), PhpType::Null));
                }
                return Ok(ExecResult::Continue);
            }
            // User-defined function lookup (skip JIT fallback — generic JIT interpreter can loop)
            //
            // The function table is reached through a cheap `Arc` clone so
            // the compiled op array can be reused instead of deep-copied on
            // every call.
            // Scope the function-table handle: it must be dropped before the
            // call runs, because `include` merges into the table and needs
            // the `Arc` to be uniquely owned at that point.
            let func_op_array: Option<std::sync::Arc<crate::engine::vm::opcodes::OpArray>> = {
                let function_table = execute_data.function_table.clone();
                function_table
                    .as_deref()
                    .and_then(|ft| {
                        ft.downcast_ref::<crate::engine::compile::function_table::FunctionTable>()
                    })
                    .and_then(|ft| ft.lookup_function(&func_name))
                    .cloned()
            };

            if let Some(func_op_array) = func_op_array {
                // Extract param names from vars - optimized with capacity
                // Borrow the parameter names from the compiled op array
                // instead of allocating a `String` per parameter per call.
                let param_names: Vec<&str> = func_op_array
                    .vars
                    .iter()
                    .map(|v| {
                        if let PhpValue::String(ref s) = v.value {
                            let name = s.as_str();
                            name.strip_prefix('$').unwrap_or(name)
                        } else {
                            ""
                        }
                    })
                    .collect();
                let variadic_param = func_op_array.variadic_param.clone();
                let ref_params = func_op_array.ref_params.clone();

                // Generator function: return a Generator object instead of executing.
                // The generator stores the op_array and initial state; execution
                // begins on the first next()/rewind() call.
                if func_op_array.is_generator {
                    let mut gen_obj = crate::engine::types::PhpObject::new("Generator");
                    gen_obj.properties.insert(
                        "__op_array".to_string(),
                        Val::new(
                            PhpValue::Object(Box::new(crate::engine::types::PhpObject::new(
                                "__GeneratorOpArray",
                            ))),
                            PhpType::Object,
                        ),
                    );
                    // Store the op_array in the generator frames slot
                    let frame_idx = execute_data.fiber_frames.len();
                    // Save the generator's op_array and initial state in a FiberFrame
                    let gen_frame = crate::engine::vm::execute_data::FiberFrame {
                        // `Arc` clone — the frame keeps the op array alive
                        // while `param_names` still borrows from it.
                        op_array: func_op_array.clone(),
                        current_op: 0,
                        temp_vars: Vec::new(),
                        symbol_table: None,
                        call_args: args.clone(),
                        call_arg_stack: Vec::new(),
                        call_arg_names: arg_names.clone(),
                        call_arg_by_ref: arg_by_ref.clone(),
                        ref_caller_scope: None,
                        ref_param_bindings: std::collections::HashMap::new(),
                        global_imports: std::collections::HashSet::new(),
                        try_stack: Vec::new(),
                    };
                    execute_data.fiber_frames.push(gen_frame);
                    gen_obj.properties.insert(
                        "__frame_index".to_string(),
                        Val::new(PhpValue::Long(frame_idx as i64), PhpType::Long),
                    );
                    gen_obj.properties.insert(
                        "__state".to_string(),
                        Val::new(PhpValue::Long(0), PhpType::Long),
                    ); // 0=pending, 1=running, 2=suspended, 3=terminated
                    gen_obj.properties.insert(
                        "__current_value".to_string(),
                        Val::new(PhpValue::Long(0), PhpType::Null),
                    );
                    gen_obj.properties.insert(
                        "__current_key".to_string(),
                        Val::new(PhpValue::Long(0), PhpType::Null),
                    );
                    gen_obj.properties.insert(
                        "__return_value".to_string(),
                        Val::new(PhpValue::Long(0), PhpType::Null),
                    );
                    gen_obj.properties.insert(
                        "__send_value".to_string(),
                        Val::new(PhpValue::Long(0), PhpType::Null),
                    );
                    gen_obj.properties.insert(
                        "__param_names".to_string(),
                        Val::new(
                            PhpValue::String(Box::new(crate::engine::string::string_init(
                                &param_names
                                    .iter()
                                    .map(|n| n.to_string())
                                    .collect::<Vec<_>>()
                                    .join(","),
                                false,
                            ))),
                            PhpType::String,
                        ),
                    );
                    gen_obj.properties.insert(
                        "__variadic_param".to_string(),
                        Val::new(
                            PhpValue::String(Box::new(crate::engine::string::string_init(
                                variadic_param.as_deref().unwrap_or(""),
                                false,
                            ))),
                            PhpType::String,
                        ),
                    );
                    gen_obj.properties.insert(
                        "__ref_params".to_string(),
                        Val::new(
                            PhpValue::String(Box::new(crate::engine::string::string_init(
                                &ref_params
                                    .iter()
                                    .map(|b| if *b { "1" } else { "0" })
                                    .collect::<Vec<_>>()
                                    .join(","),
                                false,
                            ))),
                            PhpType::String,
                        ),
                    );
                    let gen_val = Val::new(PhpValue::Object(Box::new(gen_obj)), PhpType::Object);
                    if let Some(slot) = result_slot(op) {
                        execute_data.set_temp(slot, gen_val);
                    }
                    return Ok(ExecResult::Continue);
                }

                // Note: JIT compilation check removed to prevent deadlock

                // Save current execution state
                let saved_op = execute_data.current_op;
                let saved_op_array = execute_data.op_array.take();
                let saved_temps = std::mem::take(&mut execute_data.temp_vars);
                let saved_ref_caller_scope = execute_data.ref_caller_scope.take();
                let saved_symbol_table = execute_data.symbol_table.take();
                let saved_call_arg_stack = std::mem::take(&mut execute_data.call_arg_stack);
                let saved_call_args = std::mem::take(&mut execute_data.call_args);
                let saved_call_arg_names = std::mem::take(&mut execute_data.call_arg_names);
                let saved_call_arg_by_ref = std::mem::take(&mut execute_data.call_arg_by_ref);
                let saved_global_imports = std::mem::take(&mut execute_data.global_imports);
                let saved_ref_bindings = std::mem::take(&mut execute_data.ref_param_bindings);

                if execute_data.global_script_table.is_none()
                    && let Some(ref saved) = saved_symbol_table
                {
                    execute_data.global_script_table =
                        Some(crate::engine::vm::execute_data::ExecuteData::clone_php_array(saved));
                }

                execute_data.ref_caller_scope = saved_symbol_table;
                execute_data.symbol_table = Some(crate::engine::types::PhpArray::new());

                crate::engine::vm::args::bind_call_args(
                    execute_data,
                    &param_names,
                    &args,
                    &arg_names,
                    variadic_param.as_deref(),
                    &ref_params,
                    &arg_by_ref,
                    &func_op_array.param_defaults,
                );
                crate::engine::vm::args::apply_closure_captures(
                    execute_data,
                    &func_name,
                    &func_op_array.captures,
                );

                let saved_script_dir = execute_data.current_script_dir.clone();
                let saved_magic_dir = execute_data.constants.get("__DIR__").map(clone_val);
                let saved_magic_file = execute_data.constants.get("__FILE__").map(clone_val);
                let saved_try_depth = execute_data.try_stack.len();
                // Execute the function and capture return value
                let (_status, return_val) =
                    crate::engine::vm::execute::execute_ex_returning(execute_data, &func_op_array);

                // Restore execution state
                execute_data.symbol_table = execute_data.ref_caller_scope.take();
                if let Some(mut saved) = execute_data.symbol_table.take() {
                    execute_data.merge_globals_into(&mut saved);
                    execute_data.symbol_table = Some(saved);
                }
                execute_data.ref_caller_scope = saved_ref_caller_scope;
                execute_data.global_imports = saved_global_imports;
                execute_data.ref_param_bindings = saved_ref_bindings;
                execute_data.temp_vars = saved_temps;
                execute_data.op_array = saved_op_array;
                execute_data.current_op = saved_op;
                execute_data.call_arg_stack = saved_call_arg_stack;
                execute_data.call_args = saved_call_args;
                execute_data.call_arg_names = saved_call_arg_names;
                execute_data.call_arg_by_ref = saved_call_arg_by_ref;
                execute_data.current_script_dir = saved_script_dir;
                match saved_magic_dir {
                    Some(v) => {
                        execute_data.constants.insert("__DIR__".to_string(), v);
                    }
                    None => {
                        execute_data.constants.remove("__DIR__");
                    }
                }
                match saved_magic_file {
                    Some(v) => {
                        execute_data.constants.insert("__FILE__".to_string(), v);
                    }
                    None => {
                        execute_data.constants.remove("__FILE__");
                    }
                }

                // A throw in the callee with no local catch lands here.
                if let Some(er) = crate::engine::vm::exception_dispatch::propagate_after_call(
                    execute_data,
                    saved_try_depth,
                ) {
                    return Ok(er);
                }

                // Store return value in result temp slot
                if let Some(ret) = return_val
                    && let Some(slot) = result_slot(op)
                {
                    execute_data.set_temp(slot, ret);
                }

                return Ok(ExecResult::Continue);
            }

            eprintln!("Warning: Call to undefined function {}()", func_name);
            Ok(ExecResult::Continue)
        }
    }
}

pub fn execute_bind_global(op: &Op, execute_data: &mut ExecuteData) -> Result<ExecResult, String> {
    let name_val = resolve_operand(&op.op1, execute_data);
    let name = crate::engine::operators::zval_get_string(&name_val);
    execute_data.bind_global(name.as_str());
    Ok(ExecResult::Continue)
}

pub fn execute_init_fcall(_op: &Op, execute_data: &mut ExecuteData) -> Result<ExecResult, String> {
    execute_data.call_arg_stack.push((
        execute_data.call_args.len(),
        execute_data.call_arg_names.len(),
    ));
    Ok(ExecResult::Continue)
}

pub fn execute_send_val(op: &Op, execute_data: &mut ExecuteData) -> Result<ExecResult, String> {
    let val = resolve_operand(&op.op1, execute_data);
    execute_data.call_args.push(val);
    execute_data.call_arg_names.push(None);
    execute_data.call_arg_by_ref.push(false);
    Ok(ExecResult::Continue)
}

pub fn execute_send_var_ref(op: &Op, execute_data: &mut ExecuteData) -> Result<ExecResult, String> {
    execute_data.call_args.push(clone_val(&op.op1));
    execute_data.call_arg_names.push(None);
    execute_data.call_arg_by_ref.push(true);
    Ok(ExecResult::Continue)
}

pub fn execute_send_val_named(
    op: &Op,
    execute_data: &mut ExecuteData,
) -> Result<ExecResult, String> {
    let val = resolve_operand(&op.op1, execute_data);
    let name_val = resolve_operand(&op.op2, execute_data);
    let name = crate::engine::operators::zval_get_string(&name_val);
    execute_data.call_args.push(val);
    execute_data
        .call_arg_names
        .push(Some(name.as_str().to_string()));
    execute_data.call_arg_by_ref.push(false);
    Ok(ExecResult::Continue)
}

pub fn execute_include(op: &Op, execute_data: &mut ExecuteData) -> Result<ExecResult, String> {
    let path_val = resolve_operand(&op.op1, execute_data);
    let path = crate::engine::operators::zval_get_string(&path_val);
    let path_str = path.as_str();
    let resolved = resolve_include_path(path_str, execute_data.current_script_dir.as_deref());

    let is_once = op.extended_value == 2 || op.extended_value == 3;
    if is_once && execute_data.included_files.contains(&resolved) {
        return Ok(ExecResult::Continue);
    }
    match crate::engine::compile::compile_file_with_functions(&resolved) {
        Ok((included_op_array, included_ft)) => {
            execute_data.included_files.insert(resolved.clone());
            crate::engine::compile::function_table::merge_into_execute_data(
                execute_data,
                included_ft,
            );
            let saved_op_array = execute_data.op_array.take();
            let saved_current_op = execute_data.current_op;
            let saved_script_dir = execute_data.current_script_dir.clone();
            let saved_magic_dir = execute_data.constants.get("__DIR__").map(clone_val);
            let saved_magic_file = execute_data.constants.get("__FILE__").map(clone_val);
            let saved_try_depth = execute_data.try_stack.len();
            let result =
                crate::engine::vm::execute::execute_ex(execute_data, &std::sync::Arc::new(included_op_array));
            execute_data.op_array = saved_op_array;
            execute_data.current_op = saved_current_op;
            execute_data.current_script_dir = saved_script_dir;
            match saved_magic_dir {
                Some(v) => {
                    execute_data.constants.insert("__DIR__".to_string(), v);
                }
                None => {
                    execute_data.constants.remove("__DIR__");
                }
            }
            match saved_magic_file {
                Some(v) => {
                    execute_data.constants.insert("__FILE__".to_string(), v);
                }
                None => {
                    execute_data.constants.remove("__FILE__");
                }
            }
            // A throw inside the included file with no local catch lands here.
            if let Some(er) = crate::engine::vm::exception_dispatch::propagate_after_call(
                execute_data,
                saved_try_depth,
            ) {
                return Ok(er);
            }
            if result == crate::engine::types::PhpResult::Failure {
                return Err(format!("Failed to execute included file: {}", resolved));
            }
            Ok(ExecResult::Continue)
        }
        Err(e) => {
            if op.extended_value == 1 || op.extended_value == 3 {
                Err(format!("require({}): {}", resolved, e))
            } else {
                eprintln!("Warning: include({}): {}", resolved, e);
                Ok(ExecResult::Continue)
            }
        }
    }
}

