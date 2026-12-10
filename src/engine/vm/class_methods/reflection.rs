//! Reflection class methods for the phprs VM.
//!
//! Part of the built-in class surface — see `super::ClassMethods`.

use super::{write_back, ClassMethods, MethodCall};
use crate::engine::types::{PhpType, PhpValue, Val};
use crate::engine::vm::execute_data::{ExecResult, clone_val};

/// Handler for the built-in method implementations of the reflection classes.
pub struct Handler;

impl ClassMethods for Handler {
    fn class_names(&self) -> &'static [&'static str] {
        &[
            "ReflectionClass",
            "ReflectionMethod",
            "ReflectionProperty",
            "ReflectionFunction",
            "ReflectionParameter",
        ]
    }

    fn call(&self, call: &mut MethodCall) -> Option<Result<ExecResult, String>> {
        let method_name = call.method;
        let receiver = call.receiver;
        let vm = &mut *call.vm;
        let receiver_slot = call.receiver_slot;
        let receiver_var = call.receiver_var;
        let result_slot = call.result_slot;
        let class_name = match &receiver.value {
            PhpValue::Object(o) => o.class_name.as_str(),
            _ => "",
        };

        let (base, _names_base) = vm.call_arg_stack.pop().unwrap_or((0, 0));
        let args: Vec<Val> = vm.call_args.drain(base..).collect();
        vm.called_class = Some(class_name.to_string());
        vm.set_var("this", clone_val(receiver));

        let ret = match class_name {
            "ReflectionClass" => crate::engine::vm::reflection::execute_reflection_class_method(
                method_name,
                &args,
                vm,
            ),
            "ReflectionMethod" => crate::engine::vm::reflection::execute_reflection_method(
                method_name,
                &args,
                vm,
            ),
            "ReflectionProperty" => crate::engine::vm::reflection::execute_reflection_property(
                method_name,
                &args,
                vm,
            ),
            "ReflectionFunction" => crate::engine::vm::reflection::execute_reflection_function(
                method_name,
                &args,
                vm,
            ),
            "ReflectionParameter" => crate::engine::vm::reflection::execute_reflection_parameter(
                method_name,
                &args,
                vm,
            ),
            _ => None,
        };

        // Copy modified $this back
        let this_val = vm.get_var("this");
        write_back(vm, receiver_slot, receiver_var, this_val);

        if let Some(slot) = result_slot {
            if let Some(val) = ret {
                vm.set_temp(slot, val);
            } else {
                vm.set_temp(slot, Val::new(PhpValue::Long(0), PhpType::Null));
            }
        }
        Some(Ok(ExecResult::Continue))
    }
}

pub static REFLECTION: Handler = Handler;
