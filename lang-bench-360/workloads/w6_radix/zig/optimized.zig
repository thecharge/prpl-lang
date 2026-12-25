const std = @import("std");
extern "c" fn printf(fmt: [*:0]const u8, ...) c_int;
extern "c" fn malloc(size: usize) ?*anyopaque;
extern "c" fn free(ptr: ?*anyopaque) void;

pub fn main(init: std.process.Init.Minimal) void {
    var n: usize = 1_000_000;
    var it = init.args.iterate();
    _ = it.next();
    if (it.next()) |arg| {
        n = std.fmt.parseInt(usize, arg, 10) catch 1_000_000;
    }

    const raw_a = malloc(n * @sizeOf(u32)) orelse return;
    defer free(raw_a);
    const raw_b = malloc(n * @sizeOf(u32)) orelse return;
    defer free(raw_b);
    const a: [*]u32 = @ptrCast(@alignCast(raw_a));
    const b: [*]u32 = @ptrCast(@alignCast(raw_b));

    var c0: [2048]usize = @splat(0);
    var c1: [2048]usize = @splat(0);
    var c2: [1024]usize = @splat(0);

    var rng: u64 = 0x123456789ABCDEF0;
    for (0..n) |i| {
        rng = rng *% 6364136223846793005 +% 1442695040888963407;
        const v: u32 = @truncate(rng >> 32);
        a[i] = v;
        c0[v & 2047] += 1;
        c1[(v >> 11) & 2047] += 1;
        c2[v >> 22] += 1;
    }

    var s0: usize = 0;
    var s1: usize = 0;
    for (0..2048) |k| {
        const t0 = c0[k];
        c0[k] = s0;
        s0 += t0;
        const t1 = c1[k];
        c1[k] = s1;
        s1 += t1;
    }
    var s2: usize = 0;
    for (0..1024) |k| {
        const t2 = c2[k];
        c2[k] = s2;
        s2 += t2;
    }

    for (0..n) |i| {
        const v = a[i];
        const idx = v & 2047;
        b[c0[idx]] = v;
        c0[idx] += 1;
    }
    for (0..n) |i| {
        const v = b[i];
        const idx = (v >> 11) & 2047;
        a[c1[idx]] = v;
        c1[idx] += 1;
    }
    for (0..n) |i| {
        const v = a[i];
        const idx = v >> 22;
        b[c2[idx]] = v;
        c2[idx] += 1;
    }

    var checksum: u64 = 0x9E3779B97F4A7C15;
    var sorted: u32 = 1;
    var prev: u32 = 0;
    for (0..n) |i| {
        const v = b[i];
        if (i > 0 and v < prev) sorted = 0;
        prev = v;
        checksum = checksum *% 31 +% @as(u64, v);
    }
    _ = printf("W6 pixels=%zu sorted=%u min=%u mid=%u max=%u checksum=%016llx\n", n, sorted, b[0], b[n / 2], b[n - 1], checksum);
}
