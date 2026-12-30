//! Pure and data `std/*` modules (`Task 5.2`, `Tasks 18.7–18.12`):
//! `std/bits`, `std/text`, `std/map`, `std/set`, `std/buf`, `std/csv`,
//! `std/json`, `std/stats`, `std/html`, `std/queue`, `std/meta`, `std/once`,
//! plus extended `math_ext`, `compress`, `ui_tokens`, `iso_ext`, `crypto_ext`, and `cert`.

mod aes_gcm;
mod asn1_der;
pub mod cert;
pub mod compress;
pub mod crypto_ext;
mod curve25519;
pub mod iso_ext;
#[allow(missing_docs)]
pub mod jwt_paseto;
pub mod math_ext;
#[allow(missing_docs)]
pub mod pqc_lattice;
#[allow(missing_docs)]
mod pqc_slhdsa;
pub mod protocols_device;
pub mod protocols_net;
pub mod rpc_frame;
#[cfg(test)]
mod tests_compress_iso_cert;
#[cfg(test)]
mod tests_crypto_asn1;
#[cfg(test)]
mod tests_mutants_kill;
#[cfg(test)]
mod tests_protocols;
#[cfg(test)]
mod tests_ui_tokens;
pub mod ui_tokens;

use crate::builtins::{sort_f64, tree_sum_f64};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// `std/bits`: wrapping arithmetic and complete bitwise primitives.
pub mod bits {
    /// Wrapping 64-bit integer addition.
    pub const fn wrap_add(a: i64, b: i64) -> i64 {
        a.wrapping_add(b)
    }
    /// Wrapping 64-bit integer subtraction.
    pub const fn wrap_sub(a: i64, b: i64) -> i64 {
        a.wrapping_sub(b)
    }
    /// Wrapping 64-bit integer multiplication.
    pub const fn wrap_mul(a: i64, b: i64) -> i64 {
        a.wrapping_mul(b)
    }
    /// Unsigned addition with carry `(sum, carry)`.
    pub const fn add_carry(a: u64, b: u64) -> (u64, bool) {
        a.overflowing_add(b)
    }
    /// Unsigned subtraction with borrow `(diff, borrow)`.
    pub const fn sub_borrow(a: u64, b: u64) -> (u64, bool) {
        a.overflowing_sub(b)
    }
    /// Full 128-bit widening multiplication returning `(lo, hi)`.
    #[allow(clippy::cast_possible_truncation)]
    pub const fn mul_wide(a: u64, b: u64) -> (u64, u64) {
        let wide = (a as u128) * (b as u128);
        (wide as u64, (wide >> 64) as u64)
    }
    /// Bitwise AND.
    pub const fn and(a: u64, b: u64) -> u64 {
        a & b
    }
    /// Bitwise OR.
    pub const fn or(a: u64, b: u64) -> u64 {
        a | b
    }
    /// Bitwise XOR.
    pub const fn xor(a: u64, b: u64) -> u64 {
        a ^ b
    }
    /// Bitwise NOT.
    pub const fn not(a: u64) -> u64 {
        !a
    }
    /// Logical shift left (masked to 0..64).
    pub const fn shl(a: u64, shift: u32) -> u64 {
        a.wrapping_shl(shift)
    }
    /// Logical shift right (masked to 0..64).
    pub const fn shr(a: u64, shift: u32) -> u64 {
        a.wrapping_shr(shift)
    }
    /// Rotate left.
    pub const fn rotl(a: u64, shift: u32) -> u64 {
        a.rotate_left(shift)
    }
    /// Rotate right.
    pub const fn rotr(a: u64, shift: u32) -> u64 {
        a.rotate_right(shift)
    }
    /// Population count (number of 1 bits).
    pub const fn popcount(a: u64) -> u32 {
        a.count_ones()
    }
    /// Count leading zeros.
    pub const fn clz(a: u64) -> u32 {
        a.leading_zeros()
    }
    /// Count trailing zeros.
    pub const fn ctz(a: u64) -> u32 {
        a.trailing_zeros()
    }
}

