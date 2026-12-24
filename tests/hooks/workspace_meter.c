// Inject a recycled start time without having to exhaust the host PID space.
#define _GNU_SOURCE
#include "meter.h"
#include <assert.h>

int main(void) {
    char text[128];
    struct sample initial = {0};
    pid_t pid = getpid();
    struct sample live = measure(pid, &initial);
    assert(live.available && live.cpu == -1 && live.owner == pid);
    struct sample stale = live;
    stale.start++;
    struct sample lost = measure(pid, &stale);
    assert(!lost.available);
    assert(!measure(pid, &lost).available);
    format_meter(text, sizeof(text), pid, &lost);
    assert(strstr(text, "CPU unavailable  RSS unavailable"));
    struct sample remote = measure(-1, &initial);
    assert(!remote.available);
    format_meter(text, sizeof(text), -1, &remote);
    assert(!strcmp(text, "Remote  CPU unavailable  RSS unavailable"));
    struct sample repaired = measure(pid, &live);
    assert(repaired.available && repaired.cpu >= 0);
    assert(sample_cpu(5, 105, 1000000000, 100, true) == 100);
    assert(sample_cpu(5, 205, 1000000000, 100, true) == 200);
    assert(sample_cpu(5, 105, 1000000000, 100, false) < 0);
    assert(sample_cpu(5, 0, 1000000000, 100, true) < 0);
    assert(sample_cpu(5, 5, 0, 100, true) < 0);
    assert(peak_kib(2048, 2016, 1024) == 2048);
    assert(peak_kib(2048, 2016, 3000) == 3000);
    return 0;
}
