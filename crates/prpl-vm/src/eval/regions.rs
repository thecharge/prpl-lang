//! Each lexical scope follows its owner's storage policy. Mixed chains share live bytes.
enum Scope {
    Tree(u64),
    Slab(u64),
}

impl Scope {
    fn new(backend: &str, live: u64) -> Self {
        match backend {
            prpl_constants::memory::SLAB | "fixed_slab" => Self::Slab(live),
            _ => Self::Tree(0),
        }
    }

    fn used(&self, live: u64) -> u64 {
        match self {
            Self::Tree(count) => *count,
            Self::Slab(mark) => live - *mark,
        }
    }
    fn charge(&mut self, bytes: u64) {
        if let Self::Tree(count) = self {
            *count += bytes;
        }
    }
}

pub(super) struct Regions(Vec<Scope>);

impl Regions {
    pub(super) fn new(backend: &str) -> Self {
        Self(vec![Scope::new(backend, 0)])
    }

    pub(super) fn enter(&mut self, live: u64, backend: &str) {
        self.0.push(Scope::new(backend, live));
    }

    pub(super) fn charge(&mut self, bytes: u64) {
        if let Some(scope) = self.0.last_mut() {
            scope.charge(bytes);
        }
    }

    pub(super) fn promote(&mut self, live: u64, depth: usize, bytes: u64) {
        let current = self.0.len() - 1;
        let target = current.saturating_sub(depth);
        if target == current {
            return;
        }
        let moved = bytes.min(self.0[current].used(live));
        if let Scope::Tree(count) = &mut self.0[current] {
            *count -= moved;
        }
        self.0[target].charge(moved);
        for scope in &mut self.0[target + 1..] {
            if let Scope::Slab(mark) = scope {
                *mark += moved;
            }
        }
    }

    pub(super) fn leave(&mut self, live: u64, keep: u64) -> u64 {
        if self.0.len() <= 1 {
            return 0;
        }
        let used = self.0.pop().expect("non-root scope").used(live);
        let retained = keep.min(used);
        self.charge(retained);
        used - retained
    }
}

#[test]
fn nested_promotions_and_rewinds_agree() {
    for mask in 0..8 {
        let backend = |bit| if mask & bit == 0 { "tree" } else { "slab" };
        let mut ledger = Regions::new(backend(1));
        ledger.enter(0, backend(2));
        ledger.charge(50);
        ledger.enter(50, backend(4));
        ledger.charge(80);
        ledger.promote(130, 2, 20);
        assert_eq!(ledger.leave(130, 10), 50);
        assert_eq!(ledger.leave(80, 0), 60);
        assert_eq!(ledger.leave(20, 0), 0);
    }
}
