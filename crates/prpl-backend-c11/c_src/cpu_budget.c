#ifndef PRPL_OBSERVE_CAP
#define PRPL_OBSERVE_CAP(event, index, width, lane) ((void)0)
#endif

#if (defined(__unix__) || defined(__APPLE__)) && !defined(__wasm__) &&                             \
    !defined(PRPL_EMBEDDED_NO_STD)
#ifdef __linux__
#include <sched.h>
#endif

static int64_t prpl_cgroup_v2_cpus(void) {
#ifdef __linux__
    FILE *f = fopen("/sys/fs/cgroup/cpu.max", "r");
    if (!f)
        return 0;
    char buf[64];
    long long quota = -1, period = 100000;
    int ok = fgets(buf, sizeof(buf), f) && strncmp(buf, "max", 3) != 0 &&
             sscanf(buf, "%lld %lld", &quota, &period) == 2 && quota > 0 && period > 0;
    fclose(f);
    if (ok) {
        int64_t limit = (int64_t)(1 + (quota - 1) / period);
        return limit > 0 ? limit : 1;
    }
#endif
    return 0;
}

static int64_t prpl_cgroup_v1_cpus(void) {
#ifdef __linux__
    FILE *fq = fopen("/sys/fs/cgroup/cpu/cpu.cfs_quota_us", "r");
    FILE *fp = fopen("/sys/fs/cgroup/cpu/cpu.cfs_period_us", "r");
    long long q = -1, p = -1;
    int ok =
        fq && fp && fscanf(fq, "%lld", &q) == 1 && fscanf(fp, "%lld", &p) == 1 && q > 0 && p > 0;
    if (fq)
        fclose(fq);
    if (fp)
        fclose(fp);
    if (ok) {
        int64_t limit = (int64_t)((q + p - 1) / p);
        return limit > 0 ? limit : 1;
    }
#endif
    return 0;
}

static int64_t prpl_cgroup_cpus(void) {
    int64_t v2 = prpl_cgroup_v2_cpus();
    return v2 > 0 ? v2 : prpl_cgroup_v1_cpus();
}

/* The explicit worker limit may narrow but never enlarge the process allowance. */
static inline int64_t prpl_effective_cpus(void) {
    long online = sysconf(_SC_NPROCESSORS_ONLN);
    int64_t cpus = online > 0 ? (int64_t)online : 1;
#ifdef __linux__
    cpu_set_t allowed;
    if (sched_getaffinity(0, sizeof(allowed), &allowed) == 0) {
        int count = CPU_COUNT(&allowed);
        if (count < cpus)
            cpus = count;
    } else {
        /* Do not assume the entire host is available if the mask will not fit. */
        cpus = 1;
    }
#endif
    int64_t quota = prpl_cgroup_cpus();
    if (quota > 0 && quota < cpus)
        cpus = quota;
    const char *env = getenv(PRPL_ENV_THREADS);
    if (env && *env) {
        char *end = NULL;
        long limit = strtol(env, &end, 10);
        if (end != env && *end == '\0' && limit >= 1 && limit < cpus)
            cpus = limit;
    }
    return cpus > 0 ? cpus : 1;
}
#endif