/// `std/text`: deterministic Unicode scalar string utilities.
pub mod text {
    /// Split string on delimiter.
    pub fn split(s: &str, delim: &str) -> Vec<String> {
        s.split(delim).map(ToOwned::to_owned).collect()
    }
    /// Join items with separator.
    pub fn join(items: &[String], sep: &str) -> String {
        items.join(sep)
    }
    /// Trim leading and trailing whitespace.
    pub fn trim(s: &str) -> String {
        s.trim().to_owned()
    }
    /// Slice by Unicode scalar indices `[lo, hi)`.
    pub fn slice_chars(s: &str, lo: usize, hi: usize) -> String {
        if lo >= hi {
            return String::new();
        }
        s.chars().skip(lo).take(hi - lo).collect()
    }
    /// Replace all occurrences of `from` with `to`.
    pub fn replace(s: &str, from: &str, to: &str) -> String {
        s.replace(from, to)
    }
}

/// `std/map`: deterministic insertion-ordered map (`S-PER-3`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderedMap<K, V> {
    entries: Vec<(K, V)>,
}

impl<K, V> Default for OrderedMap<K, V> {
    fn default() -> Self {
        Self {
            entries: Vec::new(),
        }
    }
}

impl<K: Eq, V> OrderedMap<K, V> {
    /// Create an empty insertion-ordered map.
    pub fn new() -> Self {
        Self::default()
    }

    /// Insert or update `key`, preserving original insertion position on update.
    pub fn insert(&mut self, key: K, value: V) -> Option<V> {
        if let Some((_, existing)) = self.entries.iter_mut().find(|(k, _)| *k == key) {
            return Some(std::mem::replace(existing, value));
        }
        self.entries.push((key, value));
        None
    }

    /// Look up `key`.
    pub fn get(&self, key: &K) -> Option<&V> {
        self.entries.iter().find(|(k, _)| k == key).map(|(_, v)| v)
    }

    /// Remove `key`, preserving order of remaining keys.
    pub fn remove(&mut self, key: &K) -> Option<V> {
        let pos = self.entries.iter().position(|(k, _)| k == key)?;
        Some(self.entries.remove(pos).1)
    }

    /// Number of entries.
    pub const fn len(&self) -> usize {
        self.entries.len()
    }

    /// True when empty.
    pub const fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Deterministic slice of `(key, value)` in insertion order.
    pub fn entries(&self) -> &[(K, V)] {
        &self.entries
    }
}

/// `std/set`: deterministic insertion-ordered set (`S-PER-3`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OrderedSet<T> {
    items: Vec<T>,
}

impl<T> Default for OrderedSet<T> {
    fn default() -> Self {
        Self { items: Vec::new() }
    }
}

impl<T: Eq + Clone> OrderedSet<T> {
    /// Create an empty insertion-ordered set.
    pub fn new() -> Self {
        Self::default()
    }

    /// Insert `val`, returning `true` if newly inserted.
    pub fn insert(&mut self, val: T) -> bool {
        if self.items.contains(&val) {
            return false;
        }
        self.items.push(val);
        true
    }

    /// True if `val` is present.
    pub fn contains(&self, val: &T) -> bool {
        self.items.contains(val)
    }

    /// Remove `val`, preserving order.
    pub fn remove(&mut self, val: &T) -> bool {
        if let Some(pos) = self.items.iter().position(|x| x == val) {
            self.items.remove(pos);
            true
        } else {
            false
        }
    }

    /// Deterministic union in insertion order.
    #[must_use]
    pub fn union(&self, other: &Self) -> Self {
        let mut out = self.clone();
        for item in &other.items {
            out.insert(item.clone());
        }
        out
    }

