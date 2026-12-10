//! Built-in PHP function implementations

use super::execute_data::ExecuteData;
use crate::engine::types::{PhpType, PhpValue, Val};

/// Helper to create a string Val
fn string_val(s: &str) -> Val {
    Val::new(
        PhpValue::String(Box::new(crate::engine::string::string_init(s, false))),
        PhpType::String,
    )
}

/// Helper to create a bool Val
fn bool_val(b: bool) -> Val {
    Val::new(
        PhpValue::Long(if b { 1 } else { 0 }),
        if b { PhpType::True } else { PhpType::False },
    )
}

/// Helper to get string from first arg (with arity check)
fn require_string_arg(args: &[Val], func: &str) -> Result<String, String> {
    if args.is_empty() {
        return Err(format!("{func}() expects 1 argument"));
    }
    Ok(crate::engine::operators::zval_get_string(&args[0])
        .as_str()
        .to_string())
}

/// Helper to create a null Val
fn null_val() -> Val {
    Val::new(PhpValue::Long(0), PhpType::Null)
}

/// Helper to create a long Val
fn long_val(n: i64) -> Val {
    Val::new(PhpValue::Long(n), PhpType::Long)
}

/// Coerce an f64 into a PHP Long when integral, otherwise a Double — matches
/// PHP's numeric result shaping (e.g. `array_sum` of integers stays int).
pub(crate) fn numeric_val(n: f64) -> Val {
    if n.fract() == 0.0 && n.abs() < 9_007_199_254_740_992.0 {
        Val::new(PhpValue::Long(n as i64), PhpType::Long)
    } else {
        Val::new(PhpValue::Double(n), PhpType::Double)
    }
}

/// PHP-style numeric string check: optional leading sign, digits, optional
/// fractional part, optional exponent. Whitespace-only padding is allowed.
fn is_numeric_string(s: &str) -> bool {
    let trimmed = s.trim();
    if trimmed.is_empty() {
        return false;
    }
    trimmed.parse::<f64>().is_ok()
        && trimmed
            .chars()
            .next()
            .map(|c| c.is_ascii_digit() || c == '+' || c == '-' || c == '.')
            .unwrap_or(false)
}

/// Extract the precision (`.N`) from a printf spec like `%.2f` or `%5.2f`.
fn parse_precision(spec: &str) -> Option<usize> {
    let dot_idx = spec.find('.')?;
    let after = &spec[dot_idx + 1..];
    let digits: String = after.chars().take_while(|c| c.is_ascii_digit()).collect();
    digits.parse().ok()
}

/// Minimal printf/sprintf supporting `%s`, `%d`, `%f`, `%%`, consuming args in order.
fn php_sprintf(fmt: &crate::engine::types::PhpString, args: &[Val]) -> String {
    let mut result = String::new();
    let mut arg_iter = args.iter();
    let bytes = fmt.as_str();
    let mut chars = bytes.char_indices().peekable();
    while let Some((_, c)) = chars.next() {
        if c != '%' {
            result.push(c);
            continue;
        }
        // Collect a simple conversion spec: optional flags/width then a verb.
        let mut spec = String::from('%');
        while let Some(&(_, pc)) = chars.peek() {
            if "0123456789.+- #".contains(pc) {
                spec.push(pc);
                chars.next();
            } else {
                break;
            }
        }
        match chars.next().map(|(_, pc)| pc) {
            Some('%') => result.push('%'),
            Some('s') => {
                let s = arg_iter
                    .next()
                    .map(|a| {
                        crate::engine::operators::zval_get_string(a)
                            .as_str()
                            .to_string()
                    })
                    .unwrap_or_default();
                result.push_str(&s);
            }
            Some('d' | 'i') => {
                let v = arg_iter
                    .next()
                    .map(crate::engine::operators::zval_get_long)
                    .unwrap_or(0);
                result.push_str(&format!("{v}"));
            }
            Some('f' | 'F') => {
                let prec = parse_precision(&spec).unwrap_or(6);
                let v = arg_iter
                    .next()
                    .map(crate::engine::operators::zval_get_double)
                    .unwrap_or(0.0);
                result.push_str(&format!("{v:.prec$}"));
            }
            Some('e' | 'E') => {
                let prec = parse_precision(&spec).unwrap_or(6);
                let v = arg_iter
                    .next()
                    .map(crate::engine::operators::zval_get_double)
                    .unwrap_or(0.0);
                result.push_str(&format!("{v:.prec$e}"));
            }
            Some('g' | 'G') => {
                let v = arg_iter
                    .next()
                    .map(crate::engine::operators::zval_get_double)
                    .unwrap_or(0.0);
                result.push_str(&format!("{v}"));
            }
            Some('x') => {
                let v = arg_iter
                    .next()
                    .map(crate::engine::operators::zval_get_long)
                    .unwrap_or(0);
                result.push_str(&format!("{v:x}"));
            }
            Some('X') => {
                let v = arg_iter
                    .next()
                    .map(crate::engine::operators::zval_get_long)
                    .unwrap_or(0);
                result.push_str(&format!("{v:X}"));
            }
            Some(other) => {
                spec.push(other);
                result.push_str(&spec);
            }
            None => result.push_str(&spec),
        }
    }
    result
}

