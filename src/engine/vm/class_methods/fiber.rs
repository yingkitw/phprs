//! `Fiber` methods for the phprs VM.
//!
//! Part of the built-in class surface — see `super::ClassMethods`.

use super::{write_back, ClassMethods, MethodCall};
use crate::engine::types::{PhpType, PhpValue, Val};
use crate::engine::vm::execute_data::{ExecResult, clone_val};
use crate::engine::vm::ExecuteData;

/// Handler for the built-in class methods of this module.
pub struct FiberHandler;

impl ClassMethods for FiberHandler {
    fn class_names(&self) -> &'static [&'static str] {
        &["Fiber"]
    }

    fn call(&self, call: &mut MethodCall) -> Option<Result<ExecResult, String>> {
        let method_name = call.method;
        let receiver = call.receiver;
        let vm = &mut *call.vm;
        let receiver_slot = call.receiver_slot;
        let receiver_var = call.receiver_var;
        let result_slot = call.result_slot;
        let obj = match &receiver.value {
            PhpValue::Object(o) => o,
            _ => return None,
        };
        let _class_name = obj.class_name.as_str();

            let (base, _names_base) = vm.call_arg_stack.pop().unwrap_or((0, 0));
            let args: Vec<Val> = vm.call_args.drain(base..).collect();
            let mn = method_name;

            if mn == "__construct" {
                let callable = args
                    .first()
                    .map(clone_val)
                    .unwrap_or_else(|| Val::new(PhpValue::Long(0), PhpType::Null));
                let mut updated = clone_val(receiver);
                if let PhpValue::Object(ref mut o) = updated.value {
                    o.properties.insert("__callable".to_string(), callable);
                }
                write_back(vm, receiver_slot, receiver_var, updated);
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, Val::new(PhpValue::Long(0), PhpType::Null));
                }
                return Some(Ok(ExecResult::Continue));
            }

            // State query methods
            if mn == "isStarted" || mn == "isSuspended" || mn == "isTerminated" || mn == "isRunning"
            {
                let state = obj
                    .properties
                    .get("__state")
                    .map(crate::engine::operators::zval_get_long)
                    .unwrap_or(0);
                let result = match mn {
                    "isStarted" => Val::new(
                        PhpValue::Long(if state >= 1 { 1 } else { 0 }),
                        if state >= 1 {
                            PhpType::True
                        } else {
                            PhpType::False
                        },
                    ),
                    "isSuspended" => Val::new(
                        PhpValue::Long(if state == 2 { 1 } else { 0 }),
                        if state == 2 {
                            PhpType::True
                        } else {
                            PhpType::False
                        },
                    ),
                    "isTerminated" => Val::new(
                        PhpValue::Long(if state == 3 { 1 } else { 0 }),
                        if state == 3 {
                            PhpType::True
                        } else {
                            PhpType::False
                        },
                    ),
                    "isRunning" => Val::new(PhpValue::Long(0), PhpType::False),
                    _ => unreachable!(),
                };
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, result);
                }
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "getReturn" {
                let ret = obj
                    .properties
                    .get("__return_value")
                    .map(clone_val)
                    .unwrap_or_else(|| Val::new(PhpValue::Long(0), PhpType::Null));
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, ret);
                }
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "start" || mn == "resume" {
                let state = obj
                    .properties
                    .get("__state")
                    .map(crate::engine::operators::zval_get_long)
                    .unwrap_or(0);
                // start: state must be pending(0); resume: state must be suspended(2)
                if (mn == "start" && state != 0) || (mn == "resume" && state != 2) {
                    if let Some(slot) = result_slot {
                        vm.set_temp(slot, Val::new(PhpValue::Long(0), PhpType::Null));
                    }
                    return Some(Ok(ExecResult::Continue));
                }

                let callable = obj
                    .properties
                    .get("__callable")
                    .map(clone_val)
                    .unwrap_or_else(|| Val::new(PhpValue::Long(0), PhpType::Null));
                let frame_index = obj
                    .properties
                    .get("__frame_index")
                    .map(crate::engine::operators::zval_get_long)
                    .unwrap_or(-1);

                // Save caller VM state (mirrors invoke_user_function)
                let saved_op = vm.current_op;
                let saved_op_array = vm.op_array.take();
                let saved_temps = std::mem::take(&mut vm.temp_vars);
                let saved_ref_caller_scope = vm.ref_caller_scope.take();
                let mut saved_symbol_table = vm.symbol_table.take();
                let saved_call_arg_stack = std::mem::take(&mut vm.call_arg_stack);
                let saved_call_args = std::mem::take(&mut vm.call_args);
                let saved_call_arg_names = std::mem::take(&mut vm.call_arg_names);
                let saved_call_arg_by_ref = std::mem::take(&mut vm.call_arg_by_ref);
                let mut saved_global_imports = std::mem::take(&mut vm.global_imports);
                let mut saved_ref_bindings = std::mem::take(&mut vm.ref_param_bindings);
                let saved_script_dir = vm.current_script_dir.clone();
                let saved_try_depth = vm.try_stack.len();

                if vm.global_script_table.is_none()
                    && let Some(ref saved) = saved_symbol_table
                {
                    vm.global_script_table = Some(ExecuteData::clone_php_array(saved));
                }

                let suspend_value: Option<Val>;
                // Updated fiber object — written back AFTER caller state restoration
                // to avoid being overwritten by saved_temps.
                let mut fiber_updated: Option<Val> = None;

                if mn == "start" {
                    // Set up the callable for the first time
                    let cb_name = crate::engine::vm::callable::callable_name(&callable);
                    // Reach the function table through a cheap `Arc` clone so
                    // the compiled op array can be reused instead of copied.
                    // Scoped so the table handle is released before the
                    // fiber body runs (an `include` inside it merges into
                    // the table and needs unique ownership).
                    let func_op_array: Option<std::sync::Arc<crate::engine::vm::opcodes::OpArray>> = {
                        let function_table = vm.function_table.clone();
                        function_table
                            .as_deref()
                            .and_then(|ft| {
                                ft.downcast_ref::<crate::engine::compile::function_table::FunctionTable>()
                            })
                            .and_then(|ft| cb_name.as_deref().and_then(|n| ft.lookup_function(n)))
                            .cloned()
                    };

                    if let Some(func_op_array) = func_op_array {
                        let param_names: Vec<&str> = func_op_array.vars.iter()
                            .map(|v| match &v.value {
                                PhpValue::String(s) => s.as_str().strip_prefix('$').unwrap_or(s.as_str()),
                                _ => "",
                            })
                            .collect();
                        let variadic_param = func_op_array.variadic_param.clone();
                        vm.ref_caller_scope = saved_symbol_table.take();
                        vm.symbol_table = Some(crate::engine::types::PhpArray::new());
                        let arg_names: Vec<Option<String>> = vec![None; args.len()];
                        let arg_by_ref: Vec<bool> = vec![false; args.len()];
                        let ref_params = func_op_array.ref_params.clone();
                        let param_defaults = func_op_array.param_defaults.clone();
                        crate::engine::vm::args::bind_call_args(
                            vm,
                            &param_names,
                            &args,
                            &arg_names,
                            variadic_param.as_deref(),
                            &ref_params,
                            &arg_by_ref,
                            &param_defaults,
                        );
                        let (_status, return_val) =
                            crate::engine::vm::execute::execute_ex_returning(vm, &func_op_array);
                        if vm.fiber_suspend_requested.is_some() {
                            // Suspended: save the fiber frame
                            // Note: ref_caller_scope, global_imports, and ref_param_bindings
                            // belong to the CALLER, not the fiber — don't save them.
                            let frame = crate::engine::vm::execute_data::FiberFrame {
                                // The fiber's own op array — `execute_ex_returning`
                                // no longer installs a copy in `vm`.
                                op_array: func_op_array,
                                current_op: vm.current_op,
                                temp_vars: std::mem::take(&mut vm.temp_vars),
                                symbol_table: vm.symbol_table.take(),
                                call_args: std::mem::take(&mut vm.call_args),
                                call_arg_stack: std::mem::take(&mut vm.call_arg_stack),
                                call_arg_names: std::mem::take(&mut vm.call_arg_names),
                                call_arg_by_ref: std::mem::take(&mut vm.call_arg_by_ref),
                                ref_caller_scope: None,
                                ref_param_bindings: std::collections::HashMap::new(),
                                global_imports: std::collections::HashSet::new(),
                                try_stack: std::mem::take(&mut vm.try_stack),
                            };
                            let idx = vm.fiber_frames.len();
                            vm.fiber_frames.push(frame);
                            suspend_value = vm.fiber_suspend_requested.take();
                            let mut updated = clone_val(receiver);
                            if let PhpValue::Object(ref mut o) = updated.value {
                                o.properties.insert(
                                    "__state".to_string(),
                                    Val::new(PhpValue::Long(2), PhpType::Long),
                                );
                                o.properties.insert(
                                    "__frame_index".to_string(),
                                    Val::new(PhpValue::Long(idx as i64), PhpType::Long),
                                );
                            }
                            fiber_updated = Some(updated);
                        } else {
                            // Terminated: capture return value
                            suspend_value = None;
                            let mut updated = clone_val(receiver);
                            if let PhpValue::Object(ref mut o) = updated.value {
                                o.properties.insert(
                                    "__state".to_string(),
                                    Val::new(PhpValue::Long(3), PhpType::Long),
                                );
                                o.properties.insert(
                                    "__return_value".to_string(),
                                    return_val.unwrap_or_else(|| {
                                        Val::new(PhpValue::Long(0), PhpType::Null)
                                    }),
                                );
                            }
                            fiber_updated = Some(updated);
                        }
                    } else {
                        // Built-in callable or unresolved — run via invoke_callable
                        vm.symbol_table = Some(crate::engine::types::PhpArray::new());
                        let _ = crate::engine::vm::callable::invoke_callable(
                            vm,
                            &callable,
                            &args,
                        );
                        suspend_value = vm.fiber_suspend_requested.take();
                        let mut updated = clone_val(receiver);
                        if let PhpValue::Object(ref mut o) = updated.value {
                            o.properties.insert(
                                "__state".to_string(),
                                Val::new(PhpValue::Long(3), PhpType::Long),
                            );
                        }
                        fiber_updated = Some(updated);
                    }
                } else {
                    // resume: restore the fiber frame and continue
                    let idx = frame_index as usize;
                    if idx >= vm.fiber_frames.len() {
                        // Frame not found — can't resume
                        suspend_value = None;
                    } else {
                        // Take ownership of the frame (no Clone needed)
                        let empty_frame = crate::engine::vm::execute_data::FiberFrame {
                            op_array: std::sync::Arc::new(crate::engine::vm::opcodes::OpArray::with_capacity(0, String::new())),
                            current_op: 0,
                            temp_vars: Vec::new(),
                            symbol_table: None,
                            call_args: Vec::new(),
                            call_arg_stack: Vec::new(),
                            call_arg_names: Vec::new(),
                            call_arg_by_ref: Vec::new(),
                            ref_caller_scope: None,
                            ref_param_bindings: std::collections::HashMap::new(),
                            global_imports: std::collections::HashSet::new(),
                            try_stack: Vec::new(),
                        };
                        let frame_slot =
                            std::mem::replace(&mut vm.fiber_frames[idx], empty_frame);
                        let crate::engine::vm::execute_data::FiberFrame {
                            op_array,
                            current_op,
                            temp_vars,
                            symbol_table,
                            call_args,
                            call_arg_stack,
                            call_arg_names,
                            call_arg_by_ref,
                            ref_caller_scope: _ref_caller_scope,
                            ref_param_bindings: _ref_param_bindings,
                            global_imports: _global_imports,
                            try_stack,
                        } = frame_slot;

                        vm.op_array = Some(op_array);
                        vm.current_op = current_op;
                        vm.temp_vars = temp_vars;
                        vm.symbol_table = symbol_table;
                        vm.call_args = call_args;
                        vm.call_arg_stack = call_arg_stack;
                        vm.call_arg_names = call_arg_names;
                        vm.call_arg_by_ref = call_arg_by_ref;
                        // ref_caller_scope, ref_param_bindings, global_imports belong to
                        // the caller — set from saved values, not the frame.
                        vm.ref_caller_scope = saved_symbol_table.take();
                        vm.ref_param_bindings = std::mem::take(&mut saved_ref_bindings);
                        vm.global_imports = std::mem::take(&mut saved_global_imports);
                        vm.try_stack = try_stack;

                        // Place the resume value in the result slot of the DoFCall
                        // that called Fiber::suspend() (at current_op - 1)
                        let resume_value = args
                            .first()
                            .map(clone_val)
                            .unwrap_or_else(|| Val::new(PhpValue::Long(0), PhpType::Null));
                        let op_array_ref = vm.op_array.as_ref().unwrap();
                        if vm.current_op > 0 {
                            let prev_op = &op_array_ref.ops[vm.current_op - 1];
                            if (prev_op.opcode == crate::engine::vm::opcodes::Opcode::DoFCall
                                || prev_op.opcode == crate::engine::vm::opcodes::Opcode::DoStaticCall)
                                && let Some(slot) = crate::engine::vm::execute_data::result_slot(prev_op)
                            {
                                vm.ensure_temp_slots(slot + 1);
                                vm.temp_vars[slot] = resume_value;
                            }
                        }

                        // Continue execution using execute_ex_resume (doesn't reset current_op)
                        // execute_ex_resume reads from vm.op_array, so keep it installed.
                        let (_status, return_val) = crate::engine::vm::execute::execute_ex_resume(vm);
                        let op_array_for_exec = vm
                            .op_array
                            .take()
                            .unwrap_or_else(|| std::sync::Arc::new(crate::engine::vm::opcodes::OpArray::with_capacity(0, String::new())));

                        if vm.fiber_suspend_requested.is_some() {
                            // Suspended again: save the updated frame
                            // Note: ref_caller_scope, global_imports, ref_param_bindings
                            // belong to the CALLER, not the fiber — don't save them.
                            let new_frame = crate::engine::vm::execute_data::FiberFrame {
                                op_array: vm.op_array.take().unwrap_or(op_array_for_exec),
                                current_op: vm.current_op,
                                temp_vars: std::mem::take(&mut vm.temp_vars),
                                symbol_table: vm.symbol_table.take(),
                                call_args: std::mem::take(&mut vm.call_args),
                                call_arg_stack: std::mem::take(&mut vm.call_arg_stack),
                                call_arg_names: std::mem::take(&mut vm.call_arg_names),
                                call_arg_by_ref: std::mem::take(&mut vm.call_arg_by_ref),
                                ref_caller_scope: None,
                                ref_param_bindings: std::collections::HashMap::new(),
                                global_imports: std::collections::HashSet::new(),
                                try_stack: std::mem::take(&mut vm.try_stack),
                            };
                            vm.fiber_frames[idx] = new_frame;
                            suspend_value = vm.fiber_suspend_requested.take();
                            let mut updated = clone_val(receiver);
                            if let PhpValue::Object(ref mut o) = updated.value {
                                o.properties.insert(
                                    "__state".to_string(),
                                    Val::new(PhpValue::Long(2), PhpType::Long),
                                );
                            }
                            fiber_updated = Some(updated);
                        } else {
                            // Terminated: capture return value, free the frame
                            vm.fiber_frames[idx] =
                                crate::engine::vm::execute_data::FiberFrame {
                                    op_array: std::sync::Arc::new(
                                        crate::engine::vm::opcodes::OpArray::with_capacity(
                                            0,
                                            String::new(),
                                        ),
                                    ),
                                    current_op: 0,
                                    temp_vars: Vec::new(),
                                    symbol_table: None,
                                    call_args: Vec::new(),
                                    call_arg_stack: Vec::new(),
                                    call_arg_names: Vec::new(),
                                    call_arg_by_ref: Vec::new(),
                                    ref_caller_scope: None,
                                    ref_param_bindings: std::collections::HashMap::new(),
                                    global_imports: std::collections::HashSet::new(),
                                    try_stack: Vec::new(),
                                };
                            suspend_value = None;
                            let mut updated = clone_val(receiver);
                            if let PhpValue::Object(ref mut o) = updated.value {
                                o.properties.insert(
                                    "__state".to_string(),
                                    Val::new(PhpValue::Long(3), PhpType::Long),
                                );
                                o.properties.insert(
                                    "__return_value".to_string(),
                                    return_val.unwrap_or_else(|| {
                                        Val::new(PhpValue::Long(0), PhpType::Null)
                                    }),
                                );
                                o.properties.insert(
                                    "__frame_index".to_string(),
                                    Val::new(PhpValue::Long(-1), PhpType::Long),
                                );
                            }
                            fiber_updated = Some(updated);
                        }
                    }
                }

                // Restore caller VM state
                // ref_caller_scope still holds the caller's symbol table (not saved into frame)
                vm.symbol_table = vm.ref_caller_scope.take();
                if let Some(mut saved) = vm.symbol_table.take() {
                    vm.merge_globals_into(&mut saved);
                    vm.symbol_table = Some(saved);
                }
                vm.ref_caller_scope = saved_ref_caller_scope;
                vm.global_imports = std::mem::take(&mut saved_global_imports);
                vm.ref_param_bindings = std::mem::take(&mut saved_ref_bindings);
                vm.temp_vars = saved_temps;
                vm.op_array = saved_op_array;
                vm.current_op = saved_op;
                vm.call_arg_stack = saved_call_arg_stack;
                vm.call_args = saved_call_args;
                vm.call_arg_names = saved_call_arg_names;
                vm.call_arg_by_ref = saved_call_arg_by_ref;
                vm.current_script_dir = saved_script_dir;
                vm.try_stack.truncate(saved_try_depth);

                // Write back the updated fiber object AFTER restoring caller state
                // (otherwise saved_temps restoration overwrites it)
                if let Some(updated) = fiber_updated {
                    write_back(vm, receiver_slot, receiver_var, updated);
                }

                // Return the suspend value (or null if terminated)
                let result =
                    suspend_value.unwrap_or_else(|| Val::new(PhpValue::Long(0), PhpType::Null));
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, result);
                }
                return Some(Ok(ExecResult::Continue));
            }
        
        None
    }
}

pub static FIBER: FiberHandler = FiberHandler;