    /// Deterministic intersection in `self` insertion order.
    #[must_use]
    pub fn intersection(&self, other: &Self) -> Self {
        Self {
            items: self
                .items
                .iter()
                .filter(|x| other.contains(x))
                .cloned()
                .collect(),
        }
    }

    /// Items in insertion order.
    pub fn as_slice(&self) -> &[T] {
        &self.items
    }
}

/// `std/buf`: O(1)-amortized growable builder with zero-copy `freeze`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Buf<T> {
    inner: Vec<T>,
}

impl<T> Default for Buf<T> {
    fn default() -> Self {
        Self { inner: Vec::new() }
    }
}

impl<T> Buf<T> {
    /// Create an empty `Buf<T>`.
    pub fn new() -> Self {
        Self::default()
    }

    /// Append one element in amortized O(1).
    pub fn push(&mut self, item: T) {
        self.inner.push(item);
    }

    /// Append a slice of elements.
    pub fn extend_from(&mut self, items: impl IntoIterator<Item = T>) {
        self.inner.extend(items);
    }

    /// Current element count.
    pub const fn len(&self) -> usize {
        self.inner.len()
    }

    /// True when empty.
    pub const fn is_empty(&self) -> bool {
        self.inner.is_empty()
    }

    /// Zero-copy freeze into an immutable owned list.
    pub fn freeze(self) -> Vec<T> {
        self.inner
    }
}

/// `std/buf` `ByteBuf`: O(1) byte builder for binary encoders and parsers.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ByteBuf {
    bytes: Vec<u8>,
}

impl ByteBuf {
    /// Create an empty `ByteBuf`.
    pub fn new() -> Self {
        Self::default()
    }
    /// Append one byte.
    pub fn push_u8(&mut self, b: u8) {
        self.bytes.push(b);
    }
    /// Append a little-endian 32-bit unsigned integer.
    pub fn write_u32_le(&mut self, v: u32) {
        self.bytes.extend_from_slice(&v.to_le_bytes());
    }
    /// Append raw bytes.
    pub fn write_bytes(&mut self, slice: &[u8]) {
        self.bytes.extend_from_slice(slice);
    }
    /// Zero-copy freeze into owned byte vector.
    pub fn freeze(self) -> Vec<u8> {
        self.bytes
    }
}

/// `std/csv`: RFC-4180 CSV parser and serializer.
pub mod csv {
    use std::collections::BTreeMap;

    /// Parse header-based CSV text into deterministic rows (`BTreeMap<col, value>`).
    pub fn parse_csv(input: &str) -> Vec<BTreeMap<String, String>> {
        let mut lines = input.lines().filter(|l| !l.trim().is_empty());
        let Some(header_line) = lines.next() else {
            return Vec::new();
        };
        let headers = split_csv_row(header_line);
        let mut rows = Vec::new();
        for line in lines {
            let cols = split_csv_row(line);
            let mut row = BTreeMap::new();
            for (i, h) in headers.iter().enumerate() {
                row.insert(h.clone(), cols.get(i).cloned().unwrap_or_default());
            }
            rows.push(row);
        }
        rows
    }

    /// Format header + rows as deterministic CSV text.
    pub fn format_csv(headers: &[String], rows: &[BTreeMap<String, String>]) -> String {
        let mut out = Vec::with_capacity(rows.len() + 1);
        out.push(headers.join(","));
        for row in rows {
            let cells: Vec<String> = headers
                .iter()
                .map(|h| escape_csv_cell(row.get(h).map_or("", String::as_str)))
                .collect();
            out.push(cells.join(","));
        }
        out.join("\n") + "\n"
    }

    fn split_csv_row(line: &str) -> Vec<String> {
        let mut out = Vec::new();
        let mut cur = String::new();
        let mut in_quotes = false;
        let mut chars = line.chars().peekable();
        while let Some(ch) = chars.next() {
            if ch == '"' {
                if in_quotes && chars.peek() == Some(&'"') {
                    chars.next();
                    cur.push('"');
                } else {
                    in_quotes = !in_quotes;
                }
            } else if ch == ',' && !in_quotes {
                out.push(std::mem::take(&mut cur));
            } else {
                cur.push(ch);
            }
        }
        out.push(cur);
        out
    }

