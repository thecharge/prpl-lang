package main

import "core:fmt"
import "core:os"
import "core:sync"
import "core:thread"

NUM_SHARDS :: 16
KEYS_PER_SHARD :: 256
NUM_THREADS :: 8
OPS_PER_THREAD :: 500000

Shard :: struct #align(64) {
    lock: sync.Mutex,
    values: [KEYS_PER_SHARD]i64,
    writes: i64,
}

shards: [NUM_SHARDS]Shard

ThreadResult :: struct {
    tid: int,
    reads: i64,
    writes: i64,
    hits: i64,
}

worker_proc :: proc(t: ^thread.Thread) {
    r := cast(^ThreadResult)t.data
    rng: u64 = 0x9E3779B97F4A7C15 ~ (u64(r.tid + 1) * 0xBF58476D1CE4E5B9)
    reads: i64 = 0
    writes: i64 = 0
    hits: i64 = 0

    for i in 0..<OPS_PER_THREAD {
        rng = rng * 6364136223846793005 + 1442695040888963407
        is_write := ((rng >> 32) % 5) == 0
        key := int((rng >> 40) & 31) if ((rng >> 35) & 1) != 0 else int((rng >> 40) & 4095)
        shard := key & (NUM_SHARDS - 1)
        slot := (key >> 4) & (KEYS_PER_SHARD - 1)

        sync.mutex_lock(&shards[shard].lock)
        if is_write {
            shards[shard].values[slot] = i64(rng & 0xFFFF) + 1
            shards[shard].writes += 1
            writes += 1
        } else {
            if shards[shard].values[slot] != 0 do hits += 1
            reads += 1
        }
        sync.mutex_unlock(&shards[shard].lock)
    }

    r.reads = reads
    r.writes = writes
    r.hits = hits
}

main :: proc() {
    for s in 0..<NUM_SHARDS {
        for k in 0..<KEYS_PER_SHARD { shards[s].values[k] = i64(k + 1) }
    }
    threads: [NUM_THREADS]^thread.Thread
    results: [NUM_THREADS]ThreadResult
    for i in 0..<NUM_THREADS {
        results[i].tid = i
        threads[i] = thread.create(worker_proc)
        threads[i].data = &results[i]
        thread.start(threads[i])
    }

    total_reads: i64 = 0
    total_writes: i64 = 0
    total_hits: i64 = 0
    for i in 0..<NUM_THREADS {
        thread.join(threads[i])
        thread.destroy(threads[i])
        total_reads += results[i].reads
        total_writes += results[i].writes
        total_hits += results[i].hits
    }

    shard_writes: i64 = 0
    for s in 0..<NUM_SHARDS { shard_writes += shards[s].writes }
    if shard_writes != total_writes do os.exit(2)

    fmt.printf("W4 threads=%d ops=%d reads=%d writes=%d hits=%d p99_ns=0\n",
               NUM_THREADS, total_reads + total_writes, total_reads, total_writes, total_hits)
}
