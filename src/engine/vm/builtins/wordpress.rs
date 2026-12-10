//! Wordpress compatibility shims.
//!
//! Part of the built-in function surface — see `super`.
#![allow(unused_imports)]

use super::{bool_val, long_val, null_val, require_string_arg, string_val};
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
    _vm: &mut ExecuteData,
) -> Result<Option<Val>, String> {
    match name {
        "do_action" => Ok(None),
        "apply_filters" => {
            if args.len() >= 2 {
                Ok(Some(clone_val(&args[1])))
            } else {
                Ok(None)
            }
        }


        _ => Ok(None),
    }
}

