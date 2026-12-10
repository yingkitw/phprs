//! String, multibyte, ctype, regex and json functions.
//!
//! Part of the built-in function surface — see `super`.
#![allow(unused_imports)]

use super::{bool_val, levenshtein, long_val, null_val, php_sprintf, require_string_arg, similar_text, simplified_metaphone, soundex, string_val};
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
        "strlen" => {
            let s = require_string_arg(args, "strlen")?;
            Ok(Some(Val::new(
                PhpValue::Long(s.len() as i64),
                PhpType::Long,
            )))
        }
        "strpos" => {
            if args.len() < 2 {
                return Err("strpos() expects at least 2 arguments".into());
            }
            let haystack = crate::engine::operators::zval_get_string(&args[0]);
            let needle = crate::engine::operators::zval_get_string(&args[1]);
            match haystack.as_str().find(needle.as_str()) {
                Some(pos) => Ok(Some(Val::new(PhpValue::Long(pos as i64), PhpType::Long))),
                None => Ok(Some(Val::new(PhpValue::Long(0), PhpType::False))),
            }
        }
        "substr" => {
            if args.len() < 2 {
                return Err("substr() expects at least 2 arguments".into());
            }
            let s = crate::engine::operators::zval_get_string(&args[0]);
            let start = crate::engine::operators::zval_get_long(&args[1]) as usize;
            let src = s.as_str();
            let len = if args.len() > 2 {
                crate::engine::operators::zval_get_long(&args[2]) as usize
            } else {
                src.len().saturating_sub(start)
            };
            let end = (start + len).min(src.len());
            let result = if start < src.len() {
                &src[start..end]
            } else {
                ""
            };
            Ok(Some(string_val(result)))
        }
        "str_replace" => {
            if args.len() < 3 {
                return Err("str_replace() expects at least 3 arguments".into());
            }
            let search = crate::engine::operators::zval_get_string(&args[0]);
            let replace = crate::engine::operators::zval_get_string(&args[1]);
            let subject = crate::engine::operators::zval_get_string(&args[2]);
            let result = subject.as_str().replace(search.as_str(), replace.as_str());
            Ok(Some(string_val(&result)))
        }
        "strtolower" => {
            let s = require_string_arg(args, "strtolower")?;
            Ok(Some(string_val(&s.to_lowercase())))
        }
        "strtoupper" => {
            let s = require_string_arg(args, "strtoupper")?;
            Ok(Some(string_val(&s.to_uppercase())))
        }
        "trim" => {
            let s = require_string_arg(args, "trim")?;
            Ok(Some(string_val(s.trim())))
        }
        "explode" => {
            if args.len() < 2 {
                return Err("explode() expects at least 2 arguments".into());
            }
            let delim = crate::engine::operators::zval_get_string(&args[0]);
            let s = crate::engine::operators::zval_get_string(&args[1]);
            let parts: Vec<&str> = s.as_str().split(delim.as_str()).collect();
            let mut arr = crate::engine::types::PhpArray::new();
            for (i, part) in parts.iter().enumerate() {
                let val = string_val(part);
                let _ = crate::engine::hash::hash_add_or_update(&mut arr, None, i as u64, val, 0);
            }
            Ok(Some(Val::new(
                PhpValue::Array(Box::new(arr)),
                PhpType::Array,
            )))
        }
        "implode" | "join" => {
            if args.len() < 2 {
                return Err("implode() expects 2 arguments".into());
            }
            let glue = crate::engine::operators::zval_get_string(&args[0]);
            if let PhpValue::Array(ref arr) = args[1].value {
                let parts: Vec<String> = arr
                    .ar_data
                    .iter()
                    .map(|b| {
                        crate::engine::operators::zval_get_string(&b.val)
                            .as_str()
                            .to_string()
                    })
                    .collect();
                let result = parts.join(glue.as_str());
                Ok(Some(string_val(&result)))
            } else {
                Ok(Some(string_val("")))
            }
        }
        "sprintf" => {
            if args.is_empty() {
                return Err("sprintf() expects at least 1 argument".into());
            }
            let fmt = crate::engine::operators::zval_get_string(&args[0]);
            Ok(Some(string_val(&php_sprintf(&fmt, &args[1..]))))
        }

        "json_encode" => {
            if args.is_empty() {
                return Err("json_encode() expects 1 argument".into());
            }
            Ok(Some(string_val(&crate::engine::vm::format::zval_to_json(&args[0]))))
        }
        "json_decode" => {
            if args.is_empty() {
                return Err("json_decode() expects 1 argument".into());
            }
            let s = crate::engine::operators::zval_get_string(&args[0]);
            Ok(Some(string_val(s.as_str())))
        }

        "htmlspecialchars" => {
            if args.is_empty() {
                return Err("htmlspecialchars() expects at least 1 argument".into());
            }
            let s = crate::engine::operators::zval_get_string(&args[0]);
            let escaped = s
                .as_str()
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;")
                .replace('"', "&quot;")
                .replace('\'', "&#039;");
            Ok(Some(string_val(&escaped)))
        }
        "htmlentities" => {
            if args.is_empty() {
                return Err("htmlentities() expects at least 1 argument".into());
            }
            let s = crate::engine::operators::zval_get_string(&args[0]);
            let escaped = s
                .as_str()
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;")
                .replace('"', "&quot;")
                .replace('\'', "&#039;");
            Ok(Some(string_val(&escaped)))
        }

        "preg_match" => {
            if args.len() < 2 {
                return Err("preg_match() expects at least 2 arguments".into());
            }
            let pattern = crate::engine::operators::zval_get_string(&args[0]);
            let subject = crate::engine::operators::zval_get_string(&args[1]);

            match crate::php::regex::preg_match(pattern.as_str(), subject.as_str(), None) {
                Ok(result) => Ok(Some(Val::new(PhpValue::Long(result), PhpType::Long))),
                Err(e) => Err(format!("preg_match error: {}", e)),
            }
        }
        "preg_match_all" => {
            if args.len() < 2 {
                return Err("preg_match_all() expects at least 2 arguments".into());
            }
            let pattern = crate::engine::operators::zval_get_string(&args[0]);
            let subject = crate::engine::operators::zval_get_string(&args[1]);

            match crate::php::regex::preg_match_all(pattern.as_str(), subject.as_str()) {
                Ok(matches) => {
                    // Return count of matches
                    Ok(Some(Val::new(
                        PhpValue::Long(matches.len() as i64),
                        PhpType::Long,
                    )))
                }
                Err(e) => Err(format!("preg_match_all error: {}", e)),
            }
        }
        "preg_replace" => {
            if args.len() < 3 {
                return Err("preg_replace() expects at least 3 arguments".into());
            }
            let pattern = crate::engine::operators::zval_get_string(&args[0]);
            let replacement = crate::engine::operators::zval_get_string(&args[1]);
            let subject = crate::engine::operators::zval_get_string(&args[2]);

            match crate::php::regex::preg_replace(
                pattern.as_str(),
                replacement.as_str(),
                subject.as_str(),
            ) {
                Ok(result) => Ok(Some(string_val(&result))),
                Err(e) => Err(format!("preg_replace error: {}", e)),
            }
        }
        "preg_split" => {
            if args.len() < 2 {
                return Err("preg_split() expects at least 2 arguments".into());
            }
            let pattern = crate::engine::operators::zval_get_string(&args[0]);
            let subject = crate::engine::operators::zval_get_string(&args[1]);
            let limit = if args.len() > 2 {
                Some(crate::engine::operators::zval_get_long(&args[2]) as usize)
            } else {
                None
            };

            match crate::php::regex::preg_split(pattern.as_str(), subject.as_str(), limit) {
                Ok(parts) => {
                    let mut arr = crate::engine::types::PhpArray::new();
                    for (i, part) in parts.iter().enumerate() {
                        let val = string_val(part);
                        let _ = crate::engine::hash::hash_add_or_update(
                            &mut arr, None, i as u64, val, 0,
                        );
                    }
                    Ok(Some(Val::new(
                        PhpValue::Array(Box::new(arr)),
                        PhpType::Array,
                    )))
                }
                Err(e) => Err(format!("preg_split error: {}", e)),
            }
        }

        "mb_strlen" => crate::php::mbstring::mb_strlen(args).map(Some),
        "mb_substr" => crate::php::mbstring::mb_substr(args).map(Some),
        "mb_strtolower" => crate::php::mbstring::mb_strtolower(args).map(Some),
        "mb_strtoupper" => crate::php::mbstring::mb_strtoupper(args).map(Some),
        "mb_strpos" => crate::php::mbstring::mb_strpos(args).map(Some),
        "mb_strrpos" => crate::php::mbstring::mb_strrpos(args).map(Some),
        "mb_convert_encoding" => crate::php::mbstring::mb_convert_encoding(args).map(Some),
        "mb_substr_count" => crate::php::mbstring::mb_substr_count(args).map(Some),
        "mb_strwidth" => crate::php::mbstring::mb_strwidth(args).map(Some),
        "mb_strimwidth" => crate::php::mbstring::mb_strimwidth(args).map(Some),

        "str_repeat" => {
            if args.len() < 2 {
                return Err("str_repeat() expects 2 arguments".into());
            }
            let s = crate::engine::operators::zval_get_string(&args[0]);
            let n = crate::engine::operators::zval_get_long(&args[1]).max(0) as usize;
            Ok(Some(string_val(&s.as_str().repeat(n))))
        }
        "str_pad" => {
            if args.len() < 2 {
                return Err("str_pad() expects at least 2 arguments".into());
            }
            let input = crate::engine::operators::zval_get_string(&args[0]);
            let target = crate::engine::operators::zval_get_long(&args[1]).max(0) as usize;
            let pad = if args.len() >= 3 {
                crate::engine::operators::zval_get_string(&args[2])
                    .as_str()
                    .to_string()
            } else {
                " ".to_string()
            };
            // STR_PAD_LEFT = 0, STR_PAD_RIGHT = 1, STR_PAD_BOTH = 2
            let pad_type = args
                .get(3)
                .map(crate::engine::operators::zval_get_long)
                .unwrap_or(1);
            let chars: Vec<char> = input.as_str().chars().collect();
            if chars.len() >= target || pad.is_empty() {
                return Ok(Some(string_val(input.as_str())));
            }
            let need = target - chars.len();
            let pad_chars: Vec<char> = pad.chars().collect();
            let fill = |n: usize| -> String {
                (0..n)
                    .map(|i| pad_chars[i % pad_chars.len()])
                    .collect()
            };
            let padded = match pad_type {
                0 => format!("{}{}", fill(need), input.as_str()),
                2 => {
                    let left = need / 2;
                    let right = need - left;
                    format!("{}{}{}", fill(left), input.as_str(), fill(right))
                }
                _ => format!("{}{}", input.as_str(), fill(need)),
            };
            Ok(Some(string_val(&padded)))
        }
        "str_shuffle" => {
            let s = require_string_arg(args, "str_shuffle")?;
            let mut chars: Vec<char> = s.chars().collect();
            // Fisher-Yates with a time-seeded xorshift (same PRNG class as math_rand).
            let mut state = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_nanos() as u64)
                .unwrap_or(0x9E3779B97F4A7C15)
                | 1;
            let mut next = move || {
                state ^= state << 13;
                state ^= state >> 7;
                state ^= state << 17;
                state
            };
            for i in (1..chars.len()).rev() {
                let j = (next() % (i as u64 + 1)) as usize;
                chars.swap(i, j);
            }
            Ok(Some(string_val(&chars.into_iter().collect::<String>())))
        }
        "ucwords" => {
            let s = require_string_arg(args, "ucwords")?;
            let mut out = String::with_capacity(s.len());
            let mut prev_alpha = false;
            for c in s.chars() {
                if c.is_alphabetic() {
                    out.push(if prev_alpha {
                        c
                    } else {
                        c.to_ascii_uppercase()
                    });
                    prev_alpha = true;
                } else {
                    out.push(c);
                    prev_alpha = false;
                }
            }
            Ok(Some(string_val(&out)))
        }
        "lcfirst" => {
            let s = require_string_arg(args, "lcfirst")?;
            let mut chars = s.chars();
            match chars.next() {
                Some(first) => {
                    let rest: String = chars.collect();
                    Ok(Some(string_val(
                        &(first.to_lowercase().to_string() + &rest),
                    )))
                }
                None => Ok(Some(string_val(""))),
            }
        }
        "str_split" => {
            let s = require_string_arg(args, "str_split")?;
            let chunk = args
                .get(1)
                .map(|a| crate::engine::operators::zval_get_long(a).max(1) as usize)
                .unwrap_or(1);
            let mut result = crate::engine::types::PhpArray::new();
            let mut idx: u64 = 0;
            let mut buf = String::new();
            for c in s.chars() {
                buf.push(c);
                if buf.chars().count() >= chunk {
                    let _ = crate::engine::hash::hash_add_or_update(
                        &mut result,
                        None,
                        idx,
                        string_val(&buf),
                        0,
                    );
                    idx += 1;
                    buf.clear();
                }
            }
            if !buf.is_empty() {
                let _ = crate::engine::hash::hash_add_or_update(
                    &mut result,
                    None,
                    idx,
                    string_val(&buf),
                    0,
                );
            }
            Ok(Some(Val::new(
                PhpValue::Array(Box::new(result)),
                PhpType::Array,
            )))
        }
        "strrev" => {
            let s = require_string_arg(args, "strrev")?;
            // PHP reverses bytes; for ASCII/UTF-8 we reverse by char for readability.
            Ok(Some(string_val(&s.chars().rev().collect::<String>())))
        }
        "str_contains" => {
            if args.len() < 2 {
                return Err("str_contains() expects 2 arguments".into());
            }
            let h = crate::engine::operators::zval_get_string(&args[0]);
            let n = crate::engine::operators::zval_get_string(&args[1]);
            Ok(Some(bool_val(h.as_str().contains(n.as_str()))))
        }
        "str_starts_with" => {
            if args.len() < 2 {
                return Err("str_starts_with() expects 2 arguments".into());
            }
            let h = crate::engine::operators::zval_get_string(&args[0]);
            let n = crate::engine::operators::zval_get_string(&args[1]);
            Ok(Some(bool_val(h.as_str().starts_with(n.as_str()))))
        }
        "str_ends_with" => {
            if args.len() < 2 {
                return Err("str_ends_with() expects 2 arguments".into());
            }
            let h = crate::engine::operators::zval_get_string(&args[0]);
            let n = crate::engine::operators::zval_get_string(&args[1]);
            Ok(Some(bool_val(h.as_str().ends_with(n.as_str()))))
        }
        "strtr" => {
            if args.len() < 2 {
                return Err("strtr() expects at least 2 arguments".into());
            }
            let s = crate::engine::operators::zval_get_string(&args[0]);
            // Two forms: strtr(str, from, to) char-map, or strtr(str, replace_assoc).
            if args.len() >= 3 {
                let from = crate::engine::operators::zval_get_string(&args[1]);
                let to = crate::engine::operators::zval_get_string(&args[2]);
                let out: String = s
                    .as_str()
                    .chars()
                    .map(|c| {
                        if let Some(pos) = from.as_str().find(c) {
                            to.as_str().chars().nth(pos).unwrap_or(c)
                        } else {
                            c
                        }
                    })
                    .collect();
                Ok(Some(string_val(&out)))
            } else if let PhpValue::Array(arr) = &args[1].value {
                let mut out = s.as_str().to_string();
                // Longest-key-first so longer substrings win.
                let mut pairs: Vec<(String, String)> = arr
                    .ar_data
                    .iter()
                    .filter_map(|b| {
                        b.key.as_ref().map(|k| {
                            (
                                k.as_str().to_string(),
                                crate::engine::operators::zval_get_string(&b.val)
                                    .as_str()
                                    .to_string(),
                            )
                        })
                    })
                    .collect();
                pairs.sort_by_key(|b| std::cmp::Reverse(b.0.len()));
                for (from, to) in pairs {
                    if !from.is_empty() {
                        out = out.replace(&from, &to);
                    }
                }
                Ok(Some(string_val(&out)))
            } else {
                Ok(Some(string_val(s.as_str())))
            }
        }
        "str_ireplace" => {
            if args.len() < 3 {
                return Err("str_ireplace() expects 3 arguments".into());
            }
            let search = crate::engine::operators::zval_get_string(&args[0]);
            let replace = crate::engine::operators::zval_get_string(&args[1]);
            let subject = crate::engine::operators::zval_get_string(&args[2]);
            let s_low = subject.as_str().to_lowercase();
            let needle_low = search.as_str().to_lowercase();
            let mut out = String::with_capacity(subject.as_str().len());
            let bytes = subject.as_str();
            let mut i = 0;
            while i < bytes.len() {
                if let Some(pos) = s_low[i..].find(&needle_low) {
                    out.push_str(&bytes[i..i + pos]);
                    out.push_str(replace.as_str());
                    i += pos + needle_low.len();
                } else {
                    out.push_str(&bytes[i..]);
                    break;
                }
            }
            Ok(Some(string_val(&out)))
        }
        "nl2br" => {
            let s = require_string_arg(args, "nl2br")?;
            let out = s
                .replace("\r\n", "<br />\r\n")
                .replace('\n', "<br />\n")
                .replace('\r', "<br />\r");
            Ok(Some(string_val(&out)))
        }
        "chunk_split" => {
            let s = require_string_arg(args, "chunk_split")?;
            let chunklen = args
                .get(1)
                .map(|a| crate::engine::operators::zval_get_long(a).max(1) as usize)
                .unwrap_or(76);
            let end = args
                .get(2)
                .map(|a| {
                    crate::engine::operators::zval_get_string(a)
                        .as_str()
                        .to_string()
                })
                .unwrap_or_else(|| "\r\n".to_string());
            let mut out = String::new();
            let bytes = s.as_bytes();
            let mut i = 0;
            while i < bytes.len() {
                let take = chunklen.min(bytes.len() - i);
                out.push_str(std::str::from_utf8(&bytes[i..i + take]).unwrap_or(""));
                out.push_str(&end);
                i += take;
            }
            Ok(Some(string_val(&out)))
        }
        "addslashes" => {
            let s = require_string_arg(args, "addslashes")?;
            let mut out = String::with_capacity(s.len());
            for c in s.chars() {
                match c {
                    '\'' | '"' | '\\' => {
                        out.push('\\');
                        out.push(c);
                    }
                    '\0' => out.push_str("\\0"),
                    _ => out.push(c),
                }
            }
            Ok(Some(string_val(&out)))
        }
        "stripslashes" => {
            let s = require_string_arg(args, "stripslashes")?;
            let mut out = String::with_capacity(s.len());
            let mut chars = s.chars();
            while let Some(c) = chars.next() {
                if c == '\\' {
                    match chars.next() {
                        Some('0') => out.push('\0'),
                        Some(next) => out.push(next),
                        None => out.push('\\'),
                    }
                } else {
                    out.push(c);
                }
            }
            Ok(Some(string_val(&out)))
        }
        "quotemeta" => {
            let s = require_string_arg(args, "quotemeta")?;
            let mut out = String::with_capacity(s.len());
            for c in s.chars() {
                if matches!(
                    c,
                    '.' | '\\' | '+' | '*' | '?' | '[' | '^' | ']' | '(' | ')' | '$'
                ) {
                    out.push('\\');
                }
                out.push(c);
            }
            Ok(Some(string_val(&out)))
        }
        "strip_tags" => {
            let s = require_string_arg(args, "strip_tags")?;
            let mut out = String::new();
            let mut in_tag = false;
            for c in s.chars() {
                if c == '<' {
                    in_tag = true;
                } else if c == '>' {
                    in_tag = false;
                } else if !in_tag {
                    out.push(c);
                }
            }
            Ok(Some(string_val(&out)))
        }
        "htmlspecialchars_decode" => {
            let s = require_string_arg(args, "htmlspecialchars_decode")?;
            let out = s
                .replace("&lt;", "<")
                .replace("&gt;", ">")
                .replace("&quot;", "\"")
                .replace("&#039;", "'")
                .replace("&#39;", "'")
                .replace("&amp;", "&");
            Ok(Some(string_val(&out)))
        }
        "wordwrap" => {
            let s = require_string_arg(args, "wordwrap")?;
            let width = args
                .get(1)
                .map(|a| crate::engine::operators::zval_get_long(a).max(1) as usize)
                .unwrap_or(75);
            let brk = args
                .get(2)
                .map(|a| {
                    crate::engine::operators::zval_get_string(a)
                        .as_str()
                        .to_string()
                })
                .unwrap_or_else(|| "\n".to_string());
            let cut = args
                .get(3)
                .map(crate::engine::operators::zval_get_bool)
                .unwrap_or(false);
            let mut out = String::new();
            for (i, line) in s.split('\n').enumerate() {
                if i > 0 {
                    out.push('\n');
                }
                let mut line_len = 0usize;
                let words: Vec<&str> = line.split(' ').collect();
                for (w_i, word) in words.iter().enumerate() {
                    if w_i > 0 {
                        if line_len + 1 + word.chars().count() > width {
                            out.push_str(&brk);
                            line_len = 0;
                        } else {
                            out.push(' ');
                            line_len += 1;
                        }
                    }
                    if cut && word.chars().count() > width {
                        let mut count = 0;
                        for c in word.chars() {
                            if count == width {
                                out.push_str(&brk);
                                count = 0;
                            }
                            out.push(c);
                            count += 1;
                            line_len = count;
                        }
                    } else {
                        out.push_str(word);
                        line_len += word.chars().count();
                    }
                }
            }
            Ok(Some(string_val(&out)))
        }
        "number_format" => {
            let num = args
                .first()
                .map(crate::engine::operators::zval_get_double)
                .unwrap_or(0.0);
            let decimals = args
                .get(1)
                .map(crate::engine::operators::zval_get_long)
                .unwrap_or(0)
                .max(0) as usize;
            let dec_sep = args
                .get(2)
                .map(|a| {
                    crate::engine::operators::zval_get_string(a)
                        .as_str()
                        .to_string()
                })
                .unwrap_or_else(|| ".".to_string());
            let thou_sep = args
                .get(3)
                .map(|a| {
                    crate::engine::operators::zval_get_string(a)
                        .as_str()
                        .to_string()
                })
                .unwrap_or_else(|| ",".to_string());
            let factor = 10f64.powi(decimals as i32);
            let rounded = (num * factor).round() / factor;
            let neg = rounded < 0.0;
            let abs = rounded.abs();
            let scaled = (abs * factor).round() as u64;
            let int_part = scaled / factor as u64;
            let frac_part = scaled % factor as u64;
            let int_str = int_part.to_string();
            let grouped = {
                let bytes = int_str.as_bytes();
                let mut out = String::new();
                for (i, b) in bytes.iter().enumerate() {
                    if i > 0 && (bytes.len() - i).is_multiple_of(3) {
                        out.push_str(&thou_sep);
                    }
                    out.push(*b as char);
                }
                out
            };
            let mut result = grouped;
            if decimals > 0 {
                result.push_str(&dec_sep);
                let frac_str = format!("{:0width$}", frac_part, width = decimals);
                result.push_str(&frac_str);
            }
            if neg {
                result.insert(0, '-');
            }
            Ok(Some(string_val(&result)))
        }
        "money_format" => {
            // money_format() is locale-dependent and deprecated as of PHP 8.4.
            // Best-effort: format the number with 2 decimals. Not locale-aware.
            let num = args
                .get(1)
                .map(crate::engine::operators::zval_get_double)
                .unwrap_or_else(|| {
                    args.first()
                        .map(crate::engine::operators::zval_get_double)
                        .unwrap_or(0.0)
                });
            Ok(Some(string_val(&format!("{:.2}", num))))
        }
        "vsprintf" => {
            if args.len() < 2 {
                return Err("vsprintf() expects 2 arguments".into());
            }
            let mut collected: Vec<Val> = Vec::new();
            if let PhpValue::Array(arr) = &args[1].value {
                for b in &arr.ar_data {
                    collected.push(clone_val(&b.val));
                }
            }
            Ok(Some(string_val(&php_sprintf(
                &crate::engine::operators::zval_get_string(&args[0]),
                &collected,
            ))))
        }

        "similar_text" => {
            if args.len() < 2 {
                return Err("similar_text() expects at least 2 arguments".into());
            }
            let a = crate::engine::operators::zval_get_string(&args[0]);
            let b = crate::engine::operators::zval_get_string(&args[1]);
            let sim = similar_text(a.as_str(), b.as_str());
            Ok(Some(Val::new(PhpValue::Long(sim as i64), PhpType::Long)))
        }
        "levenshtein" => {
            if args.len() < 2 {
                return Err("levenshtein() expects 2 arguments".into());
            }
            let a = crate::engine::operators::zval_get_string(&args[0]);
            let b = crate::engine::operators::zval_get_string(&args[1]);
            let dist = levenshtein(a.as_str(), b.as_str());
            Ok(Some(Val::new(PhpValue::Long(dist as i64), PhpType::Long)))
        }
        "soundex" => {
            let s = require_string_arg(args, "soundex")?;
            Ok(Some(string_val(&soundex(&s))))
        }
        "metaphone" => {
            // Simplified metaphone: uppercase, collapse duplicate consonants,
            // drop silent leading patterns. Not a full Lawrence-Philips metaphone.
            let s = require_string_arg(args, "metaphone")?;
            Ok(Some(string_val(&simplified_metaphone(&s))))
        }

        "ctype_alnum" => Ok(Some(bool_val(
            require_string_arg(args, "ctype_alnum")?
                .chars()
                .all(|c| c.is_ascii_alphanumeric()),
        ))),
        "ctype_alpha" => Ok(Some(bool_val(
            require_string_arg(args, "ctype_alpha")?
                .chars()
                .all(|c| c.is_ascii_alphabetic()),
        ))),
        "ctype_digit" => Ok(Some(bool_val(
            require_string_arg(args, "ctype_digit")?
                .chars()
                .all(|c| c.is_ascii_digit()),
        ))),
        "ctype_lower" => Ok(Some(bool_val(
            require_string_arg(args, "ctype_lower")?
                .chars()
                .all(|c| c.is_ascii_lowercase()),
        ))),
        "ctype_upper" => Ok(Some(bool_val(
            require_string_arg(args, "ctype_upper")?
                .chars()
                .all(|c| c.is_ascii_uppercase()),
        ))),
        "ctype_space" => Ok(Some(bool_val(
            require_string_arg(args, "ctype_space")?
                .chars()
                .all(|c| c.is_ascii_whitespace()),
        ))),
        "ctype_punct" => Ok(Some(bool_val(
            require_string_arg(args, "ctype_punct")?
                .chars()
                .all(|c| c.is_ascii_punctuation()),
        ))),
        "ctype_print" => Ok(Some(bool_val(
            require_string_arg(args, "ctype_print")?
                .chars()
                .all(|c| c.is_ascii_graphic() || c == ' '),
        ))),
        "ctype_graph" => Ok(Some(bool_val(
            require_string_arg(args, "ctype_graph")?
                .chars()
                .all(|c| c.is_ascii_graphic()),
        ))),
        "ctype_cntrl" => Ok(Some(bool_val(
            require_string_arg(args, "ctype_cntrl")?
                .chars()
                .all(|c| c.is_ascii_control()),
        ))),
        "ctype_xdigit" => Ok(Some(bool_val(
            require_string_arg(args, "ctype_xdigit")?
                .chars()
                .all(|c| c.is_ascii_hexdigit()),
        ))),

        "str_word_count" => {
            let s = require_string_arg(args, "str_word_count")?;
            let format = if args.len() > 1 {
                crate::engine::operators::zval_get_long(&args[1]) as i32
            } else {
                0
            };
            let words: Vec<&str> = s.split_whitespace().collect();
            if format == 0 {
                Ok(Some(Val::new(
                    PhpValue::Long(words.len() as i64),
                    PhpType::Long,
                )))
            } else if format == 1 {
                let mut arr = crate::engine::types::PhpArray::new();
                for (i, w) in words.iter().enumerate() {
                    let _ = crate::engine::hash::hash_add_or_update(
                        &mut arr,
                        None,
                        i as u64,
                        string_val(w),
                        0,
                    );
                }
                Ok(Some(Val::new(
                    PhpValue::Array(Box::new(arr)),
                    PhpType::Array,
                )))
            } else {
                Ok(Some(Val::new(
                    PhpValue::Long(words.len() as i64),
                    PhpType::Long,
                )))
            }
        }
        "strcoll" => {
            if args.len() < 2 {
                return Err("strcoll() expects 2 arguments".into());
            }
            let a = crate::engine::operators::zval_get_string(&args[0]);
            let b = crate::engine::operators::zval_get_string(&args[1]);
            Ok(Some(long_val(a.as_str().cmp(b.as_str()) as i64)))
        }
        "quoted_printable_decode" => {
            let s = require_string_arg(args, "quoted_printable_decode")?;
            let mut result = String::new();
            let mut chars = s.chars().peekable();
            while let Some(c) = chars.next() {
                if c == '=' {
                    if let Some(&next) = chars.peek() {
                        if next == '\n' || next == '\r' {
                            chars.next();
                            if next == '\r'
                                && let Some(&'\n') = chars.peek()
                            {
                                chars.next();
                            }
                            continue;
                        }
                        if next.is_ascii_hexdigit() {
                            chars.next();
                            if let Some(&h2) = chars.peek()
                                && h2.is_ascii_hexdigit()
                            {
                                chars.next();
                                let hex = format!("{next}{h2}");
                                if let Ok(b) = u8::from_str_radix(&hex, 16) {
                                    result.push(b as char);
                                    continue;
                                }
                            }
                        }
                    }
                    result.push(c);
                } else {
                    result.push(c);
                }
            }
            Ok(Some(string_val(&result)))
        }


        _ => Ok(None),
    }
}

