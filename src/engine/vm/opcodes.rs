//! Opcode definitions and compiled op array structures

use crate::engine::types::Val;

/// Opcode types
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Opcode {
    Nop = 0,
    Add = 1,
    Sub = 2,
    Mul = 3,
    Div = 4,
    Mod = 5,
    Sl = 6, // Shift left
    Sr = 7, // Shift right
    Concat = 8,
    BwOr = 9,
    BwAnd = 10,
    BwXor = 11,
    Pow = 12,
    BwNot = 13,
    BoolNot = 14,
    BoolAnd = 15,
    BoolOr = 16,
    BoolXor = 17,
    IsIdentical = 18,
    IsNotIdentical = 19,
    IsEqual = 20,
    IsNotEqual = 21,
    IsSmaller = 22,
    IsSmallerOrEqual = 23,
    Assign = 24,
    AssignDim = 25,
    AssignObj = 26,
    AssignStaticProp = 27,
    AssignOp = 28,
    Echo = 29,
    Return = 30,
    Jmp = 31,
    JmpZ = 32,
    JmpNZ = 33,
    InitFCall = 34,       // Initialize function call
    DoFCall = 35,         // Execute function call
    TryCatchBegin = 36,   // Begin try block
    TryCatchEnd = 37,     // End try block
    CatchBegin = 38,      // Begin catch block
    CatchEnd = 39,        // End catch block
    FinallyBegin = 40,    // Begin finally block
    FinallyEnd = 41,      // End finally block
    Throw = 42,           // Throw exception
    FetchVar = 43,        // Load variable from symbol table into temp
    SendVal = 44,         // Push argument for function call
    Include = 45,         // include/require
    InitArray = 46,       // Create empty array in temp slot
    AddArrayElement = 47, // Add element to array (op1=array temp, op2=value, extended_value for key)
    FetchDim = 48,        // Fetch array element by index/key
    NewObj = 49,          // Create new object instance (op1=class name, result=temp)
    FetchObjProp = 50,    // Fetch object property (op1=obj, op2=prop name, result=temp)
    AssignObjProp = 51,   // Assign to object property (op1=obj var, op2=prop name, result=value)
    InitMethodCall = 52,  // Init method call (op1=obj, op2=method name)
    DoMethodCall = 53,    // Execute method call (op1=method name, result=temp)
    TypeCheck = 54,       // Check type of operand
    IsSet = 55,           // Check if variable is set
    Empty = 56,           // Check if variable is empty
    Unset = 57,           // Unset a variable
    Count = 58,           // Count elements in array/string
    Keys = 59,            // Get array keys
    Values = 60,          // Get array values
    ArrayDiff = 61,       // Compare arrays
    Coalesce = 62,        // Null coalescing: if op1 is not null, result=op1, else result=op2
    JmpNullZ = 63,        // Jump if op1 is null (for ?? short-circuit)
    QmAssign = 64,        // Ternary assign: resolve op1, store in result temp slot
    FeReset = 65,         // Reset array iterator for foreach
    FeFetch = 66,         // Fetch next element from array iterator
    FetchStaticProp = 67, // Fetch static property (op1=class name, op2=prop name, result=temp)
    DoStaticCall = 68, // Execute static method call (op1=method name, op2=class name, result=temp)
    CloneObj = 69,     // Clone object (op1=obj, result=cloned obj)
    SendValNamed = 70, // Push named argument for function call (op1=value, op2=param name string)
    BindGlobal = 71,   // Import a variable from script globals into function scope
    SendVarRef = 72,   // Push variable reference for by-ref parameter (op1=var name)
    Spaceship = 73,    // Combined comparison: -1 / 0 / 1
    UnsetObjProp = 74, // Unset object property (op1=obj, op2=prop name); calls __unset if defined
    UnsetDim = 75,     // Unset array element (op1=container var, op2=key)
    Yield = 76,        // Generator yield: op1=value to yield, result=temp for sent value
    InstanceOf,        // instanceof: op1=subject, op2=target class name, result=bool
    BindCapture,      // Closure capture at creation: op1=closure name, op2=capture var name, result=value operand
    /// Sentinel: one past the last real opcode (auto-numbered). Keep last,
    /// never dispatch on it. New opcodes go right above with no explicit
    /// discriminant and the dispatch table grows automatically.
    Last,
}

impl Opcode {
    /// Total number of opcode slots (the `Last` sentinel is one past the
    /// last dispatchable index).
    pub const COUNT: usize = Self::Last as usize;
}

/// Operation structure
#[derive(Debug, Clone)]
pub struct Op {
    pub opcode: Opcode,
    pub op1: Val,
    pub op2: Val,
    pub result: Val,
    pub extended_value: u32,
}

