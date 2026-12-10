//! Core engine types
//!
//! This module contains the fundamental types used throughout the engine,
//! migrated from php_types.h

#[cfg(test)]
mod tests;

use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::Arc;

/// Result code for operations
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhpResult {
    Success = 0,
    Failure = -1,
}

impl From<i32> for PhpResult {
    fn from(value: i32) -> Self {
        match value {
            0 => PhpResult::Success,
            _ => PhpResult::Failure,
        }
    }
}

impl From<PhpResult> for i32 {
    fn from(value: PhpResult) -> Self {
        value as i32
    }
}

/// PHP value types
///
/// Note: In C, some values overlap (fake types and internal types both use 12-15).
/// We use separate enums to represent this distinction.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhpType {
    Undef = 0,
    Null = 1,
    False = 2,
    True = 3,
    Long = 4,
    Double = 5,
    String = 6,
    Array = 7,
    Object = 8,
    Resource = 9,
    Reference = 10,
    ConstantAst = 11,
    // Fake types for type hinting (values 12-17)
    Callable = 12,
    Iterable = 13,
    Void = 14,
    Static = 15,
    Mixed = 16,
    Never = 17,
    // Used for casts
    Bool = 18,
    Number = 19,
}

/// Internal types that overlap with fake types
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InternalType {
    Indirect = 12,
    Ptr = 13,
    AliasPtr = 14,
    Error = 15,
}

impl PhpType {
    /// Get the raw byte value
    pub fn as_u8(self) -> u8 {
        self as u8
    }

    /// Create from raw byte value
    pub fn from_u8(value: u8) -> Self {
        match value {
            0 => PhpType::Undef,
            1 => PhpType::Null,
            2 => PhpType::False,
            3 => PhpType::True,
            4 => PhpType::Long,
            5 => PhpType::Double,
            6 => PhpType::String,
            7 => PhpType::Array,
            8 => PhpType::Object,
            9 => PhpType::Resource,
            10 => PhpType::Reference,
            11 => PhpType::ConstantAst,
            12 => PhpType::Callable, // Could also be Indirect
            13 => PhpType::Iterable, // Could also be Ptr
            14 => PhpType::Void,     // Could also be AliasPtr
            15 => PhpType::Static,   // Could also be Error
            16 => PhpType::Mixed,
            17 => PhpType::Never,
            18 => PhpType::Bool,
            19 => PhpType::Number,
            _ => PhpType::Undef,
        }
    }
}

/// Reference counted header
#[derive(Debug)]
pub struct RefcountedH {
    pub refcount: AtomicU32,
    pub type_info: AtomicU32,
}

impl Clone for RefcountedH {
    fn clone(&self) -> Self {
        Self {
            refcount: AtomicU32::new(self.refcount.load(Ordering::Relaxed)),
            type_info: AtomicU32::new(self.type_info.load(Ordering::Relaxed)),
        }
    }
}

impl RefcountedH {
    pub fn new(type_info: u32) -> Self {
        Self {
            refcount: AtomicU32::new(1),
            type_info: AtomicU32::new(type_info),
        }
    }

    pub fn refcount(&self) -> u32 {
        self.refcount.load(Ordering::Acquire)
    }

    pub fn addref(&self) -> u32 {
        self.refcount.fetch_add(1, Ordering::AcqRel) + 1
    }

    pub fn delref(&self) -> u32 {
        self.refcount.fetch_sub(1, Ordering::AcqRel) - 1
    }
}

/// Base reference counted structure
#[derive(Debug)]
pub struct Refcounted {
    pub gc: RefcountedH,
}

impl Refcounted {
    pub fn new(type_info: u32) -> Self {
        Self {
            gc: RefcountedH::new(type_info),
        }
    }
}

/// Value union - represents the actual value stored in a Val
#[derive(Debug)]
pub enum PhpValue {
    Long(i64),
    Double(f64),
    Bool(bool),
    String(Box<PhpString>),
    Array(Box<PhpArray>),
    Object(Box<PhpObject>),
    Resource(Box<PhpResource>),
    Reference(Box<PhpReference>),
    Ast(Box<AstRef>),
    Val(Box<Val>),
    Ptr(*mut std::ffi::c_void),
    ClassEntry(*mut ClassEntry),
    Function(*mut PhpFunction),
}

