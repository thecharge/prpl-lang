//! Tier-0 memory accounting. Tree scopes own byte counts. Slab scopes save rewind offsets.
pub(super) enum Regions {
    Tree(Vec<u64>),
    Slab(Vec<u64>),
}

impl Regions {
    pub(super) fn new(backend: Option<&String>) -> Self {
        if backend.is_some_and(|name| name == prpl_constants::memory::SLAB) {
            Self::Slab(vec![0])
        } else {
            Self::Tree(vec![0])
        }
    }

    pub(super) fn enter(&mut self, live: u64) {
        match self {
            Self::Tree(counts) => counts.push(0),
            Self::Slab(offsets) => offsets.push(live),
        }
    }

    pub(super) fn charge(&mut self, bytes: u64) {
        if let Self::Tree(counts) = self
            && let Some(scope) = counts.last_mut()
        {
            *scope += bytes;
        }
    }

    pub(super) fn promote(&mut self, live: u64, depth: usize, bytes: u64) {
        if depth == 0 {
            return;
        }
        match self {
            Self::Tree(counts) => {
                let current = counts.len() - 1;
                let moved = bytes.min(counts[current]);
                counts[current] -= moved;
                counts[current.saturating_sub(depth)] += moved;
            }
            Self::Slab(offsets) => {
                let current = offsets.len() - 1;
                let moved = bytes.min(live - offsets[current]);
                for offset in &mut offsets[current.saturating_sub(depth) + 1..] {
                    *offset += moved;
                }
            }
        }
    }

    pub(super) fn leave(&mut self, live: u64, keep: u64) -> u64 {
        match self {
            Self::Tree(counts) if counts.len() > 1 => {
                let used = counts.pop().unwrap_or_default();
                let retained = keep.min(used);
                self.charge(retained);
                used - retained
            }
            Self::Slab(offsets) if offsets.len() > 1 => {
                let mark = offsets.pop().unwrap_or_default();
                (live - mark).saturating_sub(keep)
            }
            _ => 0,
        }
    }
}

#[test]
fn nested_promotions_and_rewinds_agree() {
    for mut ledger in [Regions::Tree(vec![0]), Regions::Slab(vec![0])] {
        ledger.enter(0);
        ledger.charge(50);
        ledger.enter(50);
        ledger.charge(80);
        ledger.promote(130, 2, 20);
        assert_eq!(ledger.leave(130, 10), 50);
        assert_eq!(ledger.leave(80, 0), 60);
        assert_eq!(ledger.leave(20, 0), 0);
    }
}
