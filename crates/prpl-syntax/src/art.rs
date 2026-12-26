//! Adaptive Radix Tree (ART) string interner (`46.4`).
#![allow(clippy::cast_possible_truncation, clippy::single_match_else)]
//!
//! Interns every identifier and symbol into a compact 32-bit [`SymId`] using
//! `Node4`, `Node16` (16-byte aligned with SSE2 SIMD lookup), `Node48`, and
//! `Node256` with path compression.

/// Compact 32-bit interned symbol identifier.
#[derive(Debug, Copy, Clone, Eq, PartialEq, Hash, Ord, PartialOrd)]
pub struct SymId(pub u32);

#[repr(align(16))]
struct Keys16([u8; 16]);

enum ArtNode {
    Leaf {
        key: Box<[u8]>,
        sym: SymId,
    },
    Node4 {
        prefix: Vec<u8>,
        keys: [u8; 4],
        children: [Option<Box<ArtNode>>; 4],
        count: u8,
    },
    Node16 {
        prefix: Vec<u8>,
        keys: Keys16,
        children: [Option<Box<ArtNode>>; 16],
        count: u8,
    },
    Node48 {
        prefix: Vec<u8>,
        index: [u8; 256],
        children: Box<[Option<Box<ArtNode>>; 48]>,
        count: u8,
    },
    Node256 {
        prefix: Vec<u8>,
        children: Box<[Option<Box<ArtNode>>; 256]>,
    },
}

const EMPTY_SLOT: u8 = 0xFF;

/// Adaptive Radix Tree interner mapping UTF-8 symbols to dense 32-bit [`SymId`]s.
#[derive(Default)]
pub struct ArtInterner {
    root: Option<Box<ArtNode>>,
    strings: Vec<Box<str>>,
}

impl ArtInterner {
    /// Create an empty ART interner.
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    /// Number of unique interned symbols.
    #[must_use]
    pub fn len(&self) -> usize {
        self.strings.len()
    }

    /// True when no symbols have been interned.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.strings.is_empty()
    }

    /// Intern `symbol`, returning its stable [`SymId`].
    pub fn intern(&mut self, symbol: &str) -> SymId {
        let mut key = Vec::with_capacity(symbol.len() + 1);
        key.extend_from_slice(symbol.as_bytes());
        key.push(0);
        if let Some(id) = self.lookup_bytes(&key) {
            return id;
        }
        let id = SymId(self.strings.len() as u32);
        self.strings.push(symbol.into());
        let root = self.root.take();
        self.root = Some(insert_node(root, &key, 0, id));
        id
    }

    /// Look up `symbol` without allocating a new entry.
    #[must_use]
    pub fn get(&self, symbol: &str) -> Option<SymId> {
        let mut key = Vec::with_capacity(symbol.len() + 1);
        key.extend_from_slice(symbol.as_bytes());
        key.push(0);
        self.lookup_bytes(&key)
    }

    /// Resolve a previously interned [`SymId`] back to its string slice.
    #[must_use]
    pub fn resolve(&self, id: SymId) -> &str {
        &self.strings[id.0 as usize]
    }

    fn lookup_bytes(&self, key: &[u8]) -> Option<SymId> {
        let mut cur = self.root.as_deref();
        let mut depth = 0usize;
        while let Some(node) = cur {
            match node {
                ArtNode::Leaf { key: k, sym } => {
                    return if k.as_ref() == key { Some(*sym) } else { None };
                }
                _ => {
                    let prefix = node.prefix();
                    if !key[depth..].starts_with(prefix) {
                        return None;
                    }
                    depth += prefix.len();
                    let byte = *key.get(depth)?;
                    cur = node.find_child(byte);
                    depth += 1;
                }
            }
        }
        None
    }
}

impl ArtNode {
    fn prefix(&self) -> &[u8] {
        match self {
            Self::Leaf { .. } => &[],
            Self::Node4 { prefix, .. }
            | Self::Node16 { prefix, .. }
            | Self::Node48 { prefix, .. }
            | Self::Node256 { prefix, .. } => prefix,
        }
    }

    fn find_child(&self, byte: u8) -> Option<&Self> {
        match self {
            Self::Leaf { .. } => None,
            Self::Node4 {
                keys,
                children,
                count,
                ..
            } => (0..usize::from(*count))
                .find(|&i| keys[i] == byte)
                .and_then(|i| children[i].as_deref()),
            Self::Node16 {
                keys,
                children,
                count,
                ..
            } => find_in_node16(keys, *count, byte).and_then(|i| children[i].as_deref()),
            Self::Node48 {
                index, children, ..
            } => {
                let slot = index[usize::from(byte)];
                if slot == EMPTY_SLOT {
                    None
                } else {
                    children[usize::from(slot)].as_deref()
                }
            }
            Self::Node256 { children, .. } => children[usize::from(byte)].as_deref(),
        }
    }

