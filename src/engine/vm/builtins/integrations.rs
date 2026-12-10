//! Wrappers around the `src/php` extension modules.
//!
//! Part of the built-in function surface — see `super`.
#![allow(unused_imports)]

use super::{bool_val, filter_var, long_val, null_val, require_string_arg, string_val, xml_node_to_object};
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
        "time" => crate::php::datetime::time_now(args).map(Some),
        "microtime" => crate::php::datetime::microtime(args).map(Some),
        "date" => crate::php::datetime::date_format(args).map(Some),
        "mktime" => crate::php::datetime::mktime(args).map(Some),
        "strtotime" => crate::php::datetime::strtotime(args).map(Some),

        "parse_url" => crate::php::url::parse_url(args).map(Some),
        "http_build_query" => crate::php::url::http_build_query(args).map(Some),
        "urlencode" => crate::php::url::urlencode(args).map(Some),
        "urldecode" => crate::php::url::urldecode(args).map(Some),
        "rawurlencode" => crate::php::url::rawurlencode(args).map(Some),
        "rawurldecode" => crate::php::url::rawurldecode(args).map(Some),
        "parse_str" => crate::php::url::parse_str(args).map(Some),
        "get_headers" => crate::php::url::get_headers(args).map(Some),

        "session_start" => {
            let ok = crate::php::session::session_start(vm)?;
            Ok(Some(bool_val(ok)))
        }
        "session_destroy" => {
            let ok = crate::php::session::session_destroy(vm)?;
            Ok(Some(bool_val(ok)))
        }
        "session_id" => {
            let id = crate::php::session::session_id(args, vm)?;
            Ok(Some(string_val(&id)))
        }
        "session_name" => {
            let name = crate::php::session::session_name(args, vm)?;
            Ok(Some(string_val(&name)))
        }

        "str_getcsv" => crate::php::csv::str_getcsv(args).map(Some),
        "fgetcsv" => crate::php::csv::fgetcsv(args).map(Some),
        "fputcsv" => crate::php::csv::fputcsv(args).map(Some),

        "gzcompress" => crate::php::compression::gzcompress(args).map(Some),
        "gzuncompress" => crate::php::compression::gzuncompress(args).map(Some),
        "gzencode" => crate::php::compression::gzencode(args).map(Some),
        "gzdecode" => crate::php::compression::gzdecode(args).map(Some),
        "gzdeflate" => crate::php::compression::gzdeflate(args).map(Some),
        "gzinflate" => crate::php::compression::gzinflate(args).map(Some),

        "serialize" => {
            // If the value is an object with __serialize, invoke it and use the
            // returned array as the object's properties for serialization.
            if !args.is_empty()
                && let PhpValue::Object(ref obj) = args[0].value
                && let Some(ce) = vm.class_table.get(&obj.class_name)
                && ce.methods.contains_key("__serialize")
            {
                let result = crate::engine::vm::callable::invoke_magic_method(
                    vm,
                    &args[0],
                    "__serialize",
                    &[],
                )?;
                if let Some(ret) = result
                    && let PhpValue::Array(ref arr) = ret.value
                {
                    // Build a temporary object with the array entries as
                    // properties, then serialize it.
                    let mut tmp_obj = crate::engine::types::PhpObject::new(&obj.class_name);
                    for bucket in &arr.ar_data {
                        let key = bucket.key.as_ref().map(|s| s.as_str().to_string());
                        if let Some(k) = key {
                            tmp_obj.properties.insert(k, clone_val(&bucket.val));
                        }
                    }
                    let tmp_val = Val::new(PhpValue::Object(Box::new(tmp_obj)), PhpType::Object);
                    return crate::php::serialize::php_serialize(&[tmp_val]).map(Some);
                }
            }
            crate::php::serialize::php_serialize(args).map(Some)
        }
        "unserialize" => {
            let result = crate::php::serialize::php_unserialize(args)?;
            // If the result is an object with __unserialize, invoke it with
            // the parsed properties as an array argument.
            if let PhpValue::Object(ref obj) = result.value
                && let Some(ce) = vm.class_table.get(&obj.class_name)
                && ce.methods.contains_key("__unserialize")
            {
                // Build the data array from the object's parsed properties.
                let mut data_arr = crate::engine::types::PhpArray::new();
                for (pname, pval) in &obj.properties {
                    let key = crate::engine::string::string_init(pname, false);
                    let _ = crate::engine::hash::hash_add_or_update(
                        &mut data_arr,
                        Some(&key),
                        0,
                        clone_val(pval),
                        0,
                    );
                }
                let data_val = Val::new(PhpValue::Array(Box::new(data_arr)), PhpType::Array);
                let mr = crate::engine::vm::callable::invoke_magic_method_with_this(
                    vm,
                    &result,
                    "__unserialize",
                    &[data_val],
                )?;
                // Return the modified $this if available, else the original.
                if let Some(this) = mr.this_val {
                    return Ok(Some(this));
                }
            }
            Ok(Some(result))
        }

        "filter_var" => {
            if args.is_empty() {
                return Err("filter_var() expects at least 1 argument".into());
            }
            let value = crate::engine::operators::zval_get_string(&args[0]);
            let filter = if args.len() > 1 {
                crate::engine::operators::zval_get_long(&args[1]) as i32
            } else {
                516 // FILTER_DEFAULT
            };
            Ok(filter_var(value.as_str(), filter))
        }
        "filter_input" => {
            // Simplified: returns null (no real input streams in CLI mode)
            Ok(Some(null_val()))
        }
        "filter_has_var" => Ok(Some(bool_val(false))),
        "filter_id" => Ok(Some(null_val())),
        "filter_list" => {
            let mut arr = crate::engine::types::PhpArray::new();
            let filters = [
                "int",
                "boolean",
                "float",
                "validate_regexp",
                "validate_url",
                "validate_email",
                "validate_ip",
                "string",
                "stripped",
                "encoded",
                "special_chars",
                "unsafe_raw",
                "email",
                "url",
                "number_int",
                "number_float",
                "magic_quotes",
                "callback",
            ];
            for (i, f) in filters.iter().enumerate() {
                let _ = crate::engine::hash::hash_add_or_update(
                    &mut arr,
                    None,
                    i as u64,
                    string_val(f),
                    0,
                );
            }
            Ok(Some(Val::new(
                PhpValue::Array(Box::new(arr)),
                PhpType::Array,
            )))
        }

        "curl_init" => {
            let url = if args.is_empty() {
                String::new()
            } else {
                crate::engine::operators::zval_get_string(&args[0])
                    .as_str()
                    .to_string()
            };
            let mut obj = crate::engine::types::PhpObject::new("CurlHandle");
            obj.properties.insert("url".to_string(), string_val(&url));
            obj.properties.insert(
                "options".to_string(),
                Val::new(PhpValue::Array(Box::default()), PhpType::Array),
            );
            obj.properties.insert("response".to_string(), null_val());
            obj.properties.insert(
                "info".to_string(),
                Val::new(PhpValue::Array(Box::default()), PhpType::Array),
            );
            obj.properties.insert("error".to_string(), string_val(""));
            obj.properties.insert(
                "errno".to_string(),
                Val::new(PhpValue::Long(0), PhpType::Long),
            );
            Ok(Some(Val::new(
                PhpValue::Object(Box::new(obj)),
                PhpType::Object,
            )))
        }
        "curl_setopt" => {
            if args.len() < 3 {
                return Err("curl_setopt() expects 3 arguments".into());
            }
            if let PhpValue::Object(obj) = &args[0].value {
                let mut updated = crate::engine::types::PhpObject::new("CurlHandle");
                updated.properties = obj.properties.clone();
                let opt = crate::engine::operators::zval_get_long(&args[1]);
                let key = format!("opt_{opt}");
                updated.properties.insert(key, clone_val(&args[2]));
                // Also store in options array for convenience
                if let Some(PhpValue::Array(arr)) =
                    updated.properties.get("options").map(|v| &v.value)
                {
                    let mut new_arr = crate::engine::vm::execute_data::ExecuteData::clone_php_array(arr);
                    let opt_key = crate::engine::string::string_init(&opt.to_string(), false);
                    let _ = crate::engine::hash::hash_add_or_update(
                        &mut new_arr,
                        Some(&opt_key),
                        0,
                        clone_val(&args[2]),
                        0,
                    );
                    updated.properties.insert(
                        "options".to_string(),
                        Val::new(PhpValue::Array(Box::new(new_arr)), PhpType::Array),
                    );
                }
                return Ok(Some(Val::new(
                    PhpValue::Object(Box::new(updated)),
                    PhpType::Object,
                )));
            }
            Ok(Some(bool_val(false)))
        }
        "curl_setopt_array" => {
            if args.len() < 2 {
                return Err("curl_setopt_array() expects 2 arguments".into());
            }
            if let (PhpValue::Object(obj), PhpValue::Array(opts)) = (&args[0].value, &args[1].value)
            {
                let mut updated = crate::engine::types::PhpObject::new("CurlHandle");
                updated.properties = obj.properties.clone();
                for bucket in &opts.ar_data {
                    let key = format!("opt_{}", bucket.h);
                    updated.properties.insert(key, clone_val(&bucket.val));
                }
                return Ok(Some(Val::new(
                    PhpValue::Object(Box::new(updated)),
                    PhpType::Object,
                )));
            }
            Ok(Some(bool_val(false)))
        }
        "curl_exec" => {
            if args.is_empty() {
                return Ok(Some(bool_val(false)));
            }
            if let PhpValue::Object(ref obj) = args[0].value {
                let url = obj
                    .properties
                    .get("url")
                    .map(|v| {
                        crate::engine::operators::zval_get_string(v)
                            .as_str()
                            .to_string()
                    })
                    .unwrap_or_default();
                if url.is_empty() {
                    return Ok(Some(bool_val(false)));
                }
                let method = obj
                    .properties
                    .get("opt_47") // CURLOPT_CUSTOMREQUEST = 10047
                    .map(|v| {
                        crate::engine::operators::zval_get_string(v)
                            .as_str()
                            .to_string()
                    })
                    .unwrap_or_default();
                let body = obj
                    .properties
                    .get("opt_10015") // CURLOPT_POSTFIELDS = 10015
                    .map(|v| {
                        crate::engine::operators::zval_get_string(v)
                            .as_str()
                            .to_string()
                    })
                    .unwrap_or_default();
                let timeout = obj
                    .properties
                    .get("opt_13") // CURLOPT_TIMEOUT = 13
                    .map(crate::engine::operators::zval_get_long)
                    .unwrap_or(30);
                match crate::php::curl::execute_request(&url, &method, &body, timeout as u64) {
                    Ok((resp_body, status)) => {
                        let mut updated = crate::engine::types::PhpObject::new("CurlHandle");
                        updated.properties = obj.properties.clone();
                        updated
                            .properties
                            .insert("response".to_string(), string_val(&resp_body));
                        updated.properties.insert(
                            "http_code".to_string(),
                            Val::new(PhpValue::Long(status as i64), PhpType::Long),
                        );
                        return Ok(Some(Val::new(
                            PhpValue::Object(Box::new(updated)),
                            PhpType::Object,
                        )));
                    }
                    Err(e) => {
                        let mut updated = crate::engine::types::PhpObject::new("CurlHandle");
                        updated.properties = obj.properties.clone();
                        updated
                            .properties
                            .insert("error".to_string(), string_val(&e));
                        updated.properties.insert(
                            "errno".to_string(),
                            Val::new(PhpValue::Long(1), PhpType::Long),
                        );
                        return Ok(Some(Val::new(
                            PhpValue::Object(Box::new(updated)),
                            PhpType::Object,
                        )));
                    }
                }
            }
            Ok(Some(bool_val(false)))
        }
        "curl_getinfo" => {
            if args.is_empty() {
                return Ok(Some(null_val()));
            }
            if let PhpValue::Object(ref obj) = args[0].value {
                let mut info = crate::engine::types::PhpArray::new();
                let http_code = obj
                    .properties
                    .get("http_code")
                    .map(crate::engine::operators::zval_get_long)
                    .unwrap_or(0);
                let k1 = crate::engine::string::string_init("http_code", false);
                let _ = crate::engine::hash::hash_add_or_update(
                    &mut info,
                    Some(&k1),
                    0,
                    Val::new(PhpValue::Long(http_code), PhpType::Long),
                    0,
                );
                let url = obj
                    .properties
                    .get("url")
                    .map(|v| {
                        crate::engine::operators::zval_get_string(v)
                            .as_str()
                            .to_string()
                    })
                    .unwrap_or_default();
                let k2 = crate::engine::string::string_init("url", false);
                let _ = crate::engine::hash::hash_add_or_update(
                    &mut info,
                    Some(&k2),
                    1,
                    string_val(&url),
                    0,
                );
                let k3 = crate::engine::string::string_init("content_type", false);
                let _ = crate::engine::hash::hash_add_or_update(
                    &mut info,
                    Some(&k3),
                    2,
                    string_val("text/html"),
                    0,
                );
                return Ok(Some(Val::new(
                    PhpValue::Array(Box::new(info)),
                    PhpType::Array,
                )));
            }
            Ok(Some(null_val()))
        }
        "curl_error" => {
            if args.is_empty() {
                return Ok(Some(string_val("")));
            }
            if let PhpValue::Object(ref obj) = args[0].value {
                let err = obj
                    .properties
                    .get("error")
                    .map(|v| {
                        crate::engine::operators::zval_get_string(v)
                            .as_str()
                            .to_string()
                    })
                    .unwrap_or_default();
                return Ok(Some(string_val(&err)));
            }
            Ok(Some(string_val("")))
        }
        "curl_errno" => {
            if args.is_empty() {
                return Ok(Some(Val::new(PhpValue::Long(0), PhpType::Long)));
            }
            if let PhpValue::Object(ref obj) = args[0].value {
                let errno = obj
                    .properties
                    .get("errno")
                    .map(crate::engine::operators::zval_get_long)
                    .unwrap_or(0);
                return Ok(Some(Val::new(PhpValue::Long(errno), PhpType::Long)));
            }
            Ok(Some(Val::new(PhpValue::Long(0), PhpType::Long)))
        }
        "curl_close" => Ok(Some(null_val())),
        "curl_reset" => {
            if args.is_empty() {
                return Ok(Some(null_val()));
            }
            if let PhpValue::Object(ref obj) = args[0].value {
                let mut updated = crate::engine::types::PhpObject::new("CurlHandle");
                updated.properties = obj.properties.clone();
                updated
                    .properties
                    .insert("response".to_string(), null_val());
                updated
                    .properties
                    .insert("error".to_string(), string_val(""));
                updated.properties.insert(
                    "errno".to_string(),
                    Val::new(PhpValue::Long(0), PhpType::Long),
                );
                return Ok(Some(Val::new(
                    PhpValue::Object(Box::new(updated)),
                    PhpType::Object,
                )));
            }
            Ok(Some(null_val()))
        }
        "curl_version" => {
            let mut arr = crate::engine::types::PhpArray::new();
            let k1 = crate::engine::string::string_init("version", false);
            let _ = crate::engine::hash::hash_add_or_update(
                &mut arr,
                Some(&k1),
                0,
                string_val("7.88.1"),
                0,
            );
            let k2 = crate::engine::string::string_init("ssl_version", false);
            let _ = crate::engine::hash::hash_add_or_update(
                &mut arr,
                Some(&k2),
                1,
                string_val("Rustls/0.12"),
                0,
            );
            Ok(Some(Val::new(
                PhpValue::Array(Box::new(arr)),
                PhpType::Array,
            )))
        }
        "curl_strerror" => {
            let code = if args.is_empty() {
                0
            } else {
                crate::engine::operators::zval_get_long(&args[0])
            };
            Ok(Some(string_val(match code {
                0 => "No error",
                1 => "Unsupported protocol",
                3 => "URL malformed",
                6 => "Could not resolve host",
                7 => "Failed to connect to host",
                28 => "Operation timed out",
                _ => "Unknown error",
            })))
        }

        "openssl_get_cipher_methods" => {
            let mut arr = crate::engine::types::PhpArray::new();
            let methods = [
                "aes-128-cbc",
                "aes-192-cbc",
                "aes-256-cbc",
                "aes-128-ecb",
                "aes-192-ecb",
                "aes-256-ecb",
            ];
            for (i, m) in methods.iter().enumerate() {
                let _ = crate::engine::hash::hash_add_or_update(
                    &mut arr,
                    None,
                    i as u64,
                    string_val(m),
                    0,
                );
            }
            Ok(Some(Val::new(
                PhpValue::Array(Box::new(arr)),
                PhpType::Array,
            )))
        }
        "openssl_get_md_methods" => {
            let mut arr = crate::engine::types::PhpArray::new();
            let methods = ["md5", "sha1", "sha224", "sha256", "sha384", "sha512"];
            for (i, m) in methods.iter().enumerate() {
                let _ = crate::engine::hash::hash_add_or_update(
                    &mut arr,
                    None,
                    i as u64,
                    string_val(m),
                    0,
                );
            }
            Ok(Some(Val::new(
                PhpValue::Array(Box::new(arr)),
                PhpType::Array,
            )))
        }
        "openssl_digest" => {
            if args.len() < 2 {
                return Err("openssl_digest() expects at least 2 arguments".into());
            }
            let data = crate::engine::operators::zval_get_string(&args[0]);
            let method = crate::engine::operators::zval_get_string(&args[1]);
            let raw = args.len() > 2 && crate::engine::operators::zval_get_long(&args[2]) != 0;
            let digest = crate::php::openssl::digest(data.as_str(), method.as_str(), raw);
            match digest {
                Some(d) => Ok(Some(string_val(&d))),
                None => Ok(Some(bool_val(false))),
            }
        }
        "openssl_random_pseudo_bytes" => {
            if args.is_empty() {
                return Ok(Some(bool_val(false)));
            }
            let len = crate::engine::operators::zval_get_long(&args[0]) as usize;
            let mut buf = vec![0u8; len];
            if getrandom::getrandom(&mut buf).is_ok() {
                Ok(Some(string_val(&String::from_utf8_lossy(&buf))))
            } else {
                Ok(Some(bool_val(false)))
            }
        }
        "openssl_error_string" => Ok(Some(bool_val(false))),
        "openssl_cipher_iv_length" => {
            let method = if args.is_empty() {
                "aes-128-cbc".to_string()
            } else {
                crate::engine::operators::zval_get_string(&args[0])
                    .as_str()
                    .to_string()
            };
            let iv_len = match method.as_str() {
                m if m.starts_with("aes-128") => 16,
                m if m.starts_with("aes-192") => 16,
                m if m.starts_with("aes-256") => 16,
                _ => 16,
            };
            Ok(Some(Val::new(PhpValue::Long(iv_len as i64), PhpType::Long)))
        }
        "openssl_encrypt" => {
            if args.len() < 4 {
                return Err("openssl_encrypt() expects at least 4 arguments".into());
            }
            let data = crate::engine::operators::zval_get_string(&args[0]);
            let method = crate::engine::operators::zval_get_string(&args[1]);
            let key = crate::engine::operators::zval_get_string(&args[2]);
            let iv = crate::engine::operators::zval_get_string(&args[3]);
            match crate::php::openssl::encrypt(
                data.as_str(),
                method.as_str(),
                key.as_str(),
                iv.as_str(),
            ) {
                Some(result) => Ok(Some(string_val(&result))),
                None => Ok(Some(bool_val(false))),
            }
        }
        "openssl_decrypt" => {
            if args.len() < 4 {
                return Err("openssl_decrypt() expects at least 4 arguments".into());
            }
            let data = crate::engine::operators::zval_get_string(&args[0]);
            let method = crate::engine::operators::zval_get_string(&args[1]);
            let key = crate::engine::operators::zval_get_string(&args[2]);
            let iv = crate::engine::operators::zval_get_string(&args[3]);
            match crate::php::openssl::decrypt(
                data.as_str(),
                method.as_str(),
                key.as_str(),
                iv.as_str(),
            ) {
                Some(result) => Ok(Some(string_val(&result))),
                None => Ok(Some(bool_val(false))),
            }
        }

        "simplexml_load_string" => {
            if args.is_empty() {
                return Ok(Some(bool_val(false)));
            }
            let xml = crate::engine::operators::zval_get_string(&args[0]);
            match crate::php::xml::parse_xml(xml.as_str()) {
                Ok(node) => Ok(Some(xml_node_to_object(&node, "SimpleXMLElement"))),
                Err(_) => Ok(Some(bool_val(false))),
            }
        }
        "simplexml_load_file" => {
            if args.is_empty() {
                return Ok(Some(bool_val(false)));
            }
            let path = crate::engine::operators::zval_get_string(&args[0]);
            match std::fs::read_to_string(path.as_str()) {
                Ok(content) => match crate::php::xml::parse_xml(&content) {
                    Ok(node) => Ok(Some(xml_node_to_object(&node, "SimpleXMLElement"))),
                    Err(_) => Ok(Some(bool_val(false))),
                },
                Err(_) => Ok(Some(bool_val(false))),
            }
        }
        "simplexml_import_dom" => {
            // Simplified: return false (no DOM integration yet)
            Ok(Some(bool_val(false)))
        }
        "utf8_encode" => {
            let s = require_string_arg(args, "utf8_encode")?;
            Ok(Some(string_val(&s)))
        }
        "utf8_decode" => {
            let s = require_string_arg(args, "utf8_decode")?;
            Ok(Some(string_val(&s)))
        }
        "html_entity_decode" => {
            let s = require_string_arg(args, "html_entity_decode")?;
            let lt = format!("{}lt;", '&');
            let gt = format!("{}gt;", '&');
            let quot = format!("{}quot;", '&');
            let apos = format!("{}apos;", '&');
            let amp = format!("{}amp;", '&');
            let result = s
                .replace(&lt, "<")
                .replace(&gt, ">")
                .replace(&quot, "\"")
                .replace(&apos, "'")
                .replace(&amp, "&");
            Ok(Some(string_val(&result)))
        }


        _ => Ok(None),
    }
}

