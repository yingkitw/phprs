//! `objects` opcode handlers.!//! Opcode handlers for one family of the VM's instruction set.
//!
//! Part of `super::dispatch_handlers` — the dispatch table in
//! `crate::engine::vm::execute` calls these through that module, so each
//! family only needs to export its `execute_*` functions.
#![allow(unused_imports)]

use crate::engine::hash::{
    hash_add_or_update, hash_del, hash_del_index, hash_find, hash_find_str, hash_index_find,
};
use crate::engine::operators::{zval_get_bool, zval_get_double, zval_get_long, zval_get_string};
use crate::engine::string::string_init;
use crate::engine::types::{PhpArray, PhpObject, PhpType, PhpValue, Val};
use crate::engine::vm::args::make_bool;
use crate::engine::vm::class_methods;
use crate::engine::vm::execute_data::{
    clone_val, is_temp_ref, is_var_ref, resolve_operand, result_slot, ExecResult, ExecuteData,
};
use crate::engine::vm::opcodes::{Op, OpArray, Opcode};
/// Collect the default property values a class inherits from its ancestors
/// and interfaces.
///
/// The class's own properties are *not* included — the caller seeds those
/// first and only fills in the gaps — so a redeclared property keeps the
/// child's value, as PHP requires.
fn collect_inherited_properties(
    class_table: &std::collections::HashMap<String, crate::engine::types::ClassEntry>,
    class_name: &str,
    out: &mut Vec<(String, crate::engine::types::Val)>,
    visited: &mut Vec<String>,
) {
    if visited.iter().any(|v| v == class_name) {
        return;
    }
    visited.push(class_name.to_string());
    let Some(ce) = class_table.get(class_name) else {
        return;
    };
    if let Some(parent) = &ce.parent_name {
        collect_inherited_properties(class_table, parent, out, visited);
    }
    for iface in &ce.interfaces {
        collect_inherited_properties(class_table, iface, out, visited);
    }
    for (prop_name, prop_val) in &ce.default_properties {
        // Readonly properties start uninitialized (PHP 8.1): the constructor
        // (or another in-scope write) initializes them exactly once.
        if ce
            .property_flags
            .get(prop_name)
            .map(|f| f.is_readonly)
            .unwrap_or(false)
        {
            continue;
        }
        if !out.iter().any(|(n, _)| n == prop_name) {
            out.push((prop_name.clone(), clone_val(prop_val)));
        }
    }
}

