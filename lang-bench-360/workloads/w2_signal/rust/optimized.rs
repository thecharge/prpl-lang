use std::env;

const NUM_SENSORS: usize = 16;
const WIN_SIZE: usize = 32;
const BUCKET_CAP: i64 = 100;

#[repr(align(64))]
#[derive(Clone, Copy)]
struct SensorOpt {
    win_sum: i64,
    ema_q16: i64,
    tokens: i64,
    last_ts: i64,
    win_idx: usize,
    win_count: usize,
    state: u8,
    cooldown_ticks: i32,
    window: [i64; WIN_SIZE],
}

#[inline(always)]
fn mix64(mut x: u64) -> u64 {
    x ^= x >> 30;
    x = x.wrapping_mul(0xbf58476d1ce4e5b9);
    x ^= x >> 27;
    x = x.wrapping_mul(0x94d049bb133111eb);
    x ^= x >> 31;
    x
}

fn main() {
    let n_events: i64 = env::args().nth(1).and_then(|s| s.parse().ok()).unwrap_or(2_000_000);
    let mut sensors = [SensorOpt {
        win_sum: 0,
        ema_q16: 500 << 16,
        tokens: BUCKET_CAP,
        last_ts: 0,
        win_idx: 0,
        win_count: 0,
        state: 0,
        cooldown_ticks: 0,
        window: [0; WIN_SIZE],
    }; NUM_SENSORS];

    let mut rng: u64 = 0x123456789ABCDEF0;
    let mut alerts: i64 = 0;
    let mut suppressed: i64 = 0;
    let mut transitions: i64 = 0;
    let mut checksum: u64 = 0x9E3779B97F4A7C15;

    for i in 0..n_events {
        rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let sid = ((rng >> 32) & 15) as usize;
        let base = ((rng >> 40) % 1000) as i64;
        let val = base + if (i & 255) < 12 { 900 } else { 0 };
        let ts = i << 1;

        let s = &mut sensors[sid];
        let dt = ts - s.last_ts;
        if dt >= 20 {
            let t = s.tokens + (dt / 20);
            s.tokens = if t > BUCKET_CAP { BUCKET_CAP } else { t };
            s.last_ts = ts;
        }

        let idx = s.win_idx;
        if s.win_count == WIN_SIZE {
            s.win_sum -= s.window[idx];
        } else {
            s.win_count += 1;
        }
        s.window[idx] = val;
        s.win_sum += val;
        s.win_idx = (idx + 1) & (WIN_SIZE - 1);
        let win_avg = if s.win_count == WIN_SIZE { s.win_sum >> 5 } else { s.win_sum / (s.win_count as i64) };

        let ema = s.ema_q16 + (((val << 16) - s.ema_q16) >> 3);
        s.ema_q16 = ema;
        let ema_int = ema >> 16;

        let is_anom = (val > win_avg + 350) & (ema_int > 520);
        let prev = s.state;
        match prev {
            0 => { if is_anom { s.state = 1; } }
            1 => {
                if is_anom {
                    s.state = 2;
                    if s.tokens >= 10 {
                        s.tokens -= 10;
                        alerts += 1;
                        checksum ^= mix64((i as u64) ^ ((sid as u64) << 24) ^ (ema_int as u64));
                    } else {
                        suppressed += 1;
                    }
                } else {
                    s.state = 0;
                }
            }
            2 => {
                s.state = 3;
                s.cooldown_ticks = 4;
            }
            _ => {
                s.cooldown_ticks -= 1;
                if s.cooldown_ticks <= 0 { s.state = 0; }
            }
        }
        transitions += (s.state != prev) as i64;
    }

    let final_ema: i64 = sensors.iter().map(|s| s.ema_q16 >> 16).sum();
    println!("W2 events={} alerts={} suppressed={} transitions={} final_ema={} checksum={:016x}",
             n_events, alerts, suppressed, transitions, final_ema, checksum);
}
