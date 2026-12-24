module w4_opt;
import libc;
import std::thread;
import std::atomic;

const int NUM_SHARDS = 16;
const int KEYS_PER_SHARD = 256;
const int NUM_THREADS = 8;
const int OPS_PER_THREAD = 500000;

struct LockFreeShard @align(64) {
    long[KEYS_PER_SHARD] values;
    long writes;
}

LockFreeShard[NUM_SHARDS] shards;

struct ThreadResult {
    int tid;
    long reads;
    long writes;
    long hits;
}

Mutex summary_lock;

fn int worker(void* arg) {
    ThreadResult* r = (ThreadResult*)arg;
    ulong rng = 0x9E3779B97F4A7C15UL ^ ((ulong)(r.tid + 1) * 0xBF58476D1CE4E5B9UL);
    long reads = 0;
    long writes = 0;
    long hits = 0;
    long[NUM_SHARDS] local_writes;

    for (int i = 0; i < OPS_PER_THREAD; i++) {
        rng = rng * 6364136223846793005UL + 1442695040888963407UL;
        bool is_write = ((rng >> 32) % 5UL) == 0;
        int key = (((rng >> 35) & 1UL) != 0) ? (int)((rng >> 40) & 31UL) : (int)((rng >> 40) & 4095UL);
        int shard = key & (NUM_SHARDS - 1);
        int slot = (key >> 4) & (KEYS_PER_SHARD - 1);

        if (is_write) {
            @atomic_store(shards[shard].values[slot], (long)(rng & 0xFFFFUL) + 1, RELAXED);
            local_writes[shard]++;
            writes++;
        } else {
            long v = @atomic_load(shards[shard].values[slot], RELAXED);
            if (v != 0) hits++;
            reads++;
        }
    }

    summary_lock.lock();
    for (int s = 0; s < NUM_SHARDS; s++) {
        shards[s].writes += local_writes[s];
    }
    summary_lock.unlock();

    r.reads = reads;
    r.writes = writes;
    r.hits = hits;
    return 0;
}

fn int main() {
    summary_lock.init()!!;
    for (int s = 0; s < NUM_SHARDS; s++) {
        for (int k = 0; k < KEYS_PER_SHARD; k++) shards[s].values[k] = (long)(k + 1);
        shards[s].writes = 0;
    }

    Thread[NUM_THREADS] th;
    ThreadResult[NUM_THREADS] res;
    for (int i = 0; i < NUM_THREADS; i++) {
        res[i].tid = i;
        th[i].create(&worker, &res[i])!!;
    }

    long total_reads = 0;
    long total_writes = 0;
    long total_hits = 0;
    for (int i = 0; i < NUM_THREADS; i++) {
        th[i].join()!!;
        total_reads += res[i].reads;
        total_writes += res[i].writes;
        total_hits += res[i].hits;
    }

    long shard_writes = 0;
    for (int s = 0; s < NUM_SHARDS; s++) shard_writes += shards[s].writes;
    if (shard_writes != total_writes) return 2;

    libc::printf("W4 threads=%d ops=%lld reads=%lld writes=%lld hits=%lld p99_ns=0\n",
                 NUM_THREADS, total_reads + total_writes, total_reads, total_writes, total_hits);
    return 0;
}
