//! Execution context and operand resolution helpers

use crate::engine::facade::{StdValFactory, ValFactory};
use crate::engine::types::{PhpType, PhpValue, Val};

/// Sentinel type for temp var / variable references in operands.
/// When an operand's type is `Undef` and value is `Long(n)`, it refers to temp_vars[n].
/// When an operand's type is `Undef` and value is `String(name)`, it refers to symbol_table[name].
pub(crate) const TEMP_VAR_TYPE: PhpType = PhpType::Undef;

/// Create a Val that references a temp var slot
pub fn temp_var_ref(index: u32) -> Val {
    Val::new(PhpValue::Long(index as i64), TEMP_VAR_TYPE)
}

/// Create a Val that references a named variable ($name)
pub fn var_ref(name: &str) -> Val {
    let clean = name.strip_prefix('$').unwrap_or(name);
    Val::new(
        PhpValue::String(Box::new(crate::engine::string::string_init(clean, false))),
        TEMP_VAR_TYPE,
    )
}

/// Check if a Val is a temp var reference
pub(crate) fn is_temp_ref(z: &Val) -> bool {
    z.get_type() == TEMP_VAR_TYPE && matches!(z.value, PhpValue::Long(_))
}

/// Check if a Val is a named variable reference
pub(crate) fn is_var_ref(z: &Val) -> bool {
    z.get_type() == TEMP_VAR_TYPE && matches!(z.value, PhpValue::String(_))
}

/// Resolve an operand: if it's a temp var ref, look up in temp_vars;
/// if it's a variable ref, look up in symbol_table; if it's a constant identifier,
/// look up in constants; otherwise return literal.
pub(crate) fn resolve_operand(operand: &Val, execute_data: &ExecuteData) -> Val {
    if is_temp_ref(operand)
        && let PhpValue::Long(idx) = &operand.value
    {
        return execute_data.get_temp(*idx as usize);
    }
    if is_var_ref(operand)
        && let PhpValue::String(name) = &operand.value
    {
        let n = name.as_str();
        let clean = n.strip_prefix('$').unwrap_or(n);
        return execute_data.get_var(clean);
    }
    // Bare identifier constants are emitted as ConstantAst (not real string literals)
    if operand.get_type() == PhpType::ConstantAst
        && let PhpValue::String(name) = &operand.value
    {
        let name_str = name.as_str();
        if let Some(v) = execute_data.constants.get(name_str) {
            return clone_val(v);
        }
        // PHP legacy: undefined constant name becomes a string of that name
        return Val::new(
            PhpValue::String(Box::new(crate::engine::string::string_init(
                name_str, false,
            ))),
            PhpType::String,
        );
    }
    clone_val(operand)
}

/// Get the result temp var index from an op's result field
pub(crate) fn result_slot(op: &super::opcodes::Op) -> Option<usize> {
    if is_temp_ref(&op.result)
        && let PhpValue::Long(idx) = &op.result.value
    {
        return Some(*idx as usize);
    }
    None
}

/// Helper function to clone a Val
pub(crate) fn clone_val(source: &Val) -> Val {
    StdValFactory::clone_val(source)
}

/// Result of opcode execution
pub enum ExecResult {
    Continue,
    Jump(u32),
    Return(Val),
}

