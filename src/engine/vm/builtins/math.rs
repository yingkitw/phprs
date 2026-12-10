//! Math, base-conversion and trigonometry helpers.
//!
//! Part of the built-in function surface — see `super`.
#![allow(unused_imports)]

use super::{bool_val, long_val, null_val, numeric_val, require_string_arg, string_val, to_base};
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
        "abs" => crate::php::math::math_abs(args).map(Some),
        "ceil" => crate::php::math::math_ceil(args).map(Some),
        "floor" => crate::php::math::math_floor(args).map(Some),
        "round" => crate::php::math::math_round(args).map(Some),
        "sqrt" => crate::php::math::math_sqrt(args).map(Some),
        "pow" => crate::php::math::math_pow(args).map(Some),
        "exp" => crate::php::math::math_exp(args).map(Some),
        "log" => crate::php::math::math_log(args).map(Some),
        "log10" => crate::php::math::math_log10(args).map(Some),
        "sin" => crate::php::math::math_sin(args).map(Some),
        "cos" => crate::php::math::math_cos(args).map(Some),
        "tan" => crate::php::math::math_tan(args).map(Some),
        "asin" => crate::php::math::math_asin(args).map(Some),
        "acos" => crate::php::math::math_acos(args).map(Some),
        "atan" => crate::php::math::math_atan(args).map(Some),
        "atan2" => crate::php::math::math_atan2(args).map(Some),
        "pi" => crate::php::math::math_pi(args).map(Some),
        "max" => crate::php::math::math_max(args).map(Some),
        "min" => crate::php::math::math_min(args).map(Some),
        "rand" => crate::php::math::math_rand(args).map(Some),

        "intdiv" => {
            if args.len() < 2 {
                return Err("intdiv() expects 2 arguments".into());
            }
            let a = crate::engine::operators::zval_get_long(&args[0]);
            let b = crate::engine::operators::zval_get_long(&args[1]);
            if b == 0 {
                return Err("Division by zero in intdiv()".into());
            }
            Ok(Some(Val::new(PhpValue::Long(a / b), PhpType::Long)))
        }
        "fmod" => {
            if args.len() < 2 {
                return Err("fmod() expects 2 arguments".into());
            }
            let a = crate::engine::operators::zval_get_double(&args[0]);
            let b = crate::engine::operators::zval_get_double(&args[1]);
            Ok(Some(numeric_val(a % b)))
        }
        "hypot" => {
            if args.len() < 2 {
                return Err("hypot() expects 2 arguments".into());
            }
            let a = crate::engine::operators::zval_get_double(&args[0]);
            let b = crate::engine::operators::zval_get_double(&args[1]);
            Ok(Some(Val::new(
                PhpValue::Double(a.hypot(b)),
                PhpType::Double,
            )))
        }
        "is_nan" => {
            if args.is_empty() {
                return Ok(Some(bool_val(false)));
            }
            Ok(Some(bool_val(
                crate::engine::operators::zval_get_double(&args[0]).is_nan(),
            )))
        }
        "is_infinite" => {
            if args.is_empty() {
                return Ok(Some(bool_val(false)));
            }
            Ok(Some(bool_val(
                crate::engine::operators::zval_get_double(&args[0]).is_infinite(),
            )))
        }
        "is_finite" => {
            if args.is_empty() {
                return Ok(Some(bool_val(false)));
            }
            Ok(Some(bool_val(
                crate::engine::operators::zval_get_double(&args[0]).is_finite(),
            )))
        }

        "decbin" => {
            let n = crate::engine::operators::zval_get_long(args.first().unwrap_or(&null_val()));
            Ok(Some(string_val(&format!("{:b}", n))))
        }
        "decoct" => {
            let n = crate::engine::operators::zval_get_long(args.first().unwrap_or(&null_val()));
            Ok(Some(string_val(&format!("{:o}", n))))
        }
        "dechex" => {
            let n = crate::engine::operators::zval_get_long(args.first().unwrap_or(&null_val()));
            Ok(Some(string_val(&format!("{:x}", n))))
        }
        "bindec" => {
            let s = require_string_arg(args, "bindec")?;
            let n = i64::from_str_radix(s.trim().trim_start_matches("0b"), 2).unwrap_or(0);
            Ok(Some(Val::new(PhpValue::Long(n), PhpType::Long)))
        }
        "octdec" => {
            let s = require_string_arg(args, "octdec")?;
            let n = i64::from_str_radix(s.trim(), 8).unwrap_or(0);
            Ok(Some(Val::new(PhpValue::Long(n), PhpType::Long)))
        }
        "hexdec" => {
            let s = require_string_arg(args, "hexdec")?;
            let n = i64::from_str_radix(s.trim().trim_start_matches("0x"), 16).unwrap_or(0);
            Ok(Some(Val::new(PhpValue::Long(n), PhpType::Long)))
        }
        "base_convert" => {
            if args.len() < 3 {
                return Err("base_convert() expects 3 arguments".into());
            }
            let s = crate::engine::operators::zval_get_string(&args[0]);
            let from = crate::engine::operators::zval_get_long(&args[1]).clamp(2, 36) as u32;
            let to = crate::engine::operators::zval_get_long(&args[2]).clamp(2, 36) as u32;
            let n = u64::from_str_radix(s.as_str().trim(), from)
                .map_err(|_| "base_convert(): invalid".to_string())?;
            Ok(Some(string_val(&to_base(n, to))))
        }
        "deg2rad" => Ok(Some(Val::new(
            PhpValue::Double(
                crate::engine::operators::zval_get_double(args.first().unwrap_or(&null_val()))
                    .to_radians(),
            ),
            PhpType::Double,
        ))),
        "rad2deg" => Ok(Some(Val::new(
            PhpValue::Double(
                crate::engine::operators::zval_get_double(args.first().unwrap_or(&null_val()))
                    .to_degrees(),
            ),
            PhpType::Double,
        ))),


        _ => Ok(None),
    }
}

