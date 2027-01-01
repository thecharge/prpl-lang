// Negative fixture: O(1)/O(log N) min-heap pop inside loop (callee has no loop).
use std::collections::BinaryHeap;

pub struct HeapTree {
    heap: BinaryHeap<u64>,
}

impl HeapTree {
    pub fn evict_lru_heap(&mut self, mut count: usize) -> u64 {
        let mut evicted = 0u64;
        while count > 0 {
            if let Some(victim) = self.pop_min_leaf() {
                evicted += victim;
            }
            count -= 1;
        }
        evicted
    }

    pub fn pop_min_leaf(&mut self) -> Option<u64> {
        self.heap.pop()
    }
}
