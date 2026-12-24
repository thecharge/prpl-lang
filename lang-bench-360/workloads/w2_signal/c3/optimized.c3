module w2_opt;
import libc;

const int NUM_SENSORS = 16;
const int WIN_SIZE = 32;
const long BUCKET_CAP = 100;

struct SensorOpt @align(64) {
    long win_sum;
    long ema_q16;
    long tokens;
    long last_ts;
    int win_idx;
    int win_count;
    int state;
    int cooldown_ticks;
    long[WIN_SIZE] window;
}

fn ulong mix64(ulong x) @inline {
    x ^= x >> 30;
    x *= 0xbf58476d1ce4e5b9UL;
    x ^= x >> 27;
    x *= 0x94d049bb133111ebUL;
    x ^= x >> 31;
    return x;
}

fn int main(int argc, char** argv) {
    long n_events = (argc > 1) ? libc::atoll((ZString)argv[1]) : 2000000;
    SensorOpt[NUM_SENSORS] sensors;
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
        long val = base + (((i & 255) < 12) ? 900 : 0);
        long ts = i << 1;

        SensorOpt* s = &sensors[sid];
        long dt = ts - s.last_ts;
        if (dt >= 20) {
            long nt = s.tokens + (dt / 20);
            s.tokens = nt > BUCKET_CAP ? BUCKET_CAP : nt;
            s.last_ts = ts;
        }

        int idx = s.win_idx;
        if (s.win_count == WIN_SIZE) {
            s.win_sum -= s.window[idx];
        } else {
            s.win_count++;
        }
        s.window[idx] = val;
        s.win_sum += val;
        s.win_idx = (idx + 1) & (WIN_SIZE - 1);
        long win_avg = (s.win_count == WIN_SIZE) ? (s.win_sum >> 5) : (s.win_sum / s.win_count);

        long ema = s.ema_q16 + (((val << 16) - s.ema_q16) >> 3);
        s.ema_q16 = ema;
        long ema_int = ema >> 16;

        bool is_anom = (val > win_avg + 350) && (ema_int > 520);
        int st = s.state;
        int prev = st;
        switch (st) {
            case 0: if (is_anom) st = 1;
            case 1:
                if (is_anom) {
                    st = 2;
                    if (s.tokens >= 10) {
                        s.tokens -= 10;
                        alerts++;
                        checksum ^= mix64((ulong)i ^ ((ulong)sid << 24) ^ (ulong)ema_int);
                    } else {
                        suppressed++;
                    }
                } else {
                    st = 0;
                }
            case 2:
                st = 3;
                s.cooldown_ticks = 4;
            default:
                if (--s.cooldown_ticks <= 0) st = 0;
        }
        s.state = st;
        if (st != prev) transitions++;
    }

    long final_ema = 0;
    for (int i = 0; i < NUM_SENSORS; i++) final_ema += (sensors[i].ema_q16 >> 16);
    libc::printf("W2 events=%lld alerts=%lld suppressed=%lld transitions=%lld final_ema=%lld checksum=%016llx\n",
                 n_events, alerts, suppressed, transitions, final_ema, checksum);
    return 0;
}