pub fn execute_new_obj(op: &Op, execute_data: &mut ExecuteData) -> Result<ExecResult, String> {
    let class_name_val = resolve_operand(&op.op1, execute_data);
    let class_name = crate::engine::operators::zval_get_string(&class_name_val);
    let cn = class_name.as_str();

    // Autoload (PHP semantics): instantiating an unknown class walks the
    // spl_autoload_register chain; each loader is invoked with the class
    // name until one of them defines the class. Built-in classes are known
    // without a class-table entry, so they never trigger autoloading.
    if !execute_data.class_table.contains_key(cn)
        && !class_methods::builtin_class_names().any(|n| n == cn)
        && !crate::engine::vm::exception_dispatch::is_standard_throwable(cn)
        && !execute_data.autoload_functions.is_empty()
    {
        let loaders = execute_data.autoload_functions.clone();
        for loader in loaders {
            let arg = Val::new(
                PhpValue::String(Box::new(string_init(cn, false))),
                PhpType::String,
            );
            let _ = crate::engine::vm::callable::invoke_user_function(execute_data, &loader, &[arg]);
            if execute_data.class_table.contains_key(cn) {
                break;
            }
        }
    }

    // PHP semantics: instantiating a class that no autoloader defined is a
    // catchable Error ("Class not found"), not a silent hollow object.
    // Built-in classes and standard throwables are exempt — they are valid
    // without a class-table entry.
    if !execute_data.class_table.contains_key(cn)
        && !class_methods::builtin_class_names().any(|n| n == cn)
        && !crate::engine::vm::exception_dispatch::is_standard_throwable(cn)
    {
        return Ok(crate::engine::vm::exception_dispatch::raise_error(
            execute_data,
            "Error",
            &format!("Class \"{}\" not found", cn),
        ));
    }

    let mut obj = crate::engine::types::PhpObject::new(cn);
    if let Some(ce) = execute_data.class_table.get(cn) {
        for (prop_name, prop_val) in &ce.default_properties {
            // Readonly properties start uninitialized (PHP 8.1).
            if ce
                .property_flags
                .get(prop_name)
                .map(|f| f.is_readonly)
                .unwrap_or(false)
            {
                continue;
            }
            obj.properties
                .insert(prop_name.clone(), clone_val(prop_val));
        }
        // Inherited properties: a property declared only on a parent (or on an
        // interface's default implementation) is available on the child, so
        // seed it from the hierarchy. The class's own value wins.
        let mut inherited: Vec<(String, crate::engine::types::Val)> = Vec::new();
        let mut visited: Vec<String> = Vec::new();
        collect_inherited_properties(&execute_data.class_table, cn, &mut inherited, &mut visited);
        for (prop_name, prop_val) in inherited {
            obj.properties.entry(prop_name).or_insert(prop_val);
        }
    }
    // Built-in DateTime: initialize with current timestamp (constructor
    // args are applied later in execute_do_method_call for __construct).
    if cn == "DateTime" || cn == "DateTimeImmutable" {
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0);
        obj.properties.insert(
            "timestamp".to_string(),
            Val::new(PhpValue::Long(now), PhpType::Long),
        );
        obj.properties.insert(
            "timezone_offset".to_string(),
            Val::new(PhpValue::Long(0), PhpType::Long),
        );
        obj.properties.insert(
            "timezone_name".to_string(),
            Val::new(
                PhpValue::String(Box::new(crate::engine::string::string_init("UTC", false))),
                PhpType::String,
            ),
        );
    }
    // Built-in DateTimeZone: store the timezone name. Constructor arg applied
    // in execute_do_method_call for __construct.
    if cn == "DateTimeZone" {
        obj.properties.insert(
            "name".to_string(),
            Val::new(
                PhpValue::String(Box::new(crate::engine::string::string_init("UTC", false))),
                PhpType::String,
            ),
        );
    }
    // Built-in ArrayIterator: initialize with an empty array and index 0.
    // The constructor argument (if any) is applied in execute_do_method_call.
    if cn == "ArrayIterator" {
        obj.properties.insert(
            "__storage".to_string(),
            Val::new(PhpValue::Array(Box::default()), PhpType::Array),
        );
        obj.properties.insert(
            "__index".to_string(),
            Val::new(PhpValue::Long(0), PhpType::Long),
        );
    }
    // Built-in Fiber: initialize with state=pending(0), no frame, no return value.
    // The constructor argument (callable) is applied in execute_do_method_call.
    if cn == "Fiber" {
        obj.properties.insert(
            "__state".to_string(),
            Val::new(PhpValue::Long(0), PhpType::Long), // 0=pending, 1=started, 2=suspended, 3=terminated
        );
        obj.properties.insert(
            "__frame_index".to_string(),
            Val::new(PhpValue::Long(-1), PhpType::Long),
        );
        obj.properties.insert(
            "__return_value".to_string(),
            Val::new(PhpValue::Long(0), PhpType::Null),
        );
        obj.properties.insert(
            "__callable".to_string(),
            Val::new(PhpValue::Long(0), PhpType::Null),
        );
    }
    // Built-in SplStack/SplQueue: initialize with an empty array.
    if cn == "SplStack" || cn == "SplQueue" {
        obj.properties.insert(
            "__storage".to_string(),
            Val::new(PhpValue::Array(Box::default()), PhpType::Array),
        );
    }
    // Built-in SplHeap/SplPriorityQueue: initialize with empty storage and index.
    if cn == "SplHeap" || cn == "SplPriorityQueue" || cn == "SplMinHeap" || cn == "SplMaxHeap" {
        obj.properties.insert(
            "__storage".to_string(),
            Val::new(PhpValue::Array(Box::default()), PhpType::Array),
        );
        obj.properties.insert(
            "__index".to_string(),
            Val::new(PhpValue::Long(0), PhpType::Long),
        );
    }
    // Built-in DirectoryIterator: stores path, entries, and index.
    if cn == "DirectoryIterator" {
        obj.properties.insert(
            "__path".to_string(),
            Val::new(PhpValue::Long(0), PhpType::Null),
        );
        obj.properties.insert(
            "__entries".to_string(),
            Val::new(PhpValue::Array(Box::default()), PhpType::Array),
        );
        obj.properties.insert(
            "__index".to_string(),
            Val::new(PhpValue::Long(0), PhpType::Long),
        );
    }
    // Built-in SplFileInfo/SplFileObject: stores path, content, and read position.
    if cn == "SplFileInfo" || cn == "SplFileObject" {
        obj.properties.insert(
            "__path".to_string(),
            Val::new(PhpValue::Long(0), PhpType::Null),
        );
        obj.properties.insert(
            "__content".to_string(),
            Val::new(PhpValue::Long(0), PhpType::Null),
        );
        obj.properties.insert(
            "__pos".to_string(),
            Val::new(PhpValue::Long(0), PhpType::Long),
        );
        obj.properties.insert(
            "__mode".to_string(),
            Val::new(PhpValue::Long(0), PhpType::Null),
        );
    }
    // Built-in SimpleXMLElement: parse XML string in __construct
    if cn == "SimpleXMLElement" {
        obj.properties.insert(
            "__text".to_string(),
            Val::new(PhpValue::Long(0), PhpType::Null),
        );
        obj.properties.insert(
            "__name".to_string(),
            Val::new(
                PhpValue::String(Box::new(string_init("root", false))),
                PhpType::String,
            ),
        );
    }
    // Built-in PDO: stores DSN for later connection in __construct
    if cn == "PDO" {
        obj.properties.insert(
            "__dsn".to_string(),
            Val::new(PhpValue::Long(0), PhpType::Null),
        );
        obj.properties.insert(
            "__connected".to_string(),
            Val::new(PhpValue::Long(0), PhpType::False),
        );
        obj.properties.insert(
            "__driver".to_string(),
            Val::new(PhpValue::Long(0), PhpType::Null),
        );
        obj.properties.insert(
            "__last_insert_id".to_string(),
            Val::new(PhpValue::Long(0), PhpType::Long),
        );
        obj.properties.insert(
            "__error".to_string(),
            Val::new(
                PhpValue::String(Box::new(string_init("", false))),
                PhpType::String,
            ),
        );
    }
    // Built-in PDOStatement
    if cn == "PDOStatement" {
        obj.properties.insert(
            "__sql".to_string(),
            Val::new(PhpValue::Long(0), PhpType::Null),
        );
        obj.properties.insert(
            "__rows".to_string(),
            Val::new(PhpValue::Array(Box::default()), PhpType::Array),
        );
        obj.properties.insert(
            "__pos".to_string(),
            Val::new(PhpValue::Long(0), PhpType::Long),
        );
        obj.properties.insert(
            "__params".to_string(),
            Val::new(PhpValue::Array(Box::default()), PhpType::Array),
        );
        obj.properties.insert(
            "__row_count".to_string(),
            Val::new(PhpValue::Long(0), PhpType::Long),
        );
    }
    // Built-in Throwable constructors (Exception, RuntimeException, …) store
    // their `message`/`code`/`file` from the constructor call's args. Those
    // args are not on `call_args` yet at NewObj time (SendVal runs after
    // NewObj), so the actual write happens in `execute_do_method_call` for
    // `__construct` when the class is a standard throwable.

    let obj_zval = Val::new(PhpValue::Object(Box::new(obj)), PhpType::Object);
    if let Some(slot) = result_slot(op) {
        execute_data.set_temp(slot, clone_val(&obj_zval));
    }
    Ok(ExecResult::Continue)
}

