//! `Generator` methods for the phprs VM.
//!
//! Part of the built-in class surface — see `super::ClassMethods`.

use super::{write_back, ClassMethods, MethodCall};
use crate::engine::types::{PhpType, PhpValue, Val};
use crate::engine::vm::execute_data::{ExecResult, clone_val};

/// Handler for the built-in class methods of this module.
pub struct GeneratorHandler;

impl ClassMethods for GeneratorHandler {
    fn class_names(&self) -> &'static [&'static str] {
        &["Generator"]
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
            let m_args: Vec<Val> = vm.call_args.drain(base..).collect();
            let mn = method_name;
            let state = obj
                .properties
                .get("__state")
                .map(crate::engine::operators::zval_get_long)
                .unwrap_or(0);
            let null_val = Val::new(PhpValue::Long(0), PhpType::Null);

            if mn == "valid" {
                let result = crate::engine::vm::args::make_bool(state != 3);
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, result.clone());
                }
                return Some(Ok(ExecResult::Continue));
            }
            if mn == "current" {
                let result = obj
                    .properties
                    .get("__current_value")
                    .map(clone_val)
                    .unwrap_or_else(|| clone_val(&null_val));
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, result.clone());
                }
                return Some(Ok(ExecResult::Continue));
            }
            if mn == "key" {
                let result = obj
                    .properties
                    .get("__current_key")
                    .map(clone_val)
                    .unwrap_or_else(|| clone_val(&null_val));
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, result.clone());
                }
                return Some(Ok(ExecResult::Continue));
            }
            if mn == "getReturn" {
                let result = obj
                    .properties
                    .get("__return_value")
                    .map(clone_val)
                    .unwrap_or_else(|| clone_val(&null_val));
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, result.clone());
                }
                return Some(Ok(ExecResult::Continue));
            }
            if mn == "rewind" || mn == "next" || mn == "send" {
                // For send(), get the value to pass to the yield expression
                let send_val = if mn == "send" {
                    Some(if !m_args.is_empty() {
                        clone_val(&m_args[0])
                    } else {
                        clone_val(&null_val)
                    })
                } else {
                    None
                };

                // Get the generator's frame index
                let frame_idx = obj
                    .properties
                    .get("__frame_index")
                    .map(crate::engine::operators::zval_get_long)
                    .unwrap_or(0) as usize;

                if frame_idx >= vm.fiber_frames.len() {
                    if let Some(slot) = result_slot {
                        vm.set_temp(slot, clone_val(&null_val));
                    }
                    return Some(Ok(ExecResult::Continue));
                }

                // Save current VM state (caller's state)
                let saved_op = vm.current_op;
                let saved_op_array = vm.op_array.take();
                let saved_temps = std::mem::take(&mut vm.temp_vars);
                let saved_symbol_table = vm.symbol_table.take();
                let saved_ref_caller_scope = vm.ref_caller_scope.take();
                let saved_call_arg_stack = std::mem::take(&mut vm.call_arg_stack);
                let saved_call_args = std::mem::take(&mut vm.call_args);
                let saved_call_arg_names = std::mem::take(&mut vm.call_arg_names);
                let saved_call_arg_by_ref = std::mem::take(&mut vm.call_arg_by_ref);
                let saved_global_imports = std::mem::take(&mut vm.global_imports);
                let saved_ref_bindings = std::mem::take(&mut vm.ref_param_bindings);
                let saved_script_dir = vm.current_script_dir.clone();
                let saved_try_stack = std::mem::take(&mut vm.try_stack);

                // Take the generator frame out
                let gen_frame = std::mem::replace(
                    &mut vm.fiber_frames[frame_idx],
                    crate::engine::vm::execute_data::FiberFrame {
                        op_array: std::sync::Arc::new(crate::engine::vm::opcodes::OpArray::new(String::new())),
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
                    },
                );

                // Install the generator's state into ExecuteData
                vm.op_array = Some(gen_frame.op_array);
                vm.current_op = gen_frame.current_op;
                vm.temp_vars = gen_frame.temp_vars;
                vm.symbol_table = gen_frame
                    .symbol_table
                    .or_else(|| Some(crate::engine::types::PhpArray::new()));
                vm.ref_caller_scope = gen_frame.ref_caller_scope;
                vm.call_args = gen_frame.call_args;
                vm.call_arg_stack = gen_frame.call_arg_stack;
                vm.call_arg_names = gen_frame.call_arg_names;
                vm.call_arg_by_ref = gen_frame.call_arg_by_ref;
                vm.ref_param_bindings = gen_frame.ref_param_bindings;
                vm.global_imports = gen_frame.global_imports;
                vm.try_stack = gen_frame.try_stack;

                // If this is the first call (rewind/next from state 0), bind the parameters
                if state == 0 {
                    let param_str = obj
                        .properties
                        .get("__param_names")
                        .map(|v| {
                            crate::engine::operators::zval_get_string(v)
                                .as_str()
                                .to_string()
                        })
                        .unwrap_or_default();
                    let variadic = obj
                        .properties
                        .get("__variadic_param")
                        .map(|v| {
                            crate::engine::operators::zval_get_string(v)
                                .as_str()
                                .to_string()
                        })
                        .unwrap_or_default();
                    let variadic_opt: Option<String> = if variadic.is_empty() {
                        None
                    } else {
                        Some(variadic.clone())
                    };
                    let ref_params_str = obj
                        .properties
                        .get("__ref_params")
                        .map(|v| {
                            crate::engine::operators::zval_get_string(v)
                                .as_str()
                                .to_string()
                        })
                        .unwrap_or_default();
                    let ref_params: Vec<bool> = if ref_params_str.is_empty() {
                        Vec::new()
                    } else {
                        ref_params_str.split(',').map(|s| s == "1").collect()
                    };
                    let param_names: Vec<String> = if param_str.is_empty() {
                        Vec::new()
                    } else {
                        param_str.split(',').map(|s| s.to_string()).collect()
                    };
                    let init_args = std::mem::take(&mut vm.call_args);
                    let init_arg_names = std::mem::take(&mut vm.call_arg_names);
                    let init_arg_by_ref = std::mem::take(&mut vm.call_arg_by_ref);
                    crate::engine::vm::args::bind_call_args(
                        vm,
                        &param_names,
                        &init_args,
                        &init_arg_names,
                        variadic_opt.as_deref(),
                        &ref_params,
                        &init_arg_by_ref,
                        &[],
                    );
                }

                // If send(), we need to set the sent value as the result of the
                // Yield opcode. The Yield opcode's result temp slot gets the sent value.
                // We do this by setting it in the temp_vars before resuming.
                if let Some(ref sv) = send_val {
                    // The Yield opcode's result slot is the temp var that will receive
                    // the sent value. We need to find it and set it.
                    // Since we can't easily know which temp slot the Yield uses,
                    // we'll store the send value and let the next Yield pick it up.
                    // For simplicity, we'll set it as a special var.
                    vm.set_var("__generator_send_value", clone_val(sv));
                }

                // Clear the yield flag before resuming
                vm.generator_yield_requested = None;

                // Resume execution
                let (_status, return_val) = crate::engine::vm::execute::execute_ex_resume(vm);

                // Check if we yielded or finished
                let yielded = vm.generator_yield_requested.take();
                let yielded_key = vm.generator_yield_key.take();
                let new_state = if yielded.is_some() {
                    2 // suspended
                } else {
                    3 // terminated
                };

                // Extract the generator's current state
                let gen_op_array = vm
                    .op_array
                    .take()
                    .unwrap_or_else(|| std::sync::Arc::new(crate::engine::vm::opcodes::OpArray::new(String::new())));
                let gen_current_op = vm.current_op;
                let gen_temps = std::mem::take(&mut vm.temp_vars);
                let gen_symbol_table = vm.symbol_table.take();
                let gen_ref_caller_scope = vm.ref_caller_scope.take();
                let gen_call_args = std::mem::take(&mut vm.call_args);
                let gen_call_arg_stack = std::mem::take(&mut vm.call_arg_stack);
                let gen_call_arg_names = std::mem::take(&mut vm.call_arg_names);
                let gen_call_arg_by_ref = std::mem::take(&mut vm.call_arg_by_ref);
                let gen_ref_param_bindings = std::mem::take(&mut vm.ref_param_bindings);
                let gen_global_imports = std::mem::take(&mut vm.global_imports);
                let gen_try_stack = std::mem::take(&mut vm.try_stack);

                // Save the generator frame back
                vm.fiber_frames[frame_idx] = crate::engine::vm::execute_data::FiberFrame {
                    op_array: gen_op_array,
                    current_op: gen_current_op,
                    temp_vars: gen_temps,
                    symbol_table: gen_symbol_table,
                    call_args: gen_call_args,
                    call_arg_stack: gen_call_arg_stack,
                    call_arg_names: gen_call_arg_names,
                    call_arg_by_ref: gen_call_arg_by_ref,
                    ref_caller_scope: gen_ref_caller_scope,
                    ref_param_bindings: gen_ref_param_bindings,
                    global_imports: gen_global_imports,
                    try_stack: gen_try_stack,
                };

                // Restore caller's VM state
                vm.temp_vars = saved_temps;
                vm.op_array = saved_op_array;
                vm.current_op = saved_op;
                vm.symbol_table = saved_symbol_table;
                vm.ref_caller_scope = saved_ref_caller_scope;
                vm.call_arg_stack = saved_call_arg_stack;
                vm.call_args = saved_call_args;
                vm.call_arg_names = saved_call_arg_names;
                vm.call_arg_by_ref = saved_call_arg_by_ref;
                vm.global_imports = saved_global_imports;
                vm.ref_param_bindings = saved_ref_bindings;
                vm.current_script_dir = saved_script_dir;
                vm.try_stack = saved_try_stack;

                // Update the Generator object's properties
                let mut updated = crate::engine::types::PhpObject::new("Generator");
                updated.properties = obj.properties.clone();
                updated.properties.insert(
                    "__state".to_string(),
                    Val::new(PhpValue::Long(new_state), PhpType::Long),
                );
                if let Some(ref yv) = yielded {
                    updated
                        .properties
                        .insert("__current_value".to_string(), clone_val(yv));
                    // Use the yielded key if provided, otherwise auto-increment
                    if let Some(ref yk) = yielded_key {
                        if yk.get_type() != PhpType::Null {
                            updated
                                .properties
                                .insert("__current_key".to_string(), clone_val(yk));
                        } else {
                            let old_key = obj
                                .properties
                                .get("__current_key")
                                .map(crate::engine::operators::zval_get_long)
                                .unwrap_or(-1);
                            updated.properties.insert(
                                "__current_key".to_string(),
                                Val::new(PhpValue::Long(old_key + 1), PhpType::Long),
                            );
                        }
                    } else {
                        let old_key = obj
                            .properties
                            .get("__current_key")
                            .map(crate::engine::operators::zval_get_long)
                            .unwrap_or(-1);
                        updated.properties.insert(
                            "__current_key".to_string(),
                            Val::new(PhpValue::Long(old_key + 1), PhpType::Long),
                        );
                    }
                }
                if let Some(rv) = return_val {
                    updated.properties.insert("__return_value".to_string(), rv);
                }

                // Write back the updated object
                write_back(vm, receiver_slot, receiver_var, Val::new(PhpValue::Object(Box::new(updated)), PhpType::Object));

                // Return the yielded value (for send()) or null
                let result = yielded.unwrap_or_else(|| clone_val(&null_val));
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, result.clone());
                }
                return Some(Ok(ExecResult::Continue));
            }
            // Unknown method — fall through
        
        None
    }
}

pub static GENERATOR: GeneratorHandler = GeneratorHandler;
