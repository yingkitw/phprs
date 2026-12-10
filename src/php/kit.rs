//! The interface a PHP extension module (`src/php/*`) is allowed to use.
//!
//! Extension modules are **adapters**: they translate PHP call arguments into
//! native work and build `Val`s back out. They should not reach into the
//! compiler, the opcode handlers or any other engine internals.
//!
//! Everything an extension may touch is re-exported here, plus the value
//! builders that used to be copy-pasted into individual modules
//! (`string_val` was defined four times, `make_array` twice).
//!
//! ```ignore
//! use crate::php::kit::*;
//!
//! fn my_function(args: &[Val]) -> Result<Val, String> {
//!     let s = require_string_arg(args, "my_function")?;
//!     Ok(string_val(&s.to_uppercase()))
//! }
//! ```
//!
//! The boundary is enforced by `kit::tests::extensions_do_not_reach_into_the_engine`,
//! which fails if a module under `src/php/` names `crate::engine::…` directly.

#![allow(unused_imports)]

// --- Value representation ---------------------------------------------------
pub use crate::engine::types::{
    PhpArray, PhpObject, PhpResult, PhpString, PhpType, PhpValue, Val,
};

// --- Value conversion (PHP coercion semantics) ------------------------------
pub use crate::engine::operators::{
    zval_get_bool, zval_get_double, zval_get_long, zval_get_string, zval_compare,
};

// --- Ordered hash tables (PHP arrays) --------------------------------------
pub use crate::engine::hash::{
    hash_add_or_update, hash_del, hash_find, hash_find_str, hash_index_find, hash_init,
    numeric_string_key,
};
pub use crate::engine::string::{string_init, string_concat2, string_hash_func};

// --- Request-scoped VM state (only for session/variable extensions) --------
pub use crate::engine::vm::ExecuteData;

// --- Value builders (previously duplicated per module) ---------------------

/// A PHP string value.
pub fn string_val(s: &str) -> Val {
    crate::engine::facade::string_val(s)
}

/// A PHP integer value.
pub fn long_val(n: i64) -> Val {
    crate::engine::facade::long_val(n)
}

/// A PHP float value.
pub fn double_val(n: f64) -> Val {
    crate::engine::facade::double_val(n)
}

/// A PHP boolean value.
pub fn bool_val(b: bool) -> Val {
    crate::engine::facade::bool_val(b)
}

/// A PHP `null` value.
pub fn null_val() -> Val {
    crate::engine::facade::null_val()
}

/// A PHP string value holding raw bytes (for binary-safe extensions).
pub fn bytes_val(bytes: &[u8]) -> Val {
    Val::new(
        PhpValue::String(Box::new(crate::engine::types::PhpString::from_bytes(bytes, false))),
        PhpType::String,
    )
}

/// A PHP **packed list**: `values` with integer keys `0..n-1`.
///
/// Replaces the `make_array(values)` helpers that individual modules used to
/// define. Elements are inserted through the hash layer, so the array's
/// lookup index is built as it grows.
pub fn list(values: Vec<Val>) -> Val {
    let mut arr = PhpArray::new();
    for (i, value) in values.into_iter().enumerate() {
        let _ = hash_add_or_update(&mut arr, None, i as u64, value, 0);
    }
    arr.n_next_free_element = arr.ar_data.len() as i64;
    Val::new(PhpValue::Array(Box::new(arr)), PhpType::Array)
}

/// A PHP **associative array** from `(key, value)` pairs.
///
/// A `None` key is auto-numbered (like PHP's `$a[] = …`), a `Some(key)` is
/// stored as a string key (and normalized to an integer when it is a
/// canonical decimal string, exactly like PHP).
///
/// Replaces the `make_array(pairs)` helper in `url.rs` and friends.
pub fn assoc(pairs: Vec<(Option<String>, Val)>) -> Val {
    let mut arr = PhpArray::new();
    let mut index = 0u64;
    for (key, value) in pairs {
        match key {
            Some(k) => {
                let ks = Box::new(string_init(&k, false));
                let _ = hash_add_or_update(&mut arr, Some(&*ks), 0, value, 0);
            }
            None => {
                let _ = hash_add_or_update(&mut arr, None, index, value, 0);
                index += 1;
            }
        }
    }
    arr.n_next_free_element = arr.ar_data.len() as i64;
    Val::new(PhpValue::Array(Box::new(arr)), PhpType::Array)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn list_builds_a_packed_array() {
        let a = list(vec![long_val(1), long_val(2), long_val(3)]);
        if let PhpValue::Array(ref arr) = a.value {
            assert_eq!(arr.n_num_of_elements, 3);
            assert!(arr.ar_data.iter().all(|b| b.key.is_none()));
            assert_eq!(arr.ar_data[1].h, 1);
        } else {
            panic!("list() should build an array");
        }
    }

    #[test]
    fn assoc_builds_string_and_numeric_keys() {
        let a = assoc(vec![
            (Some("name".to_string()), string_val("x")),
            (None, long_val(7)),
        ]);
        if let PhpValue::Array(ref arr) = a.value {
            assert_eq!(arr.n_num_of_elements, 2);
            assert_eq!(hash_find_str(arr, "name").map(|v| zval_get_string(v).as_str().to_string()),
                       Some("x".to_string()));
            assert!(hash_index_find(arr, 0).is_some());
        } else {
            panic!("assoc() should build an array");
        }
    }

    #[test]
    fn assoc_normalizes_numeric_string_keys_like_php() {
        let a = assoc(vec![(Some("1".to_string()), long_val(9))]);
        if let PhpValue::Array(ref arr) = a.value {
            // PHP: $a["1"] and $a[1] are the same slot.
            assert!(arr.ar_data[0].key.is_none());
            assert_eq!(arr.ar_data[0].h, 1);
        } else {
            panic!("assoc() should build an array");
        }
    }

    #[test]
    fn builders_round_trip() {
        assert_eq!(zval_get_string(&string_val("hi")).as_str(), "hi");
        assert_eq!(zval_get_long(&long_val(5)), 5);
        assert_eq!(zval_get_long(&bool_val(true)), 1);
        assert_eq!(zval_get_string(&bytes_val(&[0x61, 0x62])).as_str(), "ab");
    }
}

#[cfg(test)]
mod boundary_tests {
    /// Extension modules must reach the engine through this kit, not by
    /// naming `crate::engine::…` themselves. The kit is the extension API:
    /// when the engine's internals move, this is the only file to update.
    #[test]
    fn extensions_do_not_reach_into_the_engine() {
        let mut offenders = Vec::new();
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/php");
        for entry in walk(&root) {
            let path = entry.as_os_str().to_string_lossy().to_string();
            if path.ends_with("php/kit.rs") || path.ends_with("php/mod.rs") {
                continue;
            }
            let text = std::fs::read_to_string(&entry).unwrap_or_default();
            for (lineno, line) in text.lines().enumerate() {
                if line.contains("crate::engine::") || line.contains("phprs::engine::") {
                    offenders.push(format!("{}:{}: {}", path, lineno + 1, line.trim()));
                }
            }
        }
        assert!(
            offenders.is_empty(),
            "extension modules must use `crate::php::kit`, not the engine directly:\n{}",
            offenders.join("\n")
        );
    }

    fn walk(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
        let mut out = Vec::new();
        let entries = match std::fs::read_dir(dir) {
            Ok(e) => e,
            Err(_) => return out,
        };
        for e in entries.flatten() {
            let path = e.path();
            if path.is_dir() {
                out.extend(walk(&path));
            } else if path.extension().is_some_and(|x| x == "rs") {
                out.push(path);
            }
        }
        out
    }
}