pub fn execute_fetch_obj_prop(
    op: &Op,
    execute_data: &mut ExecuteData,
) -> Result<ExecResult, String> {
    let obj_val = resolve_operand(&op.op1, execute_data);
    let prop_name_val = resolve_operand(&op.op2, execute_data);
    let prop_name = crate::engine::operators::zval_get_string(&prop_name_val);

    let result_val = if let PhpValue::Object(ref obj) = obj_val.value {
        if let Some(v) = obj.properties.get(prop_name.as_str()) {
            clone_val(v)
        } else {
            let class_name = obj.class_name.clone();

            // Magic method: __isset for undefined properties
            let isset_allowed = execute_data
                .class_table
                .get(&class_name)
                .and_then(|ce| ce.methods.get("__isset"))
                .map(|m| {
                    let params = m.params.clone();
                    let ops: Vec<Op> = m
                        .op_array
                        .ops
                        .iter()
                        .map(|op| {
                            Op::new(
                                op.opcode,
                                clone_val(&op.op1),
                                clone_val(&op.op2),
                                clone_val(&op.result),
                                op.extended_value,
                            )
                        })
                        .collect();
                    let file_label = m
                        .op_array
                        .filename
                        .clone()
                        .filter(|f| !f.is_empty())
                        .unwrap_or_else(|| format!("{}::__isset", class_name));
                    (params, ops, file_label)
                });

            if let Some((params, ops, oparray_filename)) = isset_allowed {
                let saved_current_op = execute_data.current_op;
                let saved_op_array = execute_data.op_array.take();
                let saved_script_dir = execute_data.current_script_dir.clone();
                let saved_magic_dir = execute_data.constants.get("__DIR__").map(clone_val);
                let saved_magic_file = execute_data.constants.get("__FILE__").map(clone_val);
                let saved_called_class = execute_data.called_class.clone();
                execute_data.called_class = Some(class_name.clone());
                execute_data.set_var("this", clone_val(&obj_val));

                let name_val = Val::new(
                    PhpValue::String(Box::new(crate::engine::string::string_init(
                        prop_name.as_str(),
                        false,
                    ))),
                    PhpType::String,
                );
                crate::engine::vm::args::bind_call_args(
                    execute_data,
                    &params,
                    &[name_val],
                    &[None],
                    None,
                    &[] as &[bool],
                    &[false],
                    &[] as &[Option<Val>],
                );

                let mut method_op_array = OpArray::with_capacity(ops.len(), oparray_filename);
                method_op_array.ops = ops;
                let saved_try_depth = execute_data.try_stack.len();
                let (_status, isset_result) =
                    crate::engine::vm::execute::execute_ex_returning(execute_data, &std::sync::Arc::new(method_op_array));
                execute_data.op_array = saved_op_array;
                execute_data.current_op = saved_current_op;
                execute_data.current_script_dir = saved_script_dir;
                execute_data.called_class = saved_called_class;
                match saved_magic_dir {
                    Some(v) => {
                        execute_data.constants.insert("__DIR__".to_string(), v);
                    }
                    None => {
                        execute_data.constants.remove("__DIR__");
                    }
                }
                match saved_magic_file {
                    Some(v) => {
                        execute_data.constants.insert("__FILE__".to_string(), v);
                    }
                    None => {
                        execute_data.constants.remove("__FILE__");
                    }
                }
                if let Some(er) = crate::engine::vm::exception_dispatch::propagate_after_call(
                    execute_data,
                    saved_try_depth,
                ) {
                    return Ok(er);
                }

                let is_true = isset_result
                    .map(|v| match v.get_type() {
                        PhpType::True | PhpType::Object | PhpType::Array => true,
                        PhpType::String => {
                            let s = crate::engine::operators::zval_get_string(&v);
                            !s.as_str().is_empty() && s.as_str() != "0"
                        }
                        PhpType::Long => crate::engine::operators::zval_get_long(&v) != 0,
                        PhpType::Double => crate::engine::operators::zval_get_double(&v) != 0.0,
                        _ => false,
                    })
                    .unwrap_or(false);

                if !is_true {
                    if let Some(slot) = result_slot(op) {
                        execute_data.set_temp(slot, Val::new(PhpValue::Long(0), PhpType::Null));
                    }
                    return Ok(ExecResult::Continue);
                }
            }

            let magic_info = execute_data
                .class_table
                .get(&class_name)
                .and_then(|ce| ce.methods.get("__get"))
                .map(|m| {
                    let params = m.params.clone();
                    let ops: Vec<Op> = m
                        .op_array
                        .ops
                        .iter()
                        .map(|op| {
                            Op::new(
                                op.opcode,
                                clone_val(&op.op1),
                                clone_val(&op.op2),
                                clone_val(&op.result),
                                op.extended_value,
                            )
                        })
                        .collect();
                    let file_label = m
                        .op_array
                        .filename
                        .clone()
                        .filter(|f| !f.is_empty())
                        .unwrap_or_else(|| format!("{}::__get", class_name));
                    (params, ops, file_label)
                });
            if let Some((params, ops, oparray_filename)) = magic_info {
                let saved_current_op = execute_data.current_op;
                let saved_op_array = execute_data.op_array.take();
                let saved_script_dir = execute_data.current_script_dir.clone();
                let saved_magic_dir = execute_data.constants.get("__DIR__").map(clone_val);
                let saved_magic_file = execute_data.constants.get("__FILE__").map(clone_val);
                let saved_called_class = execute_data.called_class.clone();
                execute_data.called_class = Some(class_name.clone());
                execute_data.set_var("this", clone_val(&obj_val));

                let name_val = Val::new(
                    PhpValue::String(Box::new(crate::engine::string::string_init(
                        prop_name.as_str(),
                        false,
                    ))),
                    PhpType::String,
                );
                crate::engine::vm::args::bind_call_args(
                    execute_data,
                    &params,
                    &[name_val],
                    &[None],
                    None,
                    &[] as &[bool],
                    &[false],
                    &[] as &[Option<Val>],
                );

                let mut method_op_array = OpArray::with_capacity(ops.len(), oparray_filename);
                method_op_array.ops = ops;
                let saved_try_depth = execute_data.try_stack.len();
                let (_status, return_val) =
                    crate::engine::vm::execute::execute_ex_returning(execute_data, &std::sync::Arc::new(method_op_array));
                execute_data.op_array = saved_op_array;
                execute_data.current_op = saved_current_op;
                execute_data.current_script_dir = saved_script_dir;
                execute_data.called_class = saved_called_class;
                match saved_magic_dir {
                    Some(v) => {
                        execute_data.constants.insert("__DIR__".to_string(), v);
                    }
                    None => {
                        execute_data.constants.remove("__DIR__");
                    }
                }
                match saved_magic_file {
                    Some(v) => {
                        execute_data.constants.insert("__FILE__".to_string(), v);
                    }
                    None => {
                        execute_data.constants.remove("__FILE__");
                    }
                }
                if let Some(er) = crate::engine::vm::exception_dispatch::propagate_after_call(
                    execute_data,
                    saved_try_depth,
                ) {
                    return Ok(er);
                }

                return_val.unwrap_or_else(|| Val::new(PhpValue::Long(0), PhpType::Null))
            } else {
                Val::new(PhpValue::Long(0), PhpType::Null)
            }
        }
    } else {
        Val::new(PhpValue::Long(0), PhpType::Null)
    };

    if let Some(slot) = result_slot(op) {
        execute_data.set_temp(slot, result_val);
    }
    Ok(ExecResult::Continue)
}

