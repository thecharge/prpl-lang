const std = @import("std");
extern "c" fn printf(fmt: [*:0]const u8, ...) c_int;

const NUM_SENSORS = 16;
const WIN_SIZE = 32;
const BUCKET_CAP: i64 = 100;

const SensorOpt = struct {
    win_sum: i64 = 0,
    ema_q16: i64 = 500 << 16,
    tokens: i64 = BUCKET_CAP,
    last_ts: i64 = 0,
    win_idx: usize = 0,
    win_count: usize = 0,
    state: u8 = 0,
    cooldown_ticks: i32 = 0,
    window: [WIN_SIZE]i64 = @splat(0),
};

inline fn mix64(x0: u64) u64 {
    var x = x0;
    x ^= x >> 30;
    x *%= 0xbf58476d1ce4e5b9;
    x ^= x >> 27;
    x *%= 0x94d049bb133111eb;
    x ^= x >> 31;
    return x;
}

pub fn main(init: std.process.Init.Minimal) void {
    var n_events: i64 = 2_000_000;
    var it = init.args.iterate();
    _ = it.next();
    if (it.next()) |arg| {
        n_events = std.fmt.parseInt(i64, arg, 10) catch 2_000_000;
    }

    var sensors: [NUM_SENSORS]SensorOpt align(64) = @splat(.{});
    var rng: u64 = 0x123456789ABCDEF0;
    var alerts: i64 = 0;
    var suppressed: i64 = 0;
    var transitions: i64 = 0;
    var checksum: u64 = 0x9E3779B97F4A7C15;

    var i: i64 = 0;
    while (i < n_events) : (i += 1) {
        rng = rng *% 6364136223846793005 +% 1442695040888963407;
        const sid: usize = @intCast((rng >> 32) & 15);
        const base: i64 = @intCast((rng >> 40) % 1000);
        const val: i64 = base + if ((i & 255) < 12) @as(i64, 900) else @as(i64, 0);
        const ts: i64 = i << 1;

        const s = &sensors[sid];
        const dt = ts - s.last_ts;
        if (dt >= 20) {
            const nt = s.tokens + @divTrunc(dt, 20);
            s.tokens = if (nt > BUCKET_CAP) BUCKET_CAP else nt;
            s.last_ts = ts;
        }

        const idx = s.win_idx;
        if (s.win_count == WIN_SIZE) {
            s.win_sum -= s.window[idx];
        } else {
            s.win_count += 1;
        }
        s.window[idx] = val;
        s.win_sum += val;
        s.win_idx = (idx + 1) & (WIN_SIZE - 1);
        const win_avg = if (s.win_count == WIN_SIZE) s.win_sum >> 5 else @divTrunc(s.win_sum, @as(i64, @intCast(s.win_count)));

        const ema = s.ema_q16 + (((val << 16) - s.ema_q16) >> 3);
        s.ema_q16 = ema;
        const ema_int = ema >> 16;

        const is_anom = (val > win_avg + 350) and (ema_int > 520);
        const prev = s.state;
        switch (prev) {
            0 => { if (is_anom) s.state = 1; },
            1 => {
                if (is_anom) {
                    s.state = 2;
                    if (s.tokens >= 10) {
                        s.tokens -= 10;
                        alerts += 1;
                        checksum ^= mix64(@as(u64, @bitCast(i)) ^ (@as(u64, sid) << 24) ^ @as(u64, @bitCast(ema_int)));
                    } else {
                        suppressed += 1;
                    }
                } else {
                    s.state = 0;
                }
            },
            2 => {
                s.state = 3;
                s.cooldown_ticks = 4;
            },
            else => {
                s.cooldown_ticks -= 1;
                if (s.cooldown_ticks <= 0) s.state = 0;
            },
        }
        transitions += @intFromBool(s.state != prev);
    }

    var final_ema: i64 = 0;
    for (sensors) |s| final_ema += (s.ema_q16 >> 16);
    _ = printf("W2 events=%lld alerts=%lld suppressed=%lld transitions=%lld final_ema=%lld checksum=%016llx\n",
        @as(c_longlong, n_events), @as(c_longlong, alerts), @as(c_longlong, suppressed),
        @as(c_longlong, transitions), @as(c_longlong, final_ema), @as(c_ulonglong, checksum));
}
