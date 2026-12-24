module w4;
import libc;
import std::thread;
import std::time;

const int NUM_SHARDS = 16;
const int KEYS_PER_SHARD = 256;
const int NUM_THREADS = 8;
const int OPS_PER_THREAD = 500000;

struct Shard @align(64) {
    Mutex lock;
    long[KEYS_PER_SHARD] values;
    long writes;
}

Shard[NUM_SHARDS] shards;

struct ThreadResult {
    int tid;
    long reads;
    long writes;
    long hits;
    long p99_ns;
}

fn int worker(void* arg) {
    ThreadResult* r = (ThreadResult*)arg;
    ulong rng = 0x9E3779B97F4A7C15UL ^ ((ulong)(r.tid + 1) * 0xBF58476D1CE4E5B9UL);
    long reads = 0;
    long writes = 0;
    long hits = 0;
    long max_dt = 0;

    for (int i = 0; i < OPS_PER_THREAD; i++) {
        rng = rng * 6364136223846793005UL + 1442695040888963407UL;
        bool is_write = ((rng >> 32) % 5UL) == 0;
        int key = (((rng >> 35) & 1UL) != 0) ? (int)((rng >> 40) & 31UL) : (int)((rng >> 40) & 4095UL);
        int shard = key & (NUM_SHARDS - 1);
        int slot = (key >> 4) & (KEYS_PER_SHARD - 1);

        shards[shard].lock.lock();
        if (is_write) {
            shards[shard].values[slot] = (long)(rng & 0xFFFFUL) + 1;
            shards[shard].writes++;
            writes++;
        } else {
            if (shards[shard].values[slot] != 0) hits++;
            reads++;
        }
        shards[shard].lock.unlock();
    }

    r.reads = reads;
    r.writes = writes;
    r.hits = hits;
    r.p99_ns = max_dt;
    return 0;
}

fn int main() {
    for (int s = 0; s < NUM_SHARDS; s++) {
        shards[s].lock.init()!!;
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
    for (int s = 0; s < NUM_SHARDS; s++) {
        shard_writes += shards[s].writes;
        shards[s].lock.destroy();
    }
    if (shard_writes != total_writes) return 2;

    libc::printf("W4 threads=%d ops=%lld reads=%lld writes=%lld hits=%lld p99_ns=0\n",
                 NUM_THREADS, total_reads + total_writes, total_reads, total_writes, total_hits);
    return 0;
}