pub fn execute_assign_obj_prop(
    op: &Op,
    execute_data: &mut ExecuteData,
) -> Result<ExecResult, String> {
    let var_name_val = &op.op1;
    let prop_name_val = resolve_operand(&op.op2, execute_data);
    let prop_name = crate::engine::operators::zval_get_string(&prop_name_val);
    let value = resolve_operand(&op.result, execute_data);

    // Determine if __set should be invoked
    let (class_name_opt, has_prop) = {
        let obj_val = if is_var_ref(var_name_val) {
            if let PhpValue::String(ref s) = var_name_val.value {
                let vname = s.as_str();
                let name = vname.strip_prefix('$').unwrap_or(vname);
                execute_data.get_var(name)
            } else {
                Val::new(PhpValue::Long(0), PhpType::Null)
            }
        } else if is_temp_ref(var_name_val) {
            if let PhpValue::Long(slot_idx) = var_name_val.value {
                let slot = slot_idx as usize;
                execute_data.get_temp(slot)
            } else {
                Val::new(PhpValue::Long(0), PhpType::Null)
            }
        } else {
            Val::new(PhpValue::Long(0), PhpType::Null)
        };
        if let PhpValue::Object(ref obj) = obj_val.value {
            (
                Some(obj.class_name.clone()),
                obj.properties.contains_key(prop_name.as_str()),
            )
        } else {
            (None, false)
        }
    };

    let use_magic = if let Some(ref class_name) = class_name_opt {
        execute_data
            .class_table
            .get(class_name)
            .map(|ce| ce.methods.contains_key("__set"))
            .unwrap_or(false)
            && !has_prop
    } else {
        false
    };

    if use_magic && let Some(ref class_name) = class_name_opt {
        let magic_info = execute_data
            .class_table
            .get(class_name)
            .and_then(|ce| ce.methods.get("__set"))
            .map(|m| {
                let params = m.params.clone();
                let ops: Vec<Op> = m
                    .op_array
                    .ops
                    .iter()
                    .map(|op| {
                        Op::new(
                            op.opcode,
                            clone_val(&op.op1),
                            clone_val(&op.op2),
                            clone_val(&op.result),
                            op.extended_value,
                        )
                    })
                    .collect();
                let file_label = m
                    .op_array
                    .filename
                    .clone()
                    .filter(|f| !f.is_empty())
                    .unwrap_or_else(|| format!("{}::__set", class_name));
                (params, ops, file_label)
            });
        if let Some((params, ops, oparray_filename)) = magic_info {
            let obj_val = if is_var_ref(var_name_val) {
                if let PhpValue::String(ref s) = var_name_val.value {
                    let vname = s.as_str();
                    let name = vname.strip_prefix('$').unwrap_or(vname);
                    execute_data.get_var(name)
                } else {
                    Val::new(PhpValue::Long(0), PhpType::Null)
                }
            } else if is_temp_ref(var_name_val) {
                if let PhpValue::Long(slot_idx) = var_name_val.value {
                    let slot = slot_idx as usize;
                    execute_data.get_temp(slot)
                } else {
                    Val::new(PhpValue::Long(0), PhpType::Null)
                }
            } else {
                Val::new(PhpValue::Long(0), PhpType::Null)
            };
            let saved_current_op = execute_data.current_op;
            let saved_op_array = execute_data.op_array.take();
            let saved_script_dir = execute_data.current_script_dir.clone();
            let saved_magic_dir = execute_data.constants.get("__DIR__").map(clone_val);
            let saved_magic_file = execute_data.constants.get("__FILE__").map(clone_val);
            let saved_called_class = execute_data.called_class.clone();
            execute_data.called_class = Some(class_name.clone());
            execute_data.set_var("this", clone_val(&obj_val));

            let name_val = Val::new(
                PhpValue::String(Box::new(crate::engine::string::string_init(
                    prop_name.as_str(),
                    false,
                ))),
                PhpType::String,
            );
            crate::engine::vm::args::bind_call_args(
                execute_data,
                &params,
                &[name_val, clone_val(&value)],
                &[None, None],
                None,
                &[] as &[bool],
                &[false, false],
                &[] as &[Option<Val>],
            );

            let mut method_op_array = OpArray::with_capacity(ops.len(), oparray_filename);
            method_op_array.ops = ops;
            let saved_try_depth = execute_data.try_stack.len();
            let (_status, _return_val) =
                crate::engine::vm::execute::execute_ex_returning(execute_data, &std::sync::Arc::new(method_op_array));
            execute_data.op_array = saved_op_array;
            execute_data.current_op = saved_current_op;
            execute_data.current_script_dir = saved_script_dir;
            execute_data.called_class = saved_called_class;
            match saved_magic_dir {
                Some(v) => {
                    execute_data.constants.insert("__DIR__".to_string(), v);
                }
                None => {
                    execute_data.constants.remove("__DIR__");
                }
            }
            match saved_magic_file {
                Some(v) => {
                    execute_data.constants.insert("__FILE__".to_string(), v);
                }
                None => {
                    execute_data.constants.remove("__FILE__");
                }
            }
            if let Some(er) = crate::engine::vm::exception_dispatch::propagate_after_call(
                execute_data,
                saved_try_depth,
            ) {
                return Ok(er);
            }
            return Ok(ExecResult::Continue);
        }
    }

    // Readonly enforcement (PHP 8.1): a readonly property may be initialized
    // exactly once, and only from a class scope related to the declaring
    // class. PHP raises a catchable Error; here it is a fatal runtime error.
    if let Some(ref class_name) = class_name_opt
        && let Some((declaring, flags)) = crate::engine::vm::class_hierarchy::resolve_property_flags(
            &execute_data.class_table,
            class_name,
            prop_name.as_str(),
        )
        && flags.is_readonly
    {
        if has_prop {
            return Ok(crate::engine::vm::exception_dispatch::raise_error(
                execute_data,
                "Error",
                &format!(
                    "Cannot modify readonly property {}::${}",
                    declaring,
                    prop_name.as_str()
                ),
            ));
        }
        let in_scope = match &execute_data.called_class {
            Some(scope) => {
                scope == &declaring
                    || crate::engine::vm::class_hierarchy::is_a(
                        &execute_data.class_table,
                        scope,
                        &declaring,
                    )
                    || crate::engine::vm::class_hierarchy::is_a(
                        &execute_data.class_table,
                        &declaring,
                        scope,
                    )
            }
            None => false,
        };
        if !in_scope {
            let scope_desc = match &execute_data.called_class {
                Some(scope) => format!("scope {}", scope),
                None => "global scope".to_string(),
            };
            return Ok(crate::engine::vm::exception_dispatch::raise_error(
                execute_data,
                "Error",
                &format!(
                    "Cannot initialize readonly property {}::${} from {}",
                    declaring,
                    prop_name.as_str(),
                    scope_desc
                ),
            ));
        }
    }

    // Normal property assignment
    if is_var_ref(var_name_val) {
        if let PhpValue::String(ref s) = var_name_val.value {
            let vname = s.as_str();
            let name = vname.strip_prefix('$').unwrap_or(vname);
            let mut obj_val = execute_data.get_var(name);
            if let PhpValue::Object(ref mut obj) = obj_val.value {
                obj.properties.insert(prop_name.as_str().to_string(), value);
            }
            execute_data.set_var(name, obj_val);
        }
    } else if is_temp_ref(var_name_val)
        && let PhpValue::Long(slot_idx) = var_name_val.value
    {
        let slot = slot_idx as usize;
        let mut obj_val = execute_data.get_temp(slot);
        if let PhpValue::Object(ref mut obj) = obj_val.value {
            obj.properties.insert(prop_name.as_str().to_string(), value);
        }
        execute_data.set_temp(slot, obj_val);
    }
    Ok(ExecResult::Continue)
}

