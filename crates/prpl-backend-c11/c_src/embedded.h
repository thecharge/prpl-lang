/* PRPL Embedded no_std C11 ABI Header */
#ifndef PRPL_EMBEDDED_H
#define PRPL_EMBEDDED_H
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#if !defined(PRPL_EMBEDDED_MMIO_H) && !defined(PRPL_EMBEDDED_COMBINED_HEADER)
#include "embedded_mmio.h"
#endif

typedef struct {
    uint32_t span_id;
    uint32_t seq;
    uint32_t slab_used;
} prpl_ring_event_t;

int32_t prpl_embedded_run(void);
void prpl_emb_set_trap_hook(void (*hook)(int32_t code));
const char *prpl_emb_stdout_ptr(void);
uint32_t prpl_emb_stdout_len(void);
const char *prpl_emb_stderr_ptr(void);
uint32_t prpl_emb_stderr_len(void);
uint32_t prpl_telemetry_count(void);
bool prpl_telemetry_read(uint32_t idx, prpl_ring_event_t *out);
size_t prpl_slab_used_bytes(void);
size_t prpl_slab_cap_bytes(void);
void prpl_fixed_slab_reset(void);

#endif /* PRPL_EMBEDDED_H */
