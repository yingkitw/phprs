//! Opcode handlers for one family of the VM's instruction set.
//!
//! Part of `super::dispatch_handlers` — the dispatch table in
//! crate::engine::vm::execute` calls these through that module, so each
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
// Function families, one file per opcode family.
mod arithmetic;
mod variables;
mod control_flow;
mod arrays;
mod objects;
mod calls;
mod exceptions;
mod methods;

// Re-exported so the dispatch table can `use crate::engine::vm::dispatch_handlers::*`.
pub use arithmetic::*;
pub use variables::*;
pub use control_flow::*;
pub use arrays::*;
pub use objects::*;
pub use calls::*;
pub use exceptions::*;
pub use methods::*;

// --- Shared helpers and the opcode router ---

/// Generic opcode dispatch function for JIT compilation
pub fn dispatch_opcode(op: &Op, execute_data: &mut ExecuteData) -> Result<ExecResult, String> {
    match op.opcode {
        Opcode::Nop => execute_nop(op, execute_data),
        Opcode::Add => execute_add(op, execute_data),
        Opcode::Sub => execute_sub(op, execute_data),
        Opcode::Mul => execute_mul(op, execute_data),
        Opcode::Div => execute_div(op, execute_data),
        Opcode::Mod => execute_mod(op, execute_data),
        Opcode::Pow => execute_pow(op, execute_data),
        Opcode::BwAnd => execute_bw_and(op, execute_data),
        Opcode::BwOr => execute_bw_or(op, execute_data),
        Opcode::BwXor => execute_bw_xor(op, execute_data),
        Opcode::BwNot => execute_bw_not(op, execute_data),
        Opcode::Sl => execute_sl(op, execute_data),
        Opcode::Sr => execute_sr(op, execute_data),
        Opcode::Spaceship => execute_spaceship(op, execute_data),
        Opcode::BoolNot => execute_bool_not(op, execute_data),
        Opcode::BoolAnd => execute_bool_and(op, execute_data),
        Opcode::BoolOr => execute_bool_or(op, execute_data),
        Opcode::BoolXor => execute_bool_xor(op, execute_data),
        Opcode::Concat => execute_concat(op, execute_data),
        Opcode::Assign => execute_assign(op, execute_data),
        Opcode::AssignDim => execute_assign_dim(op, execute_data),
        Opcode::Echo => execute_echo(op, execute_data),
        Opcode::Return => execute_return(op, execute_data),
        Opcode::Jmp => execute_jmp(op, execute_data),
        Opcode::JmpZ => execute_jmpz(op, execute_data),
        Opcode::JmpNZ => execute_jmpnz(op, execute_data),
        Opcode::InitFCall => execute_init_fcall(op, execute_data),
        Opcode::DoFCall => execute_do_fcall(op, execute_data),
        Opcode::FetchVar => execute_fetch_var(op, execute_data),
        Opcode::SendVal => execute_send_val(op, execute_data),
        Opcode::SendValNamed => execute_send_val_named(op, execute_data),
        Opcode::SendVarRef => execute_send_var_ref(op, execute_data),
        Opcode::BindGlobal => execute_bind_global(op, execute_data),
        Opcode::Include => execute_include(op, execute_data),
        Opcode::InitArray => execute_init_array(op, execute_data),
        Opcode::AddArrayElement => execute_add_array_element(op, execute_data),
        Opcode::FetchDim => execute_fetch_dim(op, execute_data),
        Opcode::NewObj => execute_new_obj(op, execute_data),
        Opcode::FetchObjProp => execute_fetch_obj_prop(op, execute_data),
        Opcode::AssignObjProp => execute_assign_obj_prop(op, execute_data),
        Opcode::InitMethodCall => execute_init_method_call(op, execute_data),
        Opcode::DoMethodCall => execute_do_method_call(op, execute_data),
        Opcode::FetchStaticProp => execute_fetch_static_prop(op, execute_data),
        Opcode::DoStaticCall => execute_do_static_call(op, execute_data),
        Opcode::CloneObj => execute_clone_obj(op, execute_data),
        Opcode::Coalesce => execute_coalesce(op, execute_data),
        Opcode::QmAssign => execute_qm_assign(op, execute_data),
        Opcode::JmpNullZ => execute_jmp_null_z(op, execute_data),
        Opcode::IsIdentical => execute_is_identical(op, execute_data),
        Opcode::IsNotIdentical => execute_is_not_identical(op, execute_data),
        Opcode::IsEqual => execute_is_equal(op, execute_data),
        Opcode::IsNotEqual => execute_is_not_equal(op, execute_data),
        Opcode::IsSmaller => execute_is_smaller(op, execute_data),
        Opcode::IsSmallerOrEqual => execute_is_smaller_or_equal(op, execute_data),
        Opcode::InstanceOf => execute_instance_of(op, execute_data),
        Opcode::BindCapture => execute_bind_capture(op, execute_data),
        _ => Ok(ExecResult::Continue),
    }
}
