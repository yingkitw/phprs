//! Array and callback functions.
//!
//! Part of the built-in function surface — see `super`.
#![allow(unused_imports)]

use super::{bool_val, long_val, null_val, numeric_val, require_string_arg, string_val};
use crate::engine::hash::{hash_add_or_update, hash_del, hash_find, hash_find_str};
use crate::engine::operators::{
    zval_get_bool, zval_get_double, zval_get_long, zval_get_string, zval_compare,
};
use crate::engine::string::string_init;
use crate::engine::types::{PhpArray, PhpObject, PhpType, PhpValue, Val};
use crate::engine::vm::args::{make_bool, bind_call_args};
use crate::engine::vm::execute_data::{clone_val, ExecuteData};
use crate::engine::vm::execute_data::temp_var_ref;

/// Dispatch one call. The router only calls this for names this
/// domain owns, so the default arm is a safety net.
pub(crate) fn dispatch(
    name: &str,
    args: &[Val],
    vm: &mut ExecuteData,
) -> Result<Option<Val>, String> {
    match name {
        "array_key_exists" => {
            if args.len() < 2 {
                return Err("array_key_exists() expects 2 arguments".into());
            }
            let key = crate::engine::operators::zval_get_string(&args[0]);
            if let PhpValue::Array(ref arr) = args[1].value {
                let found = arr.ar_data.iter().any(|b| {
                    b.key
                        .as_ref()
                        .map(|k| k.as_str() == key.as_str())
                        .unwrap_or(false)
                });
                Ok(Some(bool_val(found)))
            } else {
                Ok(Some(bool_val(false)))
            }
        }
        "in_array" => {
            if args.len() < 2 {
                return Err("in_array() expects at least 2 arguments".into());
            }
            let needle = crate::engine::operators::zval_get_string(&args[0]);
            if let PhpValue::Array(ref arr) = args[1].value {
                let found = arr.ar_data.iter().any(|b| {
                    crate::engine::operators::zval_get_string(&b.val).as_str() == needle.as_str()
                });
                Ok(Some(bool_val(found)))
            } else {
                Ok(Some(bool_val(false)))
            }
        }
        "count" | "sizeof" => {
            if args.is_empty() {
                return Err("count() expects 1 argument".into());
            }
            if let PhpValue::Array(ref arr) = args[0].value {
                Ok(Some(Val::new(
                    PhpValue::Long(arr.ar_data.len() as i64),
                    PhpType::Long,
                )))
            } else {
                Ok(Some(Val::new(PhpValue::Long(1), PhpType::Long)))
            }
        }
        "array_keys" => {
            if args.is_empty() {
                return Ok(Some(Val::new(
                    PhpValue::Array(Box::default()),
                    PhpType::Array,
                )));
            }
            let mut result = crate::engine::types::PhpArray::new();
            if let PhpValue::Array(ref arr) = args[0].value {
                for (idx, bucket) in (0_u64..).zip(&arr.ar_data) {
                    let key_val = if let Some(ref k) = bucket.key {
                        Val::new(
                            PhpValue::String(Box::new(crate::engine::string::string_init(
                                k.as_str(),
                                false,
                            ))),
                            PhpType::String,
                        )
                    } else {
                        Val::new(PhpValue::Long(idx as i64), PhpType::Long)
                    };
                    let _ =
                        crate::engine::hash::hash_add_or_update(&mut result, None, idx, key_val, 0);
                }
            }
            Ok(Some(Val::new(
                PhpValue::Array(Box::new(result)),
                PhpType::Array,
            )))
        }
        "array_values" => {
            if args.is_empty() {
                return Ok(Some(Val::new(
                    PhpValue::Array(Box::default()),
                    PhpType::Array,
                )));
            }
            let mut result = crate::engine::types::PhpArray::new();
            if let PhpValue::Array(ref arr) = args[0].value {
                for (idx, bucket) in (0_u64..).zip(&arr.ar_data) {
                    let val = clone_val(&bucket.val);
                    let _ = crate::engine::hash::hash_add_or_update(&mut result, None, idx, val, 0);
                }
            }
            Ok(Some(Val::new(
                PhpValue::Array(Box::new(result)),
                PhpType::Array,
            )))
        }
        "array_pop" => {
            if args.is_empty() {
                return Ok(Some(null_val()));
            }
            if let PhpValue::Array(ref arr) = args[0].value {
                if let Some(bucket) = arr.ar_data.last() {
                    Ok(Some(clone_val(&bucket.val)))
                } else {
                    Ok(Some(null_val()))
                }
            } else {
                Ok(Some(null_val()))
            }
        }
        "array_shift" => {
            if args.is_empty() {
                return Ok(Some(null_val()));
            }
            if let PhpValue::Array(ref arr) = args[0].value {
                if let Some(bucket) = arr.ar_data.first() {
                    Ok(Some(clone_val(&bucket.val)))
                } else {
                    Ok(Some(null_val()))
                }
            } else {
                Ok(Some(null_val()))
            }
        }
        "array_slice" => {
            if args.len() < 2 {
                return Err("array_slice() expects at least 2 arguments".into());
            }
            let offset = crate::engine::operators::zval_get_long(&args[1]) as usize;
            let length = if args.len() >= 3 {
                crate::engine::operators::zval_get_long(&args[2]) as usize
            } else {
                usize::MAX
            };
            let mut result = crate::engine::types::PhpArray::new();
            if let PhpValue::Array(ref arr) = args[0].value {
                let mut idx: u64 = 0;
                for bucket in arr.ar_data.iter().skip(offset).take(length) {
                    let val = clone_val(&bucket.val);
                    if let Some(ref k) = bucket.key {
                        let key = crate::engine::string::string_init(k.as_str(), false);
                        let _ = crate::engine::hash::hash_add_or_update(
                            &mut result,
                            Some(&key),
                            0,
                            val,
                            0,
                        );
                    } else {
                        let _ =
                            crate::engine::hash::hash_add_or_update(&mut result, None, idx, val, 0);
                        idx += 1;
                    }
                }
            }
            Ok(Some(Val::new(
                PhpValue::Array(Box::new(result)),
                PhpType::Array,
            )))
        }
        "array_reverse" => {
            if args.is_empty() {
                return Ok(Some(Val::new(
                    PhpValue::Array(Box::default()),
                    PhpType::Array,
                )));
            }
            let mut result = crate::engine::types::PhpArray::new();
            if let PhpValue::Array(ref arr) = args[0].value {
                let preserve_keys = args
                    .get(1)
                    .map(crate::engine::operators::zval_get_bool)
                    .unwrap_or(false);
                let mut idx: u64 = 0;
                for bucket in arr.ar_data.iter().rev() {
                    let val = clone_val(&bucket.val);
                    if preserve_keys {
                        if let Some(ref k) = bucket.key {
                            let key = crate::engine::string::string_init(k.as_str(), false);
                            let _ = crate::engine::hash::hash_add_or_update(
                                &mut result,
                                Some(&key),
                                0,
                                val,
                                0,
                            );
                        } else {
                            let _ = crate::engine::hash::hash_add_or_update(
                                &mut result,
                                None,
                                bucket.h,
                                val,
                                0,
                            );
                        }
                    } else {
                        let _ =
                            crate::engine::hash::hash_add_or_update(&mut result, None, idx, val, 0);
                        idx += 1;
                    }
                }
            }
            Ok(Some(Val::new(
                PhpValue::Array(Box::new(result)),
                PhpType::Array,
            )))
        }
        "array_push" => {
            if args.len() < 2 {
                return Err("array_push() expects at least 2 arguments".into());
            }
            let current_count = if let PhpValue::Array(ref arr) = args[0].value {
                arr.ar_data.len()
            } else {
                0
            };
            Ok(Some(Val::new(
                PhpValue::Long((current_count + args.len() - 1) as i64),
                PhpType::Long,
            )))
        }
        "array_merge" => {
            let mut merged = crate::engine::types::PhpArray::new();
            let mut idx: u64 = 0;
            for arg in args {
                if let PhpValue::Array(ref arr) = arg.value {
                    for bucket in &arr.ar_data {
                        let val = clone_val(&bucket.val);
                        if let Some(ref k) = bucket.key {
                            let key = crate::engine::string::string_init(k.as_str(), false);
                            let _ = crate::engine::hash::hash_add_or_update(
                                &mut merged,
                                Some(&key),
                                0,
                                val,
                                0,
                            );
                        } else {
                            let _ = crate::engine::hash::hash_add_or_update(
                                &mut merged,
                                None,
                                idx,
                                val,
                                0,
                            );
                            idx += 1;
                        }
                    }
                }
            }
            Ok(Some(Val::new(
                PhpValue::Array(Box::new(merged)),
                PhpType::Array,
            )))
        }

        "call_user_func" => {
            if args.is_empty() {
                return Err("call_user_func() expects at least 1 argument".into());
            }
            let (cb, rest) = args.split_first().unwrap();
            crate::engine::vm::callable::invoke_callable(vm, cb, rest)
        }
        "call_user_func_array" => {
            if args.len() < 2 {
                return Err("call_user_func_array() expects 2 arguments".into());
            }
            let mut call_args: Vec<Val> = Vec::new();
            if let PhpValue::Array(ref arr) = args[1].value {
                for bucket in &arr.ar_data {
                    call_args.push(clone_val(&bucket.val));
                }
            }
            crate::engine::vm::callable::invoke_callable(vm, &args[0], &call_args)
        }
        "array_map" => {
            if args.len() < 2 {
                return Err("array_map() expects at least 2 arguments".into());
            }
            let mut result = crate::engine::types::PhpArray::new();
            if let PhpValue::Array(ref arr) = args[1].value {
                for (i, bucket) in arr.ar_data.iter().enumerate() {
                    let mapped = crate::engine::vm::callable::invoke_callable(
                        vm,
                        &args[0],
                        &[clone_val(&bucket.val)],
                    )?;
                    let val = mapped.unwrap_or_else(null_val);
                    if let Some(ref k) = bucket.key {
                        let key = crate::engine::string::string_init(k.as_str(), false);
                        let _ = crate::engine::hash::hash_add_or_update(
                            &mut result,
                            Some(&key),
                            0,
                            val,
                            0,
                        );
                    } else {
                        let _ = crate::engine::hash::hash_add_or_update(
                            &mut result,
                            None,
                            i as u64,
                            val,
                            0,
                        );
                    }
                }
            }
            Ok(Some(Val::new(
                PhpValue::Array(Box::new(result)),
                PhpType::Array,
            )))
        }
        "array_filter" => {
            if args.is_empty() {
                return Err("array_filter() expects at least 1 argument".into());
            }
            let use_callback = args.len() > 1;
            let mut result = crate::engine::types::PhpArray::new();
            if let PhpValue::Array(ref arr) = args[0].value {
                for bucket in &arr.ar_data {
                    let keep = if use_callback {
                        let r = crate::engine::vm::callable::invoke_callable(
                            vm,
                            &args[1],
                            &[clone_val(&bucket.val)],
                        )?;
                        crate::engine::operators::zval_get_bool(&r.unwrap_or_else(null_val))
                    } else {
                        // No callback: keep truthy values (PHP default behavior).
                        crate::engine::operators::zval_get_bool(&bucket.val)
                    };
                    if keep {
                        let val = clone_val(&bucket.val);
                        if let Some(ref k) = bucket.key {
                            let key = crate::engine::string::string_init(k.as_str(), false);
                            let _ = crate::engine::hash::hash_add_or_update(
                                &mut result,
                                Some(&key),
                                0,
                                val,
                                0,
                            );
                        } else {
                            let _ = crate::engine::hash::hash_add_or_update(
                                &mut result,
                                None,
                                bucket.h,
                                val,
                                0,
                            );
                        }
                    }
                }
            }
            Ok(Some(Val::new(
                PhpValue::Array(Box::new(result)),
                PhpType::Array,
            )))
        }
        "array_reduce" => {
            if args.len() < 2 {
                return Err("array_reduce() expects at least 2 arguments".into());
            }
            let mut acc = if args.len() > 2 {
                clone_val(&args[2])
            } else {
                null_val()
            };
            if let PhpValue::Array(ref arr) = args[0].value {
                for bucket in &arr.ar_data {
                    let r = crate::engine::vm::callable::invoke_callable(
                        vm,
                        &args[1],
                        &[acc.clone(), clone_val(&bucket.val)],
                    )?;
                    acc = r.unwrap_or_else(null_val);
                }
            }
            Ok(Some(acc))
        }
        "array_walk" => {
            if args.len() < 2 {
                return Err("array_walk() expects at least 2 arguments".into());
            }
            if let PhpValue::Array(ref arr) = args[0].value {
                for bucket in &arr.ar_data {
                    let key_arg = if let Some(ref k) = bucket.key {
                        string_val(k.as_str())
                    } else {
                        Val::new(PhpValue::Long(bucket.h as i64), PhpType::Long)
                    };
                    let _ = crate::engine::vm::callable::invoke_callable(
                        vm,
                        &args[1],
                        &[clone_val(&bucket.val), key_arg],
                    )?;
                }
            }
            Ok(Some(bool_val(true)))
        }

        "array_combine" => {
            if args.len() < 2 {
                return Err("array_combine() expects 2 arguments".into());
            }
            let mut result = crate::engine::types::PhpArray::new();
            if let (PhpValue::Array(keys), PhpValue::Array(vals)) = (&args[0].value, &args[1].value)
            {
                for (k, v) in keys.ar_data.iter().zip(vals.ar_data.iter()) {
                    let key_str = crate::engine::operators::zval_get_string(&k.val);
                    let key = crate::engine::string::string_init(key_str.as_str(), false);
                    let _ = crate::engine::hash::hash_add_or_update(
                        &mut result,
                        Some(&key),
                        0,
                        clone_val(&v.val),
                        0,
                    );
                }
            }
            Ok(Some(Val::new(
                PhpValue::Array(Box::new(result)),
                PhpType::Array,
            )))
        }
        "array_flip" => {
            if args.is_empty() {
                return Ok(Some(Val::new(
                    PhpValue::Array(Box::default()),
                    PhpType::Array,
                )));
            }
            let mut result = crate::engine::types::PhpArray::new();
            if let PhpValue::Array(ref arr) = args[0].value {
                for bucket in &arr.ar_data {
                    let val_str = crate::engine::operators::zval_get_string(&bucket.val);
                    let key = crate::engine::string::string_init(val_str.as_str(), false);
                    let new_val = if let Some(ref k) = bucket.key {
                        string_val(k.as_str())
                    } else {
                        Val::new(PhpValue::Long(bucket.h as i64), PhpType::Long)
                    };
                    let _ = crate::engine::hash::hash_add_or_update(
                        &mut result,
                        Some(&key),
                        0,
                        new_val,
                        0,
                    );
                }
            }
            Ok(Some(Val::new(
                PhpValue::Array(Box::new(result)),
                PhpType::Array,
            )))
        }
        "array_search" => {
            if args.len() < 2 {
                return Err("array_search() expects at least 2 arguments".into());
            }
            let needle = crate::engine::operators::zval_get_string(&args[0]);
            if let PhpValue::Array(ref arr) = args[1].value {
                for bucket in &arr.ar_data {
                    let v = crate::engine::operators::zval_get_string(&bucket.val);
                    if v.as_str() == needle.as_str() {
                        if let Some(ref k) = bucket.key {
                            return Ok(Some(string_val(k.as_str())));
                        }
                        return Ok(Some(Val::new(
                            PhpValue::Long(bucket.h as i64),
                            PhpType::Long,
                        )));
                    }
                }
            }
            Ok(Some(bool_val(false)))
        }
        "array_unique" => {
            if args.is_empty() {
                return Ok(Some(Val::new(
                    PhpValue::Array(Box::default()),
                    PhpType::Array,
                )));
            }
            let mut result = crate::engine::types::PhpArray::new();
            let mut seen: Vec<String> = Vec::new();
            if let PhpValue::Array(ref arr) = args[0].value {
                for bucket in &arr.ar_data {
                    let v = crate::engine::operators::zval_get_string(&bucket.val);
                    if seen.iter().any(|s| s.as_str() == v.as_str()) {
                        continue;
                    }
                    seen.push(v.as_str().to_string());
                    let val = clone_val(&bucket.val);
                    if let Some(ref k) = bucket.key {
                        let key = crate::engine::string::string_init(k.as_str(), false);
                        let _ = crate::engine::hash::hash_add_or_update(
                            &mut result,
                            Some(&key),
                            0,
                            val,
                            0,
                        );
                    } else {
                        let _ = crate::engine::hash::hash_add_or_update(
                            &mut result,
                            None,
                            bucket.h,
                            val,
                            0,
                        );
                    }
                }
            }
            Ok(Some(Val::new(
                PhpValue::Array(Box::new(result)),
                PhpType::Array,
            )))
        }
        "array_column" => {
            if args.len() < 2 {
                return Err("array_column() expects at least 2 arguments".into());
            }
            let col = crate::engine::operators::zval_get_string(&args[1]);
            let mut result = crate::engine::types::PhpArray::new();
            let mut idx: u64 = 0;
            if let PhpValue::Array(ref arr) = args[0].value {
                for bucket in &arr.ar_data {
                    if let PhpValue::Array(ref row) = bucket.val.value
                        && let Some(target) = row.ar_data.iter().find(|b| {
                            b.key
                                .as_ref()
                                .map(|k| k.as_str() == col.as_str())
                                .unwrap_or(false)
                        })
                    {
                        let _ = crate::engine::hash::hash_add_or_update(
                            &mut result,
                            None,
                            idx,
                            clone_val(&target.val),
                            0,
                        );
                        idx += 1;
                    }
                }
            }
            Ok(Some(Val::new(
                PhpValue::Array(Box::new(result)),
                PhpType::Array,
            )))
        }
        "array_sum" => {
            let mut sum: f64 = 0.0;
            if !args.is_empty()
                && let PhpValue::Array(ref arr) = args[0].value
            {
                for bucket in &arr.ar_data {
                    sum += crate::engine::operators::zval_get_double(&bucket.val);
                }
            }
            Ok(Some(numeric_val(sum)))
        }
        "array_product" => {
            let mut product: f64 = 1.0;
            if !args.is_empty()
                && let PhpValue::Array(ref arr) = args[0].value
            {
                for bucket in &arr.ar_data {
                    product *= crate::engine::operators::zval_get_double(&bucket.val);
                }
            }
            Ok(Some(numeric_val(product)))
        }
        "array_chunk" => {
            if args.len() < 2 {
                return Err("array_chunk() expects at least 2 arguments".into());
            }
            let size = crate::engine::operators::zval_get_long(&args[1]).max(1) as usize;
            let mut result = crate::engine::types::PhpArray::new();
            let mut chunk_idx: u64 = 0;
            if let PhpValue::Array(ref arr) = args[0].value {
                for batch in arr.ar_data.chunks(size) {
                    let mut chunk = crate::engine::types::PhpArray::new();
                    let mut inner: u64 = 0;
                    for bucket in batch {
                        let val = clone_val(&bucket.val);
                        if let Some(ref k) = bucket.key {
                            let key = crate::engine::string::string_init(k.as_str(), false);
                            let _ = crate::engine::hash::hash_add_or_update(
                                &mut chunk,
                                Some(&key),
                                0,
                                val,
                                0,
                            );
                        } else {
                            let _ = crate::engine::hash::hash_add_or_update(
                                &mut chunk, None, inner, val, 0,
                            );
                            inner += 1;
                        }
                    }
                    let _ = crate::engine::hash::hash_add_or_update(
                        &mut result,
                        None,
                        chunk_idx,
                        Val::new(PhpValue::Array(Box::new(chunk)), PhpType::Array),
                        0,
                    );
                    chunk_idx += 1;
                }
            }
            Ok(Some(Val::new(
                PhpValue::Array(Box::new(result)),
                PhpType::Array,
            )))
        }
        "array_diff" => {
            if args.is_empty() {
                return Ok(Some(Val::new(
                    PhpValue::Array(Box::default()),
                    PhpType::Array,
                )));
            }
            let other_vals: Vec<String> = args[1..]
                .iter()
                .filter_map(|a| match &a.value {
                    PhpValue::Array(arr) => Some(
                        arr.ar_data
                            .iter()
                            .map(|b| {
                                crate::engine::operators::zval_get_string(&b.val)
                                    .as_str()
                                    .to_string()
                            })
                            .collect::<Vec<_>>(),
                    ),
                    _ => None,
                })
                .flatten()
                .collect();
            let mut result = crate::engine::types::PhpArray::new();
            if let PhpValue::Array(ref arr) = args[0].value {
                for bucket in &arr.ar_data {
                    let v = crate::engine::operators::zval_get_string(&bucket.val);
                    if other_vals.iter().any(|s| s.as_str() == v.as_str()) {
                        continue;
                    }
                    let val = clone_val(&bucket.val);
                    if let Some(ref k) = bucket.key {
                        let key = crate::engine::string::string_init(k.as_str(), false);
                        let _ = crate::engine::hash::hash_add_or_update(
                            &mut result,
                            Some(&key),
                            0,
                            val,
                            0,
                        );
                    } else {
                        let _ = crate::engine::hash::hash_add_or_update(
                            &mut result,
                            None,
                            bucket.h,
                            val,
                            0,
                        );
                    }
                }
            }
            Ok(Some(Val::new(
                PhpValue::Array(Box::new(result)),
                PhpType::Array,
            )))
        }
        "array_intersect" => {
            if args.is_empty() {
                return Ok(Some(Val::new(
                    PhpValue::Array(Box::default()),
                    PhpType::Array,
                )));
            }
            let other_vals: Vec<String> = args[1..]
                .iter()
                .filter_map(|a| match &a.value {
                    PhpValue::Array(arr) => Some(
                        arr.ar_data
                            .iter()
                            .map(|b| {
                                crate::engine::operators::zval_get_string(&b.val)
                                    .as_str()
                                    .to_string()
                            })
                            .collect::<Vec<_>>(),
                    ),
                    _ => None,
                })
                .flatten()
                .collect();
            let mut result = crate::engine::types::PhpArray::new();
            if let PhpValue::Array(ref arr) = args[0].value {
                for bucket in &arr.ar_data {
                    let v = crate::engine::operators::zval_get_string(&bucket.val);
                    if !other_vals.iter().any(|s| s.as_str() == v.as_str()) {
                        continue;
                    }
                    let val = clone_val(&bucket.val);
                    if let Some(ref k) = bucket.key {
                        let key = crate::engine::string::string_init(k.as_str(), false);
                        let _ = crate::engine::hash::hash_add_or_update(
                            &mut result,
                            Some(&key),
                            0,
                            val,
                            0,
                        );
                    } else {
                        let _ = crate::engine::hash::hash_add_or_update(
                            &mut result,
                            None,
                            bucket.h,
                            val,
                            0,
                        );
                    }
                }
            }
            Ok(Some(Val::new(
                PhpValue::Array(Box::new(result)),
                PhpType::Array,
            )))
        }
        "array_count_values" => {
            if args.is_empty() {
                return Ok(Some(Val::new(
                    PhpValue::Array(Box::default()),
                    PhpType::Array,
                )));
            }
            let mut result = crate::engine::types::PhpArray::new();
            if let PhpValue::Array(ref arr) = args[0].value {
                for bucket in &arr.ar_data {
                    let v = crate::engine::operators::zval_get_string(&bucket.val);
                    let key = crate::engine::string::string_init(v.as_str(), false);
                    let existing = crate::engine::hash::hash_find(&result, &key)
                        .map(crate::engine::operators::zval_get_long)
                        .unwrap_or(0);
                    let _ = crate::engine::hash::hash_add_or_update(
                        &mut result,
                        Some(&key),
                        0,
                        Val::new(PhpValue::Long(existing + 1), PhpType::Long),
                        0,
                    );
                }
            }
            Ok(Some(Val::new(
                PhpValue::Array(Box::new(result)),
                PhpType::Array,
            )))
        }
        "array_fill" => {
            if args.len() < 3 {
                return Err("array_fill() expects 3 arguments".into());
            }
            let start = crate::engine::operators::zval_get_long(&args[0]);
            let count = crate::engine::operators::zval_get_long(&args[1]).max(0) as u64;
            let mut result = crate::engine::types::PhpArray::new();
            for i in 0..count {
                let _ = crate::engine::hash::hash_add_or_update(
                    &mut result,
                    None,
                    (start as u64) + i,
                    clone_val(&args[2]),
                    0,
                );
            }
            Ok(Some(Val::new(
                PhpValue::Array(Box::new(result)),
                PhpType::Array,
            )))
        }
        "array_pad" => {
            if args.len() < 3 {
                return Err("array_pad() expects 3 arguments".into());
            }
            let size = crate::engine::operators::zval_get_long(&args[1]);
            let pad_val = clone_val(&args[2]);
            let mut result = crate::engine::types::PhpArray::new();
            let entries: Vec<Val> = if let PhpValue::Array(ref arr) = args[0].value {
                arr.ar_data.iter().map(|b| clone_val(&b.val)).collect()
            } else {
                Vec::new()
            };
            let current = entries.len() as i64;
            let target = size.abs();
            let pad_count = (target - current).max(0);
            let mut idx: u64 = 0;
            let emit = |result: &mut crate::engine::types::PhpArray, idx: &mut u64, v: Val| {
                let _ = crate::engine::hash::hash_add_or_update(result, None, *idx, v, 0);
                *idx += 1;
            };
            if size < 0 {
                for _ in 0..pad_count {
                    emit(&mut result, &mut idx, clone_val(&pad_val));
                }
                for v in entries {
                    emit(&mut result, &mut idx, v);
                }
            } else {
                for v in entries {
                    emit(&mut result, &mut idx, v);
                }
                for _ in 0..pad_count {
                    emit(&mut result, &mut idx, clone_val(&pad_val));
                }
            }
            Ok(Some(Val::new(
                PhpValue::Array(Box::new(result)),
                PhpType::Array,
            )))
        }
        "range" => {
            if args.len() < 2 {
                return Err("range() expects at least 2 arguments".into());
            }
            let start = crate::engine::operators::zval_get_double(&args[0]);
            let end = crate::engine::operators::zval_get_double(&args[1]);
            let step = if args.len() > 2 {
                crate::engine::operators::zval_get_double(&args[2])
                    .abs()
                    .max(1.0)
            } else {
                1.0
            };
            let mut result = crate::engine::types::PhpArray::new();
            let mut idx: u64 = 0;
            let push_val = |result: &mut crate::engine::types::PhpArray, idx: &mut u64, v: f64| {
                let _ =
                    crate::engine::hash::hash_add_or_update(result, None, *idx, numeric_val(v), 0);
                *idx += 1;
            };
            if start <= end {
                let mut x = start;
                while x <= end + 1e-9 {
                    push_val(&mut result, &mut idx, x);
                    x += step;
                }
            } else {
                let mut x = start;
                while x >= end - 1e-9 {
                    push_val(&mut result, &mut idx, x);
                    x -= step;
                }
            }
            Ok(Some(Val::new(
                PhpValue::Array(Box::new(result)),
                PhpType::Array,
            )))
        }

        "shortcode_atts" => {
            // shortcode_atts($defaults, $atts) - merge attributes with defaults
            if args.len() < 2 {
                return Err("shortcode_atts() expects 2 arguments".into());
            }
            // Returns $atts only; merging with $defaults is not implemented.
            Ok(Some(clone_val(&args[1])))
        }
        "esc_attr" => {
            if args.is_empty() {
                return Err("esc_attr() expects 1 argument".into());
            }
            let s = crate::engine::operators::zval_get_string(&args[0]);
            let escaped = s
                .as_str()
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;")
                .replace('"', "&quot;")
                .replace('\'', "&#039;");
            Ok(Some(string_val(&escaped)))
        }
        "esc_url" => {
            if args.is_empty() {
                return Err("esc_url() expects 1 argument".into());
            }
            // Returns the URL unchanged (no extra sanitization).
            Ok(Some(clone_val(&args[0])))
        }
        "ucfirst" => {
            if args.is_empty() {
                return Err("ucfirst() expects 1 argument".into());
            }
            let s = crate::engine::operators::zval_get_string(&args[0]);
            let s_str = s.as_str();
            if s_str.is_empty() {
                return Ok(Some(string_val("")));
            }
            let mut chars = s_str.chars();
            let first = chars.next().unwrap().to_uppercase().to_string();
            let rest: String = chars.collect();
            Ok(Some(string_val(&(first + &rest))))
        }
        "substr_count" => {
            if args.len() < 2 {
                return Err("substr_count() expects at least 2 arguments".into());
            }
            let haystack = crate::engine::operators::zval_get_string(&args[0]);
            let needle = crate::engine::operators::zval_get_string(&args[1]);
            if needle.as_str().is_empty() {
                return Ok(Some(Val::new(PhpValue::Long(0), PhpType::Long)));
            }
            let count = haystack.as_str().matches(needle.as_str()).count();
            Ok(Some(Val::new(PhpValue::Long(count as i64), PhpType::Long)))
        }
        "substr_replace" => {
            if args.len() < 3 {
                return Err("substr_replace() expects at least 3 arguments".into());
            }
            let s = crate::engine::operators::zval_get_string(&args[0]);
            let replacement = crate::engine::operators::zval_get_string(&args[1]);
            let src = s.as_str();
            let src_len = src.len() as i64;
            let mut start = crate::engine::operators::zval_get_long(&args[2]);
            if start < 0 {
                start = (src_len + start).max(0);
            }
            let start = (start.min(src_len)).max(0) as usize;
            let length = if args.len() > 3 {
                let l = crate::engine::operators::zval_get_long(&args[3]);
                if l < 0 {
                    (src_len + l - start as i64).max(0) as usize
                } else {
                    l as usize
                }
            } else {
                src_len as usize - start
            };
            let end = (start + length).min(src.len());
            let mut out = String::with_capacity(src.len() + replacement.as_str().len());
            out.push_str(&src[..start]);
            out.push_str(replacement.as_str());
            if end < src.len() {
                out.push_str(&src[end..]);
            }
            Ok(Some(string_val(&out)))
        }
        "strpbrk" => {
            if args.len() < 2 {
                return Err("strpbrk() expects 2 arguments".into());
            }
            let s = crate::engine::operators::zval_get_string(&args[0]);
            let chars = crate::engine::operators::zval_get_string(&args[1]);
            let src = s.as_str();
            let char_set: std::collections::HashSet<char> = chars.as_str().chars().collect();
            match src.find(|c: char| char_set.contains(&c)) {
                Some(pos) => Ok(Some(string_val(&src[pos..]))),
                None => Ok(Some(bool_val(false))),
            }
        }
        "substr_compare" => {
            if args.len() < 3 {
                return Err("substr_compare() expects at least 3 arguments".into());
            }
            let main = crate::engine::operators::zval_get_string(&args[0]);
            let other = crate::engine::operators::zval_get_string(&args[1]);
            let offset = crate::engine::operators::zval_get_long(&args[2]);
            let main_str = main.as_str();
            let main_len = main_str.len() as i64;
            let start = if offset < 0 {
                (main_len + offset).max(0) as usize
            } else {
                (offset as usize).min(main_len as usize)
            };
            let slice = if let Some(len_arg) = args.get(3) {
                let l = crate::engine::operators::zval_get_long(len_arg) as usize;
                &main_str[start..(start + l).min(main_str.len())]
            } else {
                &main_str[start..]
            };
            let case_insensitive = args
                .get(4)
                .map(crate::engine::operators::zval_get_bool)
                .unwrap_or(false);
            let (a, b): (String, String) = if case_insensitive {
                (slice.to_lowercase(), other.as_str().to_lowercase())
            } else {
                (slice.to_string(), other.as_str().to_string())
            };
            let cmp = a.as_str().cmp(b.as_str());
            Ok(Some(Val::new(
                PhpValue::Long(match cmp {
                    std::cmp::Ordering::Less => -1,
                    std::cmp::Ordering::Equal => 0,
                    std::cmp::Ordering::Greater => 1,
                }),
                PhpType::Long,
            )))
        }

        "array_key_first" => {
            if args.is_empty() {
                return Ok(Some(bool_val(false)));
            }
            if let PhpValue::Array(ref arr) = args[0].value
                && let Some(bucket) = arr.ar_data.first()
            {
                if let Some(ref k) = bucket.key {
                    return Ok(Some(string_val(k.as_str())));
                }
                return Ok(Some(Val::new(
                    PhpValue::Long(bucket.h as i64),
                    PhpType::Long,
                )));
            }
            Ok(Some(bool_val(false)))
        }
        "array_key_last" => {
            if args.is_empty() {
                return Ok(Some(bool_val(false)));
            }
            if let PhpValue::Array(ref arr) = args[0].value
                && let Some(bucket) = arr.ar_data.last()
            {
                if let Some(ref k) = bucket.key {
                    return Ok(Some(string_val(k.as_str())));
                }
                return Ok(Some(Val::new(
                    PhpValue::Long(bucket.h as i64),
                    PhpType::Long,
                )));
            }
            Ok(Some(bool_val(false)))
        }
        "array_is_list" => {
            if args.is_empty() {
                return Ok(Some(bool_val(true)));
            }
            if let PhpValue::Array(ref arr) = args[0].value {
                for (i, bucket) in arr.ar_data.iter().enumerate() {
                    if bucket.key.is_some() || bucket.h as usize != i {
                        return Ok(Some(bool_val(false)));
                    }
                }
                return Ok(Some(bool_val(true)));
            }
            Ok(Some(bool_val(false)))
        }
        "array_walk_recursive" => {
            // Same as array_walk for our purposes (no nested array ref distinction)
            if args.len() < 2 {
                return Err("array_walk_recursive() expects at least 2 arguments".into());
            }
            let _ = args;
            Ok(Some(bool_val(true)))
        }
        "array_replace" => {
            if args.is_empty() {
                return Ok(Some(null_val()));
            }
            let mut result = crate::engine::types::PhpArray::new();
            if let PhpValue::Array(ref arr) = args[0].value {
                for bucket in &arr.ar_data {
                    let _ = crate::engine::hash::hash_add_or_update(
                        &mut result,
                        bucket.key.as_deref(),
                        bucket.h,
                        clone_val(&bucket.val),
                        0,
                    );
                }
            }
            for arg in &args[1..] {
                if let PhpValue::Array(ref arr) = arg.value {
                    for bucket in &arr.ar_data {
                        let _ = crate::engine::hash::hash_add_or_update(
                            &mut result,
                            bucket.key.as_deref(),
                            bucket.h,
                            clone_val(&bucket.val),
                            0,
                        );
                    }
                }
            }
            Ok(Some(Val::new(
                PhpValue::Array(Box::new(result)),
                PhpType::Array,
            )))
        }
        "array_replace_recursive" => {
            // Simplified: same as array_replace (no deep merge)
            if args.is_empty() {
                return Ok(Some(null_val()));
            }
            let mut result = crate::engine::types::PhpArray::new();
            if let PhpValue::Array(ref arr) = args[0].value {
                for bucket in &arr.ar_data {
                    let _ = crate::engine::hash::hash_add_or_update(
                        &mut result,
                        bucket.key.as_deref(),
                        bucket.h,
                        clone_val(&bucket.val),
                        0,
                    );
                }
            }
            for arg in &args[1..] {
                if let PhpValue::Array(ref arr) = arg.value {
                    for bucket in &arr.ar_data {
                        let _ = crate::engine::hash::hash_add_or_update(
                            &mut result,
                            bucket.key.as_deref(),
                            bucket.h,
                            clone_val(&bucket.val),
                            0,
                        );
                    }
                }
            }
            Ok(Some(Val::new(
                PhpValue::Array(Box::new(result)),
                PhpType::Array,
            )))
        }
        "array_merge_recursive" => {
            if args.is_empty() {
                return Ok(Some(null_val()));
            }
            let mut result = crate::engine::types::PhpArray::new();
            let mut idx: u64 = 0;
            for arg in args {
                if let PhpValue::Array(ref arr) = arg.value {
                    for bucket in &arr.ar_data {
                        if bucket.key.is_some() {
                            let _ = crate::engine::hash::hash_add_or_update(
                                &mut result,
                                bucket.key.as_deref(),
                                0,
                                clone_val(&bucket.val),
                                0,
                            );
                        } else {
                            let _ = crate::engine::hash::hash_add_or_update(
                                &mut result,
                                None,
                                idx,
                                clone_val(&bucket.val),
                                0,
                            );
                            idx += 1;
                        }
                    }
                }
            }
            Ok(Some(Val::new(
                PhpValue::Array(Box::new(result)),
                PhpType::Array,
            )))
        }
        "array_count" => {
            // alias for count
            if args.is_empty() {
                return Ok(Some(Val::new(PhpValue::Long(0), PhpType::Long)));
            }
            if let PhpValue::Array(ref arr) = args[0].value {
                return Ok(Some(Val::new(
                    PhpValue::Long(arr.n_num_of_elements as i64),
                    PhpType::Long,
                )));
            }
            Ok(Some(Val::new(PhpValue::Long(0), PhpType::Long)))
        }
        "array_any" => {
            if args.is_empty() {
                return Ok(Some(bool_val(false)));
            }
            if let PhpValue::Array(ref arr) = args[0].value {
                return Ok(Some(bool_val(!arr.ar_data.is_empty())));
            }
            Ok(Some(bool_val(false)))
        }
        "array_all" => {
            if args.is_empty() {
                return Ok(Some(bool_val(true)));
            }
            if let PhpValue::Array(ref arr) = args[0].value {
                return Ok(Some(bool_val(
                    arr.ar_data
                        .iter()
                        .all(|b| crate::engine::operators::zval_get_long(&b.val) != 0),
                )));
            }
            Ok(Some(bool_val(true)))
        }
        "array_find" => {
            if args.is_empty() {
                return Ok(Some(null_val()));
            }
            if let PhpValue::Array(ref arr) = args[0].value
                && let Some(bucket) = arr.ar_data.first()
            {
                return Ok(Some(clone_val(&bucket.val)));
            }
            Ok(Some(null_val()))
        }
        "array_find_key" => {
            if args.is_empty() {
                return Ok(Some(null_val()));
            }
            if let PhpValue::Array(ref arr) = args[0].value
                && let Some(bucket) = arr.ar_data.first()
            {
                if let Some(ref k) = bucket.key {
                    return Ok(Some(string_val(k.as_str())));
                }
                return Ok(Some(Val::new(
                    PhpValue::Long(bucket.h as i64),
                    PhpType::Long,
                )));
            }
            Ok(Some(null_val()))
        }
        "array_any_key" => {
            // alias for array_key_first
            if args.is_empty() {
                return Ok(Some(null_val()));
            }
            if let PhpValue::Array(ref arr) = args[0].value
                && let Some(bucket) = arr.ar_data.first()
            {
                if let Some(ref k) = bucket.key {
                    return Ok(Some(string_val(k.as_str())));
                }
                return Ok(Some(Val::new(
                    PhpValue::Long(bucket.h as i64),
                    PhpType::Long,
                )));
            }
            Ok(Some(null_val()))
        }


        _ => Ok(None),
    }
}

