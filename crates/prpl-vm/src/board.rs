//! Scope journals retain the old block only until commit or rollback.
use crate::eval::Control;
use crate::value::{Value, VmFault};
use prpl_constants::memory::{COW, DEDUP, EXCLUSIVE};
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

pub(crate) enum Saved {
    Owned(Value),
    Shared(Arc<Value>),
}

#[derive(Default)]
pub(crate) struct Board {
    named: BTreeMap<String, Value>,
    policy: Policy,
}

#[derive(Default)]
enum Policy {
    #[default]
    Default,
    Exclusive(Vec<Option<Slot>>),
    Cow(BTreeMap<String, Arc<Value>>),
    Dedup(Interns),
}

// Only dense, exclusive rows own packed storage. Journal reads remain value copies.
enum Slot {
    Plain(Value),
    Signed(Box<[i8]>),
}

impl Slot {
    fn store(value: Value) -> Self {
        if let Value::List(items) = &value
            && items.len() > 1
            && let Some(bytes) = items.iter().map(Self::byte).collect::<Option<Box<[_]>>>()
        {
            return Self::Signed(bytes);
        }
        Self::Plain(value)
    }

    fn byte(item: &Value) -> Option<i8> {
        match item {
            Value::Int(n) => i8::try_from(*n).ok(),
            _ => None,
        }
    }

    fn load(&self) -> Value {
        match self {
            Self::Plain(value) => value.clone(),
            Self::Signed(bytes) => {
                Value::List(bytes.iter().map(|n| Value::Int(i64::from(*n))).collect())
            }
        }
    }
}

#[derive(Default)]
struct Interns {
    // JSON provenance belongs to the slot. Plain text can share its bytes.
    rows: BTreeMap<String, (usize, bool)>,
    ids: HashMap<Arc<str>, usize>,
    blocks: Vec<Option<(Arc<str>, usize)>>,
    free: Vec<usize>,
}

impl Interns {
    fn insert(&mut self, key: String, text: String, json: bool) {
        let id = if let Some(id) = self.ids.get(text.as_str()) {
            *id
        } else {
            let text: Arc<str> = text.into();
            let id = self.free.pop().unwrap_or(self.blocks.len());
            if id == self.blocks.len() {
                self.blocks.push(None);
            }
            self.ids.insert(text.clone(), id);
            self.blocks[id] = Some((text, 0));
            id
        };
        if let Some((_, count)) = &mut self.blocks[id] {
            *count += 1;
        }
        self.rows.insert(key, (id, json));
    }

    fn remove(&mut self, key: &str) -> bool {
        let Some((id, _)) = self.rows.remove(key) else {
            return false;
        };
        if let Some((text, count)) = &mut self.blocks[id] {
            *count -= 1;
            if *count == 0 {
                self.ids.remove(text.as_ref());
                self.blocks[id] = None;
                self.free.push(id);
            }
        }
        true
    }

    fn value(&self, key: &str) -> Option<Value> {
        let &(id, json) = self.rows.get(key)?;
        let text = self.blocks[id].as_ref()?.0.to_string();
        Some(if json {
            Value::JsonText(text)
        } else {
            Value::Text(text)
        })
    }
}

// Sparse or noncanonical keys retain the ordinary dictionary semantics.
fn dense(key: &str, len: usize) -> Option<usize> {
    let index = key.parse::<usize>().ok()?;
    (index <= len && (key == "0" || !key.starts_with(['0', '+']))).then_some(index)
}

