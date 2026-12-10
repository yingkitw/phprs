//! Function Table
//!
//! Manages storage and lookup of compiled functions

use crate::engine::vm::OpArray;
use std::collections::HashMap;
use std::sync::Arc;

/// Function table for storing compiled functions
///
/// Compiled op arrays are stored behind an `Arc` so that calling a function
/// does not have to copy its op array: the VM installs the caller's op array
/// into the frame with a refcount bump.
#[derive(Debug, Clone)]
pub struct FunctionTable {
    functions: HashMap<String, Arc<OpArray>>,
}

impl FunctionTable {
    pub fn new() -> Self {
        Self {
            functions: HashMap::new(),
        }
    }

    /// Store a function in the table
    /// Function names are stored in lowercase for case-insensitive lookup
    pub fn store_function(&mut self, name: &str, op_array: OpArray) {
        let lower_name = name.to_lowercase();
        self.functions.insert(lower_name, Arc::new(op_array));
    }

    /// Look up a function by name (case-insensitive)
    pub fn lookup_function(&self, name: &str) -> Option<&Arc<OpArray>> {
        // Names are stored lowercased. Avoid allocating a lowercased copy
        // for the common case where the caller already spells it that way.
        if name.bytes().any(|b| b.is_ascii_uppercase()) {
            self.functions.get(&name.to_lowercase())
        } else {
            self.functions.get(name)
        }
    }

    /// Check if a function exists
    pub fn has_function(&self, name: &str) -> bool {
        let lower_name = name.to_lowercase();
        self.functions.contains_key(&lower_name)
    }

    /// Get all function names
    pub fn get_function_names(&self) -> Vec<String> {
        self.functions.keys().cloned().collect()
    }

    /// Merge functions from another table (existing names are kept).
    pub fn merge(&mut self, mut other: FunctionTable) {
        for (name, op_array) in other.functions.drain() {
            self.functions.entry(name).or_insert(op_array);
        }
    }

    /// Apply an in-place transform to every stored function/closure op array.
    pub fn for_each_op_array_mut(&mut self, mut f: impl FnMut(&mut OpArray)) {
        for op_array in self.functions.values_mut() {
            // `Arc::make_mut` clones the op array only when it is shared.
            f(Arc::make_mut(op_array));
        }
    }
}

/// Merge compiled functions from an include/require into the running script's table.
pub fn merge_into_execute_data(
    execute_data: &mut crate::engine::vm::ExecuteData,
    incoming: FunctionTable,
) {
    use std::sync::Arc;

    let merged = match execute_data.function_table.take() {
        None => incoming,
        Some(arc) => {
            let owned = Arc::downcast::<FunctionTable>(arc)
                .expect("function_table must hold FunctionTable");
            // `try_unwrap` fails when another handle to the table is alive.
            // That happens if a caller kept a clone across an `include`, so
            // fall back to copying the table rather than panicking.
            let mut base = match Arc::try_unwrap(owned) {
                Ok(table) => table,
                Err(shared) => (*shared).clone(),
            };
            base.merge(incoming);
            base
        }
    };
    execute_data.function_table = Some(Arc::new(merged));
}

impl Default for FunctionTable {
    fn default() -> Self {
        Self::new()
    }
}
