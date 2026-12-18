//! Each memory boundary sees the current rows and journals their first writes.
//! Nested commits remain reversible until the outermost boundary succeeds.
use super::{BTreeMap, RingBuf, Value, Vm};

#[derive(Default)]
pub(super) struct Savepoint {
    board_count: usize,
    ring_count: usize,
    rows: BTreeMap<usize, BTreeMap<String, Option<crate::board::Saved>>>,
    rings: BTreeMap<usize, RingBuf<Value>>,
}

impl Vm<'_> {
    pub(super) fn begin_handles(&mut self) {
        self.savepoints.push(Savepoint {
            board_count: self.boards.len(),
            ring_count: self.rings.len(),
            ..Savepoint::default()
        });
    }

    pub(crate) fn edit_ring(&mut self, id: usize) -> Option<&mut RingBuf<Value>> {
        let ring = self.rings.get_mut(id)?;
        for scope in &mut self.savepoints {
            if id < scope.ring_count {
                scope.rings.entry(id).or_insert_with(|| ring.clone());
            }
        }
        Some(ring)
    }

    pub(crate) fn write_row(&mut self, id: usize, key: String, value: Option<Value>) -> bool {
        let Some(board) = self.boards.get_mut(id) else {
            return false;
        };
        for scope in &mut self.savepoints {
            if id < scope.board_count {
                let rows = scope.rows.entry(id).or_default();
                if !rows.contains_key(&key) {
                    rows.insert(key.clone(), board.save(&key));
                }
            }
        }
        board.replace(key, value)
    }

    pub(super) fn finish_handles(&mut self, commit: bool) {
        let Some(scope) = self.savepoints.pop() else {
            return;
        };
        if commit {
            return;
        }
        self.boards.truncate(scope.board_count);
        self.rings.truncate(scope.ring_count);
        for (id, rows) in scope.rows {
            for (key, value) in rows {
                self.boards[id].restore(key, value);
            }
        }
        for (id, ring) in scope.rings {
            self.rings[id] = ring;
        }
    }
}