    fn take_child(&mut self, byte: u8) -> Option<Box<Self>> {
        match self {
            Self::Leaf { .. } => None,
            Self::Node4 {
                keys,
                children,
                count,
                ..
            } => (0..usize::from(*count))
                .find(|&i| keys[i] == byte)
                .and_then(|i| children[i].take()),
            Self::Node16 {
                keys,
                children,
                count,
                ..
            } => find_in_node16(keys, *count, byte).and_then(|i| children[i].take()),
            Self::Node48 {
                index, children, ..
            } => {
                let slot = index[usize::from(byte)];
                if slot == EMPTY_SLOT {
                    None
                } else {
                    children[usize::from(slot)].take()
                }
            }
            Self::Node256 { children, .. } => children[usize::from(byte)].take(),
        }
    }

    fn put_child(mut self: Box<Self>, byte: u8, child: Box<Self>) -> Box<Self> {
        match self.as_mut() {
            Self::Node4 {
                keys,
                children,
                count,
                ..
            } => {
                if let Some(pos) = (0..usize::from(*count)).find(|&i| keys[i] == byte) {
                    children[pos] = Some(child);
                    return self;
                }
                if *count < 4 {
                    let idx = usize::from(*count);
                    keys[idx] = byte;
                    children[idx] = Some(child);
                    *count += 1;
                    return self;
                }
                grow_4_to_16(self).put_child(byte, child)
            }
            Self::Node16 {
                keys,
                children,
                count,
                ..
            } => {
                if let Some(pos) = find_in_node16(keys, *count, byte) {
                    children[pos] = Some(child);
                    return self;
                }
                if *count < 16 {
                    let idx = usize::from(*count);
                    keys.0[idx] = byte;
                    children[idx] = Some(child);
                    *count += 1;
                    return self;
                }
                grow_16_to_48(self).put_child(byte, child)
            }
            Self::Node48 {
                index,
                children,
                count,
                ..
            } => {
                let slot = index[usize::from(byte)];
                if slot != EMPTY_SLOT {
                    children[usize::from(slot)] = Some(child);
                    return self;
                }
                if *count < 48 {
                    let idx = *count;
                    index[usize::from(byte)] = idx;
                    children[usize::from(idx)] = Some(child);
                    *count += 1;
                    return self;
                }
                grow_48_to_256(self).put_child(byte, child)
            }
            Self::Node256 { children, .. } => {
                children[usize::from(byte)] = Some(child);
                self
            }
            Self::Leaf { .. } => self,
        }
    }

    fn strip_prefix(&mut self, n: usize) {
        match self {
            Self::Leaf { .. } => {}
            Self::Node4 { prefix, .. }
            | Self::Node16 { prefix, .. }
            | Self::Node48 { prefix, .. }
            | Self::Node256 { prefix, .. } => {
                prefix.drain(..n);
            }
        }
    }
}

fn insert_node(cur: Option<Box<ArtNode>>, key: &[u8], depth: usize, sym: SymId) -> Box<ArtNode> {
    let Some(mut node) = cur else {
        return Box::new(ArtNode::Leaf {
            key: key.to_vec().into_boxed_slice(),
            sym,
        });
    };
    if let ArtNode::Leaf {
        key: existing_key, ..
    } = node.as_ref()
    {
        let common = common_prefix_len(&existing_key[depth..], &key[depth..]);
        let prefix = key[depth..depth + common].to_vec();
        let old_byte = existing_key[depth + common];
        let new_byte = key[depth + common];
        let new_leaf = Box::new(ArtNode::Leaf {
            key: key.to_vec().into_boxed_slice(),
            sym,
        });
        let branch = new_node4(prefix);
        return branch
            .put_child(old_byte, node)
            .put_child(new_byte, new_leaf);
    }
    let common = common_prefix_len(node.prefix(), &key[depth..]);
    if common < node.prefix().len() {
        let split_prefix = node.prefix()[..common].to_vec();
        let old_byte = node.prefix()[common];
        let new_byte = key[depth + common];
        node.strip_prefix(common + 1);
        let new_leaf = Box::new(ArtNode::Leaf {
            key: key.to_vec().into_boxed_slice(),
            sym,
        });
        return new_node4(split_prefix)
            .put_child(old_byte, node)
            .put_child(new_byte, new_leaf);
    }
    let next_depth = depth + common;
    let byte = key[next_depth];
    let child = node.take_child(byte);
    let updated = insert_node(child, key, next_depth + 1, sym);
    node.put_child(byte, updated)
}

