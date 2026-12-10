//! `ArrayIterator` methods for the phprs VM.
//!
//! Part of the built-in class surface — see `super::ClassMethods`.

use super::{write_back, ClassMethods, MethodCall};
use crate::engine::types::{PhpArray, PhpType, PhpValue, Val};
use crate::engine::vm::execute_data::{ExecResult, clone_val};

/// Handler for the built-in class methods of this module.
pub struct ArrayIteratorHandler;

impl ClassMethods for ArrayIteratorHandler {
    fn class_names(&self) -> &'static [&'static str] {
        &["ArrayIterator"]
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
            // Helper: get the storage array (clone-modify-set pattern)
            let storage = obj
                .properties
                .get("__storage")
                .map(clone_val)
                .unwrap_or_else(|| Val::new(PhpValue::Array(Box::default()), PhpType::Array));
            let index = obj
                .properties
                .get("__index")
                .map(crate::engine::operators::zval_get_long)
                .unwrap_or(0);

            if mn == "__construct" {
                // Set storage from constructor argument (if provided)
                if let Some(first) = args.first() {
                    let new_storage = if let PhpValue::Array(_) = first.value {
                        clone_val(first)
                    } else {
                        let mut arr = PhpArray::new();
                        let _ = crate::engine::hash::hash_add_or_update(
                            &mut arr,
                            None,
                            0,
                            clone_val(first),
                            0,
                        );
                        Val::new(PhpValue::Array(Box::new(arr)), PhpType::Array)
                    };
                    let mut updated = clone_val(receiver);
                    if let PhpValue::Object(ref mut o) = updated.value {
                        o.properties.insert("__storage".to_string(), new_storage);
                        o.properties.insert(
                            "__index".to_string(),
                            Val::new(PhpValue::Long(0), PhpType::Long),
                        );
                    }
                    write_back(vm, receiver_slot, receiver_var, updated);
                }
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, Val::new(PhpValue::Long(0), PhpType::Null));
                }
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "count" {
                let cnt = if let PhpValue::Array(ref arr) = storage.value {
                    arr.ar_data.len() as i64
                } else {
                    0
                };
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, Val::new(PhpValue::Long(cnt), PhpType::Long));
                }
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "valid" {
                let valid = if let PhpValue::Array(ref arr) = storage.value {
                    (index as usize) < arr.ar_data.len()
                } else {
                    false
                };
                if let Some(slot) = result_slot {
                    vm.set_temp(
                        slot,
                        Val::new(
                            PhpValue::Long(if valid { 1 } else { 0 }),
                            if valid { PhpType::True } else { PhpType::False },
                        ),
                    );
                }
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "current" {
                let val = if let PhpValue::Array(ref arr) = storage.value {
                    arr.ar_data.get(index as usize).map(|b| clone_val(&b.val))
                } else {
                    None
                };
                if let Some(slot) = result_slot {
                    vm.set_temp(
                        slot,
                        val.unwrap_or_else(|| Val::new(PhpValue::Long(0), PhpType::Null)),
                    );
                }
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "key" {
                let key = if let PhpValue::Array(ref arr) = storage.value {
                    arr.ar_data.get(index as usize).and_then(|b| {
                        b.key.as_ref().map(|s| {
                            Val::new(
                                PhpValue::String(Box::new(crate::engine::string::string_init(
                                    s.as_str(),
                                    false,
                                ))),
                                PhpType::String,
                            )
                        })
                    })
                } else {
                    None
                };
                let key_val = key.unwrap_or_else(|| {
                    if let PhpValue::Array(ref arr) = storage.value {
                        arr.ar_data
                            .get(index as usize)
                            .map(|b| Val::new(PhpValue::Long(b.h as i64), PhpType::Long))
                    } else {
                        None
                    }
                    .unwrap_or_else(|| Val::new(PhpValue::Long(0), PhpType::Null))
                });
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, key_val);
                }
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "next" {
                let mut updated = clone_val(receiver);
                if let PhpValue::Object(ref mut o) = updated.value {
                    o.properties.insert(
                        "__index".to_string(),
                        Val::new(PhpValue::Long(index + 1), PhpType::Long),
                    );
                }
                write_back(vm, receiver_slot, receiver_var, updated);
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "rewind" {
                let mut updated = clone_val(receiver);
                if let PhpValue::Object(ref mut o) = updated.value {
                    o.properties.insert(
                        "__index".to_string(),
                        Val::new(PhpValue::Long(0), PhpType::Long),
                    );
                }
                write_back(vm, receiver_slot, receiver_var, updated);
                return Some(Ok(ExecResult::Continue));
            }

            // ArrayAccess methods
            if mn == "offsetExists" {
                let exists = if let PhpValue::Array(ref arr) = storage.value {
                    if let Some(key_val) = args.first() {
                        if let PhpValue::Long(k) = key_val.value {
                            crate::engine::hash::hash_index_find(arr, k as u64).is_some()
                        } else if let PhpValue::String(ref s) = key_val.value {
                            let key = crate::engine::string::string_init(s.as_str(), false);
                            crate::engine::hash::hash_find(arr, &key).is_some()
                        } else {
                            false
                        }
                    } else {
                        false
                    }
                } else {
                    false
                };
                if let Some(slot) = result_slot {
                    vm.set_temp(
                        slot,
                        Val::new(
                            PhpValue::Long(if exists { 1 } else { 0 }),
                            if exists {
                                PhpType::True
                            } else {
                                PhpType::False
                            },
                        ),
                    );
                }
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "offsetGet" {
                let val = if let PhpValue::Array(ref arr) = storage.value {
                    if let Some(key_val) = args.first() {
                        if let PhpValue::Long(k) = key_val.value {
                            crate::engine::hash::hash_index_find(arr, k as u64).map(clone_val)
                        } else if let PhpValue::String(ref s) = key_val.value {
                            let key = crate::engine::string::string_init(s.as_str(), false);
                            crate::engine::hash::hash_find(arr, &key).map(clone_val)
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                } else {
                    None
                };
                if let Some(slot) = result_slot {
                    vm.set_temp(
                        slot,
                        val.unwrap_or_else(|| Val::new(PhpValue::Long(0), PhpType::Null)),
                    );
                }
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "offsetSet" {
                let key = args.first();
                let value = args.get(1);
                let mut updated = clone_val(receiver);
                if let PhpValue::Object(ref mut o) = updated.value
                    && let Some(storage_val) = o.properties.get_mut("__storage")
                    && let PhpValue::Array(ref mut arr) = storage_val.value
                    && let (Some(kv), Some(vv)) = (key, value)
                {
                    if let PhpValue::Long(k) = kv.value {
                        let _ = crate::engine::hash::hash_add_or_update(
                            arr,
                            None,
                            k as u64,
                            clone_val(vv),
                            0,
                        );
                    } else if let PhpValue::String(ref s) = kv.value {
                        let key = crate::engine::string::string_init(s.as_str(), false);
                        let _ = crate::engine::hash::hash_add_or_update(
                            arr,
                            Some(&key),
                            0,
                            clone_val(vv),
                            0,
                        );
                    }
                }
                write_back(vm, receiver_slot, receiver_var, updated);
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "offsetUnset" {
                let mut updated = clone_val(receiver);
                if let PhpValue::Object(ref mut o) = updated.value
                    && let Some(storage_val) = o.properties.get_mut("__storage")
                    && let PhpValue::Array(ref mut arr) = storage_val.value
                    && let Some(kv) = args.first()
                {
                    if let PhpValue::String(ref s) = kv.value {
                        let key = crate::engine::string::string_init(s.as_str(), false);
                        let _ = crate::engine::hash::hash_del(arr, &key);
                    } else {
                        let k = crate::engine::operators::zval_get_long(kv) as u64;
                        let _ = crate::engine::hash::hash_del_index(arr, k);
                    }
                }
                write_back(vm, receiver_slot, receiver_var, updated);
                return Some(Ok(ExecResult::Continue));
            }
        
        None
    }
}

pub static ARRAY_ITERATOR: ArrayIteratorHandler = ArrayIteratorHandler;
