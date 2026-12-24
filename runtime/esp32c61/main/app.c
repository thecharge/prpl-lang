// Console firmware for ESP32-C61-DevKitC-1 v2.0, WROOM-1 N8R2.
#include "console_port.h"
#include "esp_app_desc.h"
#include "esp_psram.h"
#include "esp_random.h"
#include "esp_system.h"
#include "esp_timer.h"
#include "freertos/FreeRTOS.h"
#include "freertos/task.h"
#include "sdkconfig.h"
#include "telemetry.h"
#include <inttypes.h>
#include <stdio.h>

#if !CONFIG_ESPTOOLPY_FLASHSIZE_8MB || !CONFIG_SPIRAM_USE_MEMMAP || !CONFIG_SPIRAM_MEMTEST
#error "Check flash capacity and PSRAM probe mode in sdkconfig.defaults"
#endif

static int64_t uptime_ms(void) { return esp_timer_get_time() / 1000; }

static bool identify(uint32_t boot) {
    char digest[65];
    if (esp_app_get_elf_sha256(digest, sizeof(digest)) != sizeof(digest))
        return false;
    const size_t psram = esp_psram_is_initialized() ? esp_psram_get_size() : 0;
    char banner[224];
    int n = snprintf(banner, sizeof(banner),
                     "\r\nPRPL_BOOT target=esp32c61 boot=%" PRIu32
                     " elf=%s psram=%zu period_ms=%" PRId64 " sample=uptime_ms_low16\r\n",
                     boot, digest, psram, board_period(0));
    return n > 0 && (size_t)n < sizeof(banner) && console_send((const uint8_t *)banner, (size_t)n);
}

static bool report(sample_clock *clock, int64_t now) {
    uint8_t sample[12];
    uint8_t status[28];
    sample_packet(clock, now, sample);
    health_packet(clock, now, esp_get_minimum_free_heap_size(), uxTaskGetStackHighWaterMark(NULL),
                  status);
    return console_send(sample, sizeof(sample)) && console_send(status, sizeof(status));
}

void app_main(void) {
    // The run ID helps a receiver distinguish a reset from a serial reconnect.
    sample_clock clock = {.boot = esp_random()};
    if (!console_open() || !identify(clock.boot))
        return;
    schedule(&clock, uptime_ms(), (uint16_t)board_period(0));
    for (;;) {
        int64_t now = uptime_ms();
        if (now >= clock.due) {
            if (!report(&clock, now))
                return;
        } else if (console_command((uint32_t)(clock.due - now)) < 0) {
            return;
        }
        schedule(&clock, uptime_ms(), (uint16_t)board_period(0));
    }
}
