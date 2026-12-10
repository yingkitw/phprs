//! Hash table implementation
//!
//! PHP arrays are **ordered hash tables**: iteration follows insertion
//! order, but lookup must be O(1).
//!
//! Before 2026-12-10 this module kept the buckets in `ar_data` and scanned
//! them linearly, which made every array read O(n) and every array build
//! O(n²) — a 4 000-element array took ~1.3 s to build and read back. The
//! table now keeps an open-addressed index (`PhpArray::ar_index`) beside
//! the ordered bucket list, mirroring Zend's `zend_hash` layout.
//!
//! Two array shapes exist, exactly like Zend:
//! - **packed list** — integer keys `0..n-1` in order. No index is
//!   allocated and a lookup is a direct position read. This is the common
//!   case for PHP lists.
//! - **hashed table** — any string key or a non-sequential integer key.
//!   `ar_index` is an open-addressed table with linear probing.
//!
//! Maintenance rule: every mutation of `ar_data` **must** go through the
//! helpers in this module (`hash_add_or_update`, `hash_del`,
//! `hash_del_index`, `hash_remove_at`, `hash_clear`, `hash_retain`) so the
//! index cannot drift out of sync with the bucket list.

use crate::engine::string::{hash_func, string_hash_func};
use crate::engine::types::{Bucket, PhpArray, PhpResult, PhpString, Val};

/// An empty index slot. Stored values are bucket positions biased by one,
/// so `0` can never collide with a real position.
const EMPTY_SLOT: u32 = 0;

/// Number of index slots needed to hold `n` buckets at a load factor of 0.5.
#[inline]
fn index_capacity(n: usize) -> usize {
    let mut cap = 8usize;
    while cap < n.saturating_mul(2) {
        cap *= 2;
    }
    cap
}

/// Map a 64-bit key hash onto an index slot.
#[inline]
fn slot_for(hash: u64, mask: usize) -> usize {
    let mixed = (hash as u32) ^ ((hash >> 32) as u32);
    (mixed as usize) & mask
}

/// Calculate table mask from table size
fn ht_size_to_mask(n_table_size: u32) -> u32 {
    if n_table_size == 0 {
        return !0u32;
    }
    !(n_table_size - 1)
}

/// PHP normalizes array keys that are canonical decimal integer strings
/// (no leading zeros, fits in i64) to integer keys: `$a["1"]` stores under 1.
pub fn numeric_string_key(s: &str) -> Option<i64> {
    if s.is_empty() || s.len() > 20 {
        return None;
    }
    let (neg, body) = match s.strip_prefix('-') {
        Some(rest) => (true, rest),
        None => (false, s),
    };
    if body.is_empty() || !body.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    // Canonical form only: "0" and non-zero-leading digits; "-0" is not canonical
    if body.len() > 1 && body.starts_with('0') {
        return None;
    }
    if neg && body == "0" {
        return None;
    }
    s.parse::<i64>().ok()
}

/// Initialize a hash table
pub fn hash_init(ht: &mut PhpArray, n_size: u32) {
    ht.n_table_size = if n_size < 8 {
        8
    } else {
        n_size.next_power_of_two()
    };
    ht.n_table_mask = ht_size_to_mask(ht.n_table_size);
    ht.ar_data = Vec::with_capacity(ht.n_table_size as usize);
    ht.ar_index = vec![EMPTY_SLOT; ht.n_table_size as usize];
    ht.n_num_used = 0;
    ht.n_num_of_elements = 0;
    ht.n_internal_pointer = 0;
    ht.n_next_free_element = 0;
}

// ---------------------------------------------------------------------------
// Index maintenance
// ---------------------------------------------------------------------------

/// Insert the bucket at `idx` into the hash index (the index must already
/// be allocated and large enough).
#[inline]
fn insert_index(ht: &mut PhpArray, idx: usize) {
    let mask = ht.ar_index.len() - 1;
    let hash = ht.ar_data[idx].h;
    let mut slot = slot_for(hash, mask);
    while ht.ar_index[slot] != EMPTY_SLOT {
        slot = (slot + 1) & mask;
    }
    ht.ar_index[slot] = (idx + 1) as u32;
}

