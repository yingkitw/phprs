//! `arithmetic` opcode handlers.!//! Opcode handlers for one family of the VM's instruction set.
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
pub fn execute_add(op: &Op, execute_data: &mut ExecuteData) -> Result<ExecResult, String> {
    let op1 = resolve_operand(&op.op1, execute_data);
    let op2 = resolve_operand(&op.op2, execute_data);

    // Try JIT inline optimization first
    if let Some(result) = crate::engine::jit::try_inline_operation(Opcode::Add, &op1, &op2) {
        if let Some(slot) = result_slot(op) {
            execute_data.set_temp(slot, result);
        }
        return Ok(ExecResult::Continue);
    }

    // Fallback to regular implementation
    let result = crate::engine::operators::zval_add(&op1, &op2);
    if let Some(slot) = result_slot(op) {
        execute_data.set_temp(slot, result);
    }
    Ok(ExecResult::Continue)
}

pub fn execute_sub(op: &Op, execute_data: &mut ExecuteData) -> Result<ExecResult, String> {
    let op1 = resolve_operand(&op.op1, execute_data);
    let op2 = resolve_operand(&op.op2, execute_data);
    let result = crate::engine::operators::zval_sub(&op1, &op2);
    if let Some(slot) = result_slot(op) {
        execute_data.set_temp(slot, result);
    }
    Ok(ExecResult::Continue)
}

pub fn execute_mul(op: &Op, execute_data: &mut ExecuteData) -> Result<ExecResult, String> {
    let op1 = resolve_operand(&op.op1, execute_data);
    let op2 = resolve_operand(&op.op2, execute_data);
    let result = crate::engine::operators::zval_mul(&op1, &op2);
    if let Some(slot) = result_slot(op) {
        execute_data.set_temp(slot, result);
    }
    Ok(ExecResult::Continue)
}

pub fn execute_div(op: &Op, execute_data: &mut ExecuteData) -> Result<ExecResult, String> {
    let op1 = resolve_operand(&op.op1, execute_data);
    let op2 = resolve_operand(&op.op2, execute_data);
    match crate::engine::operators::zval_div(&op1, &op2) {
        Ok(result) => {
            if let Some(slot) = result_slot(op) {
                execute_data.set_temp(slot, result);
            }
            Ok(ExecResult::Continue)
        }
        Err(e) => Err(e),
    }
}

pub fn execute_concat(op: &Op, execute_data: &mut ExecuteData) -> Result<ExecResult, String> {
    let op1 = resolve_operand(&op.op1, execute_data);
    let op2 = resolve_operand(&op.op2, execute_data);

    // Try JIT inline optimization first
    if let Some(result) = crate::engine::jit::try_inline_operation(Opcode::Concat, &op1, &op2) {
        if let Some(slot) = result_slot(op) {
            execute_data.set_temp(slot, result);
        }
        return Ok(ExecResult::Continue);
    }

    // Optimized string concatenation - pre-allocate exact capacity
    let s1 = if let Some(tostr) = super::calls::call_magic_tostring(&op1, execute_data) {
        tostr
    } else {
        crate::engine::operators::zval_get_string(&op1)
    };
    if execute_data.pending_exception.is_some() {
        // __toString threw: unwind the frame (propagation handled by callers).
        return Ok(ExecResult::Return(op1.clone()));
    }
    let s2 = if let Some(tostr) = super::calls::call_magic_tostring(&op2, execute_data) {
        tostr
    } else {
        crate::engine::operators::zval_get_string(&op2)
    };
    if execute_data.pending_exception.is_some() {
        return Ok(ExecResult::Return(op1.clone()));
    }
    let s1_len = s1.val.len();
    let s2_len = s2.val.len();
    let mut combined = String::with_capacity(s1_len + s2_len);
    combined.push_str(s1.as_str());
    combined.push_str(s2.as_str());

    let result = Val::new(
        PhpValue::String(Box::new(crate::engine::string::string_init(
            &combined, false,
        ))),
        PhpType::String,
    );
    if let Some(slot) = result_slot(op) {
        execute_data.set_temp(slot, result);
    }
    Ok(ExecResult::Continue)
}

