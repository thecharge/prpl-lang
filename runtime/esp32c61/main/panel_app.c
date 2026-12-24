// Optional onboard exercise. Both strapping pins stay untouched until after boot and arming.
#include "console_port.h"
#include "driver/gpio.h"
#include "driver/spi_master.h"
#include "driver/uart.h"
#include "esp_app_desc.h"
#include "esp_attr.h"
#include "esp_timer.h"
#include "freertos/FreeRTOS.h"
#include "freertos/task.h"
#include "panel.h"
#include <inttypes.h>
#include <stdio.h>
#include <string.h>

static spi_device_handle_t pixel;
static DMA_ATTR uint8_t wave[PANEL_BYTES];

static bool light(uint8_t lamp) {
    if (!panel_encode(lamp, wave))
        return false;
    spi_transaction_t packet = {.length = 8U * sizeof(wave), .tx_buffer = wave};
    return spi_device_transmit(pixel, &packet) == ESP_OK;
}

static bool start_panel(void) {
    // GPIO9 is the active-low BOOT switch. It is never configured as an output.
    const gpio_config_t input = {
        .pin_bit_mask = UINT64_C(1) << GPIO_NUM_9,
        .mode = GPIO_MODE_INPUT,
        .pull_up_en = GPIO_PULLUP_ENABLE,
        .intr_type = GPIO_INTR_DISABLE,
    };
    if (gpio_config(&input) != ESP_OK || gpio_get_level(GPIO_NUM_9) == 0)
        return false;
    // SPI2 emits only the pulse train on GPIO8. No clock or select pin is routed.
    const spi_bus_config_t bus = {.mosi_io_num = GPIO_NUM_8,
                                  .miso_io_num = -1,
                                  .sclk_io_num = -1,
                                  .quadwp_io_num = -1,
                                  .quadhd_io_num = -1,
                                  .max_transfer_sz = PANEL_BYTES};
    const spi_device_interface_config_t dev = {
        .clock_speed_hz = PANEL_HZ, .spics_io_num = -1, .queue_size = 1, .mode = 0};
    int khz = 0;
    return spi_bus_initialize(SPI2_HOST, &bus, SPI_DMA_CH_AUTO) == ESP_OK &&
           spi_bus_add_device(SPI2_HOST, &dev, &pixel) == ESP_OK &&
           spi_device_get_actual_freq(pixel, &khz) == ESP_OK && khz == PANEL_HZ / 1000 && light(0);
}

static bool message(const char *text) { return console_send((const uint8_t *)text, strlen(text)); }

static bool trace(uint32_t index, uint32_t elapsed, bool raw, panel_state state) {
    char line[96];
    int n = snprintf(line, sizeof(line), "P %" PRIu32 " %" PRIu32 " %u %u %u %u %u\r\n", index,
                     elapsed, (unsigned)raw, (unsigned)state.stable, (unsigned)state.candidate,
                     (unsigned)state.remaining, (unsigned)state.lamp);
    return n > 0 && (size_t)n < sizeof(line) && message(line);
}

static bool exercise(void) {
    const int64_t start = esp_timer_get_time();
    panel_state state = {.last = (uint32_t)(start / 1000)};
    for (uint32_t i = 0; i < 6000; ++i) {
        const int64_t now = esp_timer_get_time();
        const uint32_t elapsed = (uint32_t)(now / 1000 - start / 1000);
        const uint8_t lamp = state.lamp;
        bool pressed = gpio_get_level(GPIO_NUM_9) == 0;
        if (!panel_sample(&state, pressed, (uint32_t)(now / 1000), elapsed))
            return false;
        if (state.lamp != lamp && !light(state.lamp))
            return false;
        if (!trace(i, elapsed, pressed, state))
            return false;
        const int64_t left = start + (int64_t)(i + 1U) * 10000 - esp_timer_get_time();
        if (left <= 0)
            return false;
        vTaskDelay((uint32_t)((left + 999) / 1000));
    }
    return true;
}

static void standalone_loop(void) {
    if (!start_panel())
        return;
    const int64_t start = esp_timer_get_time();
    panel_state state = {.last = (uint32_t)(start / 1000)};
    uint8_t prev = 255;
    for (;;) {
        const int64_t now = esp_timer_get_time();
        const uint32_t elapsed = (uint32_t)((now - start) / 1000);
        bool pressed = gpio_get_level(GPIO_NUM_9) == 0;
        if (panel_sample(&state, pressed, (uint32_t)(now / 1000), elapsed) && state.lamp != prev) {
            light(state.lamp);
            prev = state.lamp;
        }
        vTaskDelay(pdMS_TO_TICKS(10));
    }
}

void app_main(void) {
    char digest[65];
    uint8_t start = 0;
    if (!console_open() || esp_app_get_elf_sha256(digest, sizeof(digest)) != sizeof(digest) ||
        !message("\r\nPRPL_PANEL elf=") || !message(digest) || !message("\r\n"))
        return;
    if (uart_read_bytes(UART_NUM_0, &start, 1, pdMS_TO_TICKS(1500)) != 1 || start != 'S') {
        standalone_loop();
        return;
    }
    if (!start_panel()) {
        message("PANEL_INIT_FAILED\r\n");
        return;
    }
    bool ok = exercise();
    bool off = light(0);
    message(ok && off ? "PANEL_DONE\r\n" : "PANEL_FAILED\r\n");
}
