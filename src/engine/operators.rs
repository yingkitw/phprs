//! Operators
//!
//! Operators
//!
//! This module implements PHP's type conversion and operator functions

use crate::engine::string::string_init;
use crate::engine::types::{PhpString, PhpType, PhpValue, Val};

/// Convert zval to long (integer)
pub fn zval_get_long(zval: &Val) -> i64 {
    match &zval.value {
        PhpValue::Long(l) => *l,
        PhpValue::Double(d) => *d as i64,
        PhpValue::Bool(b) => {
            if *b {
                1
            } else {
                0
            }
        }
        PhpValue::String(s) => {
            // Try to parse string as integer
            s.as_str().parse().unwrap_or(0)
        }
        PhpValue::Array(_) => 1,  // Arrays are truthy
        PhpValue::Object(_) => 1, // Objects are truthy
        _ => 0,
    }
}

/// Convert zval to double (float)
pub fn zval_get_double(zval: &Val) -> f64 {
    match &zval.value {
        PhpValue::Long(l) => *l as f64,
        PhpValue::Double(d) => *d,
        PhpValue::Bool(b) => {
            if *b {
                1.0
            } else {
                0.0
            }
        }
        PhpValue::String(s) => {
            // Try to parse string as float
            s.as_str().parse().unwrap_or(0.0)
        }
        _ => 0.0,
    }
}

/// Convert zval to string
pub fn zval_get_string(zval: &Val) -> PhpString {
    // Null-typed vals stringify to "" regardless of payload
    if zval.get_type() == PhpType::Null {
        return string_init("", false);
    }
    match &zval.value {
        PhpValue::String(s) => {
            // PHP strings are immutable — share the byte buffer instead of
            // copying it. `string_init` used to memcpy the whole string on
            // every string-to-string conversion.
            (**s).clone()
        }
        PhpValue::Long(l) => string_init(&l.to_string(), false),
        PhpValue::Double(d) => string_init(&d.to_string(), false),
        PhpValue::Bool(b) => string_init(if *b { "1" } else { "" }, false),
        PhpValue::Array(_) => string_init("Array", false),
        PhpValue::Object(_) => string_init("Object", false),
        _ => string_init("", false),
    }
}

/// Compare two zvals
pub fn zval_compare(z1: &Val, z2: &Val) -> i32 {
    match (&z1.value, &z2.value) {
        (PhpValue::Long(l1), PhpValue::Long(l2)) => {
            if l1 < l2 {
                -1
            } else if l1 > l2 {
                1
            } else {
                0
            }
        }
        (PhpValue::Double(d1), PhpValue::Double(d2)) => {
            if d1 < d2 {
                -1
            } else if d1 > d2 {
                1
            } else {
                0
            }
        }
        (PhpValue::Bool(b1), PhpValue::Bool(b2)) => {
            if b1 == b2 {
                0
            } else if !b1 && *b2 {
                -1
            } else {
                1
            }
        }
        (PhpValue::String(s1), PhpValue::String(s2)) => s1.as_str().cmp(s2.as_str()) as i32,
        _ => {
            // Type juggling: convert to common type and compare
            let d1 = zval_get_double(z1);
            let d2 = zval_get_double(z2);
            if d1 < d2 {
                -1
            } else if d1 > d2 {
                1
            } else {
                0
            }
        }
    }
}

/// Check if two zvals are equal
pub fn zval_is_equal(z1: &Val, z2: &Val) -> bool {
    zval_compare(z1, z2) == 0
}

/// Add two zvals
pub fn zval_add(z1: &Val, z2: &Val) -> Val {
    match (&z1.value, &z2.value) {
        (PhpValue::Long(l1), PhpValue::Long(l2)) => {
            Val::new(PhpValue::Long(l1 + l2), PhpType::Long)
        }
        (PhpValue::Double(d1), PhpValue::Double(d2)) => {
            Val::new(PhpValue::Double(d1 + d2), PhpType::Double)
        }
        (PhpValue::String(s1), PhpValue::String(s2)) => {
            let result = format!("{}{}", s1.as_str(), s2.as_str());
            let str_val = string_init(&result, false);
            Val::new(PhpValue::String(Box::new(str_val)), PhpType::String)
        }
        _ => {
            // Type juggling: convert to numbers and add
            let d1 = zval_get_double(z1);
            let d2 = zval_get_double(z2);
            Val::new(PhpValue::Double(d1 + d2), PhpType::Double)
        }
    }
}