pub fn execute_mod(op: &Op, execute_data: &mut ExecuteData) -> Result<ExecResult, String> {
    let op1 = resolve_operand(&op.op1, execute_data);
    let op2 = resolve_operand(&op.op2, execute_data);
    match crate::engine::operators::zval_mod(&op1, &op2) {
        Ok(result) => {
            if let Some(slot) = result_slot(op) {
                execute_data.set_temp(slot, result);
            }
            Ok(ExecResult::Continue)
        }
        Err(e) => Err(e),
    }
}

pub fn execute_bool_not(op: &Op, execute_data: &mut ExecuteData) -> Result<ExecResult, String> {
    let val = resolve_operand(&op.op1, execute_data);
    let b = !crate::engine::operators::zval_get_bool(&val);
    let result = Val::new(
        PhpValue::Long(if b { 1 } else { 0 }),
        if b { PhpType::True } else { PhpType::False },
    );
    if let Some(slot) = result_slot(op) {
        execute_data.set_temp(slot, result);
    }
    Ok(ExecResult::Continue)
}

pub fn execute_bw_and(op: &Op, execute_data: &mut ExecuteData) -> Result<ExecResult, String> {
    bitwise_binary(op, execute_data, |a, b| a & b)
}

pub fn execute_bw_or(op: &Op, execute_data: &mut ExecuteData) -> Result<ExecResult, String> {
    bitwise_binary(op, execute_data, |a, b| a | b)
}

pub fn execute_bw_xor(op: &Op, execute_data: &mut ExecuteData) -> Result<ExecResult, String> {
    bitwise_binary(op, execute_data, |a, b| a ^ b)
}

fn bitwise_binary(
    op: &Op,
    execute_data: &mut ExecuteData,
    f: impl Fn(i64, i64) -> i64,
) -> Result<ExecResult, String> {
    let op1 = resolve_operand(&op.op1, execute_data);
    let op2 = resolve_operand(&op.op2, execute_data);
    let result = Val::new(
        PhpValue::Long(f(
            crate::engine::operators::zval_get_long(&op1),
            crate::engine::operators::zval_get_long(&op2),
        )),
        PhpType::Long,
    );
    if let Some(slot) = result_slot(op) {
        execute_data.set_temp(slot, result);
    }
    Ok(ExecResult::Continue)
}

pub fn execute_bw_not(op: &Op, execute_data: &mut ExecuteData) -> Result<ExecResult, String> {
    let val = resolve_operand(&op.op1, execute_data);
    let n = !crate::engine::operators::zval_get_long(&val);
    let result = Val::new(PhpValue::Long(n), PhpType::Long);
    if let Some(slot) = result_slot(op) {
        execute_data.set_temp(slot, result);
    }
    Ok(ExecResult::Continue)
}

pub fn execute_sl(op: &Op, execute_data: &mut ExecuteData) -> Result<ExecResult, String> {
    shift(op, execute_data, |a, s| {
        a.checked_shl(s as u32).unwrap_or(0)
    })
}

pub fn execute_spaceship(op: &Op, execute_data: &mut ExecuteData) -> Result<ExecResult, String> {
    let op1 = resolve_operand(&op.op1, execute_data);
    let op2 = resolve_operand(&op.op2, execute_data);
    let cmp = crate::engine::operators::zval_compare(&op1, &op2).signum() as i64;
    let result = Val::new(PhpValue::Long(cmp), PhpType::Long);
    if let Some(slot) = result_slot(op) {
        execute_data.set_temp(slot, result);
    }
    Ok(ExecResult::Continue)
}

pub fn execute_sr(op: &Op, execute_data: &mut ExecuteData) -> Result<ExecResult, String> {
    // Arithmetic shift right (sign-preserving); PHP masks the shift count
    shift(op, execute_data, |a, s| a >> (s & 63))
}

