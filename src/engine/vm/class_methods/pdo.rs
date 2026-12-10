//! `PDO` methods for the phprs VM.
//!
//! Part of the built-in class surface — see `super::ClassMethods`.

use super::{write_back, ClassMethods, MethodCall};
use crate::engine::string::string_init;
use crate::engine::types::{PhpArray, PhpType, PhpValue, Val};
use crate::engine::vm::execute_data::{ExecResult, clone_val};

/// Handler for the built-in class methods of this module.
pub struct PdoHandler;

impl ClassMethods for PdoHandler {
    fn class_names(&self) -> &'static [&'static str] {
        &["PDO"]
    }

    fn call(&self, call: &mut MethodCall) -> Option<Result<ExecResult, String>> {
        let method_name = call.method;
        let receiver = call.receiver;
        let vm = &mut *call.vm;
        let receiver_slot = call.receiver_slot;
        let receiver_var = call.receiver_var;
        let result_slot = call.result_slot;
        let obj = match &receiver.value {
            PhpValue::Object(o) => o,
            _ => return None,
        };
        let class_name = obj.class_name.as_str();

        if class_name == "PDO" {
            let (base, _names_base) = vm.call_arg_stack.pop().unwrap_or((0, 0));
            let args: Vec<Val> = vm.call_args.drain(base..).collect();
            let mn = method_name;

            if mn == "__construct" {
                let dsn = args
                    .first()
                    .map(crate::engine::operators::zval_get_string)
                    .unwrap_or_else(|| string_init("", false));
                let dsn_str = dsn.as_str().to_string();
                let parts: Vec<&str> = dsn_str.splitn(2, ':').collect();
                let driver = parts.first().unwrap_or(&"").to_string();
                let path = parts.get(1).unwrap_or(&":memory:").to_string();

                let mut updated = crate::engine::types::PhpObject::new("PDO");
                updated.properties.insert(
                    "__dsn".to_string(),
                    Val::new(
                        PhpValue::String(Box::new(string_init(&dsn_str, false))),
                        PhpType::String,
                    ),
                );
                updated.properties.insert(
                    "__driver".to_string(),
                    Val::new(
                        PhpValue::String(Box::new(string_init(&driver, false))),
                        PhpType::String,
                    ),
                );

                if driver == "sqlite" {
                    match crate::php::sqlite::SqlitePdo::new(&path) {
                        Ok(pdo) => {
                            let conn_id = crate::php::sqlite::register_connection(pdo);
                            updated.properties.insert(
                                "__conn_id".to_string(),
                                Val::new(PhpValue::Long(conn_id as i64), PhpType::Long),
                            );
                            updated.properties.insert(
                                "__connected".to_string(),
                                Val::new(PhpValue::Long(1), PhpType::True),
                            );
                        }
                        Err(e) => {
                            updated.properties.insert(
                                "__error".to_string(),
                                Val::new(
                                    PhpValue::String(Box::new(string_init(&e, false))),
                                    PhpType::String,
                                ),
                            );
                            updated.properties.insert(
                                "__connected".to_string(),
                                Val::new(PhpValue::Long(0), PhpType::False),
                            );
                        }
                    }
                } else {
                    updated.properties.insert(
                        "__error".to_string(),
                        Val::new(
                            PhpValue::String(Box::new(string_init(
                                &format!("Unsupported PDO driver: {driver}"),
                                false,
                            ))),
                            PhpType::String,
                        ),
                    );
                    updated.properties.insert(
                        "__connected".to_string(),
                        Val::new(PhpValue::Long(0), PhpType::False),
                    );
                }

                let result = Val::new(PhpValue::Object(Box::new(updated)), PhpType::Object);
                write_back(vm, receiver_slot, receiver_var, result);
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "query" {
                let sql = args
                    .first()
                    .map(crate::engine::operators::zval_get_string)
                    .unwrap_or_else(|| string_init("", false));
                let conn_id = obj
                    .properties
                    .get("__conn_id")
                    .map(crate::engine::operators::zval_get_long)
                    .unwrap_or(0) as usize;

                if let Some(mut pdo) = crate::php::sqlite::take_connection(conn_id) {
                    match pdo.query(sql.as_str()) {
                        Ok(rows) => {
                            let row_count = rows.len() as i64;
                            let mut stmt_obj = crate::engine::types::PhpObject::new("PDOStatement");
                            let mut arr = PhpArray::new();
                            for (i, row) in rows.iter().enumerate() {
                                let mut row_arr = PhpArray::new();
                                for (j, (k, v)) in row.iter().enumerate() {
                                    let key = string_init(k, false);
                                    let _ = crate::engine::hash::hash_add_or_update(
                                        &mut row_arr,
                                        Some(&key),
                                        j as u64,
                                        Val::new(
                                            PhpValue::String(Box::new(string_init(v, false))),
                                            PhpType::String,
                                        ),
                                        0,
                                    );
                                }
                                let _ = crate::engine::hash::hash_add_or_update(
                                    &mut arr,
                                    None,
                                    i as u64,
                                    Val::new(PhpValue::Array(Box::new(row_arr)), PhpType::Array),
                                    0,
                                );
                            }
                            stmt_obj.properties.insert(
                                "__rows".to_string(),
                                Val::new(PhpValue::Array(Box::new(arr)), PhpType::Array),
                            );
                            stmt_obj.properties.insert(
                                "__row_count".to_string(),
                                Val::new(PhpValue::Long(row_count), PhpType::Long),
                            );
                            stmt_obj.properties.insert(
                                "__pos".to_string(),
                                Val::new(PhpValue::Long(0), PhpType::Long),
                            );
                            crate::php::sqlite::put_connection(conn_id, pdo);
                            if let Some(slot) = result_slot {
                                vm.set_temp(
                                    slot,
                                    Val::new(PhpValue::Object(Box::new(stmt_obj)), PhpType::Object),
                                );
                            }
                            return Some(Ok(ExecResult::Continue));
                        }
                        Err(_e) => {
                            crate::php::sqlite::put_connection(conn_id, pdo);
                            if let Some(slot) = result_slot {
                                vm
                                    .set_temp(slot, Val::new(PhpValue::Long(0), PhpType::False));
                            }
                            return Some(Ok(ExecResult::Continue));
                        }
                    }
                }
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, Val::new(PhpValue::Long(0), PhpType::False));
                }
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "exec" {
                let sql = args
                    .first()
                    .map(crate::engine::operators::zval_get_string)
                    .unwrap_or_else(|| string_init("", false));
                let conn_id = obj
                    .properties
                    .get("__conn_id")
                    .map(crate::engine::operators::zval_get_long)
                    .unwrap_or(0) as usize;

                if let Some(mut pdo) = crate::php::sqlite::take_connection(conn_id) {
                    let result = pdo.exec(sql.as_str());
                    let last_id = pdo.last_insert_id();
                    crate::php::sqlite::put_connection(conn_id, pdo);
                    match result {
                        Ok(affected) => {
                            // Update last_insert_id on the PDO object
                            let mut updated = clone_val(receiver);
                            if let PhpValue::Object(ref mut o) = updated.value {
                                o.properties.insert(
                                    "__last_insert_id".to_string(),
                                    Val::new(PhpValue::Long(last_id), PhpType::Long),
                                );
                            }
                            write_back(vm, receiver_slot, receiver_var, updated);
                            if let Some(slot) = result_slot {
                                vm.set_temp(
                                    slot,
                                    Val::new(PhpValue::Long(affected), PhpType::Long),
                                );
                            }
                            return Some(Ok(ExecResult::Continue));
                        }
                        Err(_) => {
                            if let Some(slot) = result_slot {
                                vm
                                    .set_temp(slot, Val::new(PhpValue::Long(0), PhpType::False));
                            }
                            return Some(Ok(ExecResult::Continue));
                        }
                    }
                }
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, Val::new(PhpValue::Long(0), PhpType::False));
                }
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "lastInsertId" {
                let last_id = obj
                    .properties
                    .get("__last_insert_id")
                    .map(crate::engine::operators::zval_get_long)
                    .unwrap_or(0);
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, Val::new(PhpValue::Long(last_id), PhpType::Long));
                }
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "prepare" {
                let sql = args
                    .first()
                    .map(crate::engine::operators::zval_get_string)
                    .unwrap_or_else(|| string_init("", false));
                let mut stmt_obj = crate::engine::types::PhpObject::new("PDOStatement");
                stmt_obj.properties.insert(
                    "__sql".to_string(),
                    Val::new(PhpValue::String(Box::new(sql)), PhpType::String),
                );
                stmt_obj.properties.insert(
                    "__rows".to_string(),
                    Val::new(PhpValue::Array(Box::default()), PhpType::Array),
                );
                stmt_obj.properties.insert(
                    "__pos".to_string(),
                    Val::new(PhpValue::Long(0), PhpType::Long),
                );
                stmt_obj.properties.insert(
                    "__params".to_string(),
                    Val::new(PhpValue::Array(Box::default()), PhpType::Array),
                );
                stmt_obj.properties.insert(
                    "__row_count".to_string(),
                    Val::new(PhpValue::Long(0), PhpType::Long),
                );
                let conn_id = obj
                    .properties
                    .get("__conn_id")
                    .map(crate::engine::operators::zval_get_long)
                    .unwrap_or(0) as usize;
                stmt_obj.properties.insert(
                    "__conn_id".to_string(),
                    Val::new(PhpValue::Long(conn_id as i64), PhpType::Long),
                );
                if let Some(slot) = result_slot {
                    vm.set_temp(
                        slot,
                        Val::new(PhpValue::Object(Box::new(stmt_obj)), PhpType::Object),
                    );
                }
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "beginTransaction" {
                let conn_id = obj
                    .properties
                    .get("__conn_id")
                    .map(crate::engine::operators::zval_get_long)
                    .unwrap_or(0) as usize;
                if let Some(mut pdo) = crate::php::sqlite::take_connection(conn_id) {
                    let result = pdo.begin_transaction();
                    crate::php::sqlite::put_connection(conn_id, pdo);
                    let ok = result.unwrap_or(false);
                    if let Some(slot) = result_slot {
                        vm.set_temp(
                            slot,
                            Val::new(
                                PhpValue::Long(if ok { 1 } else { 0 }),
                                if ok { PhpType::True } else { PhpType::False },
                            ),
                        );
                    }
                    return Some(Ok(ExecResult::Continue));
                }
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, Val::new(PhpValue::Long(0), PhpType::False));
                }
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "commit" {
                let conn_id = obj
                    .properties
                    .get("__conn_id")
                    .map(crate::engine::operators::zval_get_long)
                    .unwrap_or(0) as usize;
                if let Some(mut pdo) = crate::php::sqlite::take_connection(conn_id) {
                    let result = pdo.commit();
                    crate::php::sqlite::put_connection(conn_id, pdo);
                    let ok = result.unwrap_or(false);
                    if let Some(slot) = result_slot {
                        vm.set_temp(
                            slot,
                            Val::new(
                                PhpValue::Long(if ok { 1 } else { 0 }),
                                if ok { PhpType::True } else { PhpType::False },
                            ),
                        );
                    }
                    return Some(Ok(ExecResult::Continue));
                }
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, Val::new(PhpValue::Long(0), PhpType::False));
                }
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "rollBack" || mn == "rollback" {
                let conn_id = obj
                    .properties
                    .get("__conn_id")
                    .map(crate::engine::operators::zval_get_long)
                    .unwrap_or(0) as usize;
                if let Some(mut pdo) = crate::php::sqlite::take_connection(conn_id) {
                    let result = pdo.rollback();
                    crate::php::sqlite::put_connection(conn_id, pdo);
                    let ok = result.unwrap_or(false);
                    if let Some(slot) = result_slot {
                        vm.set_temp(
                            slot,
                            Val::new(
                                PhpValue::Long(if ok { 1 } else { 0 }),
                                if ok { PhpType::True } else { PhpType::False },
                            ),
                        );
                    }
                    return Some(Ok(ExecResult::Continue));
                }
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, Val::new(PhpValue::Long(0), PhpType::False));
                }
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "errorCode" {
                if let Some(slot) = result_slot {
                    vm.set_temp(
                        slot,
                        Val::new(
                            PhpValue::String(Box::new(string_init("00000", false))),
                            PhpType::String,
                        ),
                    );
                }
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "errorInfo" {
                let mut arr = PhpArray::new();
                let _ = crate::engine::hash::hash_add_or_update(
                    &mut arr,
                    None,
                    0,
                    Val::new(
                        PhpValue::String(Box::new(string_init("00000", false))),
                        PhpType::String,
                    ),
                    0,
                );
                let _ = crate::engine::hash::hash_add_or_update(
                    &mut arr,
                    None,
                    1,
                    Val::new(PhpValue::Long(0), PhpType::Null),
                    0,
                );
                let _ = crate::engine::hash::hash_add_or_update(
                    &mut arr,
                    None,
                    2,
                    Val::new(PhpValue::Long(0), PhpType::Null),
                    0,
                );
                if let Some(slot) = result_slot {
                    vm.set_temp(
                        slot,
                        Val::new(PhpValue::Array(Box::new(arr)), PhpType::Array),
                    );
                }
                return Some(Ok(ExecResult::Continue));
            }
        
        }
        if class_name == "PDOStatement" {
            let (base, _names_base) = vm.call_arg_stack.pop().unwrap_or((0, 0));
            let args: Vec<Val> = vm.call_args.drain(base..).collect();
            let mn = method_name;

            if mn == "execute" {
                let sql = obj
                    .properties
                    .get("__sql")
                    .map(crate::engine::operators::zval_get_string)
                    .unwrap_or_else(|| string_init("", false));
                let conn_id = obj
                    .properties
                    .get("__conn_id")
                    .map(crate::engine::operators::zval_get_long)
                    .unwrap_or(0) as usize;

                // Collect params from args (array of values)
                let params: Vec<String> =
                    if let Some(PhpValue::Array(arr)) = args.first().map(|v| &v.value) {
                        arr.ar_data
                            .iter()
                            .map(|b| {
                                crate::engine::operators::zval_get_string(&b.val)
                                    .as_str()
                                    .to_string()
                            })
                            .collect()
                    } else {
                        Vec::new()
                    };

                if let Some(mut pdo) = crate::php::sqlite::take_connection(conn_id) {
                    let sql_upper = sql.as_str().trim().to_uppercase();
                    if sql_upper.starts_with("SELECT") {
                        match pdo.prepare_execute(sql.as_str(), &params) {
                            Ok(rows) => {
                                let row_count = rows.len() as i64;
                                let mut updated = clone_val(receiver);
                                if let PhpValue::Object(ref mut o) = updated.value {
                                    let mut arr = PhpArray::new();
                                    for (i, row) in rows.iter().enumerate() {
                                        let mut row_arr = PhpArray::new();
                                        for (j, (k, v)) in row.iter().enumerate() {
                                            let key = string_init(k, false);
                                            let _ = crate::engine::hash::hash_add_or_update(
                                                &mut row_arr,
                                                Some(&key),
                                                j as u64,
                                                Val::new(
                                                    PhpValue::String(Box::new(string_init(
                                                        v, false,
                                                    ))),
                                                    PhpType::String,
                                                ),
                                                0,
                                            );
                                        }
                                        let _ = crate::engine::hash::hash_add_or_update(
                                            &mut arr,
                                            None,
                                            i as u64,
                                            Val::new(
                                                PhpValue::Array(Box::new(row_arr)),
                                                PhpType::Array,
                                            ),
                                            0,
                                        );
                                    }
                                    o.properties.insert(
                                        "__rows".to_string(),
                                        Val::new(PhpValue::Array(Box::new(arr)), PhpType::Array),
                                    );
                                    o.properties.insert(
                                        "__row_count".to_string(),
                                        Val::new(PhpValue::Long(row_count), PhpType::Long),
                                    );
                                    o.properties.insert(
                                        "__pos".to_string(),
                                        Val::new(PhpValue::Long(0), PhpType::Long),
                                    );
                                }
                                crate::php::sqlite::put_connection(conn_id, pdo);
                                write_back(vm, receiver_slot, receiver_var, updated);
                                if let Some(slot) = result_slot {
                                    vm
                                        .set_temp(slot, Val::new(PhpValue::Long(1), PhpType::True));
                                }
                                return Some(Ok(ExecResult::Continue));
                            }
                            Err(_) => {
                                crate::php::sqlite::put_connection(conn_id, pdo);
                                if let Some(slot) = result_slot {
                                    vm.set_temp(
                                        slot,
                                        Val::new(PhpValue::Long(0), PhpType::False),
                                    );
                                }
                                return Some(Ok(ExecResult::Continue));
                            }
                        }
                    } else {
                        match pdo.prepare_exec(sql.as_str(), &params) {
                            Ok(affected) => {
                                let mut updated = clone_val(receiver);
                                if let PhpValue::Object(ref mut o) = updated.value {
                                    o.properties.insert(
                                        "__row_count".to_string(),
                                        Val::new(PhpValue::Long(affected), PhpType::Long),
                                    );
                                }
                                crate::php::sqlite::put_connection(conn_id, pdo);
                                write_back(vm, receiver_slot, receiver_var, updated);
                                if let Some(slot) = result_slot {
                                    vm
                                        .set_temp(slot, Val::new(PhpValue::Long(1), PhpType::True));
                                }
                                return Some(Ok(ExecResult::Continue));
                            }
                            Err(_) => {
                                crate::php::sqlite::put_connection(conn_id, pdo);
                                if let Some(slot) = result_slot {
                                    vm.set_temp(
                                        slot,
                                        Val::new(PhpValue::Long(0), PhpType::False),
                                    );
                                }
                                return Some(Ok(ExecResult::Continue));
                            }
                        }
                    }
                }
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, Val::new(PhpValue::Long(0), PhpType::False));
                }
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "fetch" || mn == "fetchAssoc" {
                let pos = obj
                    .properties
                    .get("__pos")
                    .map(crate::engine::operators::zval_get_long)
                    .unwrap_or(0) as usize;
                if let Some(PhpValue::Array(arr)) = obj.properties.get("__rows").map(|v| &v.value)
                    && pos < arr.ar_data.len()
                {
                    let row = clone_val(&arr.ar_data[pos].val);
                    let mut updated = clone_val(receiver);
                    if let PhpValue::Object(ref mut o) = updated.value {
                        o.properties.insert(
                            "__pos".to_string(),
                            Val::new(PhpValue::Long(pos as i64 + 1), PhpType::Long),
                        );
                    }
                    write_back(vm, receiver_slot, receiver_var, updated);
                    if let Some(slot) = result_slot {
                        vm.set_temp(slot, row);
                    }
                    return Some(Ok(ExecResult::Continue));
                }
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, Val::new(PhpValue::Long(0), PhpType::False));
                }
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "fetchAll" {
                if let Some(PhpValue::Array(arr)) = obj.properties.get("__rows").map(|v| &v.value) {
                    let mut result_arr = PhpArray::new();
                    for (i, bucket) in arr.ar_data.iter().enumerate() {
                        let _ = crate::engine::hash::hash_add_or_update(
                            &mut result_arr,
                            None,
                            i as u64,
                            clone_val(&bucket.val),
                            0,
                        );
                    }
                    if let Some(slot) = result_slot {
                        vm.set_temp(
                            slot,
                            Val::new(PhpValue::Array(Box::new(result_arr)), PhpType::Array),
                        );
                    }
                    return Some(Ok(ExecResult::Continue));
                }
                if let Some(slot) = result_slot {
                    vm.set_temp(
                        slot,
                        Val::new(PhpValue::Array(Box::default()), PhpType::Array),
                    );
                }
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "rowCount" {
                let count = obj
                    .properties
                    .get("__row_count")
                    .map(crate::engine::operators::zval_get_long)
                    .unwrap_or(0);
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, Val::new(PhpValue::Long(count), PhpType::Long));
                }
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "columnCount" {
                if let Some(PhpValue::Array(arr)) = obj.properties.get("__rows").map(|v| &v.value) {
                    let count = arr
                        .ar_data
                        .first()
                        .map(|b| {
                            if let PhpValue::Array(row) = &b.val.value {
                                row.ar_data.len() as i64
                            } else {
                                0
                            }
                        })
                        .unwrap_or(0);
                    if let Some(slot) = result_slot {
                        vm.set_temp(slot, Val::new(PhpValue::Long(count), PhpType::Long));
                    }
                    return Some(Ok(ExecResult::Continue));
                }
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, Val::new(PhpValue::Long(0), PhpType::Long));
                }
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "bindParam" || mn == "bindValue" {
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, Val::new(PhpValue::Long(1), PhpType::True));
                }
                return Some(Ok(ExecResult::Continue));
            }
        
        }
        None
    }
}

