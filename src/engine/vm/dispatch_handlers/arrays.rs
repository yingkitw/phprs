//! `arrays` opcode handlers.!//! Opcode handlers for one family of the VM's instruction set.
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
pub fn execute_init_array(op: &Op, execute_data: &mut ExecuteData) -> Result<ExecResult, String> {
    let arr = crate::engine::types::PhpArray::new();
    let arr_zval = Val::new(PhpValue::Array(Box::new(arr)), PhpType::Array);
    if let Some(slot) = result_slot(op) {
        execute_data.set_temp(slot, arr_zval);
    }
    Ok(ExecResult::Continue)
}

/// The variable name an operand refers to, when it is a variable reference.
///
/// Used to write a mutated receiver back to the variable it came from.
pub(super) fn var_ref_name(v: &Val) -> Option<&str> {
    if is_var_ref(v)
        && let PhpValue::String(ref s) = v.value
    {
        return Some(s.as_str());
    }
    None
}

pub(super) fn temp_slot_index(v: &Val) -> Option<usize> {
    if is_temp_ref(v)
        && let PhpValue::Long(i) = v.value
    {
        return Some(i as usize);
    }
    None
}

pub fn execute_fe_reset(op: &Op, execute_data: &mut ExecuteData) -> Result<ExecResult, String> {
    let arr = resolve_operand(&op.op1, execute_data);
    let Some(iter_slot) = result_slot(op) else {
        return Ok(ExecResult::Continue);
    };
    if let Some(ks) = super::arrays::temp_slot_index(&op.op2) {
        execute_data.fe_key_slots.insert(iter_slot, ks as u32);
    }
    if matches!(arr.value, PhpValue::Array(_)) {
        execute_data.set_temp(iter_slot, Val::new(PhpValue::Long(0), PhpType::Long));
    } else if let PhpValue::Object(ref obj) = arr.value {
        if obj.class_name == "Generator" {
            // Generators keep the object itself as the iterator; FeFetch
            // dispatches to the appropriate method calls.
            execute_data.set_temp(iter_slot, arr.clone());
        } else {
            // PHP semantics: foreach over a plain object iterates its visible
            // properties. Object storage is an unordered HashMap (types.rs is a
            // mature module), so the snapshot iterates in sorted-key order —
            // a documented deviation from PHP's insertion order. Position is
            // tracked in a hidden null-byte-keyed element of the snapshot, so
            // no side table is needed and nested frames can't collide.
            let mut keys: Vec<&String> = obj.properties.keys().collect();
            keys.sort();
            let mut snap = crate::engine::types::PhpArray::new();
            for k in keys {
                let key_zs = crate::engine::string::string_init(k, false);
                let _ = crate::engine::hash::hash_add_or_update(
                    &mut snap,
                    Some(&key_zs),
                    0,
                    clone_val(obj.properties.get(k).unwrap()),
                    0,
                );
            }
            let pos_key = crate::engine::string::string_init("\0fe_pos", false);
            let _ = crate::engine::hash::hash_add_or_update(
                &mut snap,
                Some(&pos_key),
                0,
                Val::new(PhpValue::Long(0), PhpType::Long),
                0,
            );
            snap.n_next_free_element = snap.ar_data.len() as i64;
            execute_data.set_temp(
                iter_slot,
                Val::new(PhpValue::Array(Box::new(snap)), PhpType::Array),
            );
        }
    }
    Ok(ExecResult::Continue)
}