/// Format an integer into a string in an arbitrary base (2..=36).
fn to_base(mut n: u64, base: u32) -> String {
    if n == 0 {
        return "0".to_string();
    }
    const DIGITS: &[u8] = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut out = Vec::new();
    while n > 0 {
        out.push(DIGITS[(n % base as u64) as usize] as char);
        n /= base as u64;
    }
    out.iter().rev().collect()
}

/// PHP `similar_text` common-character count (recursive longest-common-substring).
fn similar_text(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    sim_rec(&a, &b)
}
fn sim_rec(a: &[char], b: &[char]) -> usize {
    let (mut max, mut pos1, mut pos2) = (0usize, 0usize, 0usize);
    for i in 0..a.len() {
        for j in 0..b.len() {
            let mut k = 0;
            while i + k < a.len() && j + k < b.len() && a[i + k] == b[j + k] {
                k += 1;
            }
            if k > max {
                max = k;
                pos1 = i;
                pos2 = j;
            }
        }
    }
    if max == 0 {
        return 0;
    }
    let left = sim_rec(&a[..pos1], &b[..pos2]);
    let right = sim_rec(&a[pos1 + max..], &b[pos2 + max..]);
    max + left + right
}

/// Standard edit distance.
fn levenshtein(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let (n, m) = (a.len(), b.len());
    if n == 0 {
        return m;
    }
    if m == 0 {
        return n;
    }
    let mut prev: Vec<usize> = (0..=m).collect();
    let mut cur = vec![0usize; m + 1];
    for i in 1..=n {
        cur[0] = i;
        for j in 1..=m {
            let cost = if a[i - 1] == b[j - 1] { 0 } else { 1 };
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[m]
}

/// Standard 4-letter soundex code.
fn soundex(s: &str) -> String {
    let chars: Vec<char> = s.chars().filter(|c| c.is_ascii_alphabetic()).collect();
    if chars.is_empty() {
        return String::new();
    }
    let code = |c: char| -> Option<char> {
        match c.to_ascii_uppercase() {
            'B' | 'F' | 'P' | 'V' => Some('1'),
            'C' | 'G' | 'J' | 'K' | 'Q' | 'S' | 'X' | 'Z' => Some('2'),
            'D' | 'T' => Some('3'),
            'L' => Some('4'),
            'M' | 'N' => Some('5'),
            'R' => Some('6'),
            _ => None, // A E I O U H W Y
        }
    };
    let mut out = String::new();
    out.push(chars[0].to_ascii_uppercase());
    let mut prev = code(chars[0]);
    for &c in chars.iter().skip(1) {
        if out.len() == 4 {
            break;
        }
        if let Some(d) = code(c) {
            if Some(d) != prev {
                out.push(d);
            }
            prev = Some(d);
        } else if matches!(c.to_ascii_uppercase(), 'H' | 'W') {
            // keep previous code (don't reset)
        } else {
            prev = None;
        }
    }
    while out.len() < 4 {
        out.push('0');
    }
    out
}

/// Simplified metaphone approximation (not full Lawrence-Philips). Uppercases,
/// drops duplicate adjacent consonants, removes most vowels except the first.
fn simplified_metaphone(s: &str) -> String {
    let up: Vec<char> = s
        .chars()
        .filter(|c| c.is_ascii_alphabetic())
        .map(|c| c.to_ascii_uppercase())
        .collect();
    let vowels = |c: char| matches!(c, 'A' | 'E' | 'I' | 'O' | 'U');
    let mut out = String::new();
    let mut last = '\0';
    for (i, &c) in up.iter().enumerate() {
        if c == last {
            continue;
        }
        if vowels(c) && i != 0 {
            continue;
        }
        if c == 'H' || c == 'W' {
            continue;
        }
        out.push(c);
        last = c;
    }
    if out.is_empty() {
        out = up.iter().collect();
    }
    out
}

/// Helper to check a type predicate on first arg
fn type_check(args: &[Val], predicate: impl FnOnce(PhpType) -> bool) -> Val {
    bool_val(!args.is_empty() && predicate(args[0].get_type()))
}

/// Resolve path for file operations: relative paths are resolved against current script directory
fn resolve_path_for_runtime(path: &str, execute_data: &ExecuteData) -> String {
    if path.starts_with('/') || (path.len() >= 2 && path.get(1..2) == Some(":")) {
        path.to_string()
    } else if let Some(ref dir) = execute_data.current_script_dir {
        let mut p = std::path::PathBuf::from(dir);
        p.push(path);
        p.to_string_lossy().into_owned()
    } else {
        path.to_string()
    }
}

/// Check if a function name corresponds to a built-in
/// Every function name the engine implements natively.
///
/// A single source of truth: `execute_builtin_function` dispatches on the
/// same names. Kept as a sorted static slice so the lookup is a binary
/// search instead of a 280-arm string match on every call.
#[allow(dead_code)]
pub(crate) const BUILTIN_FUNCTION_NAMES: &[&str] = &[
    "abs",
    "acos",
    "addslashes",
    "apply_filters",
    "array_all",
    "array_any",
    "array_any_key",
    "array_chunk",
    "array_column",
    "array_combine",
    "array_count",
    "array_count_values",
    "array_diff",
    "array_fill",
    "array_filter",
    "array_find",
    "array_find_key",
    "array_flip",
    "array_intersect",
    "array_is_list",
    "array_key_exists",
    "array_key_first",
    "array_key_last",
    "array_keys",
    "array_map",
    "array_merge",
    "array_merge_recursive",
    "array_pad",
    "array_pop",
    "array_product",
    "array_push",
    "array_reduce",
    "array_replace",
    "array_replace_recursive",
    "array_reverse",
    "array_search",
    "array_shift",
    "array_slice",
    "array_sum",
    "array_unique",
    "array_values",
    "array_walk",
    "array_walk_recursive",
    "asin",
    "atan",
    "atan2",
    "base64_decode",
    "base64_encode",
    "base_convert",
    "basename",
    "bin2hex",
    "bindec",
    "boolval",
    "call_user_func",
    "call_user_func_array",
    "ceil",
    "chunk_split",
    "class_exists",
    "constant",
    "cos",
    "count",
    "crc32",
    "ctype_alnum",
    "ctype_alpha",
    "ctype_cntrl",
    "ctype_digit",
    "ctype_graph",
    "ctype_lower",
    "ctype_print",
    "ctype_punct",
    "ctype_space",
    "ctype_upper",
    "ctype_xdigit",
    "curl_close",
    "curl_errno",
    "curl_error",
    "curl_exec",
    "curl_getinfo",
    "curl_init",
    "curl_reset",
    "curl_setopt",
    "curl_setopt_array",
    "curl_strerror",
    "curl_version",
    "date",
    "decbin",
    "dechex",
    "decoct",
    "define",
    "defined",
    "deg2rad",
    "die",
    "dirname",
    "do_action",
    "doubleval",
    "echo",
    "empty",
    "error_reporting",
    "esc_attr",
    "esc_url",
    "exit",
    "exp",
    "explode",
    "fgetcsv",
    "file_exists",
    "file_get_contents",
    "file_put_contents",
    "filter_has_var",
    "filter_id",
    "filter_input",
    "filter_list",
    "filter_var",
    "floatval",
    "floor",
    "fmod",
    "fputcsv",
    "function_exists",
    "get_class",
    "get_headers",
    "get_include_path",
    "get_parent_class",
    "gettype",
    "gzcompress",
    "gzdecode",
    "gzdeflate",
    "gzencode",
    "gzinflate",
    "gzuncompress",
    "hash",
    "hash_hmac",
    "hex2bin",
    "hexdec",
    "html_entity_decode",
    "htmlentities",
    "htmlspecialchars",
    "htmlspecialchars_decode",
    "http_build_query",
    "hypot",
    "implode",
    "in_array",
    "ini_get",
    "ini_set",
    "intdiv",
    "interface_exists",
    "intval",
    "is_array",
    "is_bool",
    "is_callable",
    "is_double",
    "is_finite",
    "is_float",
    "is_infinite",
    "is_int",
    "is_integer",
    "is_long",
    "is_nan",
    "is_null",
    "is_numeric",
    "is_object",
    "is_string",
    "isset",
    "join",
    "json_decode",
    "json_encode",
    "lcfirst",
    "levenshtein",
    "log",
    "log10",
    "max",
    "mb_convert_encoding",
    "mb_strimwidth",
    "mb_strlen",
    "mb_strpos",
    "mb_strrpos",
    "mb_strtolower",
    "mb_strtoupper",
    "mb_strwidth",
    "mb_substr",
    "mb_substr_count",
    "md5",
    "metaphone",
    "method_exists",
    "microtime",
    "min",
    "mktime",
    "money_format",
    "nl2br",
    "number_format",
    "ob_clean",
    "ob_end_clean",
    "ob_end_flush",
    "ob_flush",
    "ob_get_clean",
    "ob_get_contents",
    "ob_get_flush",
    "ob_get_level",
    "ob_implicit_flush",
    "ob_start",
    "octdec",
    "openssl_cipher_iv_length",
    "openssl_decrypt",
    "openssl_digest",
    "openssl_encrypt",
    "openssl_error_string",
    "openssl_get_cipher_methods",
    "openssl_get_md_methods",
    "openssl_random_pseudo_bytes",
    "parse_str",
    "parse_url",
    "password_hash",
    "password_verify",
    "phpinfo",
    "phpversion",
    "pi",
    "pow",
    "preg_match",
    "preg_match_all",
    "preg_replace",
    "preg_split",
    "print",
    "print_r",
    "property_exists",
    "quoted_printable_decode",
    "quotemeta",
    "rad2deg",
    "rand",
    "random_bytes",
    "random_int",
    "range",
    "rawurldecode",
    "rawurlencode",
    "register_shutdown_function",
    "restore_error_handler",
    "restore_exception_handler",
    "round",
    "serialize",
    "session_destroy",
    "session_id",
    "session_name",
    "session_start",
    "set_error_handler",
    "set_exception_handler",
    "set_include_path",
    "sha1",
    "shortcode_atts",
    "similar_text",
    "simplexml_import_dom",
    "simplexml_load_file",
    "simplexml_load_string",
    "sin",
    "sizeof",
    "soundex",
    "spl_autoload_functions",
    "spl_autoload_register",
    "spl_autoload_unregister",
    "sprintf",
    "sqrt",
    "str_contains",
    "str_ends_with",
    "str_getcsv",
    "str_ireplace",
    "str_pad",
    "str_repeat",
    "str_replace",
    "str_shuffle",
    "str_split",
    "str_starts_with",
    "str_word_count",
    "strcoll",
    "strip_tags",
    "stripslashes",
    "strlen",
    "strpbrk",
    "strpos",
    "strrev",
    "strtolower",
    "strtotime",
    "strtoupper",
    "strtr",
    "strval",
    "substr",
    "substr_compare",
    "substr_count",
    "substr_replace",
    "tan",
    "time",
    "trait_exists",
    "trigger_error",
    "trim",
    "ucfirst",
    "ucwords",
    "unserialize",
    "unset",
    "urldecode",
    "urlencode",
    "user_error",
    "utf8_decode",
    "utf8_encode",
    "var_dump",
    "vsprintf",
    "wordwrap",
];

/// Fast membership test for the built-in function table.
#[inline]
pub(crate) fn is_builtin_function(name: &str) -> bool {
    table::domain_of(name).is_some()
}

pub(crate) mod table;

/// Dispatch a call to a built-in function.
///
/// Routes through [`table::domain_of`] so the cost is a binary search over
/// the function table rather than a linear walk of every domain.
pub(crate) fn execute_builtin_function(
    name: &str,
    args: &[Val],
    vm: &mut ExecuteData,
) -> Result<Option<Val>, String> {
    match table::domain_of(name) {
        Some(table::Domain::Strings) => strings::dispatch(name, args, vm),
        Some(table::Domain::Arrays) => arrays::dispatch(name, args, vm),
        Some(table::Domain::Variables) => variables::dispatch(name, args, vm),
        Some(table::Domain::Io) => io::dispatch(name, args, vm),
        Some(table::Domain::Math) => math::dispatch(name, args, vm),
        Some(table::Domain::Crypto) => crypto::dispatch(name, args, vm),
        Some(table::Domain::Integrations) => integrations::dispatch(name, args, vm),
        Some(table::Domain::Wordpress) => wordpress::dispatch(name, args, vm),
        // Not a built-in: the caller falls back to user-defined lookup.
        None => Ok(None),
    }
}

mod arrays;
mod crypto;
mod integrations;
mod io;
mod math;
mod strings;
mod variables;
mod wordpress;


/// Convert an XmlNode to a SimpleXMLElement PHP object.
/// Properties: child element names → nested SimpleXMLElement objects.
/// Attributes stored as properties prefixed with "@".
/// Text content stored as "__text" property.
/// Element name stored as "__name" property.
pub(crate) fn xml_node_to_object(node: &crate::php::xml::XmlNode, class_name: &str) -> Val {
    let mut obj = crate::engine::types::PhpObject::new(class_name);
    obj.properties
        .insert("__name".to_string(), string_val(&node.name));
    if !node.text.is_empty() {
        obj.properties
            .insert("__text".to_string(), string_val(&node.text));
    }
    for (k, v) in &node.attributes {
        let key = format!("@{k}");
        obj.properties.insert(key, string_val(v));
    }
    let mut child_map: std::collections::HashMap<String, Vec<&crate::php::xml::XmlNode>> =
        std::collections::HashMap::new();
    for child in &node.children {
        child_map.entry(child.name.clone()).or_default().push(child);
    }
    for (name, children) in child_map {
        if children.len() == 1 {
            obj.properties
                .insert(name, xml_node_to_object(children[0], class_name));
        } else {
            let mut arr = crate::engine::types::PhpArray::new();
            for (i, child) in children.iter().enumerate() {
                let _ = crate::engine::hash::hash_add_or_update(
                    &mut arr,
                    None,
                    i as u64,
                    xml_node_to_object(child, class_name),
                    0,
                );
            }
            obj.properties.insert(
                name,
                Val::new(PhpValue::Array(Box::new(arr)), PhpType::Array),
            );
        }
    }
    Val::new(PhpValue::Object(Box::new(obj)), PhpType::Object)
}

/// filter_var implementation — supports FILTER_VALIDATE_INT, FILTER_VALIDATE_FLOAT,
/// FILTER_VALIDATE_BOOL, FILTER_VALIDATE_REGEXP, FILTER_VALIDATE_URL,
/// FILTER_VALIDATE_EMAIL, FILTER_VALIDATE_IP, FILTER_SANITIZE_STRING, etc.
pub(crate) fn filter_var(value: &str, filter: i32) -> Option<Val> {
    const FILTER_VALIDATE_INT: i32 = 257;
    const FILTER_VALIDATE_FLOAT: i32 = 259;
    const FILTER_VALIDATE_BOOL: i32 = 258;
    const FILTER_VALIDATE_REGEXP: i32 = 272;
    const FILTER_VALIDATE_URL: i32 = 273;
    const FILTER_VALIDATE_EMAIL: i32 = 274;
    const FILTER_VALIDATE_IP: i32 = 275;
    const FILTER_SANITIZE_STRING: i32 = 513;
    const FILTER_SANITIZE_ENCODED: i32 = 514;
    const FILTER_SANITIZE_SPECIAL_CHARS: i32 = 515;
    const FILTER_UNSAFE_RAW: i32 = 516;
    const FILTER_SANITIZE_EMAIL: i32 = 517;
    const FILTER_SANITIZE_URL: i32 = 518;
    const FILTER_SANITIZE_NUMBER_INT: i32 = 519;
    const FILTER_SANITIZE_NUMBER_FLOAT: i32 = 520;
    const FILTER_SANITIZE_ADD_SLASHES: i32 = 523;

    match filter {
        FILTER_VALIDATE_INT => match value.trim().parse::<i64>() {
            Ok(n) => Some(Val::new(PhpValue::Long(n), PhpType::Long)),
            Err(_) => Some(Val::new(PhpValue::Long(0), PhpType::False)),
        },
        FILTER_VALIDATE_FLOAT => match value.trim().parse::<f64>() {
            Ok(n) => Some(Val::new(PhpValue::Double(n), PhpType::Double)),
            Err(_) => Some(Val::new(PhpValue::Long(0), PhpType::False)),
        },
        FILTER_VALIDATE_BOOL => {
            let v = matches!(
                value.to_ascii_lowercase().as_str(),
                "1" | "true" | "on" | "yes"
            );
            Some(Val::new(
                PhpValue::Long(if v { 1 } else { 0 }),
                if v { PhpType::True } else { PhpType::False },
            ))
        }
        FILTER_VALIDATE_REGEXP => {
            if value.is_empty() {
                Some(Val::new(PhpValue::Long(0), PhpType::False))
            } else {
                Some(string_val(value))
            }
        }
        FILTER_VALIDATE_URL => {
            if url::Url::parse(value).is_ok() {
                Some(string_val(value))
            } else {
                Some(Val::new(PhpValue::Long(0), PhpType::False))
            }
        }
        FILTER_VALIDATE_EMAIL => {
            if is_valid_email(value) {
                Some(string_val(value))
            } else {
                Some(Val::new(PhpValue::Long(0), PhpType::False))
            }
        }
        FILTER_VALIDATE_IP => {
            if value.parse::<std::net::IpAddr>().is_ok() {
                Some(string_val(value))
            } else {
                Some(Val::new(PhpValue::Long(0), PhpType::False))
            }
        }
        FILTER_SANITIZE_STRING | FILTER_SANITIZE_SPECIAL_CHARS => {
            Some(string_val(&sanitize_string(value)))
        }
        FILTER_SANITIZE_ENCODED => Some(string_val(
            &value
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() || "-_.~".contains(c) {
                        c
                    } else {
                        '%'
                    }
                })
                .collect::<String>(),
        )),
        FILTER_SANITIZE_EMAIL => Some(string_val(
            &value
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || "@.-_".contains(*c))
                .collect::<String>(),
        )),
        FILTER_SANITIZE_URL => Some(string_val(
            &value
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || ":/?.&=%-_#".contains(*c))
                .collect::<String>(),
        )),
        FILTER_SANITIZE_NUMBER_INT => Some(string_val(
            &value
                .chars()
                .filter(|c| c.is_ascii_digit() || *c == '-' || *c == '+')
                .collect::<String>(),
        )),
        FILTER_SANITIZE_NUMBER_FLOAT => Some(string_val(
            &value
                .chars()
                .filter(|c| c.is_ascii_digit() || *c == '-' || *c == '+' || *c == '.')
                .collect::<String>(),
        )),
        FILTER_SANITIZE_ADD_SLASHES => {
            Some(string_val(&value.replace('\'', "\\'").replace('"', "\\\"")))
        }
        FILTER_UNSAFE_RAW => Some(string_val(value)),
        _ => Some(string_val(value)),
    }
}

