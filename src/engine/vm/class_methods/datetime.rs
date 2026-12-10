//! `DateTime / DateTimeImmutable` methods for the phprs VM.
//!
//! Part of the built-in class surface — see `super::ClassMethods`.

use super::{write_back, ClassMethods, MethodCall};
use crate::engine::types::{PhpType, PhpValue, Val};
use crate::engine::vm::execute_data::{ExecResult, clone_val};

/// Handler for the built-in class methods of this module.
pub struct DatetimeHandler;

impl ClassMethods for DatetimeHandler {
    fn class_names(&self) -> &'static [&'static str] {
        &["DateTime", "DateTimeImmutable"]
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

        if class_name == "DateTime" || class_name == "DateTimeImmutable" {
            let (base, _names_base) = vm.call_arg_stack.pop().unwrap_or((0, 0));
            let args: Vec<Val> = vm.call_args.drain(base..).collect();
            let mn = method_name;
            if mn == "__construct" {
                // DateTime constructor: parse time string, store timestamp
                let time_str = args
                    .first()
                    .map(crate::engine::operators::zval_get_string)
                    .unwrap_or_else(|| crate::engine::string::string_init("now", false));
                let ts = crate::php::datetime::parse_datetime_string(time_str.as_str())
                    .unwrap_or_else(|| {
                        std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map(|d| d.as_secs() as i64)
                            .unwrap_or(0)
                    });
                // Second argument: DateTimeZone object or timezone string
                let (tz_offset, tz_name) = if let Some(tz_arg) = args.get(1) {
                    if let PhpValue::Object(ref o) = tz_arg.value {
                        let name = o
                            .properties
                            .get("name")
                            .map(crate::engine::operators::zval_get_string)
                            .map(|s| s.as_str().to_string())
                            .unwrap_or_else(|| "UTC".to_string());
                        (crate::php::datetime::timezone_offset_at(&name, ts), name)
                    } else {
                        let name = crate::engine::operators::zval_get_string(tz_arg)
                            .as_str()
                            .to_string();
                        (crate::php::datetime::timezone_offset_at(&name, ts), name)
                    }
                } else {
                    (0, "UTC".to_string())
                };
                let mut updated = clone_val(receiver);
                if let PhpValue::Object(ref mut o) = updated.value {
                    o.properties.insert(
                        "timestamp".to_string(),
                        Val::new(PhpValue::Long(ts), PhpType::Long),
                    );
                    o.properties.insert(
                        "timezone_offset".to_string(),
                        Val::new(PhpValue::Long(tz_offset), PhpType::Long),
                    );
                    o.properties.insert(
                        "timezone_name".to_string(),
                        Val::new(
                            PhpValue::String(Box::new(crate::engine::string::string_init(
                                &tz_name, false,
                            ))),
                            PhpType::String,
                        ),
                    );
                }
                write_back(vm, receiver_slot, receiver_var, updated);
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, Val::new(PhpValue::Long(0), PhpType::Null));
                }
                return Some(Ok(ExecResult::Continue));
            }
            if mn == "format" {
                let fmt = args
                    .first()
                    .map(crate::engine::operators::zval_get_string)
                    .unwrap_or_else(|| crate::engine::string::string_init("", false));
                let ts = obj
                    .properties
                    .get("timestamp")
                    .map(crate::engine::operators::zval_get_long)
                    .unwrap_or(0);
                let tz_offset = obj
                    .properties
                    .get("timezone_offset")
                    .map(crate::engine::operators::zval_get_long)
                    .unwrap_or(0);
                let tz_name = obj
                    .properties
                    .get("timezone_name")
                    .map(crate::engine::operators::zval_get_string)
                    .map(|s| s.as_str().to_string())
                    .unwrap_or_else(|| "UTC".to_string());
                // Apply timezone offset to the timestamp before formatting
                let dt =
                    crate::php::datetime::timestamp_to_datetime_struct((ts + tz_offset) as u64);
                let formatted = crate::php::datetime::format_datetime_tz(
                    fmt.as_str(),
                    &dt,
                    tz_offset,
                    &tz_name,
                );
                let result = Val::new(
                    PhpValue::String(Box::new(crate::engine::string::string_init(
                        &formatted, false,
                    ))),
                    PhpType::String,
                );
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, result);
                }
                return Some(Ok(ExecResult::Continue));
            }
            if mn == "getTimestamp" || mn == "getTimeStamp" {
                let ts = obj
                    .properties
                    .get("timestamp")
                    .map(clone_val)
                    .unwrap_or_else(|| Val::new(PhpValue::Long(0), PhpType::Long));
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, ts);
                }
                return Some(Ok(ExecResult::Continue));
            }
            if mn == "getTimezone" || mn == "getTimeZone" {
                let tz_name = obj
                    .properties
                    .get("timezone_name")
                    .map(crate::engine::operators::zval_get_string)
                    .map(|s| s.as_str().to_string())
                    .unwrap_or_else(|| "UTC".to_string());
                let mut tz_obj = crate::engine::types::PhpObject::new("DateTimeZone");
                tz_obj.properties.insert(
                    "name".to_string(),
                    Val::new(
                        PhpValue::String(Box::new(crate::engine::string::string_init(
                            &tz_name, false,
                        ))),
                        PhpType::String,
                    ),
                );
                let result = Val::new(PhpValue::Object(Box::new(tz_obj)), PhpType::Object);
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, result);
                }
                return Some(Ok(ExecResult::Continue));
            }
            if mn == "setTimezone" {
                let tz_name = args
                    .first()
                    .and_then(|v| {
                        if let PhpValue::Object(ref o) = v.value {
                            o.properties
                                .get("name")
                                .map(crate::engine::operators::zval_get_string)
                        } else {
                            Some(crate::engine::operators::zval_get_string(v))
                        }
                    })
                    .map(|s| s.as_str().to_string())
                    .unwrap_or_else(|| "UTC".to_string());
                let tz_offset = {
                    let ts = obj
                        .properties
                        .get("timestamp")
                        .map(crate::engine::operators::zval_get_long)
                        .unwrap_or(0);
                    crate::php::datetime::timezone_offset_at(&tz_name, ts)
                };
                let mut updated = clone_val(receiver);
                if let PhpValue::Object(ref mut o) = updated.value {
                    o.properties.insert(
                        "timezone_offset".to_string(),
                        Val::new(PhpValue::Long(tz_offset), PhpType::Long),
                    );
                    o.properties.insert(
                        "timezone_name".to_string(),
                        Val::new(
                            PhpValue::String(Box::new(crate::engine::string::string_init(
                                &tz_name, false,
                            ))),
                            PhpType::String,
                        ),
                    );
                }
                write_back(vm, receiver_slot, receiver_var, updated);
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, Val::new(PhpValue::Long(0), PhpType::Null));
                }
                return Some(Ok(ExecResult::Continue));
            }
            if mn == "diff" {
                // DateTime::diff(DateTime $other): DateInterval
                let ts1 = obj
                    .properties
                    .get("timestamp")
                    .map(crate::engine::operators::zval_get_long)
                    .unwrap_or(0);
                let ts2 = args
                    .first()
                    .and_then(|v| {
                        if let PhpValue::Object(ref o) = v.value {
                            o.properties.get("timestamp")
                        } else {
                            None
                        }
                    })
                    .map(crate::engine::operators::zval_get_long)
                    .unwrap_or(0);
                let (y, m, d, h, i, s, days, invert) = crate::php::datetime::compute_diff(ts1, ts2);
                let mut interval_obj = crate::engine::types::PhpObject::new("DateInterval");
                interval_obj
                    .properties
                    .insert("y".to_string(), Val::new(PhpValue::Long(y), PhpType::Long));
                interval_obj
                    .properties
                    .insert("m".to_string(), Val::new(PhpValue::Long(m), PhpType::Long));
                interval_obj
                    .properties
                    .insert("d".to_string(), Val::new(PhpValue::Long(d), PhpType::Long));
                interval_obj
                    .properties
                    .insert("h".to_string(), Val::new(PhpValue::Long(h), PhpType::Long));
                interval_obj
                    .properties
                    .insert("i".to_string(), Val::new(PhpValue::Long(i), PhpType::Long));
                interval_obj
                    .properties
                    .insert("s".to_string(), Val::new(PhpValue::Long(s), PhpType::Long));
                interval_obj.properties.insert(
                    "days".to_string(),
                    Val::new(PhpValue::Long(days), PhpType::Long),
                );
                interval_obj.properties.insert(
                    "invert".to_string(),
                    Val::new(PhpValue::Long(if invert { 1 } else { 0 }), PhpType::Long),
                );
                let result = Val::new(PhpValue::Object(Box::new(interval_obj)), PhpType::Object);
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, result);
                }
                return Some(Ok(ExecResult::Continue));
            }
        
        }
        if class_name == "DateTimeZone" {
            let (base, _names_base) = vm.call_arg_stack.pop().unwrap_or((0, 0));
            let args: Vec<Val> = vm.call_args.drain(base..).collect();
            let mn = method_name;
            if mn == "__construct" {
                let tz_name = args
                    .first()
                    .map(crate::engine::operators::zval_get_string)
                    .map(|s| s.as_str().to_string())
                    .unwrap_or_else(|| "UTC".to_string());
                let mut updated = clone_val(receiver);
                if let PhpValue::Object(ref mut o) = updated.value {
                    o.properties.insert(
                        "name".to_string(),
                        Val::new(
                            PhpValue::String(Box::new(crate::engine::string::string_init(
                                &tz_name, false,
                            ))),
                            PhpType::String,
                        ),
                    );
                }
                write_back(vm, receiver_slot, receiver_var, updated);
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, Val::new(PhpValue::Long(0), PhpType::Null));
                }
                return Some(Ok(ExecResult::Continue));
            }
            if mn == "getName" {
                let name = obj
                    .properties
                    .get("name")
                    .map(clone_val)
                    .unwrap_or_else(|| Val::new(PhpValue::Long(0), PhpType::Null));
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, name);
                }
                return Some(Ok(ExecResult::Continue));
            }
        
        }
        None
    }
}

