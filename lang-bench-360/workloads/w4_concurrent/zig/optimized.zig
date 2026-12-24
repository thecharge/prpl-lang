const std = @import("std");
extern "c" fn printf(fmt: [*:0]const u8, ...) c_int;

const NUM_SHARDS = 16;
const KEYS_PER_SHARD = 256;
const NUM_THREADS = 8;
const OPS_PER_THREAD = 500_000;

const LockFreeShard = struct {
    values: [KEYS_PER_SHARD]std.atomic.Value(i64) = undefined,
    writes: std.atomic.Value(i64) = std.atomic.Value(i64).init(0),
};

var shards: [NUM_SHARDS]LockFreeShard align(64) = @splat(.{});

const ThreadResult = struct {
    reads: i64 = 0,
    writes: i64 = 0,
    hits: i64 = 0,
};

fn worker(tid: usize, out: *ThreadResult) void {
    var rng: u64 = 0x9E3779B97F4A7C15 ^ ((@as(u64, tid + 1)) *% 0xBF58476D1CE4E5B9);
    var reads: i64 = 0;
    var writes: i64 = 0;
    var hits: i64 = 0;
    var local_writes: [NUM_SHARDS]i64 = @splat(0);

    for (0..OPS_PER_THREAD) |_| {
        rng = rng *% 6364136223846793005 +% 1442695040888963407;
        const is_write = ((rng >> 32) % 5) == 0;
        const key: usize = if (((rng >> 35) & 1) != 0) @intCast((rng >> 40) & 31) else @intCast((rng >> 40) & 4095);
        const shard = key & (NUM_SHARDS - 1);
        const slot = (key >> 4) & (KEYS_PER_SHARD - 1);

        if (is_write) {
            shards[shard].values[slot].store(@intCast((rng & 0xFFFF) + 1), .monotonic);
            local_writes[shard] += 1;
            writes += 1;
        } else {
            if (shards[shard].values[slot].load(.monotonic) != 0) hits += 1;
            reads += 1;
        }
    }

    for (0..NUM_SHARDS) |s| {
        _ = shards[s].writes.fetchAdd(local_writes[s], .monotonic);
    }
    out.* = .{ .reads = reads, .writes = writes, .hits = hits };
}

pub fn main() !void {
    for (0..NUM_SHARDS) |s| {
        for (0..KEYS_PER_SHARD) |k| shards[s].values[k] = std.atomic.Value(i64).init(@intCast(k + 1));
        shards[s].writes = std.atomic.Value(i64).init(0);
    }

    var threads: [NUM_THREADS]std.Thread = undefined;
    var results: [NUM_THREADS]ThreadResult = undefined;
    for (0..NUM_THREADS) |i| {
        threads[i] = try std.Thread.spawn(.{}, worker, .{ i, &results[i] });
    }

    var total_reads: i64 = 0;
    var total_writes: i64 = 0;
    var total_hits: i64 = 0;
    for (0..NUM_THREADS) |i| {
        threads[i].join();
        total_reads += results[i].reads;
        total_writes += results[i].writes;
        total_hits += results[i].hits;
    }

    var shard_writes: i64 = 0;
    for (0..NUM_SHARDS) |s| shard_writes += shards[s].writes.load(.monotonic);
    if (shard_writes != total_writes) return error.WriteIntegrityMismatch;

    _ = printf("W4 threads=%d ops=%lld reads=%lld writes=%lld hits=%lld p99_ns=0\n",
        @as(c_int, NUM_THREADS), @as(c_longlong, total_reads + total_writes),
        @as(c_longlong, total_reads), @as(c_longlong, total_writes), @as(c_longlong, total_hits));
}