pub(crate) fn is_valid_email(email: &str) -> bool {
    let at = email.find('@');
    let dot = email.rfind('.');
    match (at, dot) {
        (Some(a), Some(d)) => a > 0 && d > a && d < email.len() - 1,
        _ => false,
    }
}

pub(crate) fn sanitize_string(s: &str) -> String {
    let lt = format!("{}lt;", '&');
    let gt = format!("{}gt;", '&');
    let quot = format!("{}quot;", '&');
    let amp = format!("{}amp;", '&');
    let mut result = String::new();
    for c in s.chars() {
        match c {
            '<' => result.push_str(&lt),
            '>' => result.push_str(&gt),
            '"' => result.push_str(&quot),
            '\'' => result.push_str("&#039;"),
            '&' => result.push_str(&amp),
            _ => result.push(c),
        }
    }
    result
}

#[cfg(test)]
mod builtin_name_list_tests {
    use super::{BUILTIN_FUNCTION_NAMES, is_builtin_function};

    /// The lookup is a binary search — the table must stay sorted.
    #[test]
    fn builtin_name_table_is_sorted() {
        let mut sorted = BUILTIN_FUNCTION_NAMES.to_vec();
        sorted.sort_unstable();
        assert_eq!(
            sorted, BUILTIN_FUNCTION_NAMES,
            "BUILTIN_FUNCTION_NAMES must be sorted for binary_search to work"
        );
        assert!(
            BUILTIN_FUNCTION_NAMES.windows(2).all(|w| w[0] != w[1]),
            "BUILTIN_FUNCTION_NAMES contains duplicates"
        );
    }

