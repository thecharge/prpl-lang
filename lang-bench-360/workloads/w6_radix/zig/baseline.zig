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

    const raw_src = malloc(n * @sizeOf(u32)) orelse return;
    defer free(raw_src);
    const raw_dst = malloc(n * @sizeOf(u32)) orelse return;
    defer free(raw_dst);
    var src: [*]u32 = @ptrCast(@alignCast(raw_src));
    var dst: [*]u32 = @ptrCast(@alignCast(raw_dst));

    var rng: u64 = 0x123456789ABCDEF0;
    for (0..n) |i| {
        rng = rng *% 6364136223846793005 +% 1442695040888963407;
        src[i] = @truncate(rng >> 32);
    }

    var counts: [256]usize = @splat(0);
    for (0..4) |pass| {
        const shift: u5 = @intCast(pass * 8);
        counts = @splat(0);
        for (0..n) |i| counts[(src[i] >> shift) & 0xFF] += 1;
        var sum: usize = 0;
        for (0..256) |k| {
            const c = counts[k];
            counts[k] = sum;
            sum += c;
        }
        for (0..n) |i| {
            const v = src[i];
            const b = (v >> shift) & 0xFF;
            dst[counts[b]] = v;
            counts[b] += 1;
        }
        const tmp = src;
        src = dst;
        dst = tmp;
    }

    var checksum: u64 = 0x9E3779B97F4A7C15;
    var sorted: u32 = 1;
    var prev: u32 = 0;
    for (0..n) |i| {
        const v = src[i];
        if (i > 0 and v < prev) sorted = 0;
        prev = v;
        checksum = checksum *% 31 +% @as(u64, v);
    }
    _ = printf("W6 pixels=%zu sorted=%u min=%u mid=%u max=%u checksum=%016llx\n", n, sorted, src[0], src[n / 2], src[n - 1], checksum);
}