pub fn execute_fe_fetch(op: &Op, execute_data: &mut ExecuteData) -> Result<ExecResult, String> {
    let arr = resolve_operand(&op.op1, execute_data);
    let Some(iter_slot) = result_slot(op) else {
        return Ok(ExecResult::Continue);
    };
    let Some(value_slot) = super::arrays::temp_slot_index(&op.op2) else {
        return Ok(ExecResult::Continue);
    };

    // Handle Generator objects: foreach over a generator is not directly
    // supported via FeFetch because advancing the generator requires VM
    // re-entry (saving/restoring state). Users should use the
    // while($g->valid()) { ... $g->next(); } pattern instead.
    if let PhpValue::Object(ref obj) = arr.value
        && obj.class_name == "Generator"
    {
        return Ok(ExecResult::Jump(op.extended_value));
    }

    // Plain objects iterate their property snapshot materialized by FeReset.
    if matches!(arr.value, PhpValue::Object(_)) {
        let iter_val = execute_data.get_temp(iter_slot);
        let PhpValue::Array(ref snap) = iter_val.value else {
            return Ok(ExecResult::Jump(op.extended_value));
        };
        let mut pos = 0usize;
        let mut entries: Vec<(Option<Box<crate::engine::types::PhpString>>, crate::engine::types::Val)> =
            Vec::new();
        for bucket in &snap.ar_data {
            if let Some(ref k) = bucket.key {
                if k.as_str() == "\0fe_pos" {
                    if let PhpValue::Long(p) = bucket.val.value {
                        pos = p as usize;
                    }
                    continue;
                }
                entries.push((Some(k.clone()), clone_val(&bucket.val)));
            } else {
                entries.push((None, clone_val(&bucket.val)));
            }
        }
        if pos >= entries.len() {
            return Ok(ExecResult::Jump(op.extended_value));
        }
        let (key_zs, elem) = &entries[pos];
        execute_data.set_temp(value_slot, clone_val(elem));
        if let Some(key_slot) = execute_data.fe_key_slots.get(&iter_slot).copied() {
            let key_val = if let Some(k) = key_zs {
                Val::new(
                    PhpValue::String(Box::new(crate::engine::string::string_init(k.as_str(), false))),
                    PhpType::String,
                )
            } else {
                Val::new(PhpValue::Long(pos as i64), PhpType::Long)
            };
            execute_data.set_temp(key_slot as usize, key_val);
        }
        // Advance the hidden position inside the snapshot.
        let mut snap_mut = (**snap).clone();
        for bucket in snap_mut.ar_data.iter_mut() {
            if let Some(ref k) = bucket.key
                && k.as_str() == "\0fe_pos"
            {
                bucket.val = Val::new(PhpValue::Long((pos + 1) as i64), PhpType::Long);
            }
        }
        execute_data.set_temp(
            iter_slot,
            Val::new(PhpValue::Array(Box::new(snap_mut)), PhpType::Array),
        );
        return Ok(ExecResult::Continue);
    }

    let PhpValue::Array(arr) = &arr.value else {
        return Ok(ExecResult::Jump(op.extended_value));
    };

    let iter_val = execute_data.get_temp(iter_slot);
    let current_idx = if let PhpValue::Long(i) = iter_val.value {
        i as u64
    } else {
        0
    };

    if current_idx >= arr.n_num_of_elements as u64 {
        return Ok(ExecResult::Jump(op.extended_value));
    }

    let Some(bucket) = arr.ar_data.get(current_idx as usize) else {
        return Ok(ExecResult::Jump(op.extended_value));
    };
    let elem = clone_val(&bucket.val);
    execute_data.set_temp(value_slot, elem);

    if let Some(key_slot) = execute_data.fe_key_slots.get(&iter_slot).copied() {
        let key_val = if let Some(ref key_zs) = bucket.key {
            Val::new(
                PhpValue::String(Box::new(crate::engine::string::string_init(
                    key_zs.as_str(),
                    false,
                ))),
                PhpType::String,
            )
        } else {
            Val::new(PhpValue::Long(bucket.h as i64), PhpType::Long)
        };
        execute_data.set_temp(key_slot as usize, key_val);
    }

    let next_idx = current_idx + 1;
    execute_data.set_temp(
        iter_slot,
        Val::new(PhpValue::Long(next_idx as i64), PhpType::Long),
    );

    Ok(ExecResult::Continue)
}