    /// Guard against the name table drifting away from the dispatch arms.
    ///
    /// `execute_builtin_function` handles several names through a single
    /// arm (`"is_float" | "is_double" => …`). A name list built by scanning
    /// only single-name arms silently drops those, and the builtin then
    /// looks undefined. These are the names that were lost that way.
    #[test]
    fn builtin_name_table_covers_multi_name_arms() {
        for name in [
            "is_double",
            "is_integer",
            "is_long",
            "is_numeric",
            "preg_match",
            "preg_match_all",
            "preg_replace",
            "preg_split",
            "ini_get",
            "ini_set",
            "error_reporting",
            "trigger_error",
            "user_error",
            "esc_attr",
            "esc_url",
            "get_include_path",
            "set_include_path",
            "restore_error_handler",
            "restore_exception_handler",
            "vsprintf",
            "str_pad",
            "str_shuffle",
        ] {
            assert!(
                is_builtin_function(name),
                "builtin `{name}` is missing from BUILTIN_FUNCTION_NAMES"
            );
        }
    }

    #[test]
    fn unknown_names_are_not_builtins() {
        for name in ["definitely_not_a_php_function", "no_such_builtin_xyz"] {
            assert!(!is_builtin_function(name));
        }
    }
}

#[cfg(test)]
mod builtin_table_tests {
    use super::table::BUILTIN_FUNCTIONS;
    use super::{execute_builtin_function, is_builtin_function};
    use crate::engine::vm::ExecuteData;

