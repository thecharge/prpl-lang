// UART0 has one owner. PRPL processes a single complete exchange per call.
#include "console_port.h"
#include "console.h"
#include "driver/uart.h"
#include "esp_timer.h"
#include "freertos/FreeRTOS.h"
#include "freertos/task.h"
#include "pinmap.h"
#include "sdkconfig.h"

#if !CONFIG_IDF_TARGET_ESP32C61 || !CONFIG_ESP_CONSOLE_UART_DEFAULT ||                             \
    CONFIG_ESP_CONSOLE_UART_NUM != 0
#error "The C61 adapter needs the default UART0 console"
#endif
#if CONFIG_FREERTOS_HZ != 1000 || CONFIG_ESP_CONSOLE_UART_BAUDRATE != C61_BAUD
#error "The C61 adapter needs a 1 ms tick and a 115200 baud UART"
#endif

_Static_assert(PRPL_BOARD_STACK_BYTES == CONFIG_ESP_MAIN_TASK_STACK_SIZE, "stack size mismatch");
_Static_assert(PRPL_BOARD_FLASH_BYTES == 8388608 && PRPL_BOARD_RAM_BYTES == 327680,
               "unmatched C61 module");

enum { COMMAND_US = 250000, TX_US = 250000 };
static int64_t period_ms = 1000;
static int64_t rx_end;
static int64_t tx_end;
static int first = -1;

bool console_open(void) {
    const uart_config_t config = {
        .baud_rate = CONFIG_ESP_CONSOLE_UART_BAUDRATE,
        .data_bits = UART_DATA_8_BITS,
        .parity = UART_PARITY_DISABLE,
        .stop_bits = UART_STOP_BITS_1,
        .flow_ctrl = UART_HW_FLOWCTRL_DISABLE,
        .source_clk = UART_SCLK_DEFAULT,
    };
    if (uart_is_driver_installed(UART_NUM_0))
        return false;
    if (uart_param_config(UART_NUM_0, &config) != ESP_OK)
        return false;
    if (uart_set_pin(UART_NUM_0, C61_TX, C61_RX, UART_PIN_NO_CHANGE, UART_PIN_NO_CHANGE) != ESP_OK)
        return false;
    // The nonblocking FIFO writer requires a zero-length TX buffer.
    return uart_driver_install(UART_NUM_0, 2048, 0, 0, NULL, 0) == ESP_OK;
}

int64_t board_period(int64_t period) {
    if (period >= 10 && period <= 60000)
        period_ms = period;
    return period_ms;
}

int64_t board_uart_rx(void) {
    if (first >= 0) {
        const int byte = first;
        first = -1;
        return byte;
    }
    const int64_t left = rx_end - esp_timer_get_time();
    if (left <= 0)
        return -1;
    uint8_t byte;
    const uint32_t ticks = (uint32_t)((left + 999) / 1000);
    if (uart_read_bytes(UART_NUM_0, &byte, 1, ticks) != 1)
        return -1;
    return esp_timer_get_time() <= rx_end ? byte : -1;
}

int64_t board_uart_tx(int64_t octet) {
    if (octet < 0 || octet > UINT8_MAX)
        return -1;
    if (!tx_end)
        tx_end = esp_timer_get_time() + TX_US;
    const uint8_t byte = (uint8_t)octet;
    while (esp_timer_get_time() < tx_end) {
        int n = uart_tx_chars(UART_NUM_0, (const char *)&byte, 1);
        if (n != 0)
            return n == 1 ? 1 : -1;
        vTaskDelay(1);
    }
    return -1;
}

bool console_send(const uint8_t *bytes, size_t count) {
    tx_end = 0;
    for (size_t i = 0; i < count; ++i) {
        if (board_uart_tx(bytes[i]) != 1)
            return false;
    }
    return true;
}

int console_command(uint32_t wait_ms) {
    uint8_t byte;
    int n = uart_read_bytes(UART_NUM_0, &byte, 1, wait_ms);
    if (n <= 0)
        return n;
    first = byte;
    rx_end = esp_timer_get_time() + COMMAND_US;
    tx_end = 0;
    const int32_t rc = prpl_embedded_run();
    return rc == 0 && !prpl_emb_stderr_len() ? 1 : -1;
}