pub fn execute_add_array_element(
    op: &Op,
    execute_data: &mut ExecuteData,
) -> Result<ExecResult, String> {
    if is_temp_ref(&op.op1)
        && let PhpValue::Long(slot_idx) = op.op1.value
    {
        let arr_slot = slot_idx as usize;
        let value = resolve_operand(&op.op2, execute_data);
        // Resolve the key before borrowing the slot mutably.
        let keyed = if op.extended_value != 0 {
            let key = resolve_operand(&op.result, execute_data);
            let key_str = crate::engine::operators::zval_get_string(&key);
            Some(Box::new(crate::engine::string::string_init(
                key_str.as_str(),
                false,
            )))
        } else {
            None
        };
        // Append straight into the temp slot: copying the array out and
        // back would make building a list O(n²).
        if let Some(slot) = execute_data.temp_vars.get_mut(arr_slot)
            && let PhpValue::Array(ref mut arr) = slot.value
        {
            match keyed {
                Some(key_zs) => {
                    let _ = crate::engine::hash::hash_add_or_update(arr, Some(&*key_zs), 0, value, 0);
                }
                None => {
                    let next_idx = arr.n_num_used as u64;
                    let _ = crate::engine::hash::hash_add_or_update(arr, None, next_idx, value, 0);
                }
            }
        }
    }
    Ok(ExecResult::Continue)
}

pub fn execute_fetch_dim(op: &Op, execute_data: &mut ExecuteData) -> Result<ExecResult, String> {
    let idx_val = resolve_operand(&op.op2, execute_data);
    // Missing keys read as null (PHP emits a notice but continues)
    let missing = || Val::new(PhpValue::Long(0), PhpType::Null);
    let result_val = if let Some(arr) = execute_data.scope_value_ref(&op.op1)
        && let PhpValue::Array(arr) = &arr.value
    {
        // Read the element straight out of the scope slot: copying the
        // container array out first would make every read O(n).
        match &idx_val.value {
            PhpValue::Long(i) => crate::engine::hash::hash_index_find(arr, *i as u64)
                .map(clone_val)
                .unwrap_or_else(missing),
            PhpValue::Double(d) if d.fract() == 0.0 => {
                crate::engine::hash::hash_index_find(arr, *d as i64 as u64)
                    .map(clone_val)
                    .unwrap_or_else(missing)
            }
            PhpValue::String(s) => crate::engine::hash::hash_find(arr, s)
                .map(clone_val)
                .unwrap_or_else(missing),
            _ => missing(),
        }
    } else {
        let arr_val = resolve_operand(&op.op1, execute_data);
        if let PhpValue::Object(ref obj) = arr_val.value {
            // SimpleXMLElement attribute access: $xml["attr"] → @attr property
            if obj.class_name == "SimpleXMLElement" {
                let key = crate::engine::operators::zval_get_string(&idx_val);
                let attr_key = format!("@{}", key.as_str());
                obj.properties
                    .get(&attr_key)
                    .map(clone_val)
                    .unwrap_or_else(missing)
            } else {
                missing()
            }
        } else {
            missing()
        }
    };
    if let Some(slot) = result_slot(op) {
        execute_data.set_temp(slot, result_val);
    }
    Ok(ExecResult::Continue)
}

pub fn execute_unset_dim(op: &Op, execute_data: &mut ExecuteData) -> Result<ExecResult, String> {
    let key_val = resolve_operand(&op.op2, execute_data);

    // Get the container, remove the key, write it back (clone-modify-set).
    if is_var_ref(&op.op1) {
        if let PhpValue::String(ref s) = op.op1.value {
            let vname = s.as_str();
            let name = vname.strip_prefix('$').unwrap_or(vname);
            let mut container = execute_data.get_var(name);
            if let PhpValue::Array(ref mut arr) = container.value {
                let key_str = crate::engine::operators::zval_get_string(&key_val);
                let key = crate::engine::string::string_init(key_str.as_str(), false);
                let _ = crate::engine::hash::hash_del(arr, &key);
            }
            execute_data.set_var(name, container);
        }
    } else if is_temp_ref(&op.op1)
        && let PhpValue::Long(slot_idx) = op.op1.value
    {
        let slot = slot_idx as usize;
        let mut container = execute_data.get_temp(slot);
        if let PhpValue::Array(ref mut arr) = container.value {
            let key_str = crate::engine::operators::zval_get_string(&key_val);
            let key = crate::engine::string::string_init(key_str.as_str(), false);
            let _ = crate::engine::hash::hash_del(arr, &key);
        }
        execute_data.set_temp(slot, container);
    }
    Ok(ExecResult::Continue)
}