fn shift(
    op: &Op,
    execute_data: &mut ExecuteData,
    f: impl Fn(i64, i64) -> i64,
) -> Result<ExecResult, String> {
    let op1 = resolve_operand(&op.op1, execute_data);
    let op2 = resolve_operand(&op.op2, execute_data);
    let a = crate::engine::operators::zval_get_long(&op1);
    let s = crate::engine::operators::zval_get_long(&op2) & 63; // PHP masks shift count on 64-bit
    let result = Val::new(PhpValue::Long(f(a, s)), PhpType::Long);
    if let Some(slot) = result_slot(op) {
        execute_data.set_temp(slot, result);
    }
    Ok(ExecResult::Continue)
}

pub fn execute_bool_and(op: &Op, execute_data: &mut ExecuteData) -> Result<ExecResult, String> {
    let op1 = resolve_operand(&op.op1, execute_data);
    let op2 = resolve_operand(&op.op2, execute_data);
    let r = crate::engine::operators::zval_get_bool(&op1)
        && crate::engine::operators::zval_get_bool(&op2);
    let result = Val::new(
        PhpValue::Long(if r { 1 } else { 0 }),
        if r { PhpType::True } else { PhpType::False },
    );
    if let Some(slot) = result_slot(op) {
        execute_data.set_temp(slot, result);
    }
    Ok(ExecResult::Continue)
}

pub fn execute_bool_or(op: &Op, execute_data: &mut ExecuteData) -> Result<ExecResult, String> {
    let op1 = resolve_operand(&op.op1, execute_data);
    let op2 = resolve_operand(&op.op2, execute_data);
    let r = crate::engine::operators::zval_get_bool(&op1)
        || crate::engine::operators::zval_get_bool(&op2);
    let result = Val::new(
        PhpValue::Long(if r { 1 } else { 0 }),
        if r { PhpType::True } else { PhpType::False },
    );
    if let Some(slot) = result_slot(op) {
        execute_data.set_temp(slot, result);
    }
    Ok(ExecResult::Continue)
}

pub fn execute_bool_xor(op: &Op, execute_data: &mut ExecuteData) -> Result<ExecResult, String> {
    let op1 = resolve_operand(&op.op1, execute_data);
    let op2 = resolve_operand(&op.op2, execute_data);
    let r = crate::engine::operators::zval_get_bool(&op1)
        ^ crate::engine::operators::zval_get_bool(&op2);
    let result = Val::new(
        PhpValue::Long(if r { 1 } else { 0 }),
        if r { PhpType::True } else { PhpType::False },
    );
    if let Some(slot) = result_slot(op) {
        execute_data.set_temp(slot, result);
    }
    Ok(ExecResult::Continue)
}

pub fn execute_pow(op: &Op, execute_data: &mut ExecuteData) -> Result<ExecResult, String> {
    let op1 = resolve_operand(&op.op1, execute_data);
    let op2 = resolve_operand(&op.op2, execute_data);
    // int ** non-negative int stays int (PHP semantics)
    let result = if let (PhpValue::Long(base), PhpValue::Long(exp)) = (&op1.value, &op2.value)
        && (0..=63).contains(exp)
    {
        Val::new(
            PhpValue::Long(base.wrapping_pow(*exp as u32)),
            PhpType::Long,
        )
    } else {
        let v1 = crate::engine::operators::zval_get_double(&op1);
        let v2 = crate::engine::operators::zval_get_double(&op2);
        Val::new(PhpValue::Double(v1.powf(v2)), PhpType::Double)
    };
    if let Some(slot) = result_slot(op) {
        execute_data.set_temp(slot, result);
    }
    Ok(ExecResult::Continue)
}

pub fn execute_is_identical(op: &Op, execute_data: &mut ExecuteData) -> Result<ExecResult, String> {
    let op1 = resolve_operand(&op.op1, execute_data);
    let op2 = resolve_operand(&op.op2, execute_data);
    let result = op1.value == op2.value && op1.get_type() == op2.get_type();
    if let Some(slot) = result_slot(op) {
        execute_data.set_temp(slot, crate::engine::vm::args::make_bool(result));
    }
    Ok(ExecResult::Continue)
}