/// Subtract two zvals
pub fn zval_sub(z1: &Val, z2: &Val) -> Val {
    // int - int stays int (PHP semantics)
    if let (PhpValue::Long(a), PhpValue::Long(b)) = (&z1.value, &z2.value) {
        return Val::new(PhpValue::Long(a.wrapping_sub(*b)), PhpType::Long);
    }
    let d1 = zval_get_double(z1);
    let d2 = zval_get_double(z2);
    Val::new(PhpValue::Double(d1 - d2), PhpType::Double)
}

/// Multiply two zvals
pub fn zval_mul(z1: &Val, z2: &Val) -> Val {
    // int * int stays int (PHP semantics)
    if let (PhpValue::Long(a), PhpValue::Long(b)) = (&z1.value, &z2.value) {
        return Val::new(PhpValue::Long(a.wrapping_mul(*b)), PhpType::Long);
    }
    let d1 = zval_get_double(z1);
    let d2 = zval_get_double(z2);
    Val::new(PhpValue::Double(d1 * d2), PhpType::Double)
}

/// Divide two zvals
pub fn zval_div(z1: &Val, z2: &Val) -> Result<Val, String> {
    // int / int yields int when evenly divisible (PHP: 10/2 === 5, 10/4 === 2.5)
    if let (PhpValue::Long(a), PhpValue::Long(b)) = (&z1.value, &z2.value)
        && *b != 0
        && a % b == 0
    {
        return Ok(Val::new(PhpValue::Long(a / b), PhpType::Long));
    }
    let d2 = zval_get_double(z2);
    if d2 == 0.0 {
        return Err("Division by zero".to_string());
    }
    let d1 = zval_get_double(z1);
    Ok(Val::new(PhpValue::Double(d1 / d2), PhpType::Double))
}

/// Convert zval to boolean
pub fn zval_get_bool(zval: &Val) -> bool {
    match &zval.value {
        PhpValue::Long(l) => *l != 0,
        PhpValue::Double(d) => *d != 0.0,
        PhpValue::Bool(b) => *b,
        PhpValue::String(s) => !s.as_str().is_empty() && s.as_str() != "0",
        PhpValue::Array(a) => !a.ar_data.is_empty(),
        PhpValue::Object(_) => true,
        _ => {
            // Check if it's null type
            zval.get_type() != PhpType::Null
        }
    }
}

/// Modulo two zvals
pub fn zval_mod(z1: &Val, z2: &Val) -> Result<Val, String> {
    let v1 = zval_get_long(z1);
    let v2 = zval_get_long(z2);

    if v2 == 0 {
        return Err("Division by zero".to_string());
    }

    Ok(Val::new(PhpValue::Long(v1 % v2), PhpType::Long))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_zval_get_long() {
        let z = Val::new(PhpValue::Long(42), PhpType::Long);
        assert_eq!(zval_get_long(&z), 42);

        let z = Val::new(PhpValue::Double(std::f64::consts::PI), PhpType::Double);
        assert_eq!(zval_get_long(&z), 3);
    }

    #[test]
    fn test_zval_get_double() {
        let z = Val::new(PhpValue::Long(42), PhpType::Long);
        assert_eq!(zval_get_double(&z), 42.0);
    }

    #[test]
    fn test_zval_add() {
        let z1 = Val::new(PhpValue::Long(10), PhpType::Long);
        let z2 = Val::new(PhpValue::Long(20), PhpType::Long);
        let result = zval_add(&z1, &z2);
        assert_eq!(zval_get_long(&result), 30);
    }

    #[test]
    fn test_zval_compare() {
        let z1 = Val::new(PhpValue::Long(10), PhpType::Long);
        let z2 = Val::new(PhpValue::Long(20), PhpType::Long);
        assert!(zval_compare(&z1, &z2) < 0);
        assert!(zval_compare(&z2, &z1) > 0);
        assert_eq!(zval_compare(&z1, &z1), 0);
    }

    #[test]
    fn test_zval_get_bool() {
        let z = Val::new(PhpValue::Long(1), PhpType::Long);
        assert!(zval_get_bool(&z));

        let z = Val::new(PhpValue::Long(0), PhpType::Long);
        assert!(!zval_get_bool(&z));
    }
}
