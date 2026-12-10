//! `SimpleXMLElement` methods for the phprs VM.
//!
//! Part of the built-in class surface — see `super::ClassMethods`.

use super::{write_back, ClassMethods, MethodCall};
use crate::engine::string::string_init;
use crate::engine::types::{PhpArray, PhpType, PhpValue, Val};
use crate::engine::vm::execute_data::ExecResult;

/// Handler for the built-in class methods of this module.
pub struct SimpleXmlHandler;

impl ClassMethods for SimpleXmlHandler {
    fn class_names(&self) -> &'static [&'static str] {
        &["SimpleXMLElement"]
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
        let _class_name = obj.class_name.as_str();

            let (base, _names_base) = vm.call_arg_stack.pop().unwrap_or((0, 0));
            let args: Vec<Val> = vm.call_args.drain(base..).collect();
            let mn = method_name;

            if mn == "__construct" {
                // Parse XML string and populate object properties
                let xml_str = args
                    .first()
                    .map(crate::engine::operators::zval_get_string)
                    .unwrap_or_else(|| string_init("", false));
                if let Ok(node) = crate::php::xml::parse_xml(xml_str.as_str()) {
                    let mut updated = crate::engine::types::PhpObject::new("SimpleXMLElement");
                    updated.properties.insert(
                        "__name".to_string(),
                        Val::new(
                            PhpValue::String(Box::new(string_init(&node.name, false))),
                            PhpType::String,
                        ),
                    );
                    if !node.text.is_empty() {
                        updated.properties.insert(
                            "__text".to_string(),
                            Val::new(
                                PhpValue::String(Box::new(string_init(&node.text, false))),
                                PhpType::String,
                            ),
                        );
                    }
                    for (k, v) in &node.attributes {
                        let key = format!("@{k}");
                        updated.properties.insert(
                            key,
                            Val::new(
                                PhpValue::String(Box::new(string_init(v, false))),
                                PhpType::String,
                            ),
                        );
                    }
                    let mut child_map: std::collections::HashMap<
                        String,
                        Vec<&crate::php::xml::XmlNode>,
                    > = std::collections::HashMap::new();
                    for child in &node.children {
                        child_map.entry(child.name.clone()).or_default().push(child);
                    }
                    for (name, children) in child_map {
                        if children.len() == 1 {
                            updated
                                .properties
                                .insert(name, simplexml_node_to_val(children[0]));
                        } else {
                            let mut arr = PhpArray::new();
                            for (i, child) in children.iter().enumerate() {
                                let _ = crate::engine::hash::hash_add_or_update(
                                    &mut arr,
                                    None,
                                    i as u64,
                                    simplexml_node_to_val(child),
                                    0,
                                );
                            }
                            updated.properties.insert(
                                name,
                                Val::new(PhpValue::Array(Box::new(arr)), PhpType::Array),
                            );
                        }
                    }
                    let result = Val::new(PhpValue::Object(Box::new(updated)), PhpType::Object);
                    write_back(vm, receiver_slot, receiver_var, result);
                }
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "asXML" || mn == "saveXML" {
                // Serialize the object back to XML
                let xml = simplexml_object_to_string(obj);
                if let Some(slot) = result_slot {
                    vm.set_temp(
                        slot,
                        Val::new(
                            PhpValue::String(Box::new(crate::engine::string::string_init(
                                &xml, false,
                            ))),
                            PhpType::String,
                        ),
                    );
                }
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "getName" {
                // Return the element name (stored in __name property or class hint)
                let name = obj
                    .properties
                    .get("__name")
                    .map(crate::engine::operators::zval_get_string)
                    .unwrap_or_else(|| crate::engine::string::string_init("", false));
                if let Some(slot) = result_slot {
                    vm.set_temp(
                        slot,
                        Val::new(PhpValue::String(Box::new(name)), PhpType::String),
                    );
                }
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "__toString" {
                let text = obj
                    .properties
                    .get("__text")
                    .map(crate::engine::operators::zval_get_string)
                    .unwrap_or_else(|| crate::engine::string::string_init("", false));
                if let Some(slot) = result_slot {
                    vm.set_temp(
                        slot,
                        Val::new(PhpValue::String(Box::new(text)), PhpType::String),
                    );
                }
                return Some(Ok(ExecResult::Continue));
            }

            if mn == "count" {
                // Count child elements
                let count = obj
                    .properties
                    .iter()
                    .filter(|(k, _)| !k.starts_with('@') && !k.starts_with("__"))
                    .count();
                if let Some(slot) = result_slot {
                    vm
                        .set_temp(slot, Val::new(PhpValue::Long(count as i64), PhpType::Long));
                }
                return Some(Ok(ExecResult::Continue));
            }
        
        None
    }
}

pub static SIMPLE_XML: SimpleXmlHandler = SimpleXmlHandler;
pub(super) fn simplexml_object_to_string(obj: &crate::engine::types::PhpObject) -> String {
    fn serialize_obj(o: &crate::engine::types::PhpObject, indent: usize) -> String {
        let pad = "  ".repeat(indent);
        let name = o
            .properties
            .get("__name")
            .map(|v| {
                crate::engine::operators::zval_get_string(v)
                    .as_str()
                    .to_string()
            })
            .unwrap_or_else(|| "root".to_string());
        let text = o
            .properties
            .get("__text")
            .map(|v| {
                crate::engine::operators::zval_get_string(v)
                    .as_str()
                    .to_string()
            })
            .unwrap_or_default();
        let mut attrs = String::new();
        let mut children = String::new();
        for (k, v) in &o.properties {
            if let Some(attr_name) = k.strip_prefix('@') {
                let val_str = crate::engine::operators::zval_get_string(v)
                    .as_str()
                    .to_string();
                attrs.push_str(&format!(" {attr_name}=\"{val_str}\""));
            } else if !k.starts_with("__") {
                if let PhpValue::Object(child) = &v.value {
                    children.push_str(&serialize_obj(child, indent + 1));
                    children.push('\n');
                } else if let PhpValue::Array(arr) = &v.value {
                    for bucket in &arr.ar_data {
                        if let PhpValue::Object(child) = &bucket.val.value {
                            children.push_str(&serialize_obj(child, indent + 1));
                            children.push('\n');
                        }
                    }
                }
            }
        }
        if children.is_empty() && text.is_empty() {
            format!("{pad}<{name}{attrs} />")
        } else if children.is_empty() {
            format!("{pad}<{name}{attrs}>{text}</{name}>")
        } else {
            format!("{pad}<{name}{attrs}>\n{children}{pad}</{name}>")
        }
    }
    serialize_obj(obj, 0)
}

/// Convert an XmlNode to a SimpleXMLElement Val.
pub(super) fn simplexml_node_to_val(node: &crate::php::xml::XmlNode) -> Val {
    let mut obj = crate::engine::types::PhpObject::new("SimpleXMLElement");
    obj.properties.insert(
        "__name".to_string(),
        Val::new(
            PhpValue::String(Box::new(string_init(&node.name, false))),
            PhpType::String,
        ),
    );
    if !node.text.is_empty() {
        obj.properties.insert(
            "__text".to_string(),
            Val::new(
                PhpValue::String(Box::new(string_init(&node.text, false))),
                PhpType::String,
            ),
        );
    }
    for (k, v) in &node.attributes {
        let key = format!("@{k}");
        obj.properties.insert(
            key,
            Val::new(
                PhpValue::String(Box::new(string_init(v, false))),
                PhpType::String,
            ),
        );
    }
    let mut child_map: std::collections::HashMap<String, Vec<&crate::php::xml::XmlNode>> =
        std::collections::HashMap::new();
    for child in &node.children {
        child_map.entry(child.name.clone()).or_default().push(child);
    }
    for (name, children) in child_map {
        if children.len() == 1 {
            obj.properties
                .insert(name, simplexml_node_to_val(children[0]));
        } else {
            let mut arr = PhpArray::new();
            for (i, child) in children.iter().enumerate() {
                let _ = crate::engine::hash::hash_add_or_update(
                    &mut arr,
                    None,
                    i as u64,
                    simplexml_node_to_val(child),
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
