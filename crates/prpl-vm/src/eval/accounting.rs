//! VM logical storage and owner selection, independent of process RSS.
use prpl_constants::memory::{SLAB, TREE};
use std::collections::BTreeMap;

/// The root and resolved function owners of a linked program.
#[derive(Clone, Debug)]
pub struct MemoryPlan {
    /// Entry package name.
    pub root: String,
    /// Linked function name to package name.
    pub owners: BTreeMap<String, String>,
    /// Cluster selection for packages without explicit overrides.
    pub backend: String,
    /// Named overrides from the application.
    pub overrides: BTreeMap<String, String>,
}

impl MemoryPlan {
    pub(super) fn profile_name<'a>(&self, linked: &'a str) -> std::borrow::Cow<'a, str> {
        if let Some(owner) = self.owners.get(linked)
            && let Some((id, local)) = linked.strip_prefix("__m").and_then(|s| s.split_once("__"))
            && id.parse::<usize>().is_ok()
        {
            return std::borrow::Cow::Owned(format!("{owner}.{local}"));
        }
        std::borrow::Cow::Borrowed(linked)
    }

    pub(super) fn selected(&self, owner: &str) -> &str {
        self.overrides.get(owner).unwrap_or(&self.backend)
    }
}

/// Counters updated on actual growth and rewinds of VM storage.
/// Each slot addresses 16 bytes of live VM values, including the final partial unit.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize)]
pub struct SlotCounts {
    /// Units occupied at completion.
    pub live: u64,
    /// Greatest simultaneous live unit count.
    pub peak: u64,
    /// Total unit transitions from vacant to occupied.
    pub acquired: u64,
    /// Total transitions back to vacant.
    pub released: u64,
}

impl SlotCounts {
    pub(super) fn observe(&mut self, bytes: u64) {
        let now = bytes.div_ceil(16);
        self.acquired = self.acquired.saturating_add(now.saturating_sub(self.live));
        self.released = self.released.saturating_add(self.live.saturating_sub(now));
        self.live = now;
        self.peak = self.peak.max(now);
    }
}

impl super::VmConfig {
    pub(super) fn profile_name<'a>(&self, linked: &'a str) -> std::borrow::Cow<'a, str> {
        self.memory
            .as_ref()
            .map_or_else(|| linked.into(), |plan| plan.profile_name(linked))
    }

    pub(super) fn backend(&self, owner: &str) -> &str {
        let selected = self
            .memory
            .as_ref()
            .map(|plan| plan.selected(owner))
            .or_else(|| {
                self.env_vars
                    .get(prpl_constants::env::MEMORY_BACKEND)
                    .map(String::as_str)
            });
        match selected {
            Some(SLAB) => SLAB,
            Some("fixed_slab") => "fixed_slab",
            _ => TREE,
        }
    }

    pub(super) fn root(&self) -> &str {
        self.memory
            .as_ref()
            .map_or("main", |plan| plan.root.as_str())
    }
}

// Charge and capacity answer different questions. Count usable data slots, including
// unoccupied slots, without attributing allocator metadata or hash control bytes.
// Shared immutable rows count once per reference in this per-binding measure.
pub(super) fn collection_capacity(bindings: &super::Bindings<super::Value>) -> usize {
    bindings
        .iter()
        .map(|(name, value)| {
            let index = bindings
                .index(name)
                .map_or(0, crate::value::sets::SetIndex::data_capacity);
            data_capacity(value).saturating_add(index)
        })
        .fold(0, usize::saturating_add)
}

fn data_capacity(value: &super::Value) -> usize {
    use crate::value::Value;
    let items = |xs: &[Value]| xs.iter().map(data_capacity).fold(0, usize::saturating_add);
    match value {
        Value::Text(s) | Value::JsonText(s) | Value::Decimal(s) => s.capacity(),
        Value::List(xs) => (xs.capacity() * size_of::<Value>()).saturating_add(items(xs)),
        Value::InputList(xs) => size_of_val(xs.as_ref()).saturating_add(items(xs)),
        Value::FloatList(row) => row.data_capacity(),
        Value::Record(fields) => {
            let entries = fields.capacity() * size_of::<(String, Value)>();
            fields.iter().fold(entries, |n, (key, v)| {
                n.saturating_add(key.capacity())
                    .saturating_add(data_capacity(v))
            })
        }
        _ => 0,
    }
}
