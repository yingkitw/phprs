//! Output, filesystem and output-buffering functions.
//!
//! Part of the built-in function surface — see `super`.
#![allow(unused_imports)]

use super::{bool_val, long_val, null_val, require_string_arg, resolve_path_for_runtime, string_val};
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
        "var_dump" => {
            for arg in args {
                let dump = crate::engine::vm::format::var_dump_value(arg);
                let _ = crate::php::output::php_output_write(dump.as_bytes());
            }
            Ok(None)
        }
        "print_r" => {
            if !args.is_empty() {
                let output = crate::engine::vm::format::print_r_value(&args[0]);
                let return_str =
                    args.len() > 1 && crate::engine::operators::zval_get_bool(&args[1]);
                if return_str {
                    Ok(Some(string_val(&output)))
                } else {
                    let _ = crate::php::output::php_output_write(output.as_bytes());
                    Ok(Some(Val::new(PhpValue::Long(1), PhpType::True)))
                }
            } else {
                Ok(None)
            }
        }
        "echo" | "print" => {
            for arg in args {
                let s = crate::engine::operators::zval_get_string(arg);
                let _ = crate::php::output::php_output_write(s.as_bytes());
            }
            Ok(Some(Val::new(PhpValue::Long(1), PhpType::Long)))
        }

        "file_get_contents" => {
            if args.is_empty() {
                return Err("file_get_contents() expects 1 argument".into());
            }
            let path = crate::engine::operators::zval_get_string(&args[0]);
            let path_str = path.as_str();

            // Check if it's an HTTP/HTTPS URL
            if path_str.starts_with("http://") || path_str.starts_with("https://") {
                match crate::php::http_stream::file_get_contents_http(path_str) {
                    Ok(content) => Ok(Some(string_val(&content))),
                    Err(e) => {
                        eprintln!("HTTP error: {}", e);
                        Ok(Some(Val::new(PhpValue::Long(0), PhpType::False)))
                    }
                }
            } else {
                // Local file
                let resolved = resolve_path_for_runtime(path_str, vm);
                match std::fs::read_to_string(&resolved) {
                    Ok(content) => Ok(Some(string_val(&content))),
                    Err(_) => Ok(Some(Val::new(PhpValue::Long(0), PhpType::False))),
                }
            }
        }
        "file_put_contents" => {
            if args.len() < 2 {
                return Err("file_put_contents() expects at least 2 arguments".into());
            }
            let path = crate::engine::operators::zval_get_string(&args[0]);
            let data = crate::engine::operators::zval_get_string(&args[1]);
            // FILE_APPEND = 8
            let flags = args
                .get(2)
                .map(crate::engine::operators::zval_get_long)
                .unwrap_or(0);
            let resolved = resolve_path_for_runtime(path.as_str(), vm);
            let result = if flags & 8 != 0 {
                crate::php::filesystem::php_file_append_contents(&resolved, data.as_str())
            } else {
                crate::php::filesystem::php_file_put_contents(&resolved, data.as_str())
            };
            match result {
                Ok(n) => Ok(Some(Val::new(PhpValue::Long(n as i64), PhpType::Long))),
                Err(_) => Ok(Some(Val::new(PhpValue::Long(0), PhpType::False))),
            }
        }
        "basename" => {
            if args.is_empty() {
                return Err("basename() expects at least 1 argument".into());
            }
            let path = crate::engine::operators::zval_get_string(&args[0]);
            let mut base = crate::php::filesystem::php_basename(path.as_str());
            if args.len() >= 2 {
                let suffix = crate::engine::operators::zval_get_string(&args[1]);
                let suf = suffix.as_str();
                if !suf.is_empty() && base.len() > suf.len() && base.ends_with(suf) {
                    base.truncate(base.len() - suf.len());
                }
            }
            Ok(Some(string_val(&base)))
        }
        "file_exists" => {
            if args.is_empty() {
                return Err("file_exists() expects 1 argument".into());
            }
            let path = crate::engine::operators::zval_get_string(&args[0]);
            let resolved = resolve_path_for_runtime(path.as_str(), vm);
            Ok(Some(bool_val(std::path::Path::new(&resolved).exists())))
        }

        "ob_start" => {
            if args.is_empty() {
                crate::php::output::php_output_start()?;
            } else {
                let cb = crate::engine::operators::zval_get_string(&args[0])
                    .as_str()
                    .to_string();
                crate::php::output::php_output_start_with_callback(cb)?;
            }
            Ok(Some(bool_val(true)))
        }
        "ob_end_clean" => match crate::php::output::php_output_end_clean() {
            Ok(()) => Ok(Some(bool_val(true))),
            Err(_) => Ok(Some(bool_val(false))),
        },
        "ob_end_flush" => match crate::php::output::php_output_take() {
            Ok((contents, callback)) => {
                let out = if let Some(cb_name) = callback {
                    let cb_arg = string_val(&contents);
                    match super::execute_builtin_function(&cb_name, &[cb_arg], vm)? {
                        Some(result) => crate::engine::operators::zval_get_string(&result)
                            .as_str()
                            .to_string(),
                        None => contents,
                    }
                } else {
                    contents
                };
                let _ = crate::php::output::php_output_write_to_active(out.as_bytes());
                Ok(Some(bool_val(true)))
            }
            Err(_) => Ok(Some(bool_val(false))),
        },
        "ob_get_clean" => {
            let contents = crate::php::output::php_output_get_clean().unwrap_or_default();
            Ok(Some(string_val(&contents)))
        }
        "ob_get_flush" => match crate::php::output::php_output_take_clean() {
            Ok((contents, callback)) => {
                let out = if let Some(cb_name) = callback {
                    let cb_arg = string_val(&contents);
                    match super::execute_builtin_function(&cb_name, &[cb_arg], vm)? {
                        Some(result) => crate::engine::operators::zval_get_string(&result)
                            .as_str()
                            .to_string(),
                        None => contents,
                    }
                } else {
                    contents
                };
                let _ = crate::php::output::php_output_write_to_active(out.as_bytes());
                Ok(Some(string_val(&out)))
            }
            Err(_) => Ok(Some(string_val(""))),
        },
        "ob_get_contents" => {
            let contents = crate::php::output::php_output_get_contents().unwrap_or_default();
            Ok(Some(string_val(&contents)))
        }
        "ob_get_level" => {
            let level = crate::php::output::php_output_get_level();
            Ok(Some(Val::new(PhpValue::Long(level as i64), PhpType::Long)))
        }
        "ob_clean" => {
            let _ = crate::php::output::php_output_clean();
            Ok(None)
        }
        "ob_flush" => {
            let _ = crate::php::output::php_output_flush();
            Ok(None)
        }
        "ob_implicit_flush" => Ok(None),


        _ => Ok(None),
    }
}

