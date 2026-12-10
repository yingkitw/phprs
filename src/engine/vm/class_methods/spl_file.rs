//! `SplFileInfo / SplFileObject` methods for the phprs VM.
//!
//! Part of the built-in class surface — see `super::ClassMethods`.

use super::{write_back, ClassMethods, MethodCall};
use crate::engine::types::{PhpType, PhpValue, Val};
use crate::engine::vm::execute_data::{ExecResult, clone_val};

/// Handler for the built-in class methods of this module.
pub struct SplFileHandler;

impl ClassMethods for SplFileHandler {
    fn class_names(&self) -> &'static [&'static str] {
        &["SplFileInfo", "SplFileObject"]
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
        let class_name = obj.class_name.as_str();

            let (base, _names_base) = vm.call_arg_stack.pop().unwrap_or((0, 0));
            let args: Vec<Val> = vm.call_args.drain(base..).collect();
            let mn = method_name;
            let path = obj
                .properties
                .get("__path")
                .map(crate::engine::operators::zval_get_string)
                .unwrap_or_else(|| crate::engine::string::string_init("", false));

            if mn == "__construct" {
                let p = args
                    .first()
                    .map(crate::engine::operators::zval_get_string)
                    .unwrap_or_else(|| crate::engine::string::string_init("", false));
                let mode = args
                    .get(1)
                    .map(crate::engine::operators::zval_get_string)
                    .unwrap_or_else(|| crate::engine::string::string_init("r", false));
                let content = if class_name == "SplFileObject" {
                    crate::php::filesystem::php_file_get_contents(p.as_str())
                        .ok()
                        .map(|c| {
                            Val::new(
                                PhpValue::String(Box::new(crate::engine::string::string_init(
                                    &c, false,
                                ))),
                                PhpType::String,
                            )
                        })
                        .unwrap_or_else(|| Val::new(PhpValue::Long(0), PhpType::Null))
                } else {
                    Val::new(PhpValue::Long(0), PhpType::Null)
                };
                let mut updated = clone_val(receiver);
                if let PhpValue::Object(ref mut o) = updated.value {
                    o.properties.insert(
                        "__path".to_string(),
                        Val::new(PhpValue::String(Box::new(p)), PhpType::String),
                    );
                    o.properties.insert("__content".to_string(), content);
                    o.properties.insert(
                        "__pos".to_string(),
                        Val::new(PhpValue::Long(0), PhpType::Long),
                    );
                    o.properties.insert(
                        "__mode".to_string(),
                        Val::new(PhpValue::String(Box::new(mode)), PhpType::String),
                    );
                }
                write_back(vm, receiver_slot, receiver_var, updated);
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, Val::new(PhpValue::Long(0), PhpType::Null));
                }
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "getPath" {
                let dir = crate::php::filesystem::php_dirname(path.as_str());
                if let Some(slot) = result_slot {
                    vm.set_temp(
                        slot,
                        Val::new(
                            PhpValue::String(Box::new(crate::engine::string::string_init(
                                &dir, false,
                            ))),
                            PhpType::String,
                        ),
                    );
                }
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "getFilename" {
                let base = crate::php::filesystem::php_basename(path.as_str());
                if let Some(slot) = result_slot {
                    vm.set_temp(
                        slot,
                        Val::new(
                            PhpValue::String(Box::new(crate::engine::string::string_init(
                                &base, false,
                            ))),
                            PhpType::String,
                        ),
                    );
                }
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "getPathname" {
                if let Some(slot) = result_slot {
                    vm.set_temp(
                        slot,
                        Val::new(PhpValue::String(Box::new(path)), PhpType::String),
                    );
                }
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "getRealPath" {
                let rp = crate::php::filesystem::php_realpath(path.as_str()).unwrap_or_default();
                if let Some(slot) = result_slot {
                    vm.set_temp(
                        slot,
                        Val::new(
                            PhpValue::String(Box::new(crate::engine::string::string_init(
                                &rp, false,
                            ))),
                            PhpType::String,
                        ),
                    );
                }
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "getSize" {
                let size = crate::php::filesystem::php_filesize(path.as_str()).unwrap_or(0);
                if let Some(slot) = result_slot {
                    vm
                        .set_temp(slot, Val::new(PhpValue::Long(size as i64), PhpType::Long));
                }
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "isFile" {
                let is_f = crate::php::filesystem::php_is_file(path.as_str());
                if let Some(slot) = result_slot {
                    vm.set_temp(
                        slot,
                        Val::new(
                            PhpValue::Long(if is_f { 1 } else { 0 }),
                            if is_f { PhpType::True } else { PhpType::False },
                        ),
                    );
                }
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "isDir" {
                let is_d = crate::php::filesystem::php_is_dir(path.as_str());
                if let Some(slot) = result_slot {
                    vm.set_temp(
                        slot,
                        Val::new(
                            PhpValue::Long(if is_d { 1 } else { 0 }),
                            if is_d { PhpType::True } else { PhpType::False },
                        ),
                    );
                }
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "isReadable" {
                let r = crate::php::filesystem::php_is_readable(path.as_str());
                if let Some(slot) = result_slot {
                    vm.set_temp(
                        slot,
                        Val::new(
                            PhpValue::Long(if r { 1 } else { 0 }),
                            if r { PhpType::True } else { PhpType::False },
                        ),
                    );
                }
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "isWritable" {
                let w = crate::php::filesystem::php_is_writable(path.as_str());
                if let Some(slot) = result_slot {
                    vm.set_temp(
                        slot,
                        Val::new(
                            PhpValue::Long(if w { 1 } else { 0 }),
                            if w { PhpType::True } else { PhpType::False },
                        ),
                    );
                }
                return Some(Ok(ExecResult::Continue));
            }

            // SplFileObject-specific methods
            if mn == "fgets" {
                let content = obj
                    .properties
                    .get("__content")
                    .map(crate::engine::operators::zval_get_string)
                    .unwrap_or_else(|| crate::engine::string::string_init("", false));
                let pos = obj
                    .properties
                    .get("__pos")
                    .map(crate::engine::operators::zval_get_long)
                    .unwrap_or(0);
                let content_str = content.as_str();
                let result = if (pos as usize) >= content_str.len() {
                    Val::new(PhpValue::Long(0), PhpType::False)
                } else {
                    let remaining = &content_str[pos as usize..];
                    let line_end = remaining
                        .find('\n')
                        .map(|i| i + 1)
                        .unwrap_or(remaining.len());
                    let line = &remaining[..line_end];
                    let new_pos = pos + line_end as i64;
                    let mut updated = clone_val(receiver);
                    if let PhpValue::Object(ref mut o) = updated.value {
                        o.properties.insert(
                            "__pos".to_string(),
                            Val::new(PhpValue::Long(new_pos), PhpType::Long),
                        );
                    }
                    write_back(vm, receiver_slot, receiver_var, updated);
                    Val::new(
                        PhpValue::String(Box::new(crate::engine::string::string_init(line, false))),
                        PhpType::String,
                    )
                };
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, result);
                }
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "fread" {
                let content = obj
                    .properties
                    .get("__content")
                    .map(crate::engine::operators::zval_get_string)
                    .unwrap_or_else(|| crate::engine::string::string_init("", false));
                let pos = obj
                    .properties
                    .get("__pos")
                    .map(crate::engine::operators::zval_get_long)
                    .unwrap_or(0);
                let length = args
                    .first()
                    .map(crate::engine::operators::zval_get_long)
                    .unwrap_or(0) as usize;
                let content_str = content.as_str();
                let result = if (pos as usize) >= content_str.len() {
                    Val::new(PhpValue::Long(0), PhpType::False)
                } else {
                    let remaining = &content_str[pos as usize..];
                    let read_len = length.min(remaining.len());
                    let data = &remaining[..read_len];
                    let new_pos = pos + read_len as i64;
                    let mut updated = clone_val(receiver);
                    if let PhpValue::Object(ref mut o) = updated.value {
                        o.properties.insert(
                            "__pos".to_string(),
                            Val::new(PhpValue::Long(new_pos), PhpType::Long),
                        );
                    }
                    write_back(vm, receiver_slot, receiver_var, updated);
                    Val::new(
                        PhpValue::String(Box::new(crate::engine::string::string_init(data, false))),
                        PhpType::String,
                    )
                };
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, result);
                }
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "feof" {
                let content = obj
                    .properties
                    .get("__content")
                    .map(crate::engine::operators::zval_get_string)
                    .unwrap_or_else(|| crate::engine::string::string_init("", false));
                let pos = obj
                    .properties
                    .get("__pos")
                    .map(crate::engine::operators::zval_get_long)
                    .unwrap_or(0);
                let eof = (pos as usize) >= content.as_str().len();
                if let Some(slot) = result_slot {
                    vm.set_temp(
                        slot,
                        Val::new(
                            PhpValue::Long(if eof { 1 } else { 0 }),
                            if eof { PhpType::True } else { PhpType::False },
                        ),
                    );
                }
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "fwrite" || mn == "fputs" {
                let data = args
                    .first()
                    .map(crate::engine::operators::zval_get_string)
                    .unwrap_or_else(|| crate::engine::string::string_init("", false));
                let written =
                    crate::php::filesystem::php_file_put_contents(path.as_str(), data.as_str())
                        .unwrap_or(0);
                if let Some(slot) = result_slot {
                    vm.set_temp(
                        slot,
                        Val::new(PhpValue::Long(written as i64), PhpType::Long),
                    );
                }
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "rewind" {
                let mut updated = clone_val(receiver);
                if let PhpValue::Object(ref mut o) = updated.value {
                    o.properties.insert(
                        "__pos".to_string(),
                        Val::new(PhpValue::Long(0), PhpType::Long),
                    );
                }
                write_back(vm, receiver_slot, receiver_var, updated);
                return Some(Ok(ExecResult::Continue));
            }
        
        None
    }
}

pub static SPL_FILE: SplFileHandler = SplFileHandler;
