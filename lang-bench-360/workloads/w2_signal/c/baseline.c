#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

#define NUM_SENSORS 16
#define WIN_SIZE 32
#define BUCKET_CAP 100
#define STATE_NORMAL 0
#define STATE_ELEVATED 1
#define STATE_ALERT 2
#define STATE_COOLDOWN 3

typedef struct {
    int64_t window[WIN_SIZE];
    int64_t win_sum;
    int win_idx;
    int win_count;
    int64_t ema_q16;
    int64_t tokens;
    int64_t last_ts;
    int state;
    int cooldown_ticks;
} SensorState;

static uint64_t mix64(uint64_t x) {
    x ^= x >> 30;
    x *= 0xbf58476d1ce4e5b9ULL;
    x ^= x >> 27;
    x *= 0x94d049bb133111ebULL;
    x ^= x >> 31;
    return x;
}

int main(int argc, char **argv) {
    int64_t n_events = (argc > 1) ? atoll(argv[1]) : 2000000;
    SensorState *sensors = calloc(NUM_SENSORS, sizeof(SensorState));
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
        // Periodic anomaly burst
        int64_t val = ((i & 255) < 12) ? (base + 900) : base;
        int64_t ts = i * 2;

        SensorState *s = &sensors[sid];
        // Refill token bucket (1 token per 20ms)
        int64_t dt = ts - s->last_ts;
        if (dt >= 20) {
            int64_t add = dt / 20;
            s->tokens += add;
            if (s->tokens > BUCKET_CAP) s->tokens = BUCKET_CAP;
            s->last_ts = ts;
        }

        // Sliding window update
        if (s->win_count == WIN_SIZE) {
            s->win_sum -= s->window[s->win_idx];
        } else {
            s->win_count++;
        }
        s->window[s->win_idx] = val;
        s->win_sum += val;
        s->win_idx = (s->win_idx + 1) & (WIN_SIZE - 1);
        int64_t win_avg = s->win_sum / s->win_count;

        // One-pole leaky integrator EMA (alpha = 1/8 in Q16.16)
        int64_t val_q16 = val << 16;
        s->ema_q16 = s->ema_q16 + ((val_q16 - s->ema_q16) >> 3);
        int64_t ema_int = s->ema_q16 >> 16;

        int is_anomaly = (val > win_avg + 350) && (ema_int > 520);
        int prev_state = s->state;

        if (s->state == STATE_NORMAL) {
            if (is_anomaly) s->state = STATE_ELEVATED;
        } else if (s->state == STATE_ELEVATED) {
            if (is_anomaly) {
                s->state = STATE_ALERT;
                if (s->tokens >= 10) {
                    s->tokens -= 10;
                    alerts++;
                    checksum ^= mix64((uint64_t)i ^ ((uint64_t)sid << 24) ^ (uint64_t)ema_int);
                } else {
                    suppressed++;
                }
            } else {
                s->state = STATE_NORMAL;
            }
        } else if (s->state == STATE_ALERT) {
            s->state = STATE_COOLDOWN;
            s->cooldown_ticks = 4;
        } else if (s->state == STATE_COOLDOWN) {
            s->cooldown_ticks--;
            if (s->cooldown_ticks <= 0) s->state = STATE_NORMAL;
        }

        if (s->state != prev_state) transitions++;
    }

    int64_t final_ema = 0;
    for (int i = 0; i < NUM_SENSORS; i++) final_ema += (sensors[i].ema_q16 >> 16);
    free(sensors);

    printf("W2 events=%lld alerts=%lld suppressed=%lld transitions=%lld final_ema=%lld checksum=%016llx\n",
           (long long)n_events, (long long)alerts, (long long)suppressed,
           (long long)transitions, (long long)final_ema, (unsigned long long)checksum);
    return 0;
}
