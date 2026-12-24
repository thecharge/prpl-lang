// Linux process counters for one owned child. Never sum shared pages across processes.
#ifndef WORKSPACE_METER_H
#define WORKSPACE_METER_H
#include "workspace.h"
#include <inttypes.h>
#include <stdio.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

struct sample {
    int64_t stamp, start, ticks, rss, peak;
    pid_t owner;
    double cpu;
    bool available;
};

static int64_t clock_ns(void) {
    struct timespec time;
    if (clock_gettime(CLOCK_MONOTONIC, &time))
        return -1;
    return (int64_t)time.tv_sec * 1000000000 + time.tv_nsec;
}

static bool counters(pid_t pid, struct sample *out) {
    char path[80], buf[4096];
    snprintf(path, sizeof(path), "/proc/%d/stat", pid);
    FILE *f = fopen(path, "r");
    if (!f)
        return false;
    size_t bytes = fread(buf, 1, sizeof(buf) - 1, f);
    fclose(f);
    buf[bytes] = 0;
    // The executable name can contain spaces, parentheses and even newlines.
    const char *fields = strrchr(buf, ')');
    if (!fields)
        return false;
    int64_t user, kernel;
    int count = sscanf(fields + 1,
                       " %*s %*s %*s %*s %*s %*s %*s %*s %*s %*s %*s %" SCNd64 " %" SCNd64
                       " %*s %*s %*s %*s %*s %*s %" SCNd64,
                       &user, &kernel, &out->start);
    if (count != 3 || user < 0 || kernel < 0 || user > INT64_MAX - kernel)
        return false;
    out->ticks = user + kernel;
    out->stamp = clock_ns();
    return out->stamp >= 0;
}

static bool resident(pid_t pid, struct sample *out) {
    char path[80], buf[512];
    snprintf(path, sizeof(path), "/proc/%d/status", pid);
    FILE *f = fopen(path, "r");
    if (!f)
        return false;
    out->peak = out->rss = -1;
    while (fgets(buf, sizeof(buf), f)) {
        if (sscanf(buf, "VmRSS: %" SCNd64, &out->rss) == 1)
            continue;
        (void)sscanf(buf, "VmHWM: %" SCNd64, &out->peak);
    }
    fclose(f);
    return out->rss >= 0 && out->peak >= 0;
}

static struct sample measure(pid_t pid, const struct sample *prior) {
    struct sample now = {.cpu = -1}, after = {0};
    struct sample lost = *prior;
    lost.available = false;
    lost.cpu = -1;
    if (pid <= 0 || !counters(pid, &now) || !resident(pid, &now) || !counters(pid, &after) ||
        now.start != after.start ||
        (prior->owner && (pid != prior->owner || now.start != prior->start)))
        return lost;
    now.owner = pid;
    now.peak = peak_kib(prior->peak, now.peak, now.rss);
    now.cpu = sample_cpu(prior->ticks, now.ticks, now.stamp - prior->stamp, sysconf(_SC_CLK_TCK),
                         prior->available);
    now.available = true;
    return now;
}

static void format_meter(char *buf, size_t size, pid_t pid, const struct sample *s) {
    if (pid <= 0) {
        snprintf(buf, size, "Remote  CPU unavailable  RSS unavailable");
        return;
    }
    if (!s->available || pid != s->owner) {
        snprintf(buf, size, "PID %d  CPU unavailable  RSS unavailable", pid);
        return;
    }
    char cpu[32] = "sampling";
    if (s->cpu >= 0)
        snprintf(cpu, sizeof(cpu), "%.1f%%", s->cpu);
    snprintf(buf, size, "PID %d  CPU %s  RSS %" PRId64 " KiB  Peak %" PRId64 " KiB  @%" PRId64 "ms",
             pid, cpu, s->rss, s->peak, s->stamp / 1000000);
}
#endif
