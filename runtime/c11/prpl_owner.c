/* Task 8.1: Owner table, unified granule pointers, portable IEEE 754 math,
 * canonical NaN, total-order float sort, volatile zero-wipe, and stack guard.
 */
#include "prpl_rt.h"

#include <math.h>
#include <stdlib.h>
#include <string.h>

static prpl_owner_entry_t g_owners[PRPL_MAX_OWNERS];
static uint16_t g_owner_count = 0;

prpl_gptr_t prpl_gptr_pack(uint32_t slot_id, uint32_t byte_offset) {
    uint32_t gran = byte_offset >> PRPL_GRANULE_SHIFT;
    return (((uint64_t)slot_id) << 32u) | (uint64_t)gran;
}

uint32_t prpl_gptr_slot(prpl_gptr_t p) { return (uint32_t)(p >> 32u); }

uint32_t prpl_gptr_offset(prpl_gptr_t p) {
    return ((uint32_t)(p & 0xFFFFFFFFu)) << PRPL_GRANULE_SHIFT;
}

void prpl_owner_table_reset(void) {
    memset(g_owners, 0, sizeof(g_owners));
    g_owner_count = 0;
}

uint16_t prpl_owner_register(prpl_backend_kind_t backend, prpl_spill_policy_t spill_policy,
                             prpl_isolation_mode_t isolation_mode) {
    if (g_owner_count >= PRPL_MAX_OWNERS) {
        return 0;
    }
    uint16_t id = g_owner_count++;
    g_owners[id].pkg_id = id;
    g_owners[id].backend_kind = backend;
    g_owners[id].spill_policy = spill_policy;
    g_owners[id].isolation_mode = isolation_mode;
    g_owners[id].allocated_bytes = 0;
    return id;
}

const prpl_owner_entry_t *prpl_owner_get(uint16_t pkg_id) {
    if (pkg_id >= g_owner_count) {
        return NULL;
    }
    return &g_owners[pkg_id];
}

void prpl_owner_add_bytes(uint16_t pkg_id, uint64_t bytes) {
    if (pkg_id < g_owner_count) {
        g_owners[pkg_id].allocated_bytes += bytes;
    }
}

double prpl_canon_nan(double x) {
    if (isnan(x)) {
        uint64_t qnan = UINT64_C(0x7FF8000000000000);
        double out = 0.0;
        memcpy(&out, &qnan, sizeof(out));
        return out;
    }
    return x;
}

double prpl_sqrt_f64(double x) { return prpl_canon_nan(sqrt(x)); }

double prpl_pow_f64(double base, double exp) { return prpl_canon_nan(pow(base, exp)); }

static uint64_t f64_order_key(double x) {
    double c = prpl_canon_nan(x);
    uint64_t bits = 0;
    memcpy(&bits, &c, sizeof(bits));
    uint64_t mask = ((int64_t)bits < 0) ? UINT64_MAX : (UINT64_C(1) << 63u);
    return bits ^ mask;
}

int prpl_total_cmp_f64(double a, double b) {
    uint64_t ka = f64_order_key(a);
    uint64_t kb = f64_order_key(b);
    if (ka < kb)
        return -1;
    if (ka > kb)
        return 1;
    return 0;
}

static int qsort_f64_cmp(const void *pa, const void *pb) {
    double a = *(const double *)pa;
    double b = *(const double *)pb;
    return prpl_total_cmp_f64(a, b);
}

void prpl_sort_f64(double *vals, size_t n) {
    for (size_t i = 0; i < n; ++i) {
        vals[i] = prpl_canon_nan(vals[i]);
    }
    qsort(vals, n, sizeof(double), qsort_f64_cmp);
}

void prpl_volatile_zero(void *ptr, size_t n) {
    volatile uint8_t *p = (volatile uint8_t *)ptr;
    for (size_t i = 0; i < n; ++i) {
        p[i] = 0u;
    }
}

bool prpl_stack_enter(uint32_t *depth, uint32_t max_depth) {
    if (*depth >= max_depth) {
        return false;
    }
    (*depth)++;
    return true;
}

void prpl_stack_leave(uint32_t *depth) {
    if (*depth > 0u) {
        (*depth)--;
    }
}