impl Board {
    pub(crate) fn open(args: &[Value], line: usize) -> Result<Self, Control> {
        let field = match args {
            [] | [Value::Text(_) | Value::JsonText(_)] => return Ok(Self::default()),
            [Value::Record(fields)] if fields.len() == 1 => {
                fields.get(prpl_constants::memory::FIELD)
            }
            _ => None,
        };
        let policy = match field {
            Some(Value::Text(s) | Value::JsonText(s)) if s == EXCLUSIVE => {
                Policy::Exclusive(Vec::new())
            }
            Some(Value::Text(s) | Value::JsonText(s)) if s == COW => Policy::Cow(BTreeMap::new()),
            Some(Value::Text(s) | Value::JsonText(s)) if s == DEDUP => {
                Policy::Dedup(Interns::default())
            }
            _ => {
                return Err(Control::Fault(VmFault::new(
                    prpl_diag::code::F005,
                    line,
                    prpl_diag::native::BOARD_STORAGE_POLICY,
                )));
            }
        };
        Ok(Self {
            policy,
            ..Self::default()
        })
    }

    pub(crate) fn read(&self, key: &Value) -> Option<Value> {
        if let (Policy::Exclusive(rows), Value::Int(index)) = (&self.policy, key)
            && let Ok(i) = usize::try_from(*index)
            && let Some(slot) = rows.get(i)
        {
            return slot.as_ref().map(Slot::load);
        }
        match key {
            Value::Text(name) | Value::JsonText(name) => self.get(name),
            other => self.get(&crate::value::show_value(other)),
        }
    }

    pub(crate) fn get(&self, key: &str) -> Option<Value> {
        match &self.policy {
            Policy::Exclusive(rows) => {
                if let Some(i) = dense(key, rows.len())
                    && i < rows.len()
                {
                    return rows[i].as_ref().map(Slot::load);
                }
            }
            Policy::Cow(rows) => return rows.get(key).map(|v| (**v).clone()),
            Policy::Dedup(pool) => {
                if let Some(value) = pool.value(key) {
                    return Some(value);
                }
            }
            Policy::Default => {}
        }
        self.named.get(key).cloned()
    }

    pub(crate) fn save(&self, key: &str) -> Option<Saved> {
        if let Policy::Cow(rows) = &self.policy {
            return rows.get(key).cloned().map(Saved::Shared);
        }
        self.get(key).map(Saved::Owned)
    }

    pub(crate) fn restore(&mut self, key: String, saved: Option<Saved>) {
        match saved {
            Some(Saved::Shared(block)) => {
                if let Policy::Cow(rows) = &mut self.policy {
                    rows.insert(key, block);
                }
            }
            Some(Saved::Owned(v)) => {
                self.replace(key, Some(v));
            }
            None => {
                self.replace(key, None);
            }
        }
    }

    pub(crate) fn replace(&mut self, key: String, value: Option<Value>) -> bool {
        match &mut self.policy {
            Policy::Cow(rows) => return replace_shared(rows, key, value),
            Policy::Exclusive(rows) => {
                // Adjacent columns can arrive out of order. Migrate sparse rows
                // as the bounded dense window reaches them.
                if let Some(i) = dense(&key, rows.len().saturating_add(8)) {
                    while rows.len() <= i {
                        let displaced = self.named.remove(&rows.len().to_string());
                        rows.push(displaced.map(Slot::store));
                    }
                    return std::mem::replace(&mut rows[i], value.map(Slot::store)).is_some();
                }
            }
            Policy::Dedup(pool) => {
                let found = pool.remove(&key) | self.named.remove(&key).is_some();
                match value {
                    Some(Value::Text(text)) => pool.insert(key, text, false),
                    Some(Value::JsonText(text)) => pool.insert(key, text, true),
                    Some(other) => {
                        self.named.insert(key, other);
                    }
                    None => {}
                }
                return found;
            }
            Policy::Default => {}
        }
        match value {
            Some(v) => self.named.insert(key, v),
            None => self.named.remove(&key),
        }
        .is_some()
    }

    pub(crate) fn len(&self) -> usize {
        self.named.len()
            + match &self.policy {
                Policy::Default => 0,
                Policy::Exclusive(rows) => rows.iter().flatten().count(),
                Policy::Cow(rows) => rows.len(),
                Policy::Dedup(pool) => pool.rows.len(),
            }
    }