// Safety: In PHP's execution model, these raw pointers are managed within
// a single-threaded context or with proper synchronization. We mark them
// as Send/Sync to allow use in Mutex, but actual thread safety must be
// ensured by the caller.
unsafe impl Send for PhpValue {}
unsafe impl Sync for PhpValue {}

impl PartialEq for PhpValue {
    fn eq(&self, other: &Self) -> bool {
        match (self, other) {
            (PhpValue::Long(a), PhpValue::Long(b)) => a == b,
            (PhpValue::Double(a), PhpValue::Double(b)) => a == b,
            (PhpValue::Bool(a), PhpValue::Bool(b)) => a == b,
            (PhpValue::String(a), PhpValue::String(b)) => a.val == b.val,
            (PhpValue::Array(a), PhpValue::Array(b)) => std::ptr::eq(&**a, &**b), // Shallow comparison for now
            (PhpValue::Object(a), PhpValue::Object(b)) => a.handle == b.handle,
            (PhpValue::Resource(a), PhpValue::Resource(b)) => a.handle == b.handle,
            (PhpValue::Reference(a), PhpValue::Reference(b)) => std::ptr::eq(&**a, &**b),
            (PhpValue::Ptr(a), PhpValue::Ptr(b)) => a == b,
            (PhpValue::ClassEntry(a), PhpValue::ClassEntry(b)) => a == b,
            (PhpValue::Function(a), PhpValue::Function(b)) => a == b,
            _ => false,
        }
    }
}

/// Val - PHP value container
///
/// This is the fundamental type that represents any PHP value.
/// It contains the value itself and type information.
///
/// Footprint note (2026-12-10): the former `u2: ValU2` payload (10 × `u32`
/// = 40 bytes) was **never read or written anywhere outside this module**,
/// so every `Val` carried 40 bytes of dead weight. `Val` is embedded three
/// times in every `Op` and once in every hash bucket, so removing it shrank
/// `Val` 64 → 24 bytes, `Bucket` 80 → 40 bytes and `Op` 200 → 80 bytes.
/// See MEMORY.md §"Value representation footprint".
#[derive(Debug)]
pub struct Val {
    pub value: PhpValue,
    pub type_info: u32,
}

impl Clone for Val {
    fn clone(&self) -> Self {
        Self {
            value: match &self.value {
                PhpValue::Long(l) => PhpValue::Long(*l),
                PhpValue::Double(d) => PhpValue::Double(*d),
                PhpValue::Bool(b) => PhpValue::Bool(*b),
                PhpValue::String(s) => PhpValue::String(s.clone()),
                PhpValue::Array(a) => {
                    // Deep copy — the previous implementation produced an
                    // *empty* array, silently dropping every element.
                    PhpValue::Array(a.clone())
                }
                PhpValue::Object(_o) => {
                    // For objects, create a new stdClass
                    PhpValue::Object(Box::new(PhpObject::new("stdClass")))
                }
                PhpValue::Resource(_) => {
                    // Resources can't be cloned, return null
                    PhpValue::Long(0)
                }
                PhpValue::Reference(_) => {
                    // For references, create a new reference
                    PhpValue::Long(0)
                }
                PhpValue::Ast(_) => {
                    // AST can't be cloned
                    PhpValue::Long(0)
                }
                PhpValue::Val(v) => {
                    // For boxed values, clone them
                    PhpValue::Val(v.clone())
                }
                PhpValue::Ptr(p) => PhpValue::Ptr(*p),
                PhpValue::ClassEntry(c) => PhpValue::ClassEntry(*c),
                PhpValue::Function(f) => PhpValue::Function(*f),
            },
            type_info: self.type_info,
        }
    }
}

impl Clone for PhpArray {
    /// Deep copy of the array: buckets are duplicated and the hash index is
    /// rebuilt to match.
    fn clone(&self) -> Self {
        let mut copy = PhpArray::new();
        copy.flags = self.flags;
        copy.n_num_used = self.n_num_used;
        copy.n_num_of_elements = self.n_num_of_elements;
        copy.n_internal_pointer = self.n_internal_pointer;
        copy.n_next_free_element = self.n_next_free_element;
        copy.ar_data.reserve(self.ar_data.len());
        for bucket in &self.ar_data {
            copy.ar_data.push(Bucket {
                val: crate::engine::facade::clone_val(&bucket.val),
                h: bucket.h,
                key: bucket
                    .key
                    .as_ref()
                    .map(|k| Box::new(PhpString::new(k.as_str(), false))),
            });
        }
        crate::engine::hash::hash_rebuild_index(&mut copy);
        copy
    }
}