    fn escape_csv_cell(cell: &str) -> String {
        if cell.contains(',') || cell.contains('"') || cell.contains('\n') {
            format!("\"{}\"", cell.replace('"', "\"\""))
        } else {
            cell.to_owned()
        }
    }
}

/// `std/json`: deterministic JSON parsing & canonical formatting.
pub mod json {
    /// Parse JSON string into `serde_json::Value`.
    pub fn parse_json(input: &str) -> Result<serde_json::Value, String> {
        serde_json::from_str(input).map_err(|e| e.to_string())
    }
    fn sort_value(value: &serde_json::Value) -> serde_json::Value {
        match value {
            serde_json::Value::Array(items) => {
                serde_json::Value::Array(items.iter().map(sort_value).collect())
            }
            serde_json::Value::Object(map) => {
                let mut pairs: Vec<(&String, &serde_json::Value)> = map.iter().collect();
                pairs.sort_by_key(|(a, _)| *a);
                let mut out = serde_json::Map::with_capacity(pairs.len());
                for (k, v) in pairs {
                    out.insert(k.clone(), sort_value(v));
                }
                serde_json::Value::Object(out)
            }
            other => other.clone(),
        }
    }
    /// Format `serde_json::Value` canonically (keys sorted deterministically).
    pub fn format_json(value: &serde_json::Value) -> String {
        serde_json::to_string(&sort_value(value)).unwrap_or_else(|_| "null".to_owned())
    }
}

/// `std/stats`: deterministic statistical reductions using `tree_sum_f64`.
pub mod stats {
    use super::{sort_f64, tree_sum_f64};

    /// Deterministic arithmetic mean (None if empty).
    #[allow(clippy::cast_precision_loss)]
    pub fn mean(xs: &[f64]) -> Option<f64> {
        if xs.is_empty() {
            return None;
        }
        Some(tree_sum_f64(xs) / (xs.len() as f64))
    }

    /// Deterministic median using total-order float sort.
    pub fn median(xs: &[f64]) -> Option<f64> {
        if xs.is_empty() {
            return None;
        }
        let s = sort_f64(xs);
        let mid = s.len() / 2;
        if s.len() % 2 == 1 {
            Some(s[mid])
        } else {
            Some(f64::midpoint(s[mid - 1], s[mid]))
        }
    }

    /// Deterministic population variance.
    #[allow(clippy::cast_precision_loss)]
    pub fn variance(xs: &[f64]) -> Option<f64> {
        let m = mean(xs)?;
        let sq: Vec<f64> = xs.iter().map(|&x| (x - m) * (x - m)).collect();
        Some(tree_sum_f64(&sq) / (xs.len() as f64))
    }

    /// Deterministic population standard deviation.
    pub fn stddev(xs: &[f64]) -> Option<f64> {
        variance(xs).map(f64::sqrt)
    }
}

/// `std/html`: XSS HTML escaping sanitizer (`S-SEC-4`).
pub mod html {
    /// Escape HTML special characters (`&`, `<`, `>`, `"`, `'`), clearing taint.
    pub fn escape(input: &str) -> String {
        let mut out = String::with_capacity(input.len());
        for ch in input.chars() {
            match ch {
                '&' => out.push_str("&amp;"),
                '<' => out.push_str("&lt;"),
                '>' => out.push_str("&gt;"),
                '"' => out.push_str("&quot;"),
                '\'' => out.push_str("&#x27;"),
                other => out.push(other),
            }
        }
        out
    }
}

/// `std/queue`: flat-memory fixed-capacity `Ring<T>` (`S-MEM-22`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RingBuf<T> {
    slots: Vec<Option<T>>,
    capacity: usize,
    head: usize,
    len: usize,
}