/// Execution context for PHP scripts
#[derive(Debug)]
pub struct ExecuteData {
    /// The op array of the frame currently executing.
    ///
    /// Shared (`Arc`) so installing it into a frame is a refcount bump
    /// rather than a deep copy of every opcode operand — the exception
    /// dispatcher needs it to locate `catch`/`finally` handlers.
    pub op_array: Option<std::sync::Arc<super::opcodes::OpArray>>,
    pub current_op: usize,
    pub symbol_table: Option<crate::engine::types::PhpArray>,
    pub function_table: Option<std::sync::Arc<dyn std::any::Any + Send + Sync>>,
    pub temp_vars: Vec<Val>,
    pub call_args: Vec<Val>,
    pub call_arg_names: Vec<Option<String>>,
    pub included_files: std::collections::HashSet<String>,
    pub class_table: std::collections::HashMap<String, crate::engine::types::ClassEntry>,
    /// Constants defined by define() (shared across includes)
    pub constants: std::collections::HashMap<String, Val>,
    /// Directory of the script currently being executed (for resolving relative include paths)
    pub current_script_dir: Option<String>,
    /// If set by exit()/die(), script should terminate with this code
    pub exit_requested: Option<i64>,
    /// Error handler function name (set by set_error_handler())
    pub error_handler: Option<String>,
    /// Exception handler function name (set by set_exception_handler())
    pub exception_handler: Option<String>,
    /// Shutdown function names (registered by register_shutdown_function())
    pub shutdown_functions: Vec<String>,
    /// Re-entrancy depth of `execute_ex` (includes recurse through it).
    /// Shutdown functions fire only when the outermost frame unwinds.
    pub vm_depth: usize,
    /// Closure captures by closure function name: populated by `BindCapture`
    /// ops at closure creation time, read when the closure is invoked to bind
    /// the capture variables. Keyed by name (not instance) — closures created
    /// in a loop overwrite each other's captures, a documented deviation.
    pub closure_captures: std::collections::HashMap<String, std::collections::HashMap<String, crate::engine::types::Val>>,
    /// Late static binding: the class that was actually called (for static:: resolution)
    pub called_class: Option<String>,
    /// Stack for nested function call argument tracking (InitFCall pushes, DoFCall pops)
    pub call_arg_stack: Vec<(usize, usize)>,
    /// Parallel to call_args: true when argument was passed by variable reference
    pub call_arg_by_ref: Vec<bool>,
    /// Caller scope for pass-by-reference parameters during UDF execution
    pub ref_caller_scope: Option<crate::engine::types::PhpArray>,
    /// Maps callee ref-parameter name → caller variable name
    pub ref_param_bindings: std::collections::HashMap<String, String>,
    /// SPL autoload function names (registered by spl_autoload_register())
    pub autoload_functions: Vec<String>,
    /// Temp slot for foreach key when iterating `as $key => $value` (set by FeReset).
    /// Foreach key slots keyed by iterator slot: each loop's FeFetch looks up
    /// its own iterator slot, so nested foreach loops cannot clobber each
    /// other (a single global slot was overwritten by inner loops and never
    /// restored — outer keys froze). Recursive frames reuse identical slot
    /// numbers from the same op array, making collisions value-identical.
    pub fe_key_slots: std::collections::HashMap<usize, u32>,
    /// Script-level globals snapshot (shared across function calls).
    pub global_script_table: Option<crate::engine::types::PhpArray>,
    /// Names imported via `global $name` in the current function scope.
    pub global_imports: std::collections::HashSet<String>,
    /// Session active for this request.
    pub session_active: bool,
    /// Current session id (empty until started or set via cookie).
    pub session_id: String,
    /// Session cookie/name (default PHPSESSID).
    pub session_name: String,
    /// Stack of active `try` regions: `(TryCatchBegin opcode index, op_array filename)`
    /// pairs. Pushed by TryCatchBegin, popped by TryCatchEnd (normal exit) or by
    /// Throw while searching for a matching catch. The filename disambiguates
    /// entries across frames so dispatch only considers catches in the current
    /// op_array.
    pub try_stack: Vec<(usize, Option<String>)>,
    /// The currently in-flight uncaught exception object (set by Throw until a
    /// catch claims it).
    pub pending_exception: Option<Val>,
    /// Set by `Fiber::suspend()` to break out of `execute_ex_returning`.
    /// Cleared by the fiber dispatch code after saving the fiber frame.
    pub fiber_suspend_requested: Option<Val>,
    /// Saved fiber execution frames, indexed by the `__frame_index` property
    /// on Fiber objects. Only one fiber can run at a time (synchronous VM).
    pub fiber_frames: Vec<FiberFrame>,
    /// Set by the `Yield` opcode to break out of `execute_ex_returning` with
    /// the yielded value. Cleared by the generator dispatch code after saving.
    pub generator_yield_requested: Option<Val>,
    /// The key accompanying a `Yield` opcode (null for auto-increment keys).
    pub generator_yield_key: Option<Val>,
}