pub fn execute_assign_static_prop(
    op: &Op,
    execute_data: &mut ExecuteData,
) -> Result<ExecResult, String> {
    let class_name_val = resolve_operand(&op.op1, execute_data);
    let mut class_name = crate::engine::operators::zval_get_string(&class_name_val)
        .as_str()
        .to_string();
    if class_name == "static" || class_name == "self" {
        class_name = execute_data.called_class.clone().unwrap_or_default();
    }
    let prop_name_val = resolve_operand(&op.op2, execute_data);
    let prop_name_raw = crate::engine::operators::zval_get_string(&prop_name_val);
    let prop_name_str = prop_name_raw.as_str();
    let prop_name = prop_name_str.strip_prefix('$').unwrap_or(prop_name_str);
    let value = resolve_operand(&op.result, execute_data);

    if let Some(ce) = execute_data.class_table.get_mut(&class_name) {
        ce.static_properties.insert(prop_name.to_string(), value);
    }
    Ok(ExecResult::Continue)
}

pub fn execute_fetch_static_prop(
    op: &Op,
    execute_data: &mut ExecuteData,
) -> Result<ExecResult, String> {
    let class_name_val = resolve_operand(&op.op1, execute_data);
    let mut class_name = crate::engine::operators::zval_get_string(&class_name_val)
        .as_str()
        .to_string();

    if class_name == "static" || class_name == "self" {
        class_name = execute_data.called_class.clone().unwrap_or_default();
    }

    let prop_name_val = resolve_operand(&op.op2, execute_data);
    let prop_name_raw = crate::engine::operators::zval_get_string(&prop_name_val);
    let prop_name_str = prop_name_raw.as_str();
    let prop_name = prop_name_str.strip_prefix('$').unwrap_or(prop_name_str);

    let result_val = if execute_data.class_table.contains_key(&class_name) {
        if prop_name == "class" {
            Val::new(
                PhpValue::String(Box::new(crate::engine::string::string_init(
                    &class_name,
                    false,
                ))),
                PhpType::String,
            )
        } else {
            // Walk the class, its parent chain and its interfaces for static
            // properties and constants (PHP inherits all three).
            let mut found: Option<Val> = None;
            if let Some(v) = crate::engine::vm::class_hierarchy::resolve_static_property(
                &execute_data.class_table,
                &class_name,
                prop_name,
            ) {
                found = Some(v);
            }
            if found.is_none()
                && let Some(v) = crate::engine::vm::class_hierarchy::resolve_constant(
                    &execute_data.class_table,
                    &class_name,
                    prop_name,
                )
            {
                found = Some(v);
            }
            found.unwrap_or_else(|| Val::new(PhpValue::Long(0), PhpType::Null))
        }
    } else {
        Val::new(PhpValue::Long(0), PhpType::Null)
    };

    if let Some(slot) = result_slot(op) {
        execute_data.set_temp(slot, result_val);
    }
    Ok(ExecResult::Continue)
}

