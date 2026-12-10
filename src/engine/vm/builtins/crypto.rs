//! Hashing, password hashing and random-value functions.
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
        "md5" => crate::php::hash::hash_md5(args).map(Some),
        "sha1" => crate::php::hash::hash_sha1(args).map(Some),
        "hash" => crate::php::hash::hash_generic(args).map(Some),
        "hash_hmac" => crate::php::hash::hash_hmac(args).map(Some),
        "base64_encode" => crate::php::hash::base64_encode(args).map(Some),
        "base64_decode" => crate::php::hash::base64_decode(args).map(Some),
        "crc32" => crate::php::hash::crc32(args).map(Some),
        "bin2hex" => crate::php::hash::bin2hex(args).map(Some),
        "hex2bin" => crate::php::hash::hex2bin(args).map(Some),

        "random_bytes" => crate::php::hash::random_bytes(args).map(Some),
        "random_int" => crate::php::hash::random_int(args).map(Some),
        "password_hash" => crate::php::hash::password_hash(args).map(Some),
        "password_verify" => crate::php::hash::password_verify(args).map(Some),


        _ => Ok(None),
    }
}