/// Captured VM state for a suspended Fiber, allowing resume to continue
/// execution from the point of suspension.
#[derive(Debug)]
pub struct FiberFrame {
    pub op_array: std::sync::Arc<super::opcodes::OpArray>,
    pub current_op: usize,
    pub temp_vars: Vec<Val>,
    pub symbol_table: Option<crate::engine::types::PhpArray>,
    pub call_args: Vec<Val>,
    pub call_arg_stack: Vec<(usize, usize)>,
    pub call_arg_names: Vec<Option<String>>,
    pub call_arg_by_ref: Vec<bool>,
    pub ref_caller_scope: Option<crate::engine::types::PhpArray>,
    pub ref_param_bindings: std::collections::HashMap<String, String>,
    pub global_imports: std::collections::HashSet<String>,
    pub try_stack: Vec<(usize, Option<String>)>,
}

impl Default for ExecuteData {
    fn default() -> Self {
        Self::new()
    }
}

impl ExecuteData {
    pub fn new() -> Self {
        let mut ed = Self {
            op_array: None,
            current_op: 0,
            symbol_table: Some(crate::engine::types::PhpArray::new()),
            function_table: None,
            temp_vars: Vec::new(),
            call_args: Vec::new(),
            call_arg_names: Vec::new(),
            included_files: std::collections::HashSet::new(),
            class_table: std::collections::HashMap::new(),
            constants: std::collections::HashMap::new(),
            current_script_dir: None,
            exit_requested: None,
            error_handler: None,
            exception_handler: None,
            shutdown_functions: Vec::new(),
            vm_depth: 0,
            closure_captures: std::collections::HashMap::new(),
            called_class: None,
            call_arg_stack: Vec::new(),
            call_arg_by_ref: Vec::new(),
            ref_caller_scope: None,
            ref_param_bindings: std::collections::HashMap::new(),
            autoload_functions: Vec::new(),
            fe_key_slots: std::collections::HashMap::new(),
            global_script_table: None,
            global_imports: std::collections::HashSet::new(),
            session_active: false,
            session_id: String::new(),
            session_name: String::new(),
            try_stack: Vec::new(),
            pending_exception: None,
            fiber_suspend_requested: None,
            fiber_frames: Vec::new(),
            generator_yield_requested: None,
            generator_yield_key: None,
        };
        ed.register_reflection_classes();
        ed
    }

    /// Register built-in reflection classes
    pub fn register_reflection_classes(&mut self) {
        crate::engine::vm::reflection::register_reflection_classes(self);
    }

    /// Ensure temp_vars has at least `n` slots
    pub fn ensure_temp_slots(&mut self, n: usize) {
        if self.temp_vars.len() < n {
            self.temp_vars
                .resize_with(n, || Val::new(PhpValue::Long(0), PhpType::Null));
        }
    }

    /// Get a temp var value (clone)
    pub fn get_temp(&self, index: usize) -> Val {
        self.temp_vars
            .get(index)
            .map(clone_val)
            .unwrap_or_else(|| Val::new(PhpValue::Long(0), PhpType::Null))
    }

    /// Set a temp var value
    pub fn set_temp(&mut self, index: usize, val: Val) {
        if index >= self.temp_vars.len() {
            self.ensure_temp_slots(index + 1);
        }
        self.temp_vars[index] = val;
    }

