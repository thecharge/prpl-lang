module w2;
import libc;

const int NUM_SENSORS = 16;
const int WIN_SIZE = 32;
const long BUCKET_CAP = 100;

struct SensorState {
    long[WIN_SIZE] window;
    long win_sum;
    int win_idx;
    int win_count;
    long ema_q16;
    long tokens;
    long last_ts;
    int state;
    int cooldown_ticks;
}

fn ulong mix64(ulong x) {
    x ^= x >> 30;
    x *= 0xbf58476d1ce4e5b9UL;
    x ^= x >> 27;
    x *= 0x94d049bb133111ebUL;
    x ^= x >> 31;
    return x;
}

fn int main(int argc, char** argv) {
    long n_events = (argc > 1) ? libc::atoll((ZString)argv[1]) : 2000000;
    SensorState[NUM_SENSORS] sensors;
    for (int i = 0; i < NUM_SENSORS; i++) {
        sensors[i].tokens = BUCKET_CAP;
        sensors[i].ema_q16 = 500L << 16;
    }

    ulong rng = 0x123456789ABCDEF0UL;
    long alerts = 0;
    long suppressed = 0;
    long transitions = 0;
    ulong checksum = 0x9E3779B97F4A7C15UL;

    for (long i = 0; i < n_events; i++) {
        rng = rng * 6364136223846793005UL + 1442695040888963407UL;
        int sid = (int)((rng >> 32) & 15UL);
        long base = (long)((rng >> 40) % 1000UL);
        long val = ((i & 255) < 12) ? (base + 900) : base;
        long ts = i * 2;

        SensorState* s = &sensors[sid];
        long dt = ts - s.last_ts;
        if (dt >= 20) {
            long nt = s.tokens + dt / 20;
            s.tokens = nt > BUCKET_CAP ? BUCKET_CAP : nt;
            s.last_ts = ts;
        }

        if (s.win_count == WIN_SIZE) {
            s.win_sum -= s.window[s.win_idx];
        } else {
            s.win_count++;
        }
        s.window[s.win_idx] = val;
        s.win_sum += val;
        s.win_idx = (s.win_idx + 1) & (WIN_SIZE - 1);
        long win_avg = s.win_sum / s.win_count;

        s.ema_q16 = s.ema_q16 + (((val << 16) - s.ema_q16) >> 3);
        long ema_int = s.ema_q16 >> 16;

        bool is_anom = (val > win_avg + 350) && (ema_int > 520);
        int prev = s.state;
        switch (s.state) {
            case 0:
                if (is_anom) s.state = 1;
            case 1:
                if (is_anom) {
                    s.state = 2;
                    if (s.tokens >= 10) {
                        s.tokens -= 10;
                        alerts++;
                        checksum ^= mix64((ulong)i ^ ((ulong)sid << 24) ^ (ulong)ema_int);
                    } else {
                        suppressed++;
                    }
                } else {
                    s.state = 0;
                }
            case 2:
                s.state = 3;
                s.cooldown_ticks = 4;
            default:
                s.cooldown_ticks--;
                if (s.cooldown_ticks <= 0) s.state = 0;
        }
        if (s.state != prev) transitions++;
    }

    long final_ema = 0;
    for (int i = 0; i < NUM_SENSORS; i++) final_ema += (sensors[i].ema_q16 >> 16);
    libc::printf("W2 events=%lld alerts=%lld suppressed=%lld transitions=%lld final_ema=%lld checksum=%016llx\n",
                 n_events, alerts, suppressed, transitions, final_ema, checksum);
    return 0;
}