pub fn execute_unset_obj_prop(
    op: &Op,
    execute_data: &mut ExecuteData,
) -> Result<ExecResult, String> {
    let obj_val = resolve_operand(&op.op1, execute_data);
    let prop_name_val = resolve_operand(&op.op2, execute_data);
    let prop_name = crate::engine::operators::zval_get_string(&prop_name_val);

    if let PhpValue::Object(ref obj) = obj_val.value {
        let class_name = obj.class_name.clone();
        let has_prop = obj.properties.contains_key(prop_name.as_str());

        if has_prop {
            // Property exists: remove it (clone-modify-set pattern, same as AssignObjProp).
            if is_var_ref(&op.op1) {
                if let PhpValue::String(ref s) = op.op1.value {
                    let vname = s.as_str();
                    let name = vname.strip_prefix('$').unwrap_or(vname);
                    let mut obj_val = execute_data.get_var(name);
                    if let PhpValue::Object(ref mut obj) = obj_val.value {
                        obj.properties.remove(prop_name.as_str());
                    }
                    execute_data.set_var(name, obj_val);
                }
            } else if is_temp_ref(&op.op1)
                && let PhpValue::Long(slot_idx) = op.op1.value
            {
                let slot = slot_idx as usize;
                let mut obj_val = execute_data.get_temp(slot);
                if let PhpValue::Object(ref mut obj) = obj_val.value {
                    obj.properties.remove(prop_name.as_str());
                }
                execute_data.set_temp(slot, obj_val);
            }
        } else if let Some(ce) = execute_data.class_table.get(&class_name) {
            // Property doesn't exist: check for __unset magic method.
            if let Some(m) = ce.methods.get("__unset") {
                let params = m.params.clone();
                let ops: Vec<Op> = m
                    .op_array
                    .ops
                    .iter()
                    .map(|op| {
                        Op::new(
                            op.opcode,
                            clone_val(&op.op1),
                            clone_val(&op.op2),
                            clone_val(&op.result),
                            op.extended_value,
                        )
                    })
                    .collect();
                let file_label = m
                    .op_array
                    .filename
                    .clone()
                    .filter(|f| !f.is_empty())
                    .unwrap_or_else(|| format!("{}::__unset", class_name));

                let saved_current_op = execute_data.current_op;
                let saved_op_array = execute_data.op_array.take();
                let saved_script_dir = execute_data.current_script_dir.clone();
                let saved_magic_dir = execute_data.constants.get("__DIR__").map(clone_val);
                let saved_magic_file = execute_data.constants.get("__FILE__").map(clone_val);
                let saved_called_class = execute_data.called_class.clone();
                execute_data.called_class = Some(class_name.clone());
                execute_data.set_var("this", clone_val(&obj_val));

                let name_val = Val::new(
                    PhpValue::String(Box::new(crate::engine::string::string_init(
                        prop_name.as_str(),
                        false,
                    ))),
                    PhpType::String,
                );
                crate::engine::vm::args::bind_call_args(
                    execute_data,
                    &params,
                    &[name_val],
                    &[None],
                    None,
                    &[] as &[bool],
                    &[false],
                    &[] as &[Option<Val>],
                );

                let mut method_op_array = OpArray::with_capacity(ops.len(), file_label);
                method_op_array.ops = ops;
                let saved_try_depth = execute_data.try_stack.len();
                let (_status, _result) =
                    crate::engine::vm::execute::execute_ex_returning(execute_data, &std::sync::Arc::new(method_op_array));
                execute_data.op_array = saved_op_array;
                execute_data.current_op = saved_current_op;
                execute_data.current_script_dir = saved_script_dir;
                execute_data.called_class = saved_called_class;
                match saved_magic_dir {
                    Some(v) => {
                        execute_data.constants.insert("__DIR__".to_string(), v);
                    }
                    None => {
                        execute_data.constants.remove("__DIR__");
                    }
                }
                match saved_magic_file {
                    Some(v) => {
                        execute_data.constants.insert("__FILE__".to_string(), v);
                    }
                    None => {
                        execute_data.constants.remove("__FILE__");
                    }
                }
                if let Some(er) = crate::engine::vm::exception_dispatch::propagate_after_call(
                    execute_data,
                    saved_try_depth,
                ) {
                    return Ok(er);
                }
            }
        }
    }

    Ok(ExecResult::Continue)
}

