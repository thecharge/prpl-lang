// Run the generated freestanding function on Linux, outside the physical board.
#define _POSIX_C_SOURCE 200809L
#include "capture.h"
#include <inttypes.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

static int64_t now(void) {
    struct timespec value;
    if (clock_gettime(CLOCK_MONOTONIC, &value) != 0)
        exit(70);
    return value.tv_sec * INT64_C(1000000000) + value.tv_nsec;
}

static uint32_t exit_bytes(void) {
    prpl_ring_event_t begin, end;
    if (prpl_telemetry_count() != 2 || !prpl_telemetry_read(0, &begin) ||
        !prpl_telemetry_read(1, &end) || begin.span_id != 1 || begin.slab_used ||
        end.span_id != 2 || !end.slab_used || end.slab_used > prpl_slab_cap_bytes())
        exit(73);
    return end.slab_used;
}

int main(void) {
    char reference[256];
    if (prpl_embedded_run() || prpl_emb_stderr_len() || prpl_emb_stdout_len() >= sizeof(reference))
        return 71;
    size_t n = prpl_emb_stdout_len();
    memcpy(reference, prpl_emb_stdout_ptr(), n);
    fwrite(reference, 1, n, stdout);
    for (size_t i = 0; i < 1000; ++i) {
        int64_t start = now();
        int32_t rc = prpl_embedded_run();
        int64_t elapsed = now() - start;
        if (rc || prpl_emb_stderr_len() || n != prpl_emb_stdout_len() ||
            memcmp(reference, prpl_emb_stdout_ptr(), n))
            return 72;
        printf("%" PRId64 " %" PRIu32 "\n", elapsed, exit_bytes());
    }
    return ferror(stdout) ? 74 : 0;
}