impl Val {
    pub fn new(value: PhpValue, php_type: PhpType) -> Self {
        Self {
            value,
            type_info: php_type as u32,
        }
    }

    pub fn get_type(&self) -> PhpType {
        PhpType::from_u8((self.type_info & 0xff) as u8)
    }
}

/// PHP String - reference counted string type
///
/// The byte buffer is shared (`Arc<[u8]>`) rather than owned: PHP strings
/// are immutable once created, so cloning one is a refcount bump instead
/// of a `memcpy`. That makes every value copy in the engine — opcode
/// operands, temp slots, array elements — O(1) for strings instead of
/// O(len).
#[derive(Debug, Clone)]
pub struct PhpString {
    pub gc: RefcountedH,
    pub h: u64, // hash value
    pub len: usize,
    pub val: Arc<[u8]>, // null-terminated string data (len + 1 bytes)
}

impl PhpString {
    pub fn new(s: &str, persistent: bool) -> Self {
        let bytes = s.as_bytes();
        let len = bytes.len();
        let mut val = Vec::with_capacity(len + 1);
        val.extend_from_slice(bytes);
        val.push(0); // null terminator

        let type_info = if persistent {
            // GC_STRING | IS_STR_PERSISTENT
            0x00000006 | (1 << 10)
        } else {
            0x00000006 // GC_STRING
        };

        Self {
            gc: RefcountedH::new(type_info),
            h: 0, // hash will be computed on demand
            len,
            val: val.into(),
        }
    }

    pub fn as_str(&self) -> &str {
        // Safety: we ensure val is valid UTF-8 and null-terminated
        unsafe {
            std::str::from_utf8_unchecked(std::slice::from_raw_parts(self.val.as_ptr(), self.len))
        }
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.val[..self.len]
    }

    /// Create a PhpString from raw bytes (for binary data)
    pub fn from_bytes(bytes: &[u8], persistent: bool) -> Self {
        let len = bytes.len();
        let mut val = Vec::with_capacity(len + 1);
        val.extend_from_slice(bytes);
        val.push(0); // null terminator

        let type_info = if persistent {
            0x00000006 | (1 << 10)
        } else {
            0x00000006 // GC_STRING
        };

        Self {
            gc: RefcountedH::new(type_info),
            h: 0,
            len,
            val: val.into(),
        }
    }
}

/// Hash table bucket
#[derive(Debug)]
pub struct Bucket {
    pub val: Val,
    pub h: u64,                      // hash value or numeric index
    pub key: Option<Box<PhpString>>, // string key or None for numerics
}

/// Hash table / PHP Array
///
/// This is the core data structure for PHP arrays.
///
/// Layout (mirrors Zend's `zend_hash`):
/// - `ar_data` holds the elements **in insertion order** — PHP preserves
///   insertion order when iterating, so this list is authoritative.
/// - `ar_index` is an open-addressed hash index over `ar_data` that makes
///   key lookup O(1) instead of a linear scan.
///
/// Two shapes exist, exactly like Zend:
/// - **packed list** — integer keys `0..n-1` in order. No index is
///   allocated (`ar_index` is empty) and a lookup is a direct position
///   read. This is by far the most common shape for PHP lists.
/// - **hashed table** — any string key, or a non-sequential integer key.
///   `ar_index` is maintained with linear probing.
///
/// `ar_index` slots hold `bucket_position + 1`; `0` marks an empty slot
/// (positions are therefore biased by one).
#[derive(Debug)]
pub struct PhpArray {
    pub gc: RefcountedH,
    pub flags: u32,
    pub n_table_mask: u32,
    pub ar_data: Vec<Bucket>, // array of hash buckets
    pub n_num_used: u32,
    pub n_num_of_elements: u32,
    pub n_table_size: u32,
    pub n_internal_pointer: u32,
    pub n_next_free_element: i64,
    /// Open-addressed hash index over `ar_data` (see the type docs).
    /// Empty for packed lists.
    pub ar_index: Vec<u32>,
}

