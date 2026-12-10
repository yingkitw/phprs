//! `exceptions` opcode handlers.!//! Opcode handlers for one family of the VM's instruction set.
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
pub fn execute_try_catch_begin(
    op: &Op,
    execute_data: &mut ExecuteData,
) -> Result<ExecResult, String> {
    let _ = op;
    let filename = execute_data
        .op_array
        .as_ref()
        .and_then(|o| o.filename.clone());
    execute_data
        .try_stack
        .push((execute_data.current_op, filename));
    Ok(ExecResult::Continue)
}

pub fn execute_try_catch_end(
    _op: &Op,
    execute_data: &mut ExecuteData,
) -> Result<ExecResult, String> {
    // Normal exit from the try body: drop the matching frame if it is on top.
    if let Some((idx, _)) = execute_data.try_stack.last()
        && *idx == execute_data.current_op
    {
        execute_data.try_stack.pop();
    }
    Ok(ExecResult::Continue)
}

pub fn execute_throw(op: &Op, execute_data: &mut ExecuteData) -> Result<ExecResult, String> {
    let thrown = resolve_operand(&op.op1, execute_data);
    let (class, _message) =
        crate::engine::vm::exception_dispatch::thrown_class_and_message(&thrown);
    execute_data.pending_exception = Some(clone_val(&thrown));

    match crate::engine::vm::exception_dispatch::dispatch_exception(execute_data, &class) {
        crate::engine::vm::exception_dispatch::ExceptionOutcome::Caught { body_start, var } => {
            execute_data.pending_exception = None;
            execute_data.set_var(&var, thrown);
            Ok(ExecResult::Jump(body_start))
        }
        crate::engine::vm::exception_dispatch::ExceptionOutcome::FinallyRun { body_start } => {
            // Jump to the finally body; exception stays pending for
            // re-dispatch at FinallyEnd.
            Ok(ExecResult::Jump(body_start))
        }
        crate::engine::vm::exception_dispatch::ExceptionOutcome::Uncaught => {
            // No enclosing catch in this frame: pending_exception is left set
            // and the frame unwinds. The caller's propagate_after_call (or the
            // top-level runner) catches or reports the fatal error.
            Ok(ExecResult::Return(thrown))
        }
    }
}

pub fn execute_finally_end(_op: &Op, execute_data: &mut ExecuteData) -> Result<ExecResult, String> {
    // On the normal path (no pending exception), finally just falls through.
    // During exception unwinding, re-dispatch the pending exception to either
    // find an outer catch, an outer finally, or unwind the frame.
    if let Some(thrown) = execute_data.pending_exception.take() {
        let (class, _) = crate::engine::vm::exception_dispatch::thrown_class_and_message(&thrown);
        match crate::engine::vm::exception_dispatch::dispatch_exception(execute_data, &class) {
            crate::engine::vm::exception_dispatch::ExceptionOutcome::Caught { body_start, var } => {
                execute_data.set_var(&var, thrown);
                Ok(ExecResult::Jump(body_start))
            }
            crate::engine::vm::exception_dispatch::ExceptionOutcome::FinallyRun { body_start } => {
                execute_data.pending_exception = Some(thrown);
                Ok(ExecResult::Jump(body_start))
            }
            crate::engine::vm::exception_dispatch::ExceptionOutcome::Uncaught => {
                execute_data.pending_exception = Some(clone_val(&thrown));
                Ok(ExecResult::Return(thrown))
            }
        }
    } else {
        Ok(ExecResult::Continue)
    }
}

pub fn execute_catch_marker(
    _op: &Op,
    _execute_data: &mut ExecuteData,
) -> Result<ExecResult, String> {
    // CatchBegin / CatchEnd / FinallyBegin are structural markers that are
    // no-ops during normal linear execution. Catch dispatch happens in the
    // Throw handler; finally runs on both normal and exception paths.
    Ok(ExecResult::Continue)
}