/// Rebuild the hash index from scratch over the current bucket list.
///
/// Used when the bucket positions shift (a removal) or when the table
/// outgrows its load factor.
fn rebuild_index(ht: &mut PhpArray) {
    let n = ht.ar_data.len();
    if n == 0 {
        ht.ar_index.clear();
        ht.n_table_size = 0;
        ht.n_table_mask = 0;
        return;
    }
    let cap = index_capacity(n);
    ht.ar_index.clear();
    ht.ar_index.resize(cap, EMPTY_SLOT);
    ht.n_table_size = cap as u32;
    ht.n_table_mask = ht_size_to_mask(cap as u32);
    for i in 0..n {
        insert_index(ht, i);
    }
}

/// Rebuild the hash index of `ht` over its current buckets.
///
/// Exposed for bulk builders that append buckets directly (faster than
/// going through [`hash_add_or_update`] for every element) and then need the
/// index to match.
pub fn hash_rebuild_index(ht: &mut PhpArray) {
    rebuild_index(ht);
}

/// Index the bucket that was just appended to `ar_data`.
///
/// Keeps the array in packed-list shape while it stays a sequential list of
/// integers, and switches to a hashed table as soon as that no longer
/// holds.
fn index_appended_bucket(ht: &mut PhpArray) {
    let idx = ht.ar_data.len() - 1;

    // Still a packed list? (integer key continuing the 0..n-1 sequence)
    if ht.ar_index.is_empty()
        && ht.ar_data[idx].key.is_none()
        && ht.ar_data[idx].h == idx as u64
    {
        return;
    }

    // No index yet: build one over the whole list (this also inserts the
    // bucket that was just appended).
    if ht.ar_index.is_empty() {
        rebuild_index(ht);
        return;
    }

    // Load factor exceeded: rebuild at the larger capacity.
    if ht.ar_data.len() * 2 > ht.ar_index.len() {
        rebuild_index(ht);
        return;
    }

    insert_index(ht, idx);
}

/// Probe the hash index for `hash`, returning the bucket position whose
/// entry satisfies `pred`.
///
/// The probe stops at the first empty slot — the index never contains
/// tombstones because removals rebuild the table.
#[inline]
fn probe_index<F>(ht: &PhpArray, hash: u64, pred: F) -> Option<usize>
where
    F: Fn(&Bucket) -> bool,
{
    if ht.ar_index.is_empty() {
        return None;
    }
    let mask = ht.ar_index.len() - 1;
    let mut slot = slot_for(hash, mask);
    loop {
        let entry = ht.ar_index[slot];
        if entry == EMPTY_SLOT {
            return None;
        }
        let bucket = &ht.ar_data[(entry - 1) as usize];
        if bucket.h == hash && pred(bucket) {
            return Some((entry - 1) as usize);
        }
        slot = (slot + 1) & mask;
    }
}

/// Position of the bucket holding the integer key `h`.
#[inline]
fn find_int(ht: &PhpArray, h: u64) -> Option<usize> {
    if ht.ar_index.is_empty() {
        // Packed list: the element with key `h` sits at position `h`.
        let pos = usize::try_from(h).ok()?;
        let bucket = ht.ar_data.get(pos)?;
        return if bucket.h == h && bucket.key.is_none() {
            Some(pos)
        } else {
            None
        };
    }
    probe_index(ht, h, |b| b.key.is_none())
}

/// Position of the bucket holding the string key `key` (already hashed).
#[inline]
fn find_str_hashed(ht: &PhpArray, hash: u64, key: &str) -> Option<usize> {
    probe_index(ht, hash, |b| {
        b.key
            .as_ref()
            .is_some_and(|k| k.as_str() == key)
    })
}

/// Position of the bucket holding the string key `key`.
#[inline]
fn find_str(ht: &PhpArray, key: &PhpString) -> Option<usize> {
    find_str_hashed(ht, string_hash_func(key), key.as_str())
}

/// Mutable variant of [`find_int`].
#[inline]
fn find_int_mut(ht: &mut PhpArray, h: u64) -> Option<usize> {
    if ht.ar_index.is_empty() {
        // Packed list: the element with key `h` sits at position `h`.
        let pos = usize::try_from(h).ok()?;
        let bucket = ht.ar_data.get(pos)?;
        return if bucket.h == h && bucket.key.is_none() {
            Some(pos)
        } else {
            None
        };
    }
    probe_index_mut(ht, h, |b| b.key.is_none())
}