fn common_prefix_len(a: &[u8], b: &[u8]) -> usize {
    a.iter().zip(b.iter()).take_while(|(x, y)| x == y).count()
}

fn new_node4(prefix: Vec<u8>) -> Box<ArtNode> {
    Box::new(ArtNode::Node4 {
        prefix,
        keys: [0; 4],
        children: [None, None, None, None],
        count: 0,
    })
}

fn grow_4_to_16(node: Box<ArtNode>) -> Box<ArtNode> {
    let ArtNode::Node4 {
        prefix,
        keys,
        mut children,
        count,
    } = *node
    else {
        return node;
    };
    let mut k16 = [0u8; 16];
    let mut c16: [Option<Box<ArtNode>>; 16] = std::array::from_fn(|_| None);
    for i in 0..usize::from(count) {
        k16[i] = keys[i];
        c16[i] = children[i].take();
    }
    Box::new(ArtNode::Node16 {
        prefix,
        keys: Keys16(k16),
        children: c16,
        count,
    })
}

fn grow_16_to_48(node: Box<ArtNode>) -> Box<ArtNode> {
    let ArtNode::Node16 {
        prefix,
        keys,
        mut children,
        count,
    } = *node
    else {
        return node;
    };
    let mut index = [EMPTY_SLOT; 256];
    let mut c48: Box<[Option<Box<ArtNode>>; 48]> = Box::new(std::array::from_fn(|_| None));
    for i in 0..usize::from(count) {
        index[usize::from(keys.0[i])] = i as u8;
        c48[i] = children[i].take();
    }
    Box::new(ArtNode::Node48 {
        prefix,
        index,
        children: c48,
        count,
    })
}

fn grow_48_to_256(node: Box<ArtNode>) -> Box<ArtNode> {
    let ArtNode::Node48 {
        prefix,
        index,
        mut children,
        ..
    } = *node
    else {
        return node;
    };
    let mut c256: Box<[Option<Box<ArtNode>>; 256]> = Box::new(std::array::from_fn(|_| None));
    for (byte, &slot) in index.iter().enumerate() {
        if slot != EMPTY_SLOT {
            c256[byte] = children[usize::from(slot)].take();
        }
    }
    Box::new(ArtNode::Node256 {
        prefix,
        children: c256,
    })
}

#[inline]
fn find_in_node16(keys: &Keys16, count: u8, byte: u8) -> Option<usize> {
    // 16-byte aligned SWAR comparison (auto-vectorizes to SSE2 pcmpeqb + pmovmskb with zero unsafe).
    let lo = u64::from_le_bytes(keys.0[0..8].try_into().expect("8 bytes"));
    let hi = u64::from_le_bytes(keys.0[8..16].try_into().expect("8 bytes"));
    let m_lo = swar_eq_mask_8(lo, byte);
    let m_hi = swar_eq_mask_8(hi, byte);
    let valid = (1u32 << u32::from(count)) - 1;
    let mask = (u32::from(m_lo) | (u32::from(m_hi) << 8)) & valid;
    if mask != 0 {
        Some(mask.trailing_zeros() as usize)
    } else {
        None
    }
}

#[inline]
const fn swar_eq_mask_8(word: u64, target: u8) -> u8 {
    let x = word ^ (0x0101_0101_0101_0101u64 * target as u64);
    let m = (x.wrapping_sub(0x0101_0101_0101_0101u64)) & !x & 0x8080_8080_8080_8080u64;
    (((m >> 7).wrapping_mul(0x0102_0408_1020_4080u64)) >> 56) as u8
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn art_interner_exercises_all_four_node_sizes() {
        let mut art = ArtInterner::new();
        let mut ids = Vec::new();
        // 64 distinct single-byte keys force Node4 -> Node16 -> Node48 -> Node256 transitions.
        for b in 33u8..=126u8 {
            let s = format!("{}", b as char);
            let id = art.intern(&s);
            ids.push((s, id));
        }
        // Prefix-sharing identifiers test path compression and splitting.
        for name in ["alpha", "alphabet", "alpine", "al", "beta", "beta_2", ""] {
            let id = art.intern(name);
            assert_eq!(art.intern(name), id);
            assert_eq!(art.get(name), Some(id));
            assert_eq!(art.resolve(id), name);
        }
        for (s, id) in ids {
            assert_eq!(art.get(&s), Some(id));
            assert_eq!(art.resolve(id), s);
        }
    }
}
