#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

#define NUM_SENSORS 16
#define WIN_SIZE 32
#define BUCKET_CAP 100

static inline uint64_t mix64(uint64_t x) {
    x ^= x >> 30;
    x *= 0xbf58476d1ce4e5b9ULL;
    x ^= x >> 27;
    x *= 0x94d049bb133111ebULL;
    x ^= x >> 31;
    return x;
}

typedef struct __attribute__((aligned(64))) {
    int64_t win_sum;
    int64_t ema_q16;
    int64_t tokens;
    int64_t last_ts;
    int32_t win_idx;
    int32_t win_count;
    int32_t state;
    int32_t cooldown_ticks;
    int64_t window[WIN_SIZE];
} SensorOpt;

int main(int argc, char **argv) {
    int64_t n_events = (argc > 1) ? atoll(argv[1]) : 2000000;
    SensorOpt sensors[NUM_SENSORS] = {0};
    for (int i = 0; i < NUM_SENSORS; i++) {
        sensors[i].tokens = BUCKET_CAP;
        sensors[i].ema_q16 = 500LL << 16;
    }

    uint64_t rng = 0x123456789ABCDEF0ULL;
    int64_t alerts = 0, suppressed = 0, transitions = 0;
    uint64_t checksum = 0x9E3779B97F4A7C15ULL;

    for (int64_t i = 0; i < n_events; i++) {
        rng = rng * 6364136223846793005ULL + 1442695040888963407ULL;
        int sid = (int)((rng >> 32) & 15ULL);
        int64_t base = (int64_t)((rng >> 40) % 1000ULL);
        int64_t val = base + ((((i & 255) < 12) ? 900 : 0));
        int64_t ts = i << 1;

        SensorOpt *restrict s = &sensors[sid];
        int64_t dt = ts - s->last_ts;
        if (__builtin_expect(dt >= 20, 1)) {
            int64_t t = s->tokens + (dt / 20);
            s->tokens = (t > BUCKET_CAP) ? BUCKET_CAP : t;
            s->last_ts = ts;
        }

        int32_t idx = s->win_idx;
        if (__builtin_expect(s->win_count == WIN_SIZE, 1)) {
            s->win_sum -= s->window[idx];
        } else {
            s->win_count++;
        }
        s->window[idx] = val;
        s->win_sum += val;
        s->win_idx = (idx + 1) & (WIN_SIZE - 1);
        int64_t win_avg = (__builtin_expect(s->win_count == WIN_SIZE, 1)) ? (s->win_sum >> 5) : (s->win_sum / s->win_count);

        int64_t ema = s->ema_q16 + (((val << 16) - s->ema_q16) >> 3);
        s->ema_q16 = ema;
        int64_t ema_int = ema >> 16;

        int is_anom = (val > win_avg + 350) & (ema_int > 520);
        int32_t st = s->state;
        int32_t prev = st;

        switch (st) {
            case 0:
                if (is_anom) st = 1;
                break;
            case 1:
                if (is_anom) {
                    st = 2;
                    if (s->tokens >= 10) {
                        s->tokens -= 10;
                        alerts++;
                        checksum ^= mix64((uint64_t)i ^ ((uint64_t)sid << 24) ^ (uint64_t)ema_int);
                    } else {
                        suppressed++;
                    }
                } else {
                    st = 0;
                }
                break;
            case 2:
                st = 3;
                s->cooldown_ticks = 4;
                break;
            default:
                if (--s->cooldown_ticks <= 0) st = 0;
                break;
        }
        s->state = st;
        transitions += (st != prev);
    }

    int64_t final_ema = 0;
    for (int i = 0; i < NUM_SENSORS; i++) final_ema += (sensors[i].ema_q16 >> 16);

    printf("W2 events=%lld alerts=%lld suppressed=%lld transitions=%lld final_ema=%lld checksum=%016llx\n",
           (long long)n_events, (long long)alerts, (long long)suppressed,
           (long long)transitions, (long long)final_ema, (unsigned long long)checksum);
    return 0;
}