impl PhpArray {
    pub fn new() -> Self {
        Self {
            gc: RefcountedH::new(0x00000007), // GC_ARRAY
            flags: 0,
            n_table_mask: 0,
            ar_data: Vec::new(),
            n_num_used: 0,
            n_num_of_elements: 0,
            n_table_size: 0,
            n_internal_pointer: 0,
            n_next_free_element: 0,
            ar_index: Vec::new(),
        }
    }
}

impl Default for PhpArray {
    fn default() -> Self {
        Self::new()
    }
}

/// PHP Object
#[derive(Debug)]
pub struct PhpObject {
    pub gc: RefcountedH,
    pub handle: u32,
    pub class_name: String,
    pub properties: std::collections::HashMap<String, Val>,
}

impl PhpObject {
    pub fn new(class_name: &str) -> Self {
        Self {
            gc: RefcountedH {
                refcount: std::sync::atomic::AtomicU32::new(1),
                type_info: std::sync::atomic::AtomicU32::new(8),
            },
            handle: 0,
            class_name: class_name.to_string(),
            properties: std::collections::HashMap::new(),
        }
    }
}

// Safety: See PhpValue for explanation
unsafe impl Send for PhpObject {}
unsafe impl Sync for PhpObject {}

/// PHP Resource
#[derive(Debug)]
pub struct PhpResource {
    pub gc: RefcountedH,
    pub handle: i64,
    pub r#type: i32,
    pub ptr: *mut std::ffi::c_void,
}

/// PHP Reference
#[derive(Debug)]
pub struct PhpReference {
    pub gc: RefcountedH,
    pub val: Val,
}

/// AST Reference
#[derive(Debug)]
pub struct AstRef {
    pub gc: RefcountedH,
}

/// Property modifier flags
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PropertyFlags {
    pub visibility: Visibility,
    pub is_static: bool,
    pub is_readonly: bool,
    pub is_final: bool,
}

impl Default for PropertyFlags {
    fn default() -> Self {
        Self {
            visibility: Visibility::Public,
            is_static: false,
            is_readonly: false,
            is_final: false,
        }
    }
}

/// Class entry — defines a PHP class
#[derive(Debug, Clone)]
pub struct ClassEntry {
    pub name: String,
    pub parent_name: Option<String>,
    /// Interfaces implemented by this class (`implements A, B`). Names are
    /// resolved (namespace + use-imports applied) and point at the class-table
    /// key of the interface, which uses the `__interface_` prefix so it never
    /// collides with a class of the same name.
    pub interfaces: Vec<String>,
    pub methods: std::collections::HashMap<String, ClassMethod>,
    pub default_properties: std::collections::HashMap<String, Val>,
    pub static_properties: std::collections::HashMap<String, Val>,
    pub property_flags: std::collections::HashMap<String, PropertyFlags>,
    pub constants: std::collections::HashMap<String, Val>,
    /// Names of class constants declared `final` (PHP 8.1) — cannot be overridden by child classes.
    pub final_constants: std::collections::HashSet<String>,
    pub is_final: bool,
    pub is_abstract: bool,
    pub is_enum: bool,
    pub enum_base_type: Option<PhpType>,
}

impl ClassEntry {
    pub fn new(name: &str) -> Self {
        Self {
            name: name.to_string(),
            parent_name: None,
            interfaces: Vec::new(),
            methods: std::collections::HashMap::new(),
            default_properties: std::collections::HashMap::new(),
            static_properties: std::collections::HashMap::new(),
            property_flags: std::collections::HashMap::new(),
            constants: std::collections::HashMap::new(),
            final_constants: std::collections::HashSet::new(),
            is_final: false,
            is_abstract: false,
            is_enum: false,
            enum_base_type: None,
        }
    }
}

/// A class method with its compiled opcodes
#[derive(Debug, Clone)]
pub struct ClassMethod {
    pub name: String,
    pub visibility: Visibility,
    pub is_static: bool,
    pub params: Vec<String>,
    pub op_array: crate::engine::vm::OpArray,
}

/// Visibility modifier
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Visibility {
    Public,
    Protected,
    Private,
}

/// Object handler table (Zend `zend_object_handlers`); reserved for future use in phprs.
#[derive(Debug)]
pub struct PhpObjectHandlers;

/// Function metadata type; reserved for future use in phprs.
#[derive(Debug)]
pub struct PhpFunction;
