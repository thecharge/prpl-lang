#if (defined(__unix__) || defined(__APPLE__)) && !defined(__wasm__) &&                             \
    !defined(PRPL_EMBEDDED_NO_STD)
static bool prpl_trace_workers;

#ifdef __linux__
#include <dirent.h>
#ifndef PRPL_CPU_ROOT
#define PRPL_CPU_ROOT "/sys/devices/system/cpu"
#endif

static int prpl_cpu_number(int cpu, const char *leaf) {
    char path[512];
    int n = snprintf(path, sizeof(path), "%s/cpu%d/%s", PRPL_CPU_ROOT, cpu, leaf);
    if (n < 0 || (size_t)n >= sizeof(path))
        return -1;
    FILE *file = fopen(path, "r");
    if (!file)
        return -1;
    int value;
    int ok = fscanf(file, "%d", &value);
    fclose(file);
    return ok == 1 && value >= 0 ? value : -1;
}

/* A physical package may span multiple nodes. Read the CPU's own node link. */
static int prpl_cpu_node(int cpu) {
    char path[512];
    int n = snprintf(path, sizeof(path), "%s/cpu%d", PRPL_CPU_ROOT, cpu);
    if (n < 0 || (size_t)n >= sizeof(path))
        return -1;
    DIR *dir = opendir(path);
    if (!dir)
        return -1;
    int node = -1;
    struct dirent *entry;
    while ((entry = readdir(dir))) {
        int id;
        char tail;
        if (sscanf(entry->d_name, "node%d%c", &id, &tail) == 1 && id >= 0) {
            node = id;
            break;
        }
    }
    closedir(dir);
    return node;
}

static int prpl_cpu_l3(int cpu) {
    char leaf[64];
    for (int i = 0; i < 32; ++i) {
        snprintf(leaf, sizeof(leaf), "cache/index%d/level", i);
        int level = prpl_cpu_number(cpu, leaf);
        if (level < 0)
            break;
        if (level == 3) {
            snprintf(leaf, sizeof(leaf), "cache/index%d/id", i);
            return prpl_cpu_number(cpu, leaf);
        }
    }
    return -1;
}
#endif

static void prpl_trace_pool(int64_t cap, int64_t effective, int64_t active) {
    const char *setting = getenv(PRPL_ENV_TRACE_WORKERS);
    prpl_trace_workers = setting && !strcmp(setting, "1");
    if (!prpl_trace_workers)
        return;
    fprintf(stderr, PRPL_MSG_WORKER_BUDGET, (long long)cap, (long long)effective,
            (long long)active);
#ifdef __linux__
    cpu_set_t allowed;
    if (sched_getaffinity(0, sizeof(allowed), &allowed) != 0)
        return;
    for (int cpu = 0; cpu < CPU_SETSIZE; ++cpu) {
        if (CPU_ISSET((size_t)cpu, &allowed))
            fprintf(stderr, PRPL_MSG_WORKER_CPU, cpu,
                    prpl_cpu_number(cpu, "topology/physical_package_id"),
                    prpl_cpu_number(cpu, "topology/core_id"), prpl_cpu_node(cpu), prpl_cpu_l3(cpu));
    }
#endif
}

/* Record an observation. The operating system may move the worker later. */
static void prpl_trace_worker(size_t id) {
    if (!prpl_trace_workers)
        return;
    int cpu = -1;
#ifdef __linux__
    cpu = sched_getcpu();
#endif
    fprintf(stderr, PRPL_MSG_WORKER_START, id, cpu);
}
#endif
