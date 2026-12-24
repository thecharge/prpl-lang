package main

import "core:fmt"
import "core:os"
import "core:strconv"

NUM_SENSORS :: 16
WIN_SIZE :: 32
BUCKET_CAP :: 100

SensorOpt :: struct #align(64) {
    win_sum: i64,
    ema_q16: i64,
    tokens: i64,
    last_ts: i64,
    win_idx: int,
    win_count: int,
    state: int,
    cooldown_ticks: int,
    window: [WIN_SIZE]i64,
}

mix64 :: #force_inline proc(x0: u64) -> u64 {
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
    sensors: [NUM_SENSORS]SensorOpt
    for i in 0..<NUM_SENSORS {
        sensors[i].tokens = BUCKET_CAP
        sensors[i].ema_q16 = 500 << 16
    }

    rng: u64 = 0x123456789ABCDEF0
    alerts: i64 = 0
    suppressed: i64 = 0
    transitions: i64 = 0
    checksum: u64 = 0x9E3779B97F4A7C15

    #no_bounds_check for i: i64 = 0; i < n_events; i += 1 {
        rng = rng * 6364136223846793005 + 1442695040888963407
        sid := int((rng >> 32) & 15)
        base := i64((rng >> 40) % 1000)
        val := base + (900 if (i & 255) < 12 else 0)
        ts := i << 1

        s := &sensors[sid]
        dt := ts - s.last_ts
        if dt >= 20 {
            nt := s.tokens + dt / 20
            s.tokens = BUCKET_CAP if nt > BUCKET_CAP else nt
            s.last_ts = ts
        }

        idx := s.win_idx
        if s.win_count == WIN_SIZE {
            s.win_sum -= s.window[idx]
        } else {
            s.win_count += 1
        }
        s.window[idx] = val
        s.win_sum += val
        s.win_idx = (idx + 1) & (WIN_SIZE - 1)
        win_avg := (s.win_sum >> 5) if s.win_count == WIN_SIZE else (s.win_sum / i64(s.win_count))

        ema := s.ema_q16 + (((val << 16) - s.ema_q16) >> 3)
        s.ema_q16 = ema
        ema_int := ema >> 16

        is_anom := (val > win_avg + 350) && (ema_int > 520)
        st := s.state
        prev := st
        switch st {
        case 0:
            if is_anom do st = 1
        case 1:
            if is_anom {
                st = 2
                if s.tokens >= 10 {
                    s.tokens -= 10
                    alerts += 1
                    checksum ~= mix64(u64(i) ~ (u64(sid) << 24) ~ u64(ema_int))
                } else {
                    suppressed += 1
                }
            } else {
                st = 0
            }
        case 2:
            st = 3
            s.cooldown_ticks = 4
        case:
            s.cooldown_ticks -= 1
            if s.cooldown_ticks <= 0 do st = 0
        }
        s.state = st
        if st != prev do transitions += 1
    }

    final_ema: i64 = 0
    for i in 0..<NUM_SENSORS { final_ema += (sensors[i].ema_q16 >> 16) }
    fmt.printf("W2 events=%d alerts=%d suppressed=%d transitions=%d final_ema=%d checksum=%016x\n",
               n_events, alerts, suppressed, transitions, final_ema, checksum)
}