pub static PDO: PdoHandler = PdoHandler;

/// Handler for the built-in class methods of this module.
pub struct PdoStatementHandler;

impl ClassMethods for PdoStatementHandler {
    fn class_names(&self) -> &'static [&'static str] {
        &["PDOStatement"]
    }

    fn call(&self, call: &mut MethodCall) -> Option<Result<ExecResult, String>> {
        let method_name = call.method;
        let receiver = call.receiver;
        let vm = &mut *call.vm;
        let receiver_slot = call.receiver_slot;
        let receiver_var = call.receiver_var;
        let result_slot = call.result_slot;
        let obj = match &receiver.value {
            PhpValue::Object(o) => o,
            _ => return None,
        };
        let class_name = obj.class_name.as_str();

        if class_name == "PDO" {
            let (base, _names_base) = vm.call_arg_stack.pop().unwrap_or((0, 0));
            let args: Vec<Val> = vm.call_args.drain(base..).collect();
            let mn = method_name;

            if mn == "__construct" {
                let dsn = args
                    .first()
                    .map(crate::engine::operators::zval_get_string)
                    .unwrap_or_else(|| string_init("", false));
                let dsn_str = dsn.as_str().to_string();
                let parts: Vec<&str> = dsn_str.splitn(2, ':').collect();
                let driver = parts.first().unwrap_or(&"").to_string();
                let path = parts.get(1).unwrap_or(&":memory:").to_string();

                let mut updated = crate::engine::types::PhpObject::new("PDO");
                updated.properties.insert(
                    "__dsn".to_string(),
                    Val::new(
                        PhpValue::String(Box::new(string_init(&dsn_str, false))),
                        PhpType::String,
                    ),
                );
                updated.properties.insert(
                    "__driver".to_string(),
                    Val::new(
                        PhpValue::String(Box::new(string_init(&driver, false))),
                        PhpType::String,
                    ),
                );

                if driver == "sqlite" {
                    match crate::php::sqlite::SqlitePdo::new(&path) {
                        Ok(pdo) => {
                            let conn_id = crate::php::sqlite::register_connection(pdo);
                            updated.properties.insert(
                                "__conn_id".to_string(),
                                Val::new(PhpValue::Long(conn_id as i64), PhpType::Long),
                            );
                            updated.properties.insert(
                                "__connected".to_string(),
                                Val::new(PhpValue::Long(1), PhpType::True),
                            );
                        }
                        Err(e) => {
                            updated.properties.insert(
                                "__error".to_string(),
                                Val::new(
                                    PhpValue::String(Box::new(string_init(&e, false))),
                                    PhpType::String,
                                ),
                            );
                            updated.properties.insert(
                                "__connected".to_string(),
                                Val::new(PhpValue::Long(0), PhpType::False),
                            );
                        }
                    }
                } else {
                    updated.properties.insert(
                        "__error".to_string(),
                        Val::new(
                            PhpValue::String(Box::new(string_init(
                                &format!("Unsupported PDO driver: {driver}"),
                                false,
                            ))),
                            PhpType::String,
                        ),
                    );
                    updated.properties.insert(
                        "__connected".to_string(),
                        Val::new(PhpValue::Long(0), PhpType::False),
                    );
                }

                let result = Val::new(PhpValue::Object(Box::new(updated)), PhpType::Object);
                write_back(vm, receiver_slot, receiver_var, result);
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "query" {
                let sql = args
                    .first()
                    .map(crate::engine::operators::zval_get_string)
                    .unwrap_or_else(|| string_init("", false));
                let conn_id = obj
                    .properties
                    .get("__conn_id")
                    .map(crate::engine::operators::zval_get_long)
                    .unwrap_or(0) as usize;

                if let Some(mut pdo) = crate::php::sqlite::take_connection(conn_id) {
                    match pdo.query(sql.as_str()) {
                        Ok(rows) => {
                            let row_count = rows.len() as i64;
                            let mut stmt_obj = crate::engine::types::PhpObject::new("PDOStatement");
                            let mut arr = PhpArray::new();
                            for (i, row) in rows.iter().enumerate() {
                                let mut row_arr = PhpArray::new();
                                for (j, (k, v)) in row.iter().enumerate() {
                                    let key = string_init(k, false);
                                    let _ = crate::engine::hash::hash_add_or_update(
                                        &mut row_arr,
                                        Some(&key),
                                        j as u64,
                                        Val::new(
                                            PhpValue::String(Box::new(string_init(v, false))),
                                            PhpType::String,
                                        ),
                                        0,
                                    );
                                }
                                let _ = crate::engine::hash::hash_add_or_update(
                                    &mut arr,
                                    None,
                                    i as u64,
                                    Val::new(PhpValue::Array(Box::new(row_arr)), PhpType::Array),
                                    0,
                                );
                            }
                            stmt_obj.properties.insert(
                                "__rows".to_string(),
                                Val::new(PhpValue::Array(Box::new(arr)), PhpType::Array),
                            );
                            stmt_obj.properties.insert(
                                "__row_count".to_string(),
                                Val::new(PhpValue::Long(row_count), PhpType::Long),
                            );
                            stmt_obj.properties.insert(
                                "__pos".to_string(),
                                Val::new(PhpValue::Long(0), PhpType::Long),
                            );
                            crate::php::sqlite::put_connection(conn_id, pdo);
                            if let Some(slot) = result_slot {
                                vm.set_temp(
                                    slot,
                                    Val::new(PhpValue::Object(Box::new(stmt_obj)), PhpType::Object),
                                );
                            }
                            return Some(Ok(ExecResult::Continue));
                        }
                        Err(_e) => {
                            crate::php::sqlite::put_connection(conn_id, pdo);
                            if let Some(slot) = result_slot {
                                vm
                                    .set_temp(slot, Val::new(PhpValue::Long(0), PhpType::False));
                            }
                            return Some(Ok(ExecResult::Continue));
                        }
                    }
                }
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, Val::new(PhpValue::Long(0), PhpType::False));
                }
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "exec" {
                let sql = args
                    .first()
                    .map(crate::engine::operators::zval_get_string)
                    .unwrap_or_else(|| string_init("", false));
                let conn_id = obj
                    .properties
                    .get("__conn_id")
                    .map(crate::engine::operators::zval_get_long)
                    .unwrap_or(0) as usize;

                if let Some(mut pdo) = crate::php::sqlite::take_connection(conn_id) {
                    let result = pdo.exec(sql.as_str());
                    let last_id = pdo.last_insert_id();
                    crate::php::sqlite::put_connection(conn_id, pdo);
                    match result {
                        Ok(affected) => {
                            // Update last_insert_id on the PDO object
                            let mut updated = clone_val(receiver);
                            if let PhpValue::Object(ref mut o) = updated.value {
                                o.properties.insert(
                                    "__last_insert_id".to_string(),
                                    Val::new(PhpValue::Long(last_id), PhpType::Long),
                                );
                            }
                            write_back(vm, receiver_slot, receiver_var, updated);
                            if let Some(slot) = result_slot {
                                vm.set_temp(
                                    slot,
                                    Val::new(PhpValue::Long(affected), PhpType::Long),
                                );
                            }
                            return Some(Ok(ExecResult::Continue));
                        }
                        Err(_) => {
                            if let Some(slot) = result_slot {
                                vm
                                    .set_temp(slot, Val::new(PhpValue::Long(0), PhpType::False));
                            }
                            return Some(Ok(ExecResult::Continue));
                        }
                    }
                }
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, Val::new(PhpValue::Long(0), PhpType::False));
                }
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "lastInsertId" {
                let last_id = obj
                    .properties
                    .get("__last_insert_id")
                    .map(crate::engine::operators::zval_get_long)
                    .unwrap_or(0);
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, Val::new(PhpValue::Long(last_id), PhpType::Long));
                }
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "prepare" {
                let sql = args
                    .first()
                    .map(crate::engine::operators::zval_get_string)
                    .unwrap_or_else(|| string_init("", false));
                let mut stmt_obj = crate::engine::types::PhpObject::new("PDOStatement");
                stmt_obj.properties.insert(
                    "__sql".to_string(),
                    Val::new(PhpValue::String(Box::new(sql)), PhpType::String),
                );
                stmt_obj.properties.insert(
                    "__rows".to_string(),
                    Val::new(PhpValue::Array(Box::default()), PhpType::Array),
                );
                stmt_obj.properties.insert(
                    "__pos".to_string(),
                    Val::new(PhpValue::Long(0), PhpType::Long),
                );
                stmt_obj.properties.insert(
                    "__params".to_string(),
                    Val::new(PhpValue::Array(Box::default()), PhpType::Array),
                );
                stmt_obj.properties.insert(
                    "__row_count".to_string(),
                    Val::new(PhpValue::Long(0), PhpType::Long),
                );
                let conn_id = obj
                    .properties
                    .get("__conn_id")
                    .map(crate::engine::operators::zval_get_long)
                    .unwrap_or(0) as usize;
                stmt_obj.properties.insert(
                    "__conn_id".to_string(),
                    Val::new(PhpValue::Long(conn_id as i64), PhpType::Long),
                );
                if let Some(slot) = result_slot {
                    vm.set_temp(
                        slot,
                        Val::new(PhpValue::Object(Box::new(stmt_obj)), PhpType::Object),
                    );
                }
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "beginTransaction" {
                let conn_id = obj
                    .properties
                    .get("__conn_id")
                    .map(crate::engine::operators::zval_get_long)
                    .unwrap_or(0) as usize;
                if let Some(mut pdo) = crate::php::sqlite::take_connection(conn_id) {
                    let result = pdo.begin_transaction();
                    crate::php::sqlite::put_connection(conn_id, pdo);
                    let ok = result.unwrap_or(false);
                    if let Some(slot) = result_slot {
                        vm.set_temp(
                            slot,
                            Val::new(
                                PhpValue::Long(if ok { 1 } else { 0 }),
                                if ok { PhpType::True } else { PhpType::False },
                            ),
                        );
                    }
                    return Some(Ok(ExecResult::Continue));
                }
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, Val::new(PhpValue::Long(0), PhpType::False));
                }
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "commit" {
                let conn_id = obj
                    .properties
                    .get("__conn_id")
                    .map(crate::engine::operators::zval_get_long)
                    .unwrap_or(0) as usize;
                if let Some(mut pdo) = crate::php::sqlite::take_connection(conn_id) {
                    let result = pdo.commit();
                    crate::php::sqlite::put_connection(conn_id, pdo);
                    let ok = result.unwrap_or(false);
                    if let Some(slot) = result_slot {
                        vm.set_temp(
                            slot,
                            Val::new(
                                PhpValue::Long(if ok { 1 } else { 0 }),
                                if ok { PhpType::True } else { PhpType::False },
                            ),
                        );
                    }
                    return Some(Ok(ExecResult::Continue));
                }
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, Val::new(PhpValue::Long(0), PhpType::False));
                }
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "rollBack" || mn == "rollback" {
                let conn_id = obj
                    .properties
                    .get("__conn_id")
                    .map(crate::engine::operators::zval_get_long)
                    .unwrap_or(0) as usize;
                if let Some(mut pdo) = crate::php::sqlite::take_connection(conn_id) {
                    let result = pdo.rollback();
                    crate::php::sqlite::put_connection(conn_id, pdo);
                    let ok = result.unwrap_or(false);
                    if let Some(slot) = result_slot {
                        vm.set_temp(
                            slot,
                            Val::new(
                                PhpValue::Long(if ok { 1 } else { 0 }),
                                if ok { PhpType::True } else { PhpType::False },
                            ),
                        );
                    }
                    return Some(Ok(ExecResult::Continue));
                }
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, Val::new(PhpValue::Long(0), PhpType::False));
                }
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "errorCode" {
                if let Some(slot) = result_slot {
                    vm.set_temp(
                        slot,
                        Val::new(
                            PhpValue::String(Box::new(string_init("00000", false))),
                            PhpType::String,
                        ),
                    );
                }
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "errorInfo" {
                let mut arr = PhpArray::new();
                let _ = crate::engine::hash::hash_add_or_update(
                    &mut arr,
                    None,
                    0,
                    Val::new(
                        PhpValue::String(Box::new(string_init("00000", false))),
                        PhpType::String,
                    ),
                    0,
                );
                let _ = crate::engine::hash::hash_add_or_update(
                    &mut arr,
                    None,
                    1,
                    Val::new(PhpValue::Long(0), PhpType::Null),
                    0,
                );
                let _ = crate::engine::hash::hash_add_or_update(
                    &mut arr,
                    None,
                    2,
                    Val::new(PhpValue::Long(0), PhpType::Null),
                    0,
                );
                if let Some(slot) = result_slot {
                    vm.set_temp(
                        slot,
                        Val::new(PhpValue::Array(Box::new(arr)), PhpType::Array),
                    );
                }
                return Some(Ok(ExecResult::Continue));
            }
        
        }
        if class_name == "PDOStatement" {
            let (base, _names_base) = vm.call_arg_stack.pop().unwrap_or((0, 0));
            let args: Vec<Val> = vm.call_args.drain(base..).collect();
            let mn = method_name;

            if mn == "execute" {
                let sql = obj
                    .properties
                    .get("__sql")
                    .map(crate::engine::operators::zval_get_string)
                    .unwrap_or_else(|| string_init("", false));
                let conn_id = obj
                    .properties
                    .get("__conn_id")
                    .map(crate::engine::operators::zval_get_long)
                    .unwrap_or(0) as usize;

                // Collect params from args (array of values)
                let params: Vec<String> =
                    if let Some(PhpValue::Array(arr)) = args.first().map(|v| &v.value) {
                        arr.ar_data
                            .iter()
                            .map(|b| {
                                crate::engine::operators::zval_get_string(&b.val)
                                    .as_str()
                                    .to_string()
                            })
                            .collect()
                    } else {
                        Vec::new()
                    };

                if let Some(mut pdo) = crate::php::sqlite::take_connection(conn_id) {
                    let sql_upper = sql.as_str().trim().to_uppercase();
                    if sql_upper.starts_with("SELECT") {
                        match pdo.prepare_execute(sql.as_str(), &params) {
                            Ok(rows) => {
                                let row_count = rows.len() as i64;
                                let mut updated = clone_val(receiver);
                                if let PhpValue::Object(ref mut o) = updated.value {
                                    let mut arr = PhpArray::new();
                                    for (i, row) in rows.iter().enumerate() {
                                        let mut row_arr = PhpArray::new();
                                        for (j, (k, v)) in row.iter().enumerate() {
                                            let key = string_init(k, false);
                                            let _ = crate::engine::hash::hash_add_or_update(
                                                &mut row_arr,
                                                Some(&key),
                                                j as u64,
                                                Val::new(
                                                    PhpValue::String(Box::new(string_init(
                                                        v, false,
                                                    ))),
                                                    PhpType::String,
                                                ),
                                                0,
                                            );
                                        }
                                        let _ = crate::engine::hash::hash_add_or_update(
                                            &mut arr,
                                            None,
                                            i as u64,
                                            Val::new(
                                                PhpValue::Array(Box::new(row_arr)),
                                                PhpType::Array,
                                            ),
                                            0,
                                        );
                                    }
                                    o.properties.insert(
                                        "__rows".to_string(),
                                        Val::new(PhpValue::Array(Box::new(arr)), PhpType::Array),
                                    );
                                    o.properties.insert(
                                        "__row_count".to_string(),
                                        Val::new(PhpValue::Long(row_count), PhpType::Long),
                                    );
                                    o.properties.insert(
                                        "__pos".to_string(),
                                        Val::new(PhpValue::Long(0), PhpType::Long),
                                    );
                                }
                                crate::php::sqlite::put_connection(conn_id, pdo);
                                write_back(vm, receiver_slot, receiver_var, updated);
                                if let Some(slot) = result_slot {
                                    vm
                                        .set_temp(slot, Val::new(PhpValue::Long(1), PhpType::True));
                                }
                                return Some(Ok(ExecResult::Continue));
                            }
                            Err(_) => {
                                crate::php::sqlite::put_connection(conn_id, pdo);
                                if let Some(slot) = result_slot {
                                    vm.set_temp(
                                        slot,
                                        Val::new(PhpValue::Long(0), PhpType::False),
                                    );
                                }
                                return Some(Ok(ExecResult::Continue));
                            }
                        }
                    } else {
                        match pdo.prepare_exec(sql.as_str(), &params) {
                            Ok(affected) => {
                                let mut updated = clone_val(receiver);
                                if let PhpValue::Object(ref mut o) = updated.value {
                                    o.properties.insert(
                                        "__row_count".to_string(),
                                        Val::new(PhpValue::Long(affected), PhpType::Long),
                                    );
                                }
                                crate::php::sqlite::put_connection(conn_id, pdo);
                                write_back(vm, receiver_slot, receiver_var, updated);
                                if let Some(slot) = result_slot {
                                    vm
                                        .set_temp(slot, Val::new(PhpValue::Long(1), PhpType::True));
                                }
                                return Some(Ok(ExecResult::Continue));
                            }
                            Err(_) => {
                                crate::php::sqlite::put_connection(conn_id, pdo);
                                if let Some(slot) = result_slot {
                                    vm.set_temp(
                                        slot,
                                        Val::new(PhpValue::Long(0), PhpType::False),
                                    );
                                }
                                return Some(Ok(ExecResult::Continue));
                            }
                        }
                    }
                }
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, Val::new(PhpValue::Long(0), PhpType::False));
                }
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "fetch" || mn == "fetchAssoc" {
                let pos = obj
                    .properties
                    .get("__pos")
                    .map(crate::engine::operators::zval_get_long)
                    .unwrap_or(0) as usize;
                if let Some(PhpValue::Array(arr)) = obj.properties.get("__rows").map(|v| &v.value)
                    && pos < arr.ar_data.len()
                {
                    let row = clone_val(&arr.ar_data[pos].val);
                    let mut updated = clone_val(receiver);
                    if let PhpValue::Object(ref mut o) = updated.value {
                        o.properties.insert(
                            "__pos".to_string(),
                            Val::new(PhpValue::Long(pos as i64 + 1), PhpType::Long),
                        );
                    }
                    write_back(vm, receiver_slot, receiver_var, updated);
                    if let Some(slot) = result_slot {
                        vm.set_temp(slot, row);
                    }
                    return Some(Ok(ExecResult::Continue));
                }
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, Val::new(PhpValue::Long(0), PhpType::False));
                }
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "fetchAll" {
                if let Some(PhpValue::Array(arr)) = obj.properties.get("__rows").map(|v| &v.value) {
                    let mut result_arr = PhpArray::new();
                    for (i, bucket) in arr.ar_data.iter().enumerate() {
                        let _ = crate::engine::hash::hash_add_or_update(
                            &mut result_arr,
                            None,
                            i as u64,
                            clone_val(&bucket.val),
                            0,
                        );
                    }
                    if let Some(slot) = result_slot {
                        vm.set_temp(
                            slot,
                            Val::new(PhpValue::Array(Box::new(result_arr)), PhpType::Array),
                        );
                    }
                    return Some(Ok(ExecResult::Continue));
                }
                if let Some(slot) = result_slot {
                    vm.set_temp(
                        slot,
                        Val::new(PhpValue::Array(Box::default()), PhpType::Array),
                    );
                }
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "rowCount" {
                let count = obj
                    .properties
                    .get("__row_count")
                    .map(crate::engine::operators::zval_get_long)
                    .unwrap_or(0);
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, Val::new(PhpValue::Long(count), PhpType::Long));
                }
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "columnCount" {
                if let Some(PhpValue::Array(arr)) = obj.properties.get("__rows").map(|v| &v.value) {
                    let count = arr
                        .ar_data
                        .first()
                        .map(|b| {
                            if let PhpValue::Array(row) = &b.val.value {
                                row.ar_data.len() as i64
                            } else {
                                0
                            }
                        })
                        .unwrap_or(0);
                    if let Some(slot) = result_slot {
                        vm.set_temp(slot, Val::new(PhpValue::Long(count), PhpType::Long));
                    }
                    return Some(Ok(ExecResult::Continue));
                }
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, Val::new(PhpValue::Long(0), PhpType::Long));
                }
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "bindParam" || mn == "bindValue" {
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, Val::new(PhpValue::Long(1), PhpType::True));
                }
                return Some(Ok(ExecResult::Continue));
            }
        
        }
        None
    }
}

pub static PDO_STATEMENT: PdoStatementHandler = PdoStatementHandler;
