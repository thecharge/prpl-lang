#define _GNU_SOURCE
#include <dlfcn.h>
#include <inttypes.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <sys/resource.h>
#include <time.h>
typedef int64_t (*Kernel)(int64_t, int64_t, int64_t);
static uint64_t ns(void) {
    struct timespec t;
    if (clock_gettime(CLOCK_MONOTONIC_RAW, &t))
        exit(4);
    return (uint64_t)t.tv_sec * 1000000000 + t.tv_nsec;
}
static long vmhwm(void) {
    char buf[256];
    long v = -1;
    FILE *f = fopen("/proc/self/status", "r");
    if (!f)
        return v;
    while (fgets(buf, sizeof buf, f))
        if (sscanf(buf, "VmHWM: %ld kB", &v) == 1)
            break;
    fclose(f);
    return v;
}
int main(int argc, char **argv) {
    if (argc != 7)
        return 2;
    void *h = dlopen(argv[1], RTLD_NOW | RTLD_LOCAL);
    if (!h) {
        fprintf(stderr, "%s\n", dlerror());
        return 5;
    }
    void (*init)(void) = (void (*)(void))dlsym(h, "prpl_init");
    if (init)
        init();
    Kernel f = (Kernel)dlsym(h, argv[2]);
    if (!f) {
        fprintf(stderr, "missing %s\n", argv[2]);
        return 6;
    }
    int64_t n = strtoll(argv[3], 0, 10), seed = strtoll(argv[4], 0, 10),
            q = strtoll(argv[5], 0, 10), reps = strtoll(argv[6], 0, 10);
    int64_t warm = f(n, seed, q);
    if (warm < 0)
        return 7;
    int64_t checksum = 0;
    uint64_t t = ns();
    for (int64_t r = 0; r < reps; r++) {
        int64_t v = f(n, seed + r, q);
        if (v < 0)
            return 8;
        checksum += v;
    }
    uint64_t dt = ns() - t;
    struct rusage u;
    getrusage(RUSAGE_SELF, &u);
    printf("{\"ns\":%" PRIu64 ",\"reps\":%" PRId64 ",\"warm\":%" PRId64 ",\"checksum\":%" PRId64
           ",\"vmhwm_kib\":%ld,\"rss_kib\":%ld}\n",
           dt, reps, warm, checksum, vmhwm(), u.ru_maxrss);
    return 0;
}