pub fn execute_is_not_identical(
    op: &Op,
    execute_data: &mut ExecuteData,
) -> Result<ExecResult, String> {
    let op1 = resolve_operand(&op.op1, execute_data);
    let op2 = resolve_operand(&op.op2, execute_data);
    let result = !(op1.value == op2.value && op1.get_type() == op2.get_type());
    if let Some(slot) = result_slot(op) {
        execute_data.set_temp(slot, crate::engine::vm::args::make_bool(result));
    }
    Ok(ExecResult::Continue)
}

pub fn execute_is_equal(op: &Op, execute_data: &mut ExecuteData) -> Result<ExecResult, String> {
    let op1 = resolve_operand(&op.op1, execute_data);
    let op2 = resolve_operand(&op.op2, execute_data);
    let result = crate::engine::operators::zval_is_equal(&op1, &op2);
    if let Some(slot) = result_slot(op) {
        execute_data.set_temp(slot, crate::engine::vm::args::make_bool(result));
    }
    Ok(ExecResult::Continue)
}

pub fn execute_is_not_equal(op: &Op, execute_data: &mut ExecuteData) -> Result<ExecResult, String> {
    let op1 = resolve_operand(&op.op1, execute_data);
    let op2 = resolve_operand(&op.op2, execute_data);
    let result = !crate::engine::operators::zval_is_equal(&op1, &op2);
    if let Some(slot) = result_slot(op) {
        execute_data.set_temp(slot, crate::engine::vm::args::make_bool(result));
    }
    Ok(ExecResult::Continue)
}

pub fn execute_is_smaller(op: &Op, execute_data: &mut ExecuteData) -> Result<ExecResult, String> {
    let op1 = resolve_operand(&op.op1, execute_data);
    let op2 = resolve_operand(&op.op2, execute_data);
    let result = crate::engine::operators::zval_compare(&op1, &op2) < 0;
    if let Some(slot) = result_slot(op) {
        execute_data.set_temp(slot, crate::engine::vm::args::make_bool(result));
    }
    Ok(ExecResult::Continue)
}

pub fn execute_is_smaller_or_equal(
    op: &Op,
    execute_data: &mut ExecuteData,
) -> Result<ExecResult, String> {
    let op1 = resolve_operand(&op.op1, execute_data);
    let op2 = resolve_operand(&op.op2, execute_data);
    let result = crate::engine::operators::zval_compare(&op1, &op2) <= 0;
    if let Some(slot) = result_slot(op) {
        execute_data.set_temp(slot, crate::engine::vm::args::make_bool(result));
    }
    Ok(ExecResult::Continue)
}

pub fn execute_type_check(op: &Op, execute_data: &mut ExecuteData) -> Result<ExecResult, String> {
    let val = resolve_operand(&op.op1, execute_data);
    let type_name = if let PhpValue::String(ref s) = op.op2.value {
        s.as_str().to_lowercase()
    } else {
        String::new()
    };
    let result = match type_name.as_str() {
        "int" | "integer" | "long" => val.get_type() == PhpType::Long,
        "float" | "double" => val.get_type() == PhpType::Double,
        "string" => val.get_type() == PhpType::String,
        "bool" | "boolean" => val.get_type() == PhpType::True || val.get_type() == PhpType::False,
        "array" => val.get_type() == PhpType::Array,
        "object" => val.get_type() == PhpType::Object,
        "null" => val.get_type() == PhpType::Null,
        "numeric" => {
            let s = crate::engine::operators::zval_get_string(&val);
            s.as_str().parse::<f64>().is_ok()
                || val.get_type() == PhpType::Long
                || val.get_type() == PhpType::Double
        }
        _ => false,
    };
    if let Some(slot) = result_slot(op) {
        execute_data.set_temp(slot, crate::engine::vm::args::make_bool(result));
    }
    Ok(ExecResult::Continue)
}