    /// Look up a variable by name in the symbol table
    pub fn get_var(&self, name: &str) -> Val {
        if let Some(caller_var) = self.ref_param_bindings.get(name) {
            if let Some(val) = self
                .ref_caller_scope
                .as_ref()
                .and_then(|scope| crate::engine::hash::hash_find_str(scope, caller_var))
            {
                return clone_val(val);
            }
            return Val::new(PhpValue::Long(0), PhpType::Null);
        }
        if self.global_imports.contains(name) {
            if let Some(val) = self
                .global_script_table
                .as_ref()
                .and_then(|global| crate::engine::hash::hash_find_str(global, name))
            {
                return clone_val(val);
            }
            return Val::new(PhpValue::Long(0), PhpType::Null);
        }
        if let Some(val) = self
            .symbol_table
            .as_ref()
            .and_then(|st| crate::engine::hash::hash_find_str(st, name))
        {
            return clone_val(val);
        }
        Val::new(PhpValue::Long(0), PhpType::Null)
    }

    /// Set a variable in the symbol table
    pub fn set_var(&mut self, name: &str, val: Val) {
        if let Some(caller_var) = self.ref_param_bindings.get(name).cloned() {
            if let Some(ref mut scope) = self.ref_caller_scope {
                let key = crate::engine::string::string_init(&caller_var, false);
                let key_box = Box::new(key);
                let _ = crate::engine::hash::hash_add_or_update(scope, Some(&*key_box), 0, val, 0);
            }
            return;
        }
        if self.global_imports.contains(name) {
            self.ensure_global_script_table();
            if let Some(ref mut global) = self.global_script_table {
                let key = crate::engine::string::string_init(name, false);
                let key_box = Box::new(key);
                let _ = crate::engine::hash::hash_add_or_update(global, Some(&*key_box), 0, val, 0);
            }
            return;
        }
        if let Some(ref mut st) = self.symbol_table {
            let key = crate::engine::string::string_init(name, false);
            let key_box = Box::new(key);
            let _ = crate::engine::hash::hash_add_or_update(st, Some(&*key_box), 0, val, 0);
        }
    }

    /// Remove a variable from the symbol table (PHP `unset($var)`).
    /// Mirrors `set_var`'s scope resolution: ref-param bindings, globals, local.
    pub fn unset_var(&mut self, name: &str) {
        if let Some(caller_var) = self.ref_param_bindings.get(name).cloned() {
            if let Some(ref mut scope) = self.ref_caller_scope {
                let key = crate::engine::string::string_init(&caller_var, false);
                let _ = crate::engine::hash::hash_del(scope, &key);
            }
            return;
        }
        if self.global_imports.contains(name) {
            self.ensure_global_script_table();
            if let Some(ref mut global) = self.global_script_table {
                let key = crate::engine::string::string_init(name, false);
                let _ = crate::engine::hash::hash_del(global, &key);
            }
            return;
        }
        if let Some(ref mut st) = self.symbol_table {
            let key = crate::engine::string::string_init(name, false);
            let _ = crate::engine::hash::hash_del(st, &key);
        }
    }

    /// Ensure the script-global table exists (lazy init from current symbol table).
    fn ensure_global_script_table(&mut self) {
        if self.global_script_table.is_none() {
            if let Some(ref st) = self.symbol_table {
                self.global_script_table = Some(Self::clone_php_array(st));
            } else {
                self.global_script_table = Some(crate::engine::types::PhpArray::new());
            }
        }
    }

    /// Import a script-global variable into the current function scope.
    pub fn bind_global(&mut self, name: &str) {
        self.ensure_global_script_table();
        self.global_imports.insert(name.to_string());
    }

    /// Merge imported globals back into the caller symbol table on function return.
    pub fn merge_globals_into(&self, outer: &mut crate::engine::types::PhpArray) {
        if let Some(ref global) = self.global_script_table {
            for name in &self.global_imports {
                let key = crate::engine::string::string_init(name, false);
                if let Some(val) = crate::engine::hash::hash_find(global, &key) {
                    let key_box = Box::new(key);
                    let _ = crate::engine::hash::hash_add_or_update(
                        outer,
                        Some(&*key_box),
                        0,
                        clone_val(val),
                        0,
                    );
                }
            }
        }
    }