impl Op {
    pub fn new(opcode: Opcode, op1: Val, op2: Val, result: Val, extended_value: u32) -> Self {
        Self {
            opcode,
            op1,
            op2,
            result,
            extended_value,
        }
    }
}

/// Op array (compiled script)
#[derive(Debug, Clone)]
pub struct OpArray {
    pub ops: Vec<Op>,
    pub vars: Vec<Val>, // Variables
    pub filename: Option<String>,
    pub line_start: u32,
    pub line_end: u32,
    pub function_name: Option<String>,
    pub class_table: std::collections::HashMap<String, crate::engine::types::ClassEntry>,
    pub variadic_param: Option<String>,
    /// Per-parameter pass-by-reference flags (aligned with `vars`).
    pub ref_params: Vec<bool>,
    /// Per-parameter default values (aligned with the parameter list, when the
    /// caller supplies one). `Some(val)` when the parameter was declared with a
    /// default (`function f($b = 0)`); the entry is absent when the parameter
    /// is required. Defaults are evaluated at compile time, so only constant
    /// expressions are supported (literals, literal arithmetic, arrays).
    pub param_defaults: Vec<Option<Val>>,
    /// True if the function body contains `yield` (makes it a generator).
    pub is_generator: bool,
    /// Closure capture variable names (`use ($a, $b)` or arrow-fn auto-captures),
    /// trailing after the real parameters in `vars`. Bound at invocation time
    /// from the per-closure capture registry (see `ExecuteData::closure_captures`).
    pub captures: Vec<String>,
}

impl OpArray {
    pub fn new(filename: String) -> Self {
        Self {
            ops: Vec::new(),
            vars: Vec::new(),
            filename: Some(filename),
            line_start: 0,
            line_end: 0,
            class_table: std::collections::HashMap::new(),
            function_name: None,
            variadic_param: None,
            ref_params: Vec::new(),
            param_defaults: Vec::new(),
            is_generator: false,
            captures: Vec::new(),
        }
    }

    /// Create OpArray with pre-allocated capacity for performance
    pub fn with_capacity(capacity: usize, filename: String) -> Self {
        Self {
            ops: Vec::with_capacity(capacity),
            vars: Vec::new(),
            filename: Some(filename),
            line_start: 0,
            line_end: 0,
            class_table: std::collections::HashMap::new(),
            function_name: None,
            variadic_param: None,
            ref_params: Vec::new(),
            param_defaults: Vec::new(),
            is_generator: false,
            captures: Vec::new(),
        }
    }

    #[inline]
    pub fn add_op(&mut self, op: Op) {
        self.ops.push(op);
    }
}

/// Get opcode name for debugging/display
pub fn get_opcode_name(opcode: Opcode) -> &'static str {
    match opcode {
        Opcode::Nop => "NOP",
        Opcode::Add => "ADD",
        Opcode::Sub => "SUB",
        Opcode::Mul => "MUL",
        Opcode::Div => "DIV",
        Opcode::Mod => "MOD",
        Opcode::Concat => "CONCAT",
        Opcode::Assign => "ASSIGN",
        Opcode::InitFCall => "INIT_FCALL",
        Opcode::DoFCall => "DO_FCALL",
        Opcode::IsSet => "ISSET",
        Opcode::Empty => "EMPTY",
        Opcode::Unset => "UNSET",
        Opcode::Count => "COUNT",
        Opcode::Keys => "KEYS",
        Opcode::Values => "VALUES",
        Opcode::ArrayDiff => "ARRAY_DIFF",
        Opcode::Coalesce => "COALESCE",
        Opcode::JmpNullZ => "JMP_NULLZ",
        Opcode::BoolAnd => "BOOL_AND",
        Opcode::BoolOr => "BOOL_OR",
        Opcode::FeReset => "FE_RESET",
        Opcode::FeFetch => "FE_FETCH",
        Opcode::FetchStaticProp => "FETCH_STATIC_PROP",
        Opcode::DoStaticCall => "DO_STATIC_CALL",
        Opcode::CloneObj => "CLONE_OBJ",
        Opcode::SendValNamed => "SEND_VAL_NAMED",
        Opcode::BindGlobal => "BIND_GLOBAL",
        Opcode::SendVarRef => "SEND_VAR_REF",
        Opcode::Spaceship => "SPACESHIP",
        Opcode::UnsetObjProp => "UNSET_OBJ_PROP",
        Opcode::UnsetDim => "UNSET_DIM",
        Opcode::InstanceOf => "INSTANCEOF",
        Opcode::BindCapture => "BIND_CAPTURE",
        _ => "UNKNOWN",
    }
}