impl<T> RingBuf<T> {
    /// Allocate a fixed-capacity ring buffer with `capacity >= 1`.
    pub fn new(capacity: usize) -> Self {
        Self {
            slots: Vec::new(),
            capacity: capacity.max(1),
            head: 0,
            len: 0,
        }
    }

    /// Fixed maximum capacity.
    pub const fn capacity(&self) -> usize {
        self.capacity
    }

    /// Current element count.
    pub const fn len(&self) -> usize {
        self.len
    }

    /// True when empty.
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Push `val`, overwriting the oldest element when full (flat O(1) memory, `S-MEM-22`).
    pub fn push(&mut self, val: T) {
        let _ = self.push_returning_evicted(val);
    }

    /// Push `val` and return the evicted oldest item if the ring was already full.
    pub fn push_returning_evicted(&mut self, val: T) -> Option<T> {
        if self.slots.is_empty() {
            self.slots.resize_with(self.capacity, || None);
        }
        let cap = self.capacity;
        let idx = (self.head + self.len) % cap;
        if self.len == cap {
            self.head = (self.head + 1) % cap;
            self.slots[idx].replace(val)
        } else {
            self.slots[idx] = Some(val);
            self.len += 1;
            None
        }
    }

    /// Return elements in FIFO order without removing them.
    pub fn items(&self) -> Vec<T>
    where
        T: Clone,
    {
        let cap = self.slots.len();
        let mut out = Vec::with_capacity(self.len);
        for i in 0..self.len {
            if let Some(v) = &self.slots[(self.head + i) % cap] {
                out.push(v.clone());
            }
        }
        out
    }

    /// Pop the oldest element.
    pub fn pop(&mut self) -> Option<T> {
        if self.len == 0 {
            return None;
        }
        let val = self.slots[self.head].take();
        self.head = (self.head + 1) % self.slots.len();
        self.len -= 1;
        val
    }
}

/// Canonical PRPL toolchain version string (`std/meta`).
pub const PRPL_VERSION: &str = env!("CARGO_PKG_VERSION");
/// Canonical PRPL author attribution (`std/meta`).
pub const PRPL_AUTHOR: &str = "Radoslav Sandov";
/// Canonical PRPL website URL (`std/meta`).
pub const PRPL_WEBSITE: &str = "https://sndv.xyz";
/// Canonical PRPL about banner (`std/meta`).
pub const PRPL_ABOUT: &str =
    "PRPL by Radoslav Sandov (https://sndv.xyz) — compiled zero-GC systems language";
/// Canonical PRPL SPDX license (`std/meta`).
pub const PRPL_LICENSE: &str = "MIT";

/// `std/meta`: embedded build metadata (`version`, `git_rev`, `lock_sha256`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BuildMeta {
    /// Package name.
    pub name: String,
    /// Package `SemVer` version.
    pub version: String,
    /// Exact git commit SHA embedded at build time.
    pub git_rev: String,
    /// Canonical SHA-256 of `prpl.lock`.
    pub lock_sha256: String,
}

/// `std/once`: deterministic single-initialization cell.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct OnceCell<T> {
    value: Option<T>,
}

impl<T> OnceCell<T> {
    /// Create an uninitialized `OnceCell`.
    pub const fn new() -> Self {
        Self { value: None }
    }

    /// Get existing value or compute and store it once.
    pub fn get_or_init(&mut self, init: impl FnOnce() -> T) -> &T {
        self.value.get_or_insert_with(init)
    }

    /// Read stored value if initialized.
    pub const fn get(&self) -> Option<&T> {
        self.value.as_ref()
    }
}

/// Helper to build a deterministic `BTreeMap` for CSV/JSON helpers.
pub fn kv_row(pairs: &[(&str, &str)]) -> BTreeMap<String, String> {
    pairs
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect()
}
