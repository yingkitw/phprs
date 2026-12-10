//! `methods` opcode handlers.!//! Opcode handlers for one family of the VM's instruction set.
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
pub fn execute_init_method_call(
    _op: &Op,
    execute_data: &mut ExecuteData,
) -> Result<ExecResult, String> {
    execute_data.call_arg_stack.push((
        execute_data.call_args.len(),
        execute_data.call_arg_names.len(),
    ));
    Ok(ExecResult::Continue)
}

pub fn execute_do_method_call(
    op: &Op,
    execute_data: &mut ExecuteData,
) -> Result<ExecResult, String> {
    let method_name_val = resolve_operand(&op.op1, execute_data);
    let method_name = crate::engine::operators::zval_get_string(&method_name_val);
    let obj_val = resolve_operand(&op.op2, execute_data);

    if let PhpValue::Object(ref obj) = obj_val.value {
        let class_name = obj.class_name.clone();

        // Built-in Throwable getters: $e->getMessage(), getCode(), …
        if crate::engine::vm::exception_dispatch::is_standard_throwable(&class_name)
            && crate::engine::vm::exception_dispatch::execute_throwable_getter(
                &class_name,
                method_name.as_str(),
                &obj_val,
            )
            .map(|getter_result| {
                if let Some(slot) = result_slot(op) {
                    execute_data.set_temp(slot, getter_result);
                }
                true
            })
            .unwrap_or(false)
        {
            let (base, _names_base) = execute_data.call_arg_stack.pop().unwrap_or((0, 0));
            execute_data.call_args.drain(base..);
            return Ok(ExecResult::Continue);
        }

        // Handle built-in reflection classes
        // Built-in class methods live in their own modules; the registry
        // dispatches to whichever one owns the receiver's class. A handler
        // that does not implement the requested method returns `None`, and
        // the call falls through to the user-defined method lookup below.
        {
            let receiver_slot = super::arrays::temp_slot_index(&op.op2);
            let receiver_var = super::arrays::var_ref_name(&op.op2);
            let mut call = crate::engine::vm::class_methods::MethodCall {
                method: method_name.as_str(),
                receiver: &obj_val,
                vm: execute_data,
                receiver_slot,
                receiver_var,
                result_slot: result_slot(op),
            };
            if let Some(result) = crate::engine::vm::class_methods::dispatch(&mut call) {
                return result;
            }
        }
        // Extract method info (owned copies to avoid borrow conflict).
        // Resolution walks the class, then its parent chain, then its
        // interfaces, so inherited and interface-provided methods are found.
        let method_info: Option<crate::engine::vm::class_hierarchy::MethodInfo> =
            crate::engine::vm::class_hierarchy::resolve_method(
                &execute_data.class_table,
                &class_name,
                method_name.as_str(),
            );

        if let Some(info) = method_info {
            let params = info.params;
            let ops = info.ops;
            let oparray_filename = info.file_label;
            let saved_current_op = execute_data.current_op;
            let saved_op_array = execute_data.op_array.take();
            let saved_script_dir = execute_data.current_script_dir.clone();
            let saved_magic_dir = execute_data.constants.get("__DIR__").map(clone_val);
            let saved_magic_file = execute_data.constants.get("__FILE__").map(clone_val);
            let saved_called_class = execute_data.called_class.clone();
            execute_data.called_class = Some(class_name.clone());
            // Set up $this
            execute_data.set_var("this", clone_val(&obj_val));

            // Set up method parameters (supports named args and variadic)
            let (base, names_base) = execute_data.call_arg_stack.pop().unwrap_or((0, 0));
            let args: Vec<Val> = execute_data.call_args.drain(base..).collect();
            let arg_names: Vec<Option<String>> =
                execute_data.call_arg_names.drain(names_base..).collect();
            let arg_by_ref: Vec<bool> = execute_data.call_arg_by_ref.drain(base..).collect();
            let variadic = info.variadic_param.clone();
            let ref_params = info.ref_params.clone();
            crate::engine::vm::args::bind_call_args(
                execute_data,
                &params,
                &args,
                &arg_names,
                variadic.as_deref(),
                &ref_params,
                &arg_by_ref,
                &info.param_defaults,
            );

            // Execute method
            let mut method_op_array = OpArray::with_capacity(ops.len(), oparray_filename);
            method_op_array.ops = ops;
            let saved_try_depth = execute_data.try_stack.len();
            let (_status, return_val) =
                crate::engine::vm::execute::execute_ex_returning(execute_data, &std::sync::Arc::new(method_op_array));
            execute_data.op_array = saved_op_array;
            execute_data.current_op = saved_current_op;
            execute_data.current_script_dir = saved_script_dir;
            execute_data.called_class = saved_called_class;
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
            if let Some(er) = crate::engine::vm::exception_dispatch::propagate_after_call(
                execute_data,
                saved_try_depth,
            ) {
                return Ok(er);
            }

            // Copy modified $this back to the original object location (objects are reference-like in PHP)
            let this_val = execute_data.get_var("this");
            if let PhpValue::Object(_) = this_val.value {
                if is_temp_ref(&op.op2) {
                    if let PhpValue::Long(slot_idx) = op.op2.value {
                        execute_data.set_temp(slot_idx as usize, this_val);
                    }
                } else if is_var_ref(&op.op2)
                    && let PhpValue::String(ref s) = op.op2.value
                {
                    let vname = s.as_str();
                    let name = vname.strip_prefix('$').unwrap_or(vname);
                    execute_data.set_var(name, this_val);
                }
            }

            // Store return value
            if let Some(slot) = result_slot(op) {
                if let Some(ret) = return_val {
                    execute_data.set_temp(slot, ret);
                } else {
                    execute_data.set_temp(slot, Val::new(PhpValue::Long(0), PhpType::Null));
                }
            }
            return Ok(ExecResult::Continue);
        }

        // Method not found — try __call magic method. Never for
        // `__construct`: `new X()` must not invoke `__call` when the class
        // has no user-declared constructor, and running it here would let the
        // callee's temporaries clobber the not-yet-assigned NewObj result.
        let magic_info = if method_name.as_str() == "__construct" {
            None
        } else {
            execute_data
                .class_table
                .get(&class_name)
                .and_then(|ce| ce.methods.get("__call"))
                .map(|m| {
                    let params = m.params.clone();
                    let ops: Vec<Op> = m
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
                    let file_label = m
                        .op_array
                        .filename
                        .clone()
                        .filter(|f| !f.is_empty())
                        .unwrap_or_else(|| format!("{}::__call", class_name));
                    (params, ops, file_label)
                })
        };

        if let Some((params, ops, oparray_filename)) = magic_info {
            let saved_current_op = execute_data.current_op;
            let saved_op_array = execute_data.op_array.take();
            let saved_script_dir = execute_data.current_script_dir.clone();
            let saved_magic_dir = execute_data.constants.get("__DIR__").map(clone_val);
            let saved_magic_file = execute_data.constants.get("__FILE__").map(clone_val);
            let saved_called_class = execute_data.called_class.clone();
            execute_data.called_class = Some(class_name.clone());
            execute_data.set_var("this", clone_val(&obj_val));

            // Drain args now that we know __call is going to consume them.
            let (base, names_base) = execute_data.call_arg_stack.pop().unwrap_or((0, 0));
            let args: Vec<Val> = execute_data.call_args.drain(base..).collect();
            let _arg_names: Vec<Option<String>> =
                execute_data.call_arg_names.drain(names_base..).collect();

            let name_val = Val::new(
                PhpValue::String(Box::new(crate::engine::string::string_init(
                    method_name.as_str(),
                    false,
                ))),
                PhpType::String,
            );
            let mut arr = crate::engine::types::PhpArray::new();
            for (i, arg) in args.iter().enumerate() {
                let _ = crate::engine::hash::hash_add_or_update(
                    &mut arr,
                    None,
                    i as u64,
                    clone_val(arg),
                    0,
                );
            }
            arr.n_next_free_element = args.len() as i64;
            let args_val = Val::new(PhpValue::Array(Box::new(arr)), PhpType::Array);
            crate::engine::vm::args::bind_call_args(
                execute_data,
                &params,
                &[name_val, args_val],
                &[None, None],
                None,
                &[] as &[bool],
                &[false, false],
                &[] as &[Option<Val>],
            );

            let mut method_op_array = OpArray::with_capacity(ops.len(), oparray_filename);
            method_op_array.ops = ops;
            let saved_try_depth = execute_data.try_stack.len();
            let (_status, return_val) =
                crate::engine::vm::execute::execute_ex_returning(execute_data, &std::sync::Arc::new(method_op_array));
            execute_data.op_array = saved_op_array;
            execute_data.current_op = saved_current_op;
            execute_data.current_script_dir = saved_script_dir;
            execute_data.called_class = saved_called_class;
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
    }

    let (base, _names_base) = execute_data.call_arg_stack.pop().unwrap_or((0, 0));
    let args: Vec<Val> = execute_data.call_args.drain(base..).collect();
    if let PhpValue::Object(ref obj) = obj_val.value
        && method_name.as_str() == "__construct"
        && crate::engine::vm::exception_dispatch::is_standard_throwable(&obj.class_name)
    {
        let msg = args
            .first()
            .map(|v| {
                crate::engine::operators::zval_get_string(v)
                    .as_str()
                    .to_string()
            })
            .unwrap_or_default();
        let code = args
            .get(1)
            .map(crate::engine::operators::zval_get_long)
            .unwrap_or(0);
        let mut updated = clone_val(&obj_val);
        if let PhpValue::Object(ref mut o) = updated.value {
            o.properties.insert(
                "message".to_string(),
                Val::new(
                    PhpValue::String(Box::new(crate::engine::string::string_init(&msg, false))),
                    PhpType::String,
                ),
            );
            o.properties.insert(
                "code".to_string(),
                Val::new(PhpValue::Long(code), PhpType::Long),
            );
            if let Some(file) = execute_data.constants.get("__FILE__") {
                o.properties.insert("file".to_string(), clone_val(file));
            }
        }
        // Write back to the slot the NewObj result lives in.
        if let PhpValue::Long(idx) = op.op2.value {
            execute_data.set_temp(idx as usize, updated);
        }
    } else if let Some(slot) = result_slot(op) {
        execute_data.set_temp(slot, Val::new(PhpValue::Long(0), PhpType::Null));
    }
    Ok(ExecResult::Continue)
}

pub fn execute_do_static_call(
    op: &Op,
    execute_data: &mut ExecuteData,
) -> Result<ExecResult, String> {
    let method_name_val = resolve_operand(&op.op1, execute_data);
    let method_name = crate::engine::operators::zval_get_string(&method_name_val);

    let class_name_val = resolve_operand(&op.op2, execute_data);
    let mut class_name = crate::engine::operators::zval_get_string(&class_name_val)
        .as_str()
        .to_string();

    if class_name == "static" {
        class_name = execute_data.called_class.clone().unwrap_or_default();
    }

    let resolved_class = class_name.clone();

    // Built-in DateTime::createFromFormat() static method
    if (resolved_class == "DateTime" || resolved_class == "DateTimeImmutable")
        && method_name.as_str() == "createFromFormat"
    {
        let (base, _names_base) = execute_data.call_arg_stack.pop().unwrap_or((0, 0));
        let args: Vec<Val> = execute_data.call_args.drain(base..).collect();
        let fmt = args
            .first()
            .map(crate::engine::operators::zval_get_string)
            .unwrap_or_else(|| crate::engine::string::string_init("", false));
        let dt_str = args
            .get(1)
            .map(crate::engine::operators::zval_get_string)
            .unwrap_or_else(|| crate::engine::string::string_init("", false));
        let ts = crate::php::datetime::parse_from_format(fmt.as_str(), dt_str.as_str());
        let mut obj = crate::engine::types::PhpObject::new(&resolved_class);
        obj.properties.insert(
            "timestamp".to_string(),
            Val::new(PhpValue::Long(ts.unwrap_or(0)), PhpType::Long),
        );
        let result_val = Val::new(PhpValue::Object(Box::new(obj)), PhpType::Object);
        if let Some(slot) = result_slot(op) {
            execute_data.set_temp(slot, result_val);
        }
        return Ok(ExecResult::Continue);
    }

    // Built-in Fiber::suspend() static method — sets the suspend flag so the
    // execution loop breaks. Returns the suspend value as a placeholder; the
    // actual return value (from resume()) is placed in the DoFCall result slot
    // by the resume handler.
    if resolved_class == "Fiber" && method_name.as_str() == "suspend" {
        let (base, _names_base) = execute_data.call_arg_stack.pop().unwrap_or((0, 0));
        let args: Vec<Val> = execute_data.call_args.drain(base..).collect();
        let suspend_val = args
            .first()
            .map(clone_val)
            .unwrap_or_else(|| Val::new(PhpValue::Long(0), PhpType::Null));
        execute_data.fiber_suspend_requested = Some(suspend_val);
        // Return null as placeholder — resume() overwrites the result slot
        if let Some(slot) = result_slot(op) {
            execute_data.set_temp(slot, Val::new(PhpValue::Long(0), PhpType::Null));
        }
        return Ok(ExecResult::Continue);
    }

    let method_info: Option<crate::engine::vm::class_hierarchy::MethodInfo> =
        crate::engine::vm::class_hierarchy::resolve_method(
            &execute_data.class_table,
            &resolved_class,
            method_name.as_str(),
        );

    if let Some(info) = method_info {
        let params = info.params;
        let ops = info.ops;
        let oparray_filename = info.file_label;
        let saved_current_op = execute_data.current_op;
        let saved_op_array = execute_data.op_array.take();
        let saved_script_dir = execute_data.current_script_dir.clone();
        let saved_magic_dir = execute_data.constants.get("__DIR__").map(clone_val);
        let saved_magic_file = execute_data.constants.get("__FILE__").map(clone_val);
        let saved_called_class = execute_data.called_class.clone();
        execute_data.called_class = Some(resolved_class.clone());

        let (base, names_base) = execute_data.call_arg_stack.pop().unwrap_or((0, 0));
        let args: Vec<Val> = execute_data.call_args.drain(base..).collect();
        let arg_names: Vec<Option<String>> =
            execute_data.call_arg_names.drain(names_base..).collect();
        let arg_by_ref: Vec<bool> = execute_data.call_arg_by_ref.drain(base..).collect();
        let variadic = info.variadic_param.clone();
        let ref_params = info.ref_params.clone();
        crate::engine::vm::args::bind_call_args(
            execute_data,
            &params,
            &args,
            &arg_names,
            variadic.as_deref(),
            &ref_params,
            &arg_by_ref,
            &info.param_defaults,
        );

        let mut method_op_array = OpArray::with_capacity(ops.len(), oparray_filename);
        method_op_array.ops = ops;
        let saved_try_depth = execute_data.try_stack.len();
        let (_status, return_val) =
            crate::engine::vm::execute::execute_ex_returning(execute_data, &std::sync::Arc::new(method_op_array));
        execute_data.op_array = saved_op_array;
        execute_data.current_op = saved_current_op;
        execute_data.current_script_dir = saved_script_dir;
        execute_data.called_class = saved_called_class;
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

    // Magic method: __callStatic
    if let Some(ce) = execute_data.class_table.get(&resolved_class)
        && let Some(magic) = ce.methods.get("__callStatic")
    {
        let saved_current_op = execute_data.current_op;
        let saved_op_array = execute_data.op_array.take();
        let saved_script_dir = execute_data.current_script_dir.clone();
        let saved_magic_dir = execute_data.constants.get("__DIR__").map(clone_val);
        let saved_magic_file = execute_data.constants.get("__FILE__").map(clone_val);
        let saved_called_class = execute_data.called_class.clone();
        execute_data.called_class = Some(resolved_class.clone());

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
        let file_label = magic
            .op_array
            .filename
            .clone()
            .filter(|f| !f.is_empty())
            .unwrap_or_else(|| format!("{}::__callStatic", resolved_class));

        let (base, names_base) = execute_data.call_arg_stack.pop().unwrap_or((0, 0));
        let _ = execute_data.call_args.drain(base..);
        let _ = execute_data.call_arg_names.drain(names_base..);
        if let Some(p0) = params.first() {
            execute_data.set_var(
                p0,
                Val::new(
                    PhpValue::String(Box::new(crate::engine::string::string_init(
                        method_name.as_str(),
                        false,
                    ))),
                    PhpType::String,
                ),
            );
        }
        if let Some(p1) = params.get(1) {
            let arr = crate::engine::types::PhpArray::new();
            let arr_val = Val::new(PhpValue::Array(Box::new(arr)), PhpType::Array);
            execute_data.set_var(p1, arr_val);
        }

        let mut method_op_array = OpArray::with_capacity(ops.len(), file_label);
        method_op_array.ops = ops;
        let (_status, return_val) =
            crate::engine::vm::execute::execute_ex_returning(execute_data, &std::sync::Arc::new(method_op_array));
        execute_data.op_array = saved_op_array;
        execute_data.current_op = saved_current_op;
        execute_data.current_script_dir = saved_script_dir;
        execute_data.called_class = saved_called_class;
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

        if let Some(slot) = result_slot(op) {
            if let Some(ret) = return_val {
                execute_data.set_temp(slot, ret);
            } else {
                execute_data.set_temp(slot, Val::new(PhpValue::Long(0), PhpType::Null));
            }
        }
        return Ok(ExecResult::Continue);
    }

    let _ = execute_data.call_arg_stack.pop();
    if let Some(slot) = result_slot(op) {
        execute_data.set_temp(slot, Val::new(PhpValue::Long(0), PhpType::Null));
    }
    Ok(ExecResult::Continue)
}

