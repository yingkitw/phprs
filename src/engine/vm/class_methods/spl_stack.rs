//! `SplStack / SplQueue` methods for the phprs VM.
//!
//! Part of the built-in class surface — see `super::ClassMethods`.

use super::{write_back, ClassMethods, MethodCall};
use crate::engine::types::{PhpType, PhpValue, Val};
use crate::engine::vm::execute_data::{ExecResult, clone_val};

/// Handler for the built-in class methods of this module.
pub struct SplStackHandler;

impl ClassMethods for SplStackHandler {
    fn class_names(&self) -> &'static [&'static str] {
        &["SplStack", "SplQueue"]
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
            let mut storage = obj
                .properties
                .get("__storage")
                .map(clone_val)
                .unwrap_or_else(|| Val::new(PhpValue::Array(Box::default()), PhpType::Array));

            if mn == "push" || mn == "enqueue" {
                let mut updated = clone_val(receiver);
                if let PhpValue::Object(ref mut o) = updated.value {
                    if let PhpValue::Array(ref mut arr) = storage.value {
                        let next_idx = arr.ar_data.len() as u64;
                        let _ = crate::engine::hash::hash_add_or_update(
                            arr,
                            None,
                            next_idx,
                            args.first()
                                .map(clone_val)
                                .unwrap_or_else(|| Val::new(PhpValue::Long(0), PhpType::Null)),
                            0,
                        );
                    }
                    o.properties.insert("__storage".to_string(), storage);
                }
                write_back(vm, receiver_slot, receiver_var, updated);
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, Val::new(PhpValue::Long(0), PhpType::Null));
                }
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "pop" || mn == "dequeue" {
                let result = if let PhpValue::Array(ref arr) = storage.value {
                    if arr.ar_data.is_empty() {
                        Val::new(PhpValue::Long(0), PhpType::Null)
                    } else if mn == "pop" {
                        clone_val(&arr.ar_data.last().unwrap().val)
                    } else {
                        clone_val(&arr.ar_data.first().unwrap().val)
                    }
                } else {
                    Val::new(PhpValue::Long(0), PhpType::Null)
                };

                let mut updated = clone_val(receiver);
                if let PhpValue::Object(ref mut o) = updated.value
                    && let PhpValue::Array(ref mut arr) = storage.value
                {
                    if !arr.ar_data.is_empty() {
                        let last = arr.ar_data.len() - 1;
                        if mn == "pop" {
                            crate::engine::hash::hash_remove_at(arr, last);
                        } else {
                            crate::engine::hash::hash_remove_at(arr, 0);
                        }
                    }
                    o.properties.insert("__storage".to_string(), storage);
                }
                write_back(vm, receiver_slot, receiver_var, updated);
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, result);
                }
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "top" {
                let result = if let PhpValue::Array(ref arr) = storage.value {
                    if arr.ar_data.is_empty() {
                        Val::new(PhpValue::Long(0), PhpType::Null)
                    } else {
                        clone_val(&arr.ar_data.last().unwrap().val)
                    }
                } else {
                    Val::new(PhpValue::Long(0), PhpType::Null)
                };
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, result);
                }
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "bottom" {
                let result = if let PhpValue::Array(ref arr) = storage.value {
                    if arr.ar_data.is_empty() {
                        Val::new(PhpValue::Long(0), PhpType::Null)
                    } else {
                        clone_val(&arr.ar_data.first().unwrap().val)
                    }
                } else {
                    Val::new(PhpValue::Long(0), PhpType::Null)
                };
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, result);
                }
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "count" || mn == "isEmpty" {
                let cnt = if let PhpValue::Array(ref arr) = storage.value {
                    arr.ar_data.len() as i64
                } else {
                    0
                };
                if mn == "count" {
                    if let Some(slot) = result_slot {
                        vm.set_temp(slot, Val::new(PhpValue::Long(cnt), PhpType::Long));
                    }
                } else {
                    let empty = cnt == 0;
                    if let Some(slot) = result_slot {
                        vm.set_temp(
                            slot,
                            Val::new(
                                PhpValue::Long(if empty { 1 } else { 0 }),
                                if empty { PhpType::True } else { PhpType::False },
                            ),
                        );
                    }
                }
                return Some(Ok(ExecResult::Continue));
            }
        
        None
    }
}

pub static SPL_STACK: SplStackHandler = SplStackHandler;