/// Mutable variant of [`find_str_hashed`].
#[inline]
fn find_str_hashed_mut(ht: &mut PhpArray, hash: u64, key: &str) -> Option<usize> {
    probe_index_mut(ht, hash, |b| {
        b.key
            .as_ref()
            .is_some_and(|k| k.as_str() == key)
    })
}

/// Mutable variant of [`probe_index`].
#[inline]
fn probe_index_mut<F>(ht: &mut PhpArray, hash: u64, pred: F) -> Option<usize>
where
    F: Fn(&Bucket) -> bool,
{
    if ht.ar_index.is_empty() {
        return None;
    }
    let mask = ht.ar_index.len() - 1;
    let mut slot = slot_for(hash, mask);
    loop {
        let entry = ht.ar_index[slot];
        if entry == EMPTY_SLOT {
            return None;
        }
        let pos = (entry - 1) as usize;
        let bucket = &ht.ar_data[pos];
        if bucket.h == hash && pred(bucket) {
            return Some(pos);
        }
        slot = (slot + 1) & mask;
    }
}

// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------

/// Add or update an element in the hash table
pub fn hash_add_or_update(
    ht: &mut PhpArray,
    key: Option<&PhpString>,
    h: u64,
    p_data: Val,
    flag: u32,
) -> PhpResult {
    // Normalize canonical integer strings to integer keys (PHP semantics)
    if let Some(k) = key
        && let Some(idx) = numeric_string_key(k.as_str())
    {
        return hash_add_or_update(ht, None, idx as u64, p_data, flag);
    }

    // Check if key already exists
    let existing_idx = match key {
        Some(k) => find_str(ht, k),
        None => find_int(ht, h),
    };

    if let Some(idx) = existing_idx {
        if flag & 0x01 == 0 {
            // HASH_UPDATE
            // Update existing
            ht.ar_data[idx].val = p_data;
            return PhpResult::Success;
        } else {
            // HASH_ADD - fail if exists
            return PhpResult::Failure;
        }
    }

    // Add new bucket
    let (bucket_hash, bucket_key) = match key {
        Some(k) => (
            string_hash_func(k),
            Some(Box::new(PhpString::new(k.as_str(), false))),
        ),
        None => (h, None),
    };
    let bucket = Bucket {
        val: p_data,
        h: bucket_hash,
        key: bucket_key,
    };

    ht.ar_data.push(bucket);
    ht.n_num_used += 1;
    ht.n_num_of_elements += 1;
    index_appended_bucket(ht);

    PhpResult::Success
}

/// Find an element in the hash table by string key
pub fn hash_find<'a>(ht: &'a PhpArray, key: &PhpString) -> Option<&'a Val> {
    // Integer-like string keys address integer slots (PHP semantics)
    if let Some(idx) = numeric_string_key(key.as_str()) {
        return hash_index_find(ht, idx as u64);
    }
    find_str(ht, key).map(|pos| &ht.ar_data[pos].val)
}

/// Find an element in the hash table by string key, without allocating a
/// `PhpString` for the lookup.
///
/// Same semantics as [`hash_find`]; the key is hashed directly from the
/// `&str`. Used by the symbol table, where every variable read would
/// otherwise allocate a throw-away key string.
pub fn hash_find_str<'a>(ht: &'a PhpArray, key: &str) -> Option<&'a Val> {
    if let Some(idx) = numeric_string_key(key) {
        return hash_index_find(ht, idx as u64);
    }
    find_str_hashed(ht, hash_func(key.as_bytes()), key).map(|pos| &ht.ar_data[pos].val)
}

/// Mutable variant of [`hash_find_str`].
///
/// Lets callers mutate a slot in place instead of copying the whole table
/// out and back (which is O(n) per access).
pub fn hash_find_str_mut<'a>(ht: &'a mut PhpArray, key: &str) -> Option<&'a mut Val> {
    if let Some(idx) = numeric_string_key(key) {
        return hash_index_find_mut(ht, idx as u64);
    }
    find_str_hashed_mut(ht, hash_func(key.as_bytes()), key).map(|pos| &mut ht.ar_data[pos].val)
}

/// Mutable variant of [`hash_index_find`].
pub fn hash_index_find_mut(ht: &mut PhpArray, h: u64) -> Option<&mut Val> {
    find_int_mut(ht, h).map(|pos| &mut ht.ar_data[pos].val)
}