pub static DATETIME: DatetimeHandler = DatetimeHandler;

/// Handler for the built-in class methods of this module.
pub struct DatetimeZoneHandler;

impl ClassMethods for DatetimeZoneHandler {
    fn class_names(&self) -> &'static [&'static str] {
        &["DateTimeZone"]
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

        if class_name == "DateTime" || class_name == "DateTimeImmutable" {
            let (base, _names_base) = vm.call_arg_stack.pop().unwrap_or((0, 0));
            let args: Vec<Val> = vm.call_args.drain(base..).collect();
            let mn = method_name;
            if mn == "__construct" {
                // DateTime constructor: parse time string, store timestamp
                let time_str = args
                    .first()
                    .map(crate::engine::operators::zval_get_string)
                    .unwrap_or_else(|| crate::engine::string::string_init("now", false));
                let ts = crate::php::datetime::parse_datetime_string(time_str.as_str())
                    .unwrap_or_else(|| {
                        std::time::SystemTime::now()
                            .duration_since(std::time::UNIX_EPOCH)
                            .map(|d| d.as_secs() as i64)
                            .unwrap_or(0)
                    });
                // Second argument: DateTimeZone object or timezone string
                let (tz_offset, tz_name) = if let Some(tz_arg) = args.get(1) {
                    if let PhpValue::Object(ref o) = tz_arg.value {
                        let name = o
                            .properties
                            .get("name")
                            .map(crate::engine::operators::zval_get_string)
                            .map(|s| s.as_str().to_string())
                            .unwrap_or_else(|| "UTC".to_string());
                        (crate::php::datetime::timezone_offset_at(&name, ts), name)
                    } else {
                        let name = crate::engine::operators::zval_get_string(tz_arg)
                            .as_str()
                            .to_string();
                        (crate::php::datetime::timezone_offset_at(&name, ts), name)
                    }
                } else {
                    (0, "UTC".to_string())
                };
                let mut updated = clone_val(receiver);
                if let PhpValue::Object(ref mut o) = updated.value {
                    o.properties.insert(
                        "timestamp".to_string(),
                        Val::new(PhpValue::Long(ts), PhpType::Long),
                    );
                    o.properties.insert(
                        "timezone_offset".to_string(),
                        Val::new(PhpValue::Long(tz_offset), PhpType::Long),
                    );
                    o.properties.insert(
                        "timezone_name".to_string(),
                        Val::new(
                            PhpValue::String(Box::new(crate::engine::string::string_init(
                                &tz_name, false,
                            ))),
                            PhpType::String,
                        ),
                    );
                }
                write_back(vm, receiver_slot, receiver_var, updated);
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, Val::new(PhpValue::Long(0), PhpType::Null));
                }
                return Some(Ok(ExecResult::Continue));
            }
            if mn == "format" {
                let fmt = args
                    .first()
                    .map(crate::engine::operators::zval_get_string)
                    .unwrap_or_else(|| crate::engine::string::string_init("", false));
                let ts = obj
                    .properties
                    .get("timestamp")
                    .map(crate::engine::operators::zval_get_long)
                    .unwrap_or(0);
                let tz_offset = obj
                    .properties
                    .get("timezone_offset")
                    .map(crate::engine::operators::zval_get_long)
                    .unwrap_or(0);
                let tz_name = obj
                    .properties
                    .get("timezone_name")
                    .map(crate::engine::operators::zval_get_string)
                    .map(|s| s.as_str().to_string())
                    .unwrap_or_else(|| "UTC".to_string());
                // Apply timezone offset to the timestamp before formatting
                let dt =
                    crate::php::datetime::timestamp_to_datetime_struct((ts + tz_offset) as u64);
                let formatted = crate::php::datetime::format_datetime_tz(
                    fmt.as_str(),
                    &dt,
                    tz_offset,
                    &tz_name,
                );
                let result = Val::new(
                    PhpValue::String(Box::new(crate::engine::string::string_init(
                        &formatted, false,
                    ))),
                    PhpType::String,
                );
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, result);
                }
                return Some(Ok(ExecResult::Continue));
            }
            if mn == "getTimestamp" || mn == "getTimeStamp" {
                let ts = obj
                    .properties
                    .get("timestamp")
                    .map(clone_val)
                    .unwrap_or_else(|| Val::new(PhpValue::Long(0), PhpType::Long));
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, ts);
                }
                return Some(Ok(ExecResult::Continue));
            }
            if mn == "getTimezone" || mn == "getTimeZone" {
                let tz_name = obj
                    .properties
                    .get("timezone_name")
                    .map(crate::engine::operators::zval_get_string)
                    .map(|s| s.as_str().to_string())
                    .unwrap_or_else(|| "UTC".to_string());
                let mut tz_obj = crate::engine::types::PhpObject::new("DateTimeZone");
                tz_obj.properties.insert(
                    "name".to_string(),
                    Val::new(
                        PhpValue::String(Box::new(crate::engine::string::string_init(
                            &tz_name, false,
                        ))),
                        PhpType::String,
                    ),
                );
                let result = Val::new(PhpValue::Object(Box::new(tz_obj)), PhpType::Object);
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, result);
                }
                return Some(Ok(ExecResult::Continue));
            }
            if mn == "setTimezone" {
                let tz_name = args
                    .first()
                    .and_then(|v| {
                        if let PhpValue::Object(ref o) = v.value {
                            o.properties
                                .get("name")
                                .map(crate::engine::operators::zval_get_string)
                        } else {
                            Some(crate::engine::operators::zval_get_string(v))
                        }
                    })
                    .map(|s| s.as_str().to_string())
                    .unwrap_or_else(|| "UTC".to_string());
                let tz_offset = {
                    let ts = obj
                        .properties
                        .get("timestamp")
                        .map(crate::engine::operators::zval_get_long)
                        .unwrap_or(0);
                    crate::php::datetime::timezone_offset_at(&tz_name, ts)
                };
                let mut updated = clone_val(receiver);
                if let PhpValue::Object(ref mut o) = updated.value {
                    o.properties.insert(
                        "timezone_offset".to_string(),
                        Val::new(PhpValue::Long(tz_offset), PhpType::Long),
                    );
                    o.properties.insert(
                        "timezone_name".to_string(),
                        Val::new(
                            PhpValue::String(Box::new(crate::engine::string::string_init(
                                &tz_name, false,
                            ))),
                            PhpType::String,
                        ),
                    );
                }
                write_back(vm, receiver_slot, receiver_var, updated);
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, Val::new(PhpValue::Long(0), PhpType::Null));
                }
                return Some(Ok(ExecResult::Continue));
            }
            if mn == "diff" {
                // DateTime::diff(DateTime $other): DateInterval
                let ts1 = obj
                    .properties
                    .get("timestamp")
                    .map(crate::engine::operators::zval_get_long)
                    .unwrap_or(0);
                let ts2 = args
                    .first()
                    .and_then(|v| {
                        if let PhpValue::Object(ref o) = v.value {
                            o.properties.get("timestamp")
                        } else {
                            None
                        }
                    })
                    .map(crate::engine::operators::zval_get_long)
                    .unwrap_or(0);
                let (y, m, d, h, i, s, days, invert) = crate::php::datetime::compute_diff(ts1, ts2);
                let mut interval_obj = crate::engine::types::PhpObject::new("DateInterval");
                interval_obj
                    .properties
                    .insert("y".to_string(), Val::new(PhpValue::Long(y), PhpType::Long));
                interval_obj
                    .properties
                    .insert("m".to_string(), Val::new(PhpValue::Long(m), PhpType::Long));
                interval_obj
                    .properties
                    .insert("d".to_string(), Val::new(PhpValue::Long(d), PhpType::Long));
                interval_obj
                    .properties
                    .insert("h".to_string(), Val::new(PhpValue::Long(h), PhpType::Long));
                interval_obj
                    .properties
                    .insert("i".to_string(), Val::new(PhpValue::Long(i), PhpType::Long));
                interval_obj
                    .properties
                    .insert("s".to_string(), Val::new(PhpValue::Long(s), PhpType::Long));
                interval_obj.properties.insert(
                    "days".to_string(),
                    Val::new(PhpValue::Long(days), PhpType::Long),
                );
                interval_obj.properties.insert(
                    "invert".to_string(),
                    Val::new(PhpValue::Long(if invert { 1 } else { 0 }), PhpType::Long),
                );
                let result = Val::new(PhpValue::Object(Box::new(interval_obj)), PhpType::Object);
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, result);
                }
                return Some(Ok(ExecResult::Continue));
            }
        
        }
        if class_name == "DateTimeZone" {
            let (base, _names_base) = vm.call_arg_stack.pop().unwrap_or((0, 0));
            let args: Vec<Val> = vm.call_args.drain(base..).collect();
            let mn = method_name;
            if mn == "__construct" {
                let tz_name = args
                    .first()
                    .map(crate::engine::operators::zval_get_string)
                    .map(|s| s.as_str().to_string())
                    .unwrap_or_else(|| "UTC".to_string());
                let mut updated = clone_val(receiver);
                if let PhpValue::Object(ref mut o) = updated.value {
                    o.properties.insert(
                        "name".to_string(),
                        Val::new(
                            PhpValue::String(Box::new(crate::engine::string::string_init(
                                &tz_name, false,
                            ))),
                            PhpType::String,
                        ),
                    );
                }
                write_back(vm, receiver_slot, receiver_var, updated);
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, Val::new(PhpValue::Long(0), PhpType::Null));
                }
                return Some(Ok(ExecResult::Continue));
            }
            if mn == "getName" {
                let name = obj
                    .properties
                    .get("name")
                    .map(clone_val)
                    .unwrap_or_else(|| Val::new(PhpValue::Long(0), PhpType::Null));
                if let Some(slot) = result_slot {
                    vm.set_temp(slot, name);
                }
                return Some(Ok(ExecResult::Continue));
            }
        
        }
        None
    }
}

pub static DATETIME_ZONE: DatetimeZoneHandler = DatetimeZoneHandler;
