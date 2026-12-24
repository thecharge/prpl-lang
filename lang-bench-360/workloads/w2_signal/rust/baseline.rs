use std::env;

const NUM_SENSORS: usize = 16;
const WIN_SIZE: usize = 32;
const BUCKET_CAP: i64 = 100;

#[derive(Clone, Copy, PartialEq, Eq)]
enum State { Normal, Elevated, Alert, Cooldown }

struct SensorState {
    window: [i64; WIN_SIZE],
    win_sum: i64,
    win_idx: usize,
    win_count: usize,
    ema_q16: i64,
    tokens: i64,
    last_ts: i64,
    state: State,
    cooldown_ticks: i32,
}

impl SensorState {
    fn new() -> Self {
        Self {
            window: [0; WIN_SIZE],
            win_sum: 0,
            win_idx: 0,
            win_count: 0,
            ema_q16: 500 << 16,
            tokens: BUCKET_CAP,
            last_ts: 0,
            state: State::Normal,
            cooldown_ticks: 0,
        }
    }
}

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
    let mut sensors: Vec<SensorState> = (0..NUM_SENSORS).map(|_| SensorState::new()).collect();
    let mut rng: u64 = 0x123456789ABCDEF0;
    let mut alerts: i64 = 0;
    let mut suppressed: i64 = 0;
    let mut transitions: i64 = 0;
    let mut checksum: u64 = 0x9E3779B97F4A7C15;

    for i in 0..n_events {
        rng = rng.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let sid = ((rng >> 32) & 15) as usize;
        let base = ((rng >> 40) % 1000) as i64;
        let val = if (i & 255) < 12 { base + 900 } else { base };
        let ts = i * 2;

        let s = &mut sensors[sid];
        let dt = ts - s.last_ts;
        if dt >= 20 {
            s.tokens = (s.tokens + dt / 20).min(BUCKET_CAP);
            s.last_ts = ts;
        }

        if s.win_count == WIN_SIZE {
            s.win_sum -= s.window[s.win_idx];
        } else {
            s.win_count += 1;
        }
        s.window[s.win_idx] = val;
        s.win_sum += val;
        s.win_idx = (s.win_idx + 1) & (WIN_SIZE - 1);
        let win_avg = s.win_sum / (s.win_count as i64);

        let val_q16 = val << 16;
        s.ema_q16 += (val_q16 - s.ema_q16) >> 3;
        let ema_int = s.ema_q16 >> 16;

        let is_anomaly = val > win_avg + 350 && ema_int > 520;
        let prev = s.state;
        match s.state {
            State::Normal => {
                if is_anomaly { s.state = State::Elevated; }
            }
            State::Elevated => {
                if is_anomaly {
                    s.state = State::Alert;
                    if s.tokens >= 10 {
                        s.tokens -= 10;
                        alerts += 1;
                        checksum ^= mix64((i as u64) ^ ((sid as u64) << 24) ^ (ema_int as u64));
                    } else {
                        suppressed += 1;
                    }
                } else {
                    s.state = State::Normal;
                }
            }
            State::Alert => {
                s.state = State::Cooldown;
                s.cooldown_ticks = 4;
            }
            State::Cooldown => {
                s.cooldown_ticks -= 1;
                if s.cooldown_ticks <= 0 { s.state = State::Normal; }
            }
        }
        if s.state != prev { transitions += 1; }
    }

    let final_ema: i64 = sensors.iter().map(|s| s.ema_q16 >> 16).sum();
    println!("W2 events={} alerts={} suppressed={} transitions={} final_ema={} checksum={:016x}",
             n_events, alerts, suppressed, transitions, final_ema, checksum);
}
