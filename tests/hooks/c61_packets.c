#include "telemetry.h"
#include <assert.h>
#include <stdio.h>

int main(void) {
    sample_clock clock = {.boot = 0xfe010002, .sequence = 65535};
    schedule(&clock, 0, 1000);
    uint8_t sample[12];
    sample_packet(&clock, 1000, sample);
    assert(clock.sequence == 0 && clock.due == 2000);
    assert(fwrite(sample, 1, sizeof(sample), stdout) == sizeof(sample));
    schedule(&clock, 1001, 0);
    schedule(&clock, 1001, 9);
    schedule(&clock, 1001, 60001);
    schedule(&clock, 1001, 1000);
    assert(clock.period == 1000 && clock.due == 2000);
    sample_packet(&clock, 4030, sample);
    assert(clock.due == 5000 && clock.missed == 2);
    assert(fwrite(sample, 1, sizeof(sample), stdout) == sizeof(sample));
    uint8_t status[28];
    health_packet(&clock, 4030, 64000, 256, status);
    assert(fwrite(status, 1, sizeof(status), stdout) == sizeof(status));
    schedule(&clock, 4031, 10);
    assert(clock.period == 10 && clock.due == 4041);
    schedule(&clock, 4032, 60000);
    assert(clock.period == 60000 && clock.due == 64032);
    return 0;
}