pub fn execute_count(op: &Op, execute_data: &mut ExecuteData) -> Result<ExecResult, String> {
    let val = resolve_operand(&op.op1, execute_data);
    let count = match &val.value {
        PhpValue::Array(arr) => arr.ar_data.len() as i64,
        PhpValue::String(s) => s.as_str().chars().count() as i64,
        _ => 0,
    };
    if let Some(slot) = result_slot(op) {
        execute_data.set_temp(slot, Val::new(PhpValue::Long(count), PhpType::Long));
    }
    Ok(ExecResult::Continue)
}

pub fn execute_keys(op: &Op, execute_data: &mut ExecuteData) -> Result<ExecResult, String> {
    let val = resolve_operand(&op.op1, execute_data);
    let mut result = crate::engine::types::PhpArray::new();
    if let PhpValue::Array(arr) = &val.value {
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
            let _ = crate::engine::hash::hash_add_or_update(&mut result, None, idx, key_val, 0);
        }
    }
    if let Some(slot) = result_slot(op) {
        execute_data.set_temp(
            slot,
            Val::new(PhpValue::Array(Box::new(result)), PhpType::Array),
        );
    }
    Ok(ExecResult::Continue)
}

pub fn execute_values(op: &Op, execute_data: &mut ExecuteData) -> Result<ExecResult, String> {
    let val = resolve_operand(&op.op1, execute_data);
    let mut result = crate::engine::types::PhpArray::new();
    if let PhpValue::Array(arr) = &val.value {
        for (idx, bucket) in (0_u64..).zip(&arr.ar_data) {
            let _ = crate::engine::hash::hash_add_or_update(
                &mut result,
                None,
                idx,
                clone_val(&bucket.val),
                0,
            );
        }
    }
    if let Some(slot) = result_slot(op) {
        execute_data.set_temp(
            slot,
            Val::new(PhpValue::Array(Box::new(result)), PhpType::Array),
        );
    }
    Ok(ExecResult::Continue)
}

pub fn execute_array_diff(op: &Op, execute_data: &mut ExecuteData) -> Result<ExecResult, String> {
    let arr1 = resolve_operand(&op.op1, execute_data);
    let arr2 = resolve_operand(&op.op2, execute_data);
    let mut result = crate::engine::types::PhpArray::new();
    if let (PhpValue::Array(a1), PhpValue::Array(a2)) = (&arr1.value, &arr2.value) {
        let values2: Vec<String> = a2
            .ar_data
            .iter()
            .map(|b| {
                crate::engine::operators::zval_get_string(&b.val)
                    .as_str()
                    .to_string()
            })
            .collect();
        for (idx, bucket) in (0_u64..).zip(&a1.ar_data) {
            let v = crate::engine::operators::zval_get_string(&bucket.val);
            if !values2.contains(&v.as_str().to_string()) {
                let _ = crate::engine::hash::hash_add_or_update(
                    &mut result,
                    None,
                    idx,
                    clone_val(&bucket.val),
                    0,
                );
            }
        }
    }
    if let Some(slot) = result_slot(op) {
        execute_data.set_temp(
            slot,
            Val::new(PhpValue::Array(Box::new(result)), PhpType::Array),
        );
    }
    Ok(ExecResult::Continue)
}

