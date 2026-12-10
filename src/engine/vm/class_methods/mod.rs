//! Built-in class method dispatch.
//!
//! Every built-in PHP class (`DateTime`, `Generator`, `Fiber`, `ArrayObject`,
//! `SplStack`, `PDO`, …) is implemented in its own module behind the
//! [`ClassMethods`] interface. The VM does not know which module handles a
//! class; it asks the registry, and a handler answers only for the classes
//! it owns.
//!
//! The interface is deliberately small. A handler receives a [`MethodCall`]
//! — the method name, the receiver, the arguments, the VM state and the two
//! result slots — and returns:
//!
//! * `None` — "this class does not implement that method"; the VM falls
//!   through to the next candidate (and eventually reports an undefined
//!   method),
//! * `Some(Ok(ExecResult::…))` — the method was handled.
//!
//! Handlers never see the `Op` they were invoked from, the internals of the
//! dispatch table, or any other engine module's private state.

mod array_iterator;
mod datetime;
mod directory_iterator;
mod fiber;
mod generator;
mod pdo;
mod reflection;
mod simplexml;
mod spl_file;
mod spl_heap;
mod spl_stack;

use super::execute_data::{ExecResult, ExecuteData};
use crate::engine::types::{PhpObject, PhpType, PhpValue, Val};

/// The context of one built-in class method call.
///
/// This is the *entire* interface between the VM and a built-in class.
pub struct MethodCall<'a> {
    /// Name of the method being invoked.
    pub method: &'a str,
    /// The receiver (`$this`), as the VM holds it.
    pub receiver: &'a Val,
    /// VM state (symbol table, temp slots, class table, …).
    pub vm: &'a mut ExecuteData,
    /// Temp slot holding the receiver — the write-back target when a handler
    /// replaces the receiver with a mutated copy.
    pub receiver_slot: Option<usize>,
    /// Variable the receiver is bound to, when the receiver came from a
    /// variable rather than a temp slot. Used for the same write-back.
    pub receiver_var: Option<&'a str>,
    /// Temp slot that receives the method's return value.
    pub result_slot: Option<usize>,
}

impl MethodCall<'_> {
    /// The receiver as an object, when it is one.
    pub fn object(&self) -> Option<&PhpObject> {
        match &self.receiver.value {
            PhpValue::Object(obj) => Some(obj),
            _ => None,
        }
    }

    /// The receiver's class name (empty when the receiver is not an object).
    pub fn class_name(&self) -> &str {
        match &self.receiver.value {
            PhpValue::Object(obj) => obj.class_name.as_str(),
            _ => "",
        }
    }

    /// A `null` value, for methods that return nothing.
    pub fn null() -> Val {
        Val::new(PhpValue::Long(0), PhpType::Null)
    }
}

/// Write an updated receiver back to where it came from.
///
/// Mirrors the VM's write-back paths exactly: a receiver that lives in a
/// temp slot is written to the slot, one bound to a variable is written to
/// the variable.
pub fn write_back(vm: &mut ExecuteData, slot: Option<usize>, var: Option<&str>, updated: Val) {
    if let Some(slot) = slot {
        vm.set_temp(slot, updated);
    } else if let Some(name) = var {
        let clean = name.strip_prefix('$').unwrap_or(name);
        vm.set_var(clean, updated);
    }
}

/// Write an updated receiver back to the temp slot it came from.
///
/// Used by handlers whose receiver is always a temp slot.
pub fn write_back_to_slot(vm: &mut ExecuteData, slot: Option<usize>, updated: Val) {
    if let Some(slot) = slot {
        vm.set_temp(slot, updated);
    }
}

/// Write an updated receiver back to the variable it is bound to.
///
/// Used by handlers whose receiver is always a variable.
pub fn write_back_to_variable(vm: &mut ExecuteData, var: Option<&str>, updated: Val) {
    if let Some(name) = var {
        let clean = name.strip_prefix('$').unwrap_or(name);
        vm.set_var(clean, updated);
    }
}

/// A built-in class's method dispatcher.
///
/// One implementation per built-in class (or a family of closely related
/// classes, e.g. `SplStack`/`SplQueue`).
pub trait ClassMethods: Send + Sync {
    /// The class names this handler owns.
    fn class_names(&self) -> &'static [&'static str];

    /// Handle a method call.
    ///
    /// Returns `None` when the requested method is not implemented by this
    /// class, so the dispatcher can fall through.
    fn call(&self, call: &mut MethodCall) -> Option<Result<ExecResult, String>>;
}

/// Every built-in class handler, in dispatch order.
static HANDLERS: &[&dyn ClassMethods] = &[
    &datetime::DATETIME,
    &datetime::DATETIME_ZONE,
    &generator::GENERATOR,
    &fiber::FIBER,
    &array_iterator::ARRAY_ITERATOR,
    &spl_stack::SPL_STACK,
    &directory_iterator::DIRECTORY_ITERATOR,
    &spl_heap::SPL_HEAP,
    &spl_file::SPL_FILE,
    &simplexml::SIMPLE_XML,
    &pdo::PDO,
    &pdo::PDO_STATEMENT,
    &reflection::REFLECTION,
];

/// Try to handle a method call on a built-in class.
///
/// Returns `None` when no built-in class claims the receiver — the caller
/// then reports an undefined method.
pub fn dispatch(call: &mut MethodCall) -> Option<Result<ExecResult, String>> {
    // Copy the shared reference out of the context so the class name is not
    // borrowed from `call` while the handler needs `&mut call`.
    let receiver: &Val = call.receiver;
    let class_name = match &receiver.value {
        PhpValue::Object(obj) => obj.class_name.as_str(),
        _ => "",
    };
    for handler in HANDLERS {
        if handler.class_names().contains(&class_name) {
            return handler.call(call);
        }
    }
    None
}

/// Names of every class with a built-in method implementation.
///
/// Used by `class_exists()` and the reflection layer.
pub fn builtin_class_names() -> impl Iterator<Item = &'static str> {
    HANDLERS.iter().flat_map(|h| h.class_names().iter().copied())
}