pub fn execute_instance_of(op: &Op, execute_data: &mut ExecuteData) -> Result<ExecResult, String> {
    let subject = resolve_operand(&op.op1, execute_data);
    let target_val = resolve_operand(&op.op2, execute_data);
    let result = if let PhpValue::Object(ref obj) = subject.value {
        let raw = match target_val.value {
            PhpValue::String(ref s) => s.as_str().to_string(),
            PhpValue::Object(ref t) => t.class_name.clone(),
            _ => String::new(),
        };
        let target = resolve_instanceof_class_keyword(&raw, execute_data);
        crate::engine::vm::class_hierarchy::is_a(
            &execute_data.class_table,
            &obj.class_name,
            &target,
        )
    } else {
        false
    };
    if let Some(slot) = result_slot(op) {
        execute_data.set_temp(slot, crate::engine::vm::args::make_bool(result));
    }
    Ok(ExecResult::Continue)
}

/// Resolve the `self` / `static` / `parent` class keywords for `instanceof`
/// against the frame's `called_class`. Anything else passes through.
fn resolve_instanceof_class_keyword(raw: &str, execute_data: &ExecuteData) -> String {
    match raw {
        "self" | "static" => execute_data
            .called_class
            .clone()
            .unwrap_or_else(|| raw.to_string()),
        "parent" => {
            let Some(current) = &execute_data.called_class else {
                return raw.to_string();
            };
            execute_data
                .class_table
                .get(current)
                .and_then(|ce| ce.parent_name.clone())
                .unwrap_or_else(|| raw.to_string())
        }
        _ => raw.to_string(),
    }
}

