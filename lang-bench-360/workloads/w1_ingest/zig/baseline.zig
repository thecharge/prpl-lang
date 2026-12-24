const std = @import("std");

extern "c" fn fopen(path: [*:0]const u8, mode: [*:0]const u8) ?*anyopaque;
extern "c" fn fclose(f: *anyopaque) c_int;
extern "c" fn fgets(buf: [*]u8, n: c_int, f: *anyopaque) ?[*]u8;
extern "c" fn printf(fmt: [*:0]const u8, ...) c_int;

fn mix64(x0: u64) u64 {
    var x = x0;
    x ^= x >> 30;
    x *%= 0xbf58476d1ce4e5b9;
    x ^= x >> 27;
    x *%= 0x94d049bb133111eb;
    x ^= x >> 31;
    return x;
}

fn parseIntAfter(line: []const u8, key: []const u8) ?i64 {
    const idx = std.mem.indexOf(u8, line, key) orelse return null;
    const rest = line[idx + key.len ..];
    var end: usize = 0;
    while (end < rest.len and rest[end] >= '0' and rest[end] <= '9') : (end += 1) {}
    if (end == 0) return null;
    return std.fmt.parseInt(i64, rest[0..end], 10) catch null;
}

fn parseStrAfter(line: []const u8, key: []const u8) ?[]const u8 {
    const idx = std.mem.indexOf(u8, line, key) orelse return null;
    const rest = line[idx + key.len ..];
    const q = std.mem.indexOfScalar(u8, rest, '"') orelse return null;
    return rest[0..q];
}

pub fn main(init: std.process.Init.Minimal) void {
    var it = init.args.iterate();
    _ = it.next();
    const path = it.next() orelse return;
    const f = fopen(path, "rb") orelse return;
    defer _ = fclose(f);

    var buf: [1024]u8 = undefined;
    var total: i64 = 0;
    var matched: i64 = 0;
    var sum_lat: i64 = 0;
    var max_lat: i64 = 0;
    var sum_bytes: i64 = 0;
    var hash: u64 = 0x14650fb0739d0383;

    while (fgets(&buf, 1024, f) != null) {
        const line = std.mem.sliceTo(&buf, 0);
        if (line.len == 0 or line[0] != '{') continue;
        total += 1;
        const ts = parseIntAfter(line, "\"ts\":") orelse continue;
        const svc = parseStrAfter(line, "\"svc\":\"") orelse continue;
        const lvl = parseStrAfter(line, "\"lvl\":\"") orelse continue;
        const lat = parseIntAfter(line, "\"lat\":") orelse continue;
        const bytes = parseIntAfter(line, "\"bytes\":") orelse continue;

        const lvl_ok = std.mem.eql(u8, lvl, "error") or std.mem.eql(u8, lvl, "warn");
        const svc_ok = std.mem.eql(u8, svc, "checkout") or std.mem.eql(u8, svc, "billing");
        if (lvl_ok and svc_ok and lat >= 250) {
            matched += 1;
            sum_lat += lat;
            if (lat > max_lat) max_lat = lat;
            sum_bytes += bytes;
            const k = @as(u64, @bitCast(ts)) ^ (@as(u64, @bitCast(lat)) << 17) ^ (@as(u64, @bitCast(bytes)) << 33);
            hash ^= mix64(k);
        }
    }

    _ = printf("W1 total=%lld matched=%lld sum_lat=%lld max_lat=%lld sum_bytes=%lld hash=%016llx\n",
        @as(c_longlong, total), @as(c_longlong, matched), @as(c_longlong, sum_lat),
        @as(c_longlong, max_lat), @as(c_longlong, sum_bytes), @as(c_ulonglong, hash));
}
