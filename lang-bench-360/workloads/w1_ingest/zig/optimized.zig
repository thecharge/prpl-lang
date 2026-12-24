const std = @import("std");

extern "c" fn fopen(path: [*:0]const u8, mode: [*:0]const u8) ?*anyopaque;
extern "c" fn fclose(f: *anyopaque) c_int;
extern "c" fn fseek(f: *anyopaque, off: c_long, whence: c_int) c_int;
extern "c" fn ftell(f: *anyopaque) c_long;
extern "c" fn fread(ptr: [*]u8, size: usize, nmemb: usize, f: *anyopaque) usize;
extern "c" fn malloc(size: usize) ?[*]u8;
extern "c" fn free(ptr: [*]u8) void;
extern "c" fn printf(fmt: [*:0]const u8, ...) c_int;

inline fn mix64(x0: u64) u64 {
    var x = x0;
    x ^= x >> 30;
    x *%= 0xbf58476d1ce4e5b9;
    x ^= x >> 27;
    x *%= 0x94d049bb133111eb;
    x ^= x >> 31;
    return x;
}

inline fn findNlSimd(buf: []const u8, start: usize) usize {
    var p = start;
    const nl_vec: @Vector(32, u8) = @splat('\n');
    while (p + 32 <= buf.len) : (p += 32) {
        const chunk: @Vector(32, u8) = buf[p..][0..32].*;
        const mask: u32 = @bitCast(chunk == nl_vec);
        if (mask != 0) return p + @ctz(mask);
    }
    while (p < buf.len) : (p += 1) {
        if (buf[p] == '\n') return p;
    }
    return buf.len;
}

inline fn parseU64Fast(buf: []const u8, pos: *usize) i64 {
    var v: i64 = 0;
    var p = pos.*;
    while (p < buf.len) {
        const d = buf[p] -% '0';
        if (d >= 10) break;
        v = v * 10 + @as(i64, d);
        p += 1;
    }
    pos.* = p;
    return v;
}

const WorkerResult = struct {
    total: i64 = 0,
    matched: i64 = 0,
    sum_lat: i64 = 0,
    max_lat: i64 = 0,
    sum_bytes: i64 = 0,
    hash: u64 = 0,
};

fn workerFn(slice: []const u8, out: *WorkerResult) void {
    var p: usize = 0;
    var res = WorkerResult{};
    while (p < slice.len) {
        const nl = findNlSimd(slice, p);
        if (p < nl and slice[p] == '{') {
            res.total += 1;
            var q = p + 6;
            const ts = parseU64Fast(slice[0..nl], &q);
            q += 8;
            const svc0 = slice[q];
            var svc_len: usize = 0;
            if (svc0 == 'c' and q + 9 <= nl and std.mem.eql(u8, slice[q .. q + 9], "checkout\"")) {
                svc_len = 9;
            } else if (svc0 == 'b' and q + 8 <= nl and std.mem.eql(u8, slice[q .. q + 8], "billing\"")) {
                svc_len = 8;
            }
            if (svc_len > 0) {
                q += svc_len + 8;
                const lvl0 = slice[q];
                var lvl_len: usize = 0;
                if (lvl0 == 'e' and q + 6 <= nl and std.mem.eql(u8, slice[q .. q + 6], "error\"")) {
                    lvl_len = 6;
                } else if (lvl0 == 'w' and q + 5 <= nl and std.mem.eql(u8, slice[q .. q + 5], "warn\"")) {
                    lvl_len = 5;
                }
                if (lvl_len > 0) {
                    q += lvl_len + 7;
                    const lat = parseU64Fast(slice[0..nl], &q);
                    if (lat >= 250) {
                        q += 9;
                        const bytes = parseU64Fast(slice[0..nl], &q);
                        res.matched += 1;
                        res.sum_lat += lat;
                        if (lat > res.max_lat) res.max_lat = lat;
                        res.sum_bytes += bytes;
                        const k = @as(u64, @bitCast(ts)) ^ (@as(u64, @bitCast(lat)) << 17) ^ (@as(u64, @bitCast(bytes)) << 33);
                        res.hash ^= mix64(k);
                    }
                }
            }
        }
        p = if (nl < slice.len) nl + 1 else slice.len;
    }
    out.* = res;
}

pub fn main(init: std.process.Init.Minimal) !void {
    var it = init.args.iterate();
    _ = it.next();
    const path = it.next() orelse return;
    const f = fopen(path, "rb") orelse return;
    _ = fseek(f, 0, 2);
    const sz: usize = @intCast(ftell(f));
    _ = fseek(f, 0, 0);
    const ptr = malloc(sz) orelse return;
    defer free(ptr);
    const rd = fread(ptr, 1, sz, f);
    _ = fclose(f);
    const data: []const u8 = ptr[0..rd];

    const nthreads: usize = if (rd < 1024 * 1024) 1 else 8;
    var results: [8]WorkerResult = undefined;
    var threads: [8]std.Thread = undefined;

    var cur: usize = 0;
    const chunk = rd / nthreads;
    for (0..nthreads) |i| {
        const s = cur;
        var e = if (i == nthreads - 1) rd else s + chunk;
        if (e < rd) {
            while (e < rd and data[e] != '\n') : (e += 1) {}
            if (e < rd) e += 1;
        }
        cur = e;
        threads[i] = try std.Thread.spawn(.{}, workerFn, .{ data[s..e], &results[i] });
    }

    var total: i64 = 0;
    var matched: i64 = 0;
    var sum_lat: i64 = 0;
    var max_lat: i64 = 0;
    var sum_bytes: i64 = 0;
    var hash: u64 = 0x14650fb0739d0383;
    for (0..nthreads) |i| {
        threads[i].join();
        total += results[i].total;
        matched += results[i].matched;
        sum_lat += results[i].sum_lat;
        if (results[i].max_lat > max_lat) max_lat = results[i].max_lat;
        sum_bytes += results[i].sum_bytes;
        hash ^= results[i].hash;
    }

    _ = printf("W1 total=%lld matched=%lld sum_lat=%lld max_lat=%lld sum_bytes=%lld hash=%016llx\n",
        @as(c_longlong, total), @as(c_longlong, matched), @as(c_longlong, sum_lat),
        @as(c_longlong, max_lat), @as(c_longlong, sum_bytes), @as(c_ulonglong, hash));
}