    /// The router is a binary search — the table must stay sorted.
    #[test]
    fn builtin_table_is_sorted() {
        let mut sorted: Vec<&str> = BUILTIN_FUNCTIONS.iter().map(|(n, _)| *n).collect();
        sorted.sort_unstable();
        assert!(sorted.windows(2).all(|w| w[0] < w[1]),
            "BUILTIN_FUNCTIONS must be strictly sorted by name");
    }

    /// Every registered name must actually dispatch. A name in the table but
    /// missing from its domain's `match` silently reports "undefined
    /// function", which is exactly the drift this table exists to prevent.
    #[test]
    fn every_registered_builtin_dispatches() {
        for (name, _) in BUILTIN_FUNCTIONS {
            let mut vm = ExecuteData::new();
            let result = execute_builtin_function(name, &[], &mut vm);
            match result {
                Err(msg) => assert!(
                    !msg.to_lowercase().contains("undefined"),
                    "`{name}` is registered but its domain reports it undefined: {msg}"
                ),
                Ok(_) => {}
            }
        }
    }

    /// Membership and routing agree: a name the table lists is a builtin, a
    /// name it does not list is not.
    #[test]
    fn membership_matches_routing() {
        for (name, _) in BUILTIN_FUNCTIONS {
            assert!(is_builtin_function(name), "`{name}` should be a builtin");
        }
        for name in ["not_a_php_function", "definitely_missing_builtin"] {
            assert!(!is_builtin_function(name), "`{name}` should not be a builtin");
        }
    }
}
