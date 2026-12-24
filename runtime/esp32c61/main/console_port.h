#ifndef PRPL_C61_CONSOLE_PORT_H
#define PRPL_C61_CONSOLE_PORT_H

#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

bool console_open(void);
int console_command(uint32_t wait_ms);
bool console_send(const uint8_t *bytes, size_t count);
int64_t board_period(int64_t period);
int64_t board_uart_rx(void);
int64_t board_uart_tx(int64_t octet);

#endif
