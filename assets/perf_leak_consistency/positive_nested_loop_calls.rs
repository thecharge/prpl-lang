// Positive fixture: 2-hop cross-function quadratic loop (evict -> scan_shards).
pub struct ShardTree {
    shards: Vec<Vec<u64>>,
}

impl ShardTree {
    pub fn evict_lru_naive(&mut self, mut count: usize) -> u64 {
        let mut evicted = 0u64;
        while count > 0 {
            let victim = self.scan_shards();
            evicted += victim;
            count -= 1;
        }
        evicted
    }

    pub fn scan_shards(&self) -> u64 {
        let mut best = u64::MAX;
        for shard in &self.shards {
            if let Some(&ts) = shard.first() {
                if ts < best {
                    best = ts;
                }
            }
        }
        best
    }
}
