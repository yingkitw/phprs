//! Call-argument binding.
//!
//! Shared by the `DoFCall` / `DoMethodCall` / `DoStaticCall` handlers and the
//! built-in class method handlers: one place that knows how PHP call
//! arguments are matched to a callee's parameters.

use crate::engine::types::{PhpType, PhpValue, Val};
use crate::engine::vm::execute_data::{clone_val, is_var_ref, ExecuteData};

/// A boolean `Val` (`true` / `false`), for built-in predicates.
pub(crate) fn make_bool(val: bool) -> Val {
    Val::new(
        PhpValue::Long(if val { 1 } else { 0 }),
        if val { PhpType::True } else { PhpType::False },
    )
}

// PHP call binding intrinsically needs all eight inputs (positional args,
// parallel named/by-ref arrays, variadic, param defaults). A CallArgs bundle
// was considered and rejected: 23 call sites each construct these from
// different local shapes, so the bundle would add conversion noise without
// removing the arity.
#[allow(clippy::too_many_arguments)]
pub(crate) fn bind_call_args<S: AsRef<str>>(
    execute_data: &mut ExecuteData,
    param_names: &[S],
    args: &[Val],
    arg_names: &[Option<String>],
    variadic_param: Option<&str>,
    ref_params: &[bool],
    arg_by_ref: &[bool],
    param_defaults: &[Option<Val>],
) {
    let regular_count = if variadic_param.is_some() {
        param_names.len().saturating_sub(1)
    } else {
        param_names.len()
    };

    let mut bound = vec![false; regular_count];

    let bind_one =
        |execute_data: &mut ExecuteData, pos: usize, clean: &str, arg: &Val, arg_idx: usize| {
            if ref_params.get(pos).copied().unwrap_or(false)
                && arg_by_ref.get(arg_idx).copied().unwrap_or(false)
                && is_var_ref(arg)
                && let PhpValue::String(ref s) = arg.value
            {
                let caller = s.as_str();
                let caller_clean = caller.strip_prefix('$').unwrap_or(caller);
                execute_data
                    .ref_param_bindings
                    .insert(clean.to_string(), caller_clean.to_string());
                return;
            }
            execute_data.set_var(clean, clone_val(arg));
        };

    // First pass: bind named arguments
    for (i, name_opt) in arg_names.iter().enumerate() {
        if let Some(name) = name_opt
            && let Some(pos) = param_names[..regular_count]
                .iter()
                .position(|p| p.as_ref().strip_prefix('$').unwrap_or(p.as_ref()) == name.as_str())
            && let Some(arg) = args.get(i)
        {
            let p = param_names[pos].as_ref();
            let clean = p.strip_prefix('$').unwrap_or(p);
            bind_one(execute_data, pos, clean, arg, i);
            bound[pos] = true;
        }
    }

    // Second pass: bind positional arguments to remaining params
    let mut param_idx = 0;
    for (i, name_opt) in arg_names.iter().enumerate() {
        if name_opt.is_none() {
            while param_idx < regular_count && bound[param_idx] {
                param_idx += 1;
            }
            if param_idx < regular_count
                && let Some(arg) = args.get(i)
            {
                let p = param_names[param_idx].as_ref();
                let clean = p.strip_prefix('$').unwrap_or(p);
                bind_one(execute_data, param_idx, clean, arg, i);
                bound[param_idx] = true;
                param_idx += 1;
            }
        }
    }

    // Pack extra arguments into variadic array
    if let Some(var_name) = variadic_param {
        let mut arr = crate::engine::types::PhpArray::new();
        let mut idx: u64 = 0;
        for (i, arg) in args.iter().enumerate() {
            let is_extra = if let Some(ref name) = arg_names[i] {
                // Named arg is extra if not matched to a regular param
                param_names[..regular_count]
                    .iter()
                    .position(|p| p.as_ref().strip_prefix('$').unwrap_or(p.as_ref()) == name.as_str())
                    .is_none()
            } else {
                // Positional arg is extra if beyond regular_count
                let pos = arg_names[..i].iter().filter(|n| n.is_none()).count();
                pos >= regular_count
            };
            if is_extra {
                let _ =
                    crate::engine::hash::hash_add_or_update(&mut arr, None, idx, clone_val(arg), 0);
                idx += 1;
            }
        }
        let arr_val = Val::new(PhpValue::Array(Box::new(arr)), PhpType::Array);
        let clean = var_name.strip_prefix('$').unwrap_or(var_name);
        execute_data.set_var(clean, arr_val);
    }

    // Final pass: fill unbound parameters from their declared defaults. A
    // parameter with neither a bound argument nor a default is left unset —
    // reading it yields the usual empty value (PHP would fatal here; that
    // strictness is a separate gap).
    for (pos, name) in param_names.iter().enumerate().take(regular_count) {
        if bound[pos] {
            continue;
        }
        if let Some(Some(default)) = param_defaults.get(pos) {
            let name = name.as_ref();
            let clean = name.strip_prefix('$').unwrap_or(name);
            execute_data.set_var(clean, clone_val(default));
        }
    }
}

/// Bind closure captures after positional/named argument binding.
/// PHP semantics: captures bind by value at creation time; they were recorded
/// in the registry by `BindCapture` ops and always win over positional binding
/// (capture vars trail the real parameters in `op_array.vars`).
pub(crate) fn apply_closure_captures(
    execute_data: &mut ExecuteData,
    closure_name: &str,
    captures: &[String],
) {
    if captures.is_empty() {
        return;
    }
    let Some(recorded) = execute_data.closure_captures.get(closure_name) else {
        return;
    };
    let pairs: Vec<(String, Val)> = captures
        .iter()
        .filter_map(|cap| {
            let clean = cap.strip_prefix('$').unwrap_or(cap);
            recorded.get(clean).map(|v| (clean.to_string(), clone_val(v)))
        })
        .collect();
    for (name, val) in pairs {
        execute_data.set_var(&name, val);
    }
}