    pub(crate) fn keys(&self) -> Vec<String> {
        let mut keys: Vec<_> = self.named.keys().cloned().collect();
        match &self.policy {
            Policy::Default => return keys,
            Policy::Exclusive(rows) => keys.extend(
                rows.iter()
                    .enumerate()
                    .filter(|(_, row)| row.is_some())
                    .map(|(i, _)| i.to_string()),
            ),
            Policy::Cow(rows) => keys.extend(rows.keys().cloned()),
            Policy::Dedup(pool) => keys.extend(pool.rows.keys().cloned()),
        }
        keys.sort();
        keys
    }
}

fn replace_shared(
    rows: &mut BTreeMap<String, Arc<Value>>,
    key: String,
    value: Option<Value>,
) -> bool {
    let Some(value) = value else {
        return rows.remove(&key).is_some();
    };
    if let Some(block) = rows.get_mut(&key) {
        if let Some(unique) = Arc::get_mut(block) {
            *unique = value;
        } else {
            *block = Arc::new(value);
        }
        return true;
    }
    rows.insert(key, Arc::new(value));
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exclusive_slots_have_no_shared_owners() {
        let mut b = Board {
            policy: Policy::Exclusive(Vec::new()),
            ..Board::default()
        };
        for i in 0..32 {
            b.replace(i.to_string(), Some(Value::Int(i)));
        }
        b.replace("2".into(), Some(Value::Int(99)));
        assert!(b.named.is_empty());
        let Policy::Exclusive(rows) = b.policy else {
            panic!()
        };
        assert_eq!(rows.len(), 32);
        assert_eq!(rows[2].as_ref().map(Slot::load), Some(Value::Int(99)));
    }

    #[test]
    fn exclusive_packed_rows_restore_without_truncating_wide_updates() {
        let mut board = Board {
            policy: Policy::Exclusive(Vec::new()),
            ..Board::default()
        };
        let narrow = Value::List(vec![Value::Int(-128), Value::Int(127)]);
        let wide = Value::List(vec![Value::Int(-129), Value::Int(128)]);
        board.replace("0".into(), Some(narrow.clone()));
        let Policy::Exclusive(rows) = &board.policy else {
            panic!()
        };
        assert!(matches!(&rows[0], Some(Slot::Signed(bytes)) if **bytes == [-128, 127]));
        let saved = board.save("0");
        board.replace("0".into(), Some(wide.clone()));
        assert_eq!(board.read(&Value::Int(0)), Some(wide));
        board.restore("0".into(), saved);
        assert_eq!(board.get("0"), Some(narrow));
    }

    #[test]
    fn exclusive_columns_can_arrive_out_of_order() {
        let mut b = Board {
            policy: Policy::Exclusive(Vec::new()),
            ..Board::default()
        };
        b.replace("12".into(), Some(Value::Int(44)));
        for i in [0, 1, 3, 4, 2, 6, 9, 15] {
            b.replace(i.to_string(), Some(Value::List(vec![Value::Int(1); 32])));
        }
        assert_eq!(b.get("12"), Some(Value::Int(44)));
        assert_eq!(b.len(), 9);
        assert!(b.named.is_empty());
        let Policy::Exclusive(rows) = b.policy else {
            panic!()
        };
        assert!(matches!(rows[15], Some(Slot::Signed(_))));
    }

    #[test]
    fn deleting_nested_storage_releases_only_the_selected_payload() {
        for policy in [
            Policy::Default,
            Policy::Exclusive(Vec::new()),
            Policy::Cow(BTreeMap::new()),
            Policy::Dedup(Interns::default()),
        ] {
            let mut board = Board {
                policy,
                ..Board::default()
            };
            let mut insert = |key: &str| {
                let items: Arc<[Value]> = Arc::from([Value::Text(key.to_owned())]);
                let weak = Arc::downgrade(&items);
                let row = Value::Record(indexmap::IndexMap::from([(
                    "items".to_owned(),
                    Value::InputList(items),
                )]));
                board.replace(key.to_owned(), Some(Value::List(vec![row])));
                weak
            };
            let neighbor = insert("0");
            let removed = insert("1");
            assert!(removed.upgrade().is_some());
            assert!(board.replace("1".to_owned(), None));
            assert!(removed.upgrade().is_none());
            assert_eq!(neighbor.strong_count(), 1);
            assert_eq!(board.keys(), ["0"]);
            drop(board);
            assert!(neighbor.upgrade().is_none());
        }
    }

    #[test]
    fn shared_journal_detaches_only_after_a_loan() {
        let mut b = Board {
            policy: Policy::Cow(BTreeMap::new()),
            ..Board::default()
        };
        let address = |b: &Board| {
            let Policy::Cow(rows) = &b.policy else {
                panic!()
            };
            Arc::as_ptr(&rows["slot"])
        };
        b.replace("slot".into(), Some(Value::Int(1)));
        let original = address(&b);
        b.replace("slot".into(), Some(Value::Int(2)));
        assert_eq!(address(&b), original);
        let saved = b.save("slot");
        b.replace("slot".into(), Some(Value::Int(3)));
        assert_ne!(address(&b), original);
        b.restore("slot".into(), saved);
        assert_eq!(address(&b), original);
        assert_eq!(b.get("slot"), Some(Value::Int(2)));
    }

    #[test]
    fn intern_handles_retire_only_on_last_delete() {
        let mut pool = Interns::default();
        for i in 0..80 {
            pool.insert(i.to_string(), format!("group {}", i % 12), false);
        }
        assert_eq!(pool.ids.len(), 12);
        assert_eq!(pool.rows["0"], pool.rows["12"]);
        let handle = pool.rows["0"];
        for i in (0..80).step_by(12) {
            assert!(pool.remove(&i.to_string()));
        }
        assert!(!pool.ids.contains_key("group 0"));
        pool.insert("new".into(), "fresh".into(), false);
        assert_eq!(pool.rows["new"], handle);
        assert_eq!(pool.blocks.len(), 12);
        assert_eq!(pool.value("new"), Some(Value::Text("fresh".into())));
        pool.insert("j".into(), "{\"ok\":true}".into(), true);
        assert_eq!(
            pool.value("j"),
            Some(Value::JsonText("{\"ok\":true}".into()))
        );
        assert_eq!(pool.value("missing"), None);
    }

    #[test]
    fn board_open_selects_requested_policy_or_faults() {
        let mk = |name: &str| {
            Value::Record(indexmap::IndexMap::from([(
                prpl_constants::memory::FIELD.to_owned(),
                Value::Text(name.to_owned()),
            )]))
        };
        assert!(matches!(
            Board::open(&[mk(EXCLUSIVE)], 1),
            Ok(Board {
                policy: Policy::Exclusive(_),
                ..
            })
        ));
        assert!(matches!(
            Board::open(&[mk(COW)], 1),
            Ok(Board {
                policy: Policy::Cow(_),
                ..
            })
        ));
        assert!(matches!(
            Board::open(&[mk(DEDUP)], 1),
            Ok(Board {
                policy: Policy::Dedup(_),
                ..
            })
        ));
        assert!(Board::open(&[], 1).is_ok());
        assert!(matches!(
            Board::open(&[mk("bogus")], 7),
            Err(Control::Fault(f)) if f.code == prpl_diag::code::F005 && f.line == 7
        ));
    }

    #[test]
    fn dense_key_validation_rejects_noncanonical_indices() {
        for (key, len, want) in [
            ("0", 0, Some(0)),
            ("1", 1, Some(1)),
            ("2", 1, None),
            ("01", 5, None),
            ("+1", 5, None),
            ("abc", 5, None),
        ] {
            assert_eq!(dense(key, len), want);
        }
    }
}
