// Optional monitor for one Linux listener. Only numeric totals cross the local pipe.
#include <sys/ioctl.h>

static atomic_size_t monitor_active, monitor_total, monitor_retries;
static _Atomic int64_t monitor_revision = 1;
static atomic_bool monitor_rejected;

static void prpl_observe_request(bool enter) {
    if (enter)
        atomic_fetch_add(&monitor_active, 1);
    else {
        atomic_fetch_sub(&monitor_active, 1);
        atomic_fetch_add(&monitor_total, 1);
    }
}

static void prpl_observe_relay(const prpl_relay *relay) {
    if (relay->requested && relay->url) {
        atomic_store(&monitor_revision, relay->revision);
        atomic_store(&monitor_rejected, relay->rejected);
    }
}

static void prpl_observe_response(prpl_val_t result) {
    if (result.tag != PV_REC)
        return;
    prpl_val_t headers = pv_rec_get_field(result, "headers");
    if (headers.tag != PV_REC)
        return;
    prpl_val_t attempts = pv_rec_get_field(headers, "x-gateway-attempts");
    if (attempts.tag == PV_TEXT && !strcmp(attempts.as.s, "2"))
        atomic_fetch_add(&monitor_retries, 1);
}

static long monitor_queue(prpl_http_worker_slot *workers, size_t width) {
    long queued = 0;
    for (size_t i = 0; i < width; ++i) {
        int bytes = 0;
        if (ioctl(workers[i].channel[0], FIONREAD, &bytes) < 0)
            return -1;
        queued += bytes / sizeof(int);
    }
    return queued;
}

static void prpl_observe_workers(prpl_http_worker_slot *workers, size_t width) {
    static int64_t next;
    int64_t now = pv_monotonic_now_ns();
    if (now < next)
        return;
    next = now + INT64_C(100000000);
    size_t clients = 0;
    for (size_t i = 0; i < width; ++i)
        clients += atomic_load(&workers[i].clients);
    char line[256];
    int n =
        snprintf(line, sizeof(line), "sample %" PRId64 " %zu %zu %ld %zu %zu %zu %" PRId64 " %u\n",
                 now, width, clients, monitor_queue(workers, width), atomic_load(&monitor_active),
                 atomic_load(&monitor_total), atomic_load(&monitor_retries),
                 atomic_load(&monitor_revision), (unsigned)atomic_load(&monitor_rejected));
    // The launcher marks the pipe nonblocking. Skip a frame when the display falls behind.
    if (n > 0 && (size_t)n < sizeof(line)) {
        ssize_t sent = write(STDOUT_FILENO, line, (size_t)n);
        (void)sent;
    }
}
