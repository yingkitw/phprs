//! `DirectoryIterator` methods for the phprs VM.
//!
//! Part of the built-in class surface — see `super::ClassMethods`.

use super::{write_back, ClassMethods, MethodCall};
use crate::engine::types::{PhpArray, PhpType, PhpValue, Val};
use crate::engine::vm::execute_data::{ExecResult, clone_val};

/// Handler for the built-in class methods of this module.
pub struct DirectoryIteratorHandler;

impl ClassMethods for DirectoryIteratorHandler {
    fn class_names(&self) -> &'static [&'static str] {
        &["DirectoryIterator"]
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
                let path = args
                    .first()
                    .map(crate::engine::operators::zval_get_string)
                    .unwrap_or_else(|| crate::engine::string::string_init(".", false));
                let entries =
                    crate::php::filesystem::php_scandir(path.as_str()).unwrap_or_default();
                let mut arr = PhpArray::new();
                for e in entries {
                    let idx = arr.ar_data.len() as u64;
                    let _ = crate::engine::hash::hash_add_or_update(
                        &mut arr,
                        None,
                        idx,
                        Val::new(
                            PhpValue::String(Box::new(crate::engine::string::string_init(
                                &e, false,
                            ))),
                            PhpType::String,
                        ),
                        0,
                    );
                }
                let mut updated = clone_val(receiver);
                if let PhpValue::Object(ref mut o) = updated.value {
                    o.properties.insert(
                        "__path".to_string(),
                        Val::new(PhpValue::String(Box::new(path)), PhpType::String),
                    );
                    o.properties.insert(
                        "__entries".to_string(),
                        Val::new(PhpValue::Array(Box::new(arr)), PhpType::Array),
                    );
                    o.properties.insert(
                        "__index".to_string(),
                        Val::new(PhpValue::Long(0), PhpType::Long),
                    );
                }
                write_back(vm, receiver_slot, receiver_var, updated);
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, Val::new(PhpValue::Long(0), PhpType::Null));
                }
                return Some(Ok(ExecResult::Continue));
            }

            let entries = obj
                .properties
                .get("__entries")
                .map(clone_val)
                .unwrap_or_else(|| Val::new(PhpValue::Array(Box::default()), PhpType::Array));
            let index = obj
                .properties
                .get("__index")
                .map(crate::engine::operators::zval_get_long)
                .unwrap_or(0);
            let path = obj
                .properties
                .get("__path")
                .map(crate::engine::operators::zval_get_string)
                .unwrap_or_else(|| crate::engine::string::string_init(".", false));

            let get_current_filename = || -> Option<String> {
                if let PhpValue::Array(ref arr) = entries.value
                    && (index as usize) < arr.ar_data.len()
                    && let PhpValue::String(ref s) = arr.ar_data[index as usize].val.value
                {
                    return Some(s.as_str().to_string());
                }
                None
            };

            if mn == "valid" {
                let valid = if let PhpValue::Array(ref arr) = entries.value {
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

            if mn == "current" || mn == "getFilename" {
                let result = get_current_filename()
                    .map(|s| {
                        Val::new(
                            PhpValue::String(Box::new(crate::engine::string::string_init(
                                &s, false,
                            ))),
                            PhpType::String,
                        )
                    })
                    .unwrap_or_else(|| Val::new(PhpValue::Long(0), PhpType::Null));
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, result);
                }
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "getPathname" {
                let result = get_current_filename()
                    .map(|f| {
                        let full = if path.as_str().ends_with('/') {
                            format!("{}{}", path.as_str(), f)
                        } else {
                            format!("{}/{}", path.as_str(), f)
                        };
                        Val::new(
                            PhpValue::String(Box::new(crate::engine::string::string_init(
                                &full, false,
                            ))),
                            PhpType::String,
                        )
                    })
                    .unwrap_or_else(|| Val::new(PhpValue::Long(0), PhpType::Null));
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, result);
                }
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "key" {
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, Val::new(PhpValue::Long(index), PhpType::Long));
                }
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "next" || mn == "rewind" {
                let new_index = if mn == "next" { index + 1 } else { 0 };
                let mut updated = clone_val(receiver);
                if let PhpValue::Object(ref mut o) = updated.value {
                    o.properties.insert(
                        "__index".to_string(),
                        Val::new(PhpValue::Long(new_index), PhpType::Long),
                    );
                }
                write_back(vm, receiver_slot, receiver_var, updated);
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, Val::new(PhpValue::Long(0), PhpType::Null));
                }
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "getPath" {
                if let Some(slot) = result_slot {
                    vm.set_temp(
                        slot,
                        Val::new(PhpValue::String(Box::new(path)), PhpType::String),
                    );
                }
                return Some(Ok(ExecResult::Continue));
            }
        
        None
    }
}

pub static DIRECTORY_ITERATOR: DirectoryIteratorHandler = DirectoryIteratorHandler;
