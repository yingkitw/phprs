//! `SplHeap family` methods for the phprs VM.
//!
//! Part of the built-in class surface — see `super::ClassMethods`.

use super::{write_back, ClassMethods, MethodCall};
use crate::engine::types::{PhpArray, PhpType, PhpValue, Val};
use crate::engine::vm::execute_data::{ExecResult, clone_val};

/// Handler for the built-in class methods of this module.
pub struct SplHeapHandler;

impl ClassMethods for SplHeapHandler {
    fn class_names(&self) -> &'static [&'static str] {
        &["SplHeap", "SplPriorityQueue", "SplMinHeap", "SplMaxHeap"]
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
            let mut storage = obj
                .properties
                .get("__storage")
                .map(clone_val)
                .unwrap_or_else(|| Val::new(PhpValue::Array(Box::default()), PhpType::Array));
            let is_min_heap = class_name == "SplMinHeap";

            // Helper: compare two values for heap ordering.
            // Returns Ordering::Less if a should come before b (a has higher priority).
            let compare_vals = |a: &Val, b: &Val| -> std::cmp::Ordering {
                use crate::engine::operators::{zval_get_long, zval_get_string};
                let ord = match (&a.value, &b.value) {
                    (PhpValue::Long(x), PhpValue::Long(y)) => x.cmp(y),
                    (PhpValue::Double(x), PhpValue::Double(y)) => {
                        x.partial_cmp(y).unwrap_or(std::cmp::Ordering::Equal)
                    }
                    (PhpValue::Long(x), PhpValue::Double(y)) => (*x as f64)
                        .partial_cmp(y)
                        .unwrap_or(std::cmp::Ordering::Equal),
                    (PhpValue::Double(x), PhpValue::Long(y)) => x
                        .partial_cmp(&(*y as f64))
                        .unwrap_or(std::cmp::Ordering::Equal),
                    _ => {
                        let as_l = zval_get_long(a);
                        let bs_l = zval_get_long(b);
                        if as_l != 0 || bs_l != 0 {
                            as_l.cmp(&bs_l)
                        } else {
                            zval_get_string(a).as_str().cmp(zval_get_string(b).as_str())
                        }
                    }
                };
                // Reverse: higher value = higher priority = comes first (Less)
                ord.reverse()
            };

            if mn == "insert" {
                let mut updated = clone_val(receiver);
                if let PhpValue::Object(ref mut _o) = updated.value
                    && let PhpValue::Array(ref mut arr) = storage.value
                {
                    if class_name == "SplPriorityQueue" {
                        // Store as nested array [value, priority]
                        let value = args
                            .first()
                            .map(clone_val)
                            .unwrap_or_else(|| Val::new(PhpValue::Long(0), PhpType::Null));
                        let priority = args
                            .get(1)
                            .map(clone_val)
                            .unwrap_or_else(|| Val::new(PhpValue::Long(0), PhpType::Long));
                        let mut pair = PhpArray::new();
                        let _ =
                            crate::engine::hash::hash_add_or_update(&mut pair, None, 0, value, 0);
                        let _ = crate::engine::hash::hash_add_or_update(
                            &mut pair, None, 1, priority, 0,
                        );
                        let idx = arr.ar_data.len() as u64;
                        let _ = crate::engine::hash::hash_add_or_update(
                            arr,
                            None,
                            idx,
                            Val::new(PhpValue::Array(Box::new(pair)), PhpType::Array),
                            0,
                        );
                    } else {
                        let idx = arr.ar_data.len() as u64;
                        let _ = crate::engine::hash::hash_add_or_update(
                            arr,
                            None,
                            idx,
                            args.first()
                                .map(clone_val)
                                .unwrap_or_else(|| Val::new(PhpValue::Long(0), PhpType::Null)),
                            0,
                        );
                    }
                }
                // Write back the modified storage to the updated object
                if let PhpValue::Object(ref mut o) = updated.value {
                    o.properties.insert("__storage".to_string(), storage);
                }
                write_back(vm, receiver_slot, receiver_var, updated);
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, Val::new(PhpValue::Long(0), PhpType::Null));
                }
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "extract" {
                // Sort and extract the top element
                let result = if let PhpValue::Array(ref mut arr) = storage.value {
                    if arr.ar_data.is_empty() {
                        Val::new(PhpValue::Long(0), PhpType::Null)
                    } else {
                        // Sort: for SplHeap/SplMaxHeap/SplPriorityQueue, max on top; for SplMinHeap, min on top
                        if class_name == "SplPriorityQueue" {
                            arr.ar_data.sort_by(|a, b| {
                                let pa = if let PhpValue::Array(ref p) = a.val.value {
                                    p.ar_data.get(1).map(|b| &b.val).cloned()
                                } else {
                                    None
                                };
                                let pb = if let PhpValue::Array(ref p) = b.val.value {
                                    p.ar_data.get(1).map(|b| &b.val).cloned()
                                } else {
                                    None
                                };
                                match (pa, pb) {
                                    (Some(pa), Some(pb)) => {
                                        if is_min_heap {
                                            compare_vals(&pb, &pa)
                                        } else {
                                            compare_vals(&pa, &pb)
                                        }
                                    }
                                    _ => std::cmp::Ordering::Equal,
                                }
                            });
                            // Extract first element's value (index 0 of the pair)
                            if let PhpValue::Array(ref pair) = arr.ar_data[0].val.value {
                                if let Some(v) = pair.ar_data.first() {
                                    clone_val(&v.val)
                                } else {
                                    Val::new(PhpValue::Long(0), PhpType::Null)
                                }
                            } else {
                                Val::new(PhpValue::Long(0), PhpType::Null)
                            }
                        } else {
                            arr.ar_data.sort_by(|a, b| {
                                if is_min_heap {
                                    compare_vals(&b.val, &a.val)
                                } else {
                                    compare_vals(&a.val, &b.val)
                                }
                            });
                            clone_val(&arr.ar_data[0].val)
                        }
                    }
                } else {
                    Val::new(PhpValue::Long(0), PhpType::Null)
                };

                let mut updated = clone_val(receiver);
                if let PhpValue::Object(ref mut _o) = updated.value
                    && let PhpValue::Array(ref mut arr) = storage.value
                    && !arr.ar_data.is_empty()
                {
                    crate::engine::hash::hash_remove_at(arr, 0);
                }
                if let PhpValue::Object(ref mut o) = updated.value {
                    o.properties.insert("__storage".to_string(), storage);
                }
                write_back(vm, receiver_slot, receiver_var, updated);
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, result);
                }
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "top" {
                let result = if let PhpValue::Array(ref mut arr) = storage.value {
                    if arr.ar_data.is_empty() {
                        Val::new(PhpValue::Long(0), PhpType::Null)
                    } else {
                        if class_name == "SplPriorityQueue" {
                            arr.ar_data.sort_by(|a, b| {
                                let pa = if let PhpValue::Array(ref p) = a.val.value {
                                    p.ar_data.get(1).map(|b| &b.val).cloned()
                                } else {
                                    None
                                };
                                let pb = if let PhpValue::Array(ref p) = b.val.value {
                                    p.ar_data.get(1).map(|b| &b.val).cloned()
                                } else {
                                    None
                                };
                                match (pa, pb) {
                                    (Some(pa), Some(pb)) => {
                                        if is_min_heap {
                                            compare_vals(&pb, &pa)
                                        } else {
                                            compare_vals(&pa, &pb)
                                        }
                                    }
                                    _ => std::cmp::Ordering::Equal,
                                }
                            });
                            if let PhpValue::Array(ref pair) = arr.ar_data[0].val.value {
                                if let Some(v) = pair.ar_data.first() {
                                    clone_val(&v.val)
                                } else {
                                    Val::new(PhpValue::Long(0), PhpType::Null)
                                }
                            } else {
                                Val::new(PhpValue::Long(0), PhpType::Null)
                            }
                        } else {
                            arr.ar_data.sort_by(|a, b| {
                                if is_min_heap {
                                    compare_vals(&b.val, &a.val)
                                } else {
                                    compare_vals(&a.val, &b.val)
                                }
                            });
                            clone_val(&arr.ar_data[0].val)
                        }
                    }
                } else {
                    Val::new(PhpValue::Long(0), PhpType::Null)
                };

                let mut updated = clone_val(receiver);
                if let PhpValue::Object(ref mut o) = updated.value {
                    o.properties.insert("__storage".to_string(), storage);
                }
                write_back(vm, receiver_slot, receiver_var, updated);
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

            // Iterator interface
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
            if mn == "valid" {
                let index = obj
                    .properties
                    .get("__index")
                    .map(crate::engine::operators::zval_get_long)
                    .unwrap_or(0);
                let cnt = if let PhpValue::Array(ref arr) = storage.value {
                    arr.ar_data.len() as i64
                } else {
                    0
                };
                let valid = index < cnt;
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
                let index = obj
                    .properties
                    .get("__index")
                    .map(crate::engine::operators::zval_get_long)
                    .unwrap_or(0);
                let result = if let PhpValue::Array(ref arr) = storage.value {
                    if (index as usize) < arr.ar_data.len() {
                        if class_name == "SplPriorityQueue" {
                            if let PhpValue::Array(ref pair) = arr.ar_data[index as usize].val.value
                            {
                                pair.ar_data
                                    .first()
                                    .map(|b| clone_val(&b.val))
                                    .unwrap_or_else(|| Val::new(PhpValue::Long(0), PhpType::Null))
                            } else {
                                Val::new(PhpValue::Long(0), PhpType::Null)
                            }
                        } else {
                            clone_val(&arr.ar_data[index as usize].val)
                        }
                    } else {
                        Val::new(PhpValue::Long(0), PhpType::Null)
                    }
                } else {
                    Val::new(PhpValue::Long(0), PhpType::Null)
                };
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, result);
                }
                return Some(Ok(ExecResult::Continue));
            }
            if mn == "key" {
                let index = obj
                    .properties
                    .get("__index")
                    .map(crate::engine::operators::zval_get_long)
                    .unwrap_or(0);
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, Val::new(PhpValue::Long(index), PhpType::Long));
                }
                return Some(Ok(ExecResult::Continue));
            }
            if mn == "next" {
                let index = obj
                    .properties
                    .get("__index")
                    .map(crate::engine::operators::zval_get_long)
                    .unwrap_or(0);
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
        
        None
    }
}

pub static SPL_HEAP: SplHeapHandler = SplHeapHandler;
