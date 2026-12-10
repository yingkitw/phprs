//! `variables` opcode handlers.!//! Opcode handlers for one family of the VM's instruction set.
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
pub fn execute_nop(_op: &Op, _execute_data: &mut ExecuteData) -> Result<ExecResult, String> {
    Ok(ExecResult::Continue)
}

pub fn execute_fetch_var(op: &Op, execute_data: &mut ExecuteData) -> Result<ExecResult, String> {
    let val = resolve_operand(&op.op1, execute_data);
    if let Some(slot) = result_slot(op) {
        execute_data.set_temp(slot, val);
    }
    Ok(ExecResult::Continue)
}

pub fn execute_assign(op: &Op, execute_data: &mut ExecuteData) -> Result<ExecResult, String> {
    let val = resolve_operand(&op.op2, execute_data);
    if let PhpValue::String(var_name) = &op.op1.value {
        let name = var_name.as_str();
        let clean = name.strip_prefix('$').unwrap_or(name);
        execute_data.set_var(clean, clone_val(&val));
    }
    if let Some(slot) = result_slot(op) {
        execute_data.set_temp(slot, val);
    }
    Ok(ExecResult::Continue)
}

fn assign_dim_into(arr: &mut PhpArray, append: bool, key: &Option<Val>, val: Val) {
    if append {
        let next_idx = arr.n_num_used as u64;
        let _ = crate::engine::hash::hash_add_or_update(arr, None, next_idx, val, 0);
    } else if let Some(key) = key {
        match &key.value {
            PhpValue::Long(i) => {
                let _ = crate::engine::hash::hash_add_or_update(arr, None, *i as u64, val, 0);
            }
            PhpValue::Double(d) if d.fract() == 0.0 => {
                let _ = crate::engine::hash::hash_add_or_update(arr, None, *d as i64 as u64, val, 0);
            }
            PhpValue::String(ks) => {
                let key_zs = Box::new(crate::engine::string::string_init(ks.as_str(), false));
                let _ = crate::engine::hash::hash_add_or_update(arr, Some(&*key_zs), 0, val, 0);
            }
            _ => {}
        }
    }
}

pub fn execute_assign_dim(op: &Op, execute_data: &mut ExecuteData) -> Result<ExecResult, String> {
    let val = resolve_operand(&op.op2, execute_data);
    let append = op.extended_value == 1;
    let key = if append {
        None
    } else {
        Some(resolve_operand(&op.result, execute_data))
    };

    // Fast path: update the container **in place**. Copying the container
    // array out of the scope and writing it back is O(n) per assignment,
    // which turns `for (...) { $a[$k] = $v; }` into O(n²).
    if let Some(slot) = execute_data.scope_value_mut(&op.op1) {
        if slot.get_type() == PhpType::Null {
            *slot = Val::new(PhpValue::Array(Box::default()), PhpType::Array);
        }
        if let PhpValue::Array(ref mut arr) = slot.value {
            assign_dim_into(arr, append, &key, val);
        }
        return Ok(ExecResult::Continue);
    }

    // Slow path: the operand does not name a scope slot (a literal or a
    // computed expression). Fall back to copy-modify-write-back.
    let write_back = |execute_data: &mut ExecuteData, container: Val, op1: &Val| {
        if is_temp_ref(op1) {
            if let PhpValue::Long(idx) = op1.value {
                execute_data.set_temp(idx as usize, container);
            }
        } else if let PhpValue::String(var_s) = &op1.value {
            let name = var_s.as_str();
            let clean = name.strip_prefix('$').unwrap_or(name);
            execute_data.set_var(clean, container);
        }
    };

    let mut container = if is_temp_ref(&op.op1) {
        resolve_operand(&op.op1, execute_data)
    } else if let PhpValue::String(var_s) = &op.op1.value {
        let name = var_s.as_str();
        let clean = name.strip_prefix('$').unwrap_or(name);
        execute_data.get_var(clean)
    } else {
        return Ok(ExecResult::Continue);
    };

    if container.get_type() == PhpType::Null {
        container = Val::new(PhpValue::Array(Box::default()), PhpType::Array);
    }

    if let PhpValue::Array(ref mut arr) = container.value {
        assign_dim_into(arr, append, &key, val);
        write_back(execute_data, container, &op.op1);
    }
    Ok(ExecResult::Continue)
}

pub fn execute_echo(op: &Op, execute_data: &mut ExecuteData) -> Result<ExecResult, String> {
    let val = resolve_operand(&op.op1, execute_data);
    let had_pending_before = execute_data.pending_exception.is_some();
    let s = if let Some(tostr) = super::calls::call_magic_tostring(&val, execute_data) {
        tostr
    } else {
        crate::engine::operators::zval_get_string(&val)
    };
    if !had_pending_before && execute_data.pending_exception.is_some() {
        // __toString threw: unwind the frame (propagation handled by callers).
        return Ok(ExecResult::Return(val));
    }
    let _ = crate::php::output::php_output_write(s.as_bytes());
    Ok(ExecResult::Continue)
}

pub fn execute_return(op: &Op, execute_data: &mut ExecuteData) -> Result<ExecResult, String> {
    let val = resolve_operand(&op.op1, execute_data);
    Ok(ExecResult::Return(val))
}

