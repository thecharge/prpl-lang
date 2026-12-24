const std = @import("std");
extern "c" fn printf(fmt: [*:0]const u8, ...) c_int;

inline fn fnv1a(s: []const u8) u64 {
    var h: u64 = 0xcbf29ce484222325;
    for (s) |b| {
        h ^= b;
        h *%= 0x100000001b3;
    }
    return h;
}

pub fn main(init: std.process.Init.Minimal) void {
    var it = init.args.iterate();
    _ = it.next();
    const input: []const u8 = it.next() orelse "prpl-lang-bench-360-edge-payload";
    const h = fnv1a(input);
    _ = printf("{\"workload\":\"W5\",\"len\":%zu,\"fnv1a\":\"%016llx\"}\n", input.len, @as(c_ulonglong, h));
}