    /// Clone a PHP array (shallow copy of elements).
    pub fn clone_php_array(arr: &crate::engine::types::PhpArray) -> crate::engine::types::PhpArray {
        let mut copy = crate::engine::types::PhpArray::new();
        for bucket in &arr.ar_data {
            let val = clone_val(&bucket.val);
            if let Some(ref key) = bucket.key {
                let _ = crate::engine::hash::hash_add_or_update(
                    &mut copy,
                    Some(key.as_ref()),
                    bucket.h,
                    val,
                    0,
                );
            } else {
                let _ = crate::engine::hash::hash_add_or_update(&mut copy, None, bucket.h, val, 0);
            }
        }
        copy
    }

    /// Remove a variable from the symbol table
    pub fn remove_var(&mut self, name: &str) {
        if let Some(ref mut st) = self.symbol_table {
            let key = crate::engine::string::string_init(name, false);
            let _ = crate::engine::hash::hash_del(st, &key);
        }
    }

    /// Mutable access to the value bound to a variable name in the current
    /// scope.
    ///
    /// Mirrors [`ExecuteData::get_var`]`'s scope resolution: by-reference
    /// parameters resolve to the caller's scope, `global` imports to the
    /// script-global table, everything else to the local symbol table.
    ///
    /// Returns `None` when the variable does not exist.
    pub fn var_value_mut(&mut self, name: &str) -> Option<&mut Val> {
        if let Some(caller_var) = self.ref_param_bindings.get(name).cloned() {
            let scope = self.ref_caller_scope.as_mut()?;
            return crate::engine::hash::hash_find_str_mut(scope, &caller_var);
        }
        if self.global_imports.contains(name) {
            let global = self.global_script_table.as_mut()?;
            return crate::engine::hash::hash_find_str_mut(global, name);
        }
        let st = self.symbol_table.as_mut()?;
        crate::engine::hash::hash_find_str_mut(st, name)
    }

    /// Borrow the value stored in the scope slot designated by `operand`.
    ///
    /// `operand` is a temp-var reference, a variable reference, or — as
    /// `AssignDim` encodes it — a plain string holding the container
    /// variable's name. Returns `None` when the operand does not name a
    /// scope slot.
    ///
    /// Handlers use this to read or update a container **in place**: going
    /// through [`resolve_operand`] copies the whole array, which turns
    /// `for (...) { $a[$k] = $v; }` into O(n²).
    pub fn scope_value_mut(&mut self, operand: &Val) -> Option<&mut Val> {
        if is_temp_ref(operand)
            && let PhpValue::Long(idx) = &operand.value
        {
            return self.temp_vars.get_mut(*idx as usize);
        }
        if let PhpValue::String(name) = &operand.value {
            let n = name.as_str();
            let clean = n.strip_prefix('$').unwrap_or(n).to_string();
            return self.var_value_mut(&clean);
        }
        None
    }

    /// Read-only variant of [`ExecuteData::scope_value_mut`].
    pub fn scope_value_ref(&self, operand: &Val) -> Option<&Val> {
        if is_temp_ref(operand)
            && let PhpValue::Long(idx) = &operand.value
        {
            return self.temp_vars.get(*idx as usize);
        }
        if is_var_ref(operand)
            && let PhpValue::String(name) = &operand.value
        {
            let n = name.as_str();
            let clean = n.strip_prefix('$').unwrap_or(n);
            if let Some(caller_var) = self.ref_param_bindings.get(clean) {
                let scope = self.ref_caller_scope.as_ref()?;
                return crate::engine::hash::hash_find_str(scope, caller_var);
            }
            if self.global_imports.contains(clean) {
                let global = self.global_script_table.as_ref()?;
                return crate::engine::hash::hash_find_str(global, clean);
            }
            let st = self.symbol_table.as_ref()?;
            return crate::engine::hash::hash_find_str(st, clean);
        }
        None
    }
}