pub fn execute_clone_obj(op: &Op, execute_data: &mut ExecuteData) -> Result<ExecResult, String> {
    let obj_val = resolve_operand(&op.op1, execute_data);

    let cloned = if let PhpValue::Object(ref obj) = obj_val.value {
        let mut new_obj = crate::engine::types::PhpObject::new(&obj.class_name);
        for (k, v) in &obj.properties {
            new_obj.properties.insert(k.clone(), clone_val(v));
        }
        new_obj.handle = obj.handle;
        Val::new(PhpValue::Object(Box::new(new_obj)), PhpType::Object)
    } else {
        Val::new(PhpValue::Long(0), PhpType::Null)
    };

    if let Some(slot) = result_slot(op) {
        execute_data.set_temp(slot, cloned);
    }
    Ok(ExecResult::Continue)
}

pub fn execute_unset(op: &Op, execute_data: &mut ExecuteData) -> Result<ExecResult, String> {
    if let PhpValue::String(ref s) = op.op1.value {
        let vname = s.as_str();
        let name = vname.strip_prefix('$').unwrap_or(vname);
        execute_data.unset_var(name);
    }
    Ok(ExecResult::Continue)
}

pub fn execute_assign_obj(op: &Op, execute_data: &mut ExecuteData) -> Result<ExecResult, String> {
    let val = resolve_operand(&op.result, execute_data);
    let obj = resolve_operand(&op.op1, execute_data);
    if let PhpValue::Object(obj_inner) = &obj.value {
        let mut updated = crate::engine::types::PhpObject::new(&obj_inner.class_name);
        updated.properties = obj_inner.properties.clone();
        if let PhpValue::String(prop_name) = &op.op2.value {
            updated
                .properties
                .insert(prop_name.as_str().to_string(), clone_val(&val));
        }
        let new_obj = Val::new(PhpValue::Object(Box::new(updated)), PhpType::Object);
        // Write back to the variable/temp holding the object
        if is_var_ref(&op.op1)
            && let PhpValue::String(ref name) = op.op1.value
        {
            let n = name.as_str();
            let clean = n.strip_prefix('$').unwrap_or(n);
            execute_data.set_var(clean, new_obj);
        } else if is_temp_ref(&op.op1)
            && let PhpValue::Long(idx) = op.op1.value
        {
            execute_data.set_temp(idx as usize, new_obj);
        }
    }
    Ok(ExecResult::Continue)
}

pub fn execute_is_set(op: &Op, execute_data: &mut ExecuteData) -> Result<ExecResult, String> {
    let val = resolve_operand(&op.op1, execute_data);
    let result = val.get_type() != PhpType::Null && val.get_type() != PhpType::Undef;
    if let Some(slot) = result_slot(op) {
        execute_data.set_temp(slot, crate::engine::vm::args::make_bool(result));
    }
    Ok(ExecResult::Continue)
}

pub fn execute_empty(op: &Op, execute_data: &mut ExecuteData) -> Result<ExecResult, String> {
    let val = resolve_operand(&op.op1, execute_data);
    let is_empty = match val.get_type() {
        PhpType::Null | PhpType::False | PhpType::Undef => true,
        PhpType::Long => crate::engine::operators::zval_get_long(&val) == 0,
        PhpType::Double => crate::engine::operators::zval_get_double(&val) == 0.0,
        PhpType::String => {
            let s = crate::engine::operators::zval_get_string(&val);
            s.as_str().is_empty() || s.as_str() == "0"
        }
        PhpType::Array => {
            if let PhpValue::Array(arr) = &val.value {
                arr.ar_data.is_empty()
            } else {
                false
            }
        }
        _ => false,
    };
    if let Some(slot) = result_slot(op) {
        execute_data.set_temp(slot, crate::engine::vm::args::make_bool(is_empty));
    }
    Ok(ExecResult::Continue)
}

pub fn execute_yield(op: &Op, execute_data: &mut ExecuteData) -> Result<ExecResult, String> {
    let yield_value = resolve_operand(&op.op1, execute_data);
    let yield_key = resolve_operand(&op.op2, execute_data);
    // Signal the execution loop to break, carrying the yielded value and key.
    // We store the key in a separate field on ExecuteData.
    execute_data.generator_yield_requested = Some(yield_value);
    execute_data.generator_yield_key = Some(yield_key);
    Ok(ExecResult::Continue)
}

/// BindCapture: record a closure capture value at creation time.
/// op1 = closure name constant, op2 = capture variable name constant,
/// result = operand holding the captured value.
pub fn execute_bind_capture(op: &Op, execute_data: &mut ExecuteData) -> Result<ExecResult, String> {
    let closure_name = crate::engine::operators::zval_get_string(&op.op1);
    let var_name_raw = crate::engine::operators::zval_get_string(&op.op2);
    let vn = var_name_raw.as_str();
    let var_name = vn.strip_prefix('$').unwrap_or(vn).to_string();
    let value = resolve_operand(&op.result, execute_data);
    execute_data
        .closure_captures
        .entry(closure_name.as_str().to_string())
        .or_default()
        .insert(var_name, clone_val(&value));
    Ok(ExecResult::Continue)
}