/// Find an element in the hash table by numeric index
pub fn hash_index_find(ht: &PhpArray, h: u64) -> Option<&Val> {
    find_int(ht, h).map(|pos| &ht.ar_data[pos].val)
}

/// Delete an element from the hash table by string key
pub fn hash_del(ht: &mut PhpArray, key: &PhpString) -> PhpResult {
    // Integer-like string keys address integer slots (PHP semantics)
    if let Some(idx) = numeric_string_key(key.as_str()) {
        return hash_del_index(ht, idx as u64);
    }
    let Some(pos) = find_str(ht, key) else {
        return PhpResult::Failure;
    };
    remove_at(ht, pos);
    PhpResult::Success
}

/// Delete an element from the hash table by numeric index
pub fn hash_del_index(ht: &mut PhpArray, h: u64) -> PhpResult {
    let Some(pos) = find_int(ht, h) else {
        return PhpResult::Failure;
    };
    remove_at(ht, pos);
    PhpResult::Success
}

/// Remove the bucket at `pos`, keeping the hash index in sync.
pub fn hash_remove_at(ht: &mut PhpArray, pos: usize) -> Option<Bucket> {
    if pos >= ht.ar_data.len() {
        return None;
    }
    let removed = ht.ar_data.remove(pos);
    ht.n_num_used = ht.ar_data.len() as u32;
    ht.n_num_of_elements = ht.n_num_used;
    // Bucket positions shifted: rebuild the index.
    rebuild_index(ht);
    Some(removed)
}

/// Remove every element from the table.
pub fn hash_clear(ht: &mut PhpArray) {
    ht.ar_data.clear();
    ht.ar_index.clear();
    ht.n_num_used = 0;
    ht.n_num_of_elements = 0;
    ht.n_table_size = 0;
    ht.n_table_mask = 0;
    ht.n_internal_pointer = 0;
    ht.n_next_free_element = 0;
}

/// Keep only the buckets that satisfy `pred`, keeping the hash index in
/// sync.
pub fn hash_retain(ht: &mut PhpArray, pred: impl Fn(&Bucket) -> bool) {
    ht.ar_data.retain(|b| pred(b));
    ht.n_num_used = ht.ar_data.len() as u32;
    ht.n_num_of_elements = ht.n_num_used;
    rebuild_index(ht);
}

/// Remove the bucket at `pos` and fix up the counters.
fn remove_at(ht: &mut PhpArray, pos: usize) {
    ht.ar_data.remove(pos);
    ht.n_num_used = ht.ar_data.len() as u32;
    ht.n_num_of_elements = ht.n_num_used;
    // Bucket positions shifted: rebuild the index.
    rebuild_index(ht);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::engine::operators::zval_get_long;
    use crate::engine::string::string_init;
    use crate::engine::types::{PhpType, PhpValue, Val};

    #[test]
    fn test_hash_init() {
        let mut ht = PhpArray::new();
        hash_init(&mut ht, 16);
        assert_eq!(ht.n_table_size, 16);
        assert_eq!(ht.n_num_of_elements, 0);
    }

    #[test]
    fn test_hash_add_and_find() {
        let mut ht = PhpArray::new();
        hash_init(&mut ht, 8);

        let key = string_init("test_key", false);
        let val = Val::new(PhpValue::Long(42), PhpType::Long);

        let result = hash_add_or_update(&mut ht, Some(&key), 0, val, 0);
        assert_eq!(result, PhpResult::Success);

        let found = hash_find(&ht, &key);
        assert!(found.is_some());
        if let Some(z) = found {
            assert_eq!(zval_get_long(z), 42);
        }
    }

    #[test]
    fn test_hash_del() {
        let mut ht = PhpArray::new();
        hash_init(&mut ht, 8);

        let key = string_init("test_key", false);
        let val = Val::new(PhpValue::Long(42), PhpType::Long);

        hash_add_or_update(&mut ht, Some(&key), 0, val, 0);
        assert_eq!(ht.n_num_of_elements, 1);

        let result = hash_del(&mut ht, &key);
        assert_eq!(result, PhpResult::Success);
        assert_eq!(ht.n_num_of_elements, 0);

        let found = hash_find(&ht, &key);
        assert!(found.is_none());
    }
}
