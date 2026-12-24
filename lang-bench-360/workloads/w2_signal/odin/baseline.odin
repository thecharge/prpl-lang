package main

import "core:fmt"
import "core:os"
import "core:strconv"

NUM_SENSORS :: 16
WIN_SIZE :: 32
BUCKET_CAP :: 100

SensorState :: struct {
    window: [WIN_SIZE]i64,
    win_sum: i64,
    win_idx: int,
    win_count: int,
    ema_q16: i64,
    tokens: i64,
    last_ts: i64,
    state: int,
    cooldown_ticks: int,
}

mix64 :: proc(x0: u64) -> u64 {
    x := x0
    x ~= x >> 30
    x *= 0xbf58476d1ce4e5b9
    x ~= x >> 27
    x *= 0x94d049bb133111eb
    x ~= x >> 31
    return x
}

main :: proc() {
    n_events: i64 = 2000000
    if len(os.args) > 1 {
        if v, ok := strconv.parse_i64(os.args[1]); ok { n_events = v }
    }
    sensors: [NUM_SENSORS]SensorState
    for i in 0..<NUM_SENSORS {
        sensors[i].tokens = BUCKET_CAP
        sensors[i].ema_q16 = 500 << 16
    }

    rng: u64 = 0x123456789ABCDEF0
    alerts: i64 = 0
    suppressed: i64 = 0
    transitions: i64 = 0
    checksum: u64 = 0x9E3779B97F4A7C15

    for i: i64 = 0; i < n_events; i += 1 {
        rng = rng * 6364136223846793005 + 1442695040888963407
        sid := int((rng >> 32) & 15)
        base := i64((rng >> 40) % 1000)
        val := (base + 900) if (i & 255) < 12 else base
        ts := i * 2

        s := &sensors[sid]
        dt := ts - s.last_ts
        if dt >= 20 {
            nt := s.tokens + dt / 20
            s.tokens = BUCKET_CAP if nt > BUCKET_CAP else nt
            s.last_ts = ts
        }

        if s.win_count == WIN_SIZE {
            s.win_sum -= s.window[s.win_idx]
        } else {
            s.win_count += 1
        }
        s.window[s.win_idx] = val
        s.win_sum += val
        s.win_idx = (s.win_idx + 1) & (WIN_SIZE - 1)
        win_avg := s.win_sum / i64(s.win_count)

        s.ema_q16 += ((val << 16) - s.ema_q16) >> 3
        ema_int := s.ema_q16 >> 16

        is_anom := (val > win_avg + 350) && (ema_int > 520)
        prev := s.state
        switch s.state {
        case 0:
            if is_anom do s.state = 1
        case 1:
            if is_anom {
                s.state = 2
                if s.tokens >= 10 {
                    s.tokens -= 10
                    alerts += 1
                    checksum ~= mix64(u64(i) ~ (u64(sid) << 24) ~ u64(ema_int))
                } else {
                    suppressed += 1
                }
            } else {
                s.state = 0
            }
        case 2:
            s.state = 3
            s.cooldown_ticks = 4
        case:
            s.cooldown_ticks -= 1
            if s.cooldown_ticks <= 0 do s.state = 0
        }
        if s.state != prev do transitions += 1
    }

    final_ema: i64 = 0
    for i in 0..<NUM_SENSORS { final_ema += (sensors[i].ema_q16 >> 16) }
    fmt.printf("W2 events=%d alerts=%d suppressed=%d transitions=%d final_ema=%d checksum=%016x\n",
               n_events, alerts, suppressed, transitions, final_ema, checksum)
}
