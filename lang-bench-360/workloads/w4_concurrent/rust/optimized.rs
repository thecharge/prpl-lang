use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::Arc;
use std::thread;
use std::time::Instant;

const NUM_SHARDS: usize = 16;
const KEYS_PER_SHARD: usize = 256;
const NUM_THREADS: usize = 8;
const OPS_PER_THREAD: usize = 500_000;

#[repr(align(64))]
struct LockFreeShard {
    values: [AtomicI64; KEYS_PER_SHARD],
    writes: AtomicI64,
}

fn main() {
    let shards: Arc<Vec<LockFreeShard>> = Arc::new(
        (0..NUM_SHARDS)
            .map(|_| LockFreeShard {
                values: std::array::from_fn(|k| AtomicI64::new((k + 1) as i64)),
                writes: AtomicI64::new(0),
            })
            .collect(),
    );

    let mut handles = Vec::with_capacity(NUM_THREADS);
    for tid in 0..NUM_THREADS {
        let shards = Arc::clone(&shards);
        handles.push(thread::spawn(move || {
            let mut rng: u64 = 0x9E3779B97F4A7C15 ^ (((tid + 1) as u64).wrapping_mul(0xBF58476D1CE4E5B9));
            let mut reads: i64 = 0;
            let mut writes: i64 = 0;
            let mut hits: i64 = 0;
            let mut local_writes = [0i64; NUM_SHARDS];
            let mut samples = Vec::with_capacity(OPS_PER_THREAD / 64);

            for i in 0..OPS_PER_THREAD {
                rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
                let is_write = ((rng >> 32) % 5) == 0;
                let key = if ((rng >> 35) & 1) != 0 {
                    ((rng >> 40) & 31) as usize
                } else {
                    ((rng >> 40) & 4095) as usize
                };
                let shard = key & (NUM_SHARDS - 1);
                let slot = (key >> 4) & (KEYS_PER_SHARD - 1);

                let t0 = if (i & 63) == 0 { Some(Instant::now()) } else { None };
                if is_write {
                    shards[shard].values[slot].store(((rng & 0xFFFF) + 1) as i64, Ordering::Relaxed);
                    local_writes[shard] += 1;
                    writes += 1;
                } else {
                    if shards[shard].values[slot].load(Ordering::Relaxed) != 0 { hits += 1; }
                    reads += 1;
                }
                if let Some(t) = t0 {
                    samples.push(t.elapsed().as_nanos() as i64);
                }
            }
            for s in 0..NUM_SHARDS {
                shards[s].writes.fetch_add(local_writes[s], Ordering::Relaxed);
            }
            samples.sort_unstable();
            let p99 = samples[(samples.len() * 99) / 100];
            (reads, writes, hits, p99)
        }));
    }

    let (mut total_reads, mut total_writes, mut total_hits, mut max_p99) = (0i64, 0i64, 0i64, 0i64);
    for h in handles {
        let (r, w, ht, p99) = h.join().unwrap();
        total_reads += r;
        total_writes += w;
        total_hits += ht;
        if p99 > max_p99 { max_p99 = p99; }
    }
    let shard_writes: i64 = shards.iter().map(|s| s.writes.load(Ordering::Relaxed)).sum();
    assert_eq!(shard_writes, total_writes);
    println!("W4 threads={} ops={} reads={} writes={} hits={} p99_ns={}",
             NUM_THREADS, total_reads + total_writes, total_reads, total_writes, total_hits, max_p99);
}
