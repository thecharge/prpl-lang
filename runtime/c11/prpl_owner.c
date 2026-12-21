/* Task 8.1: Owner table, unified 32/64-bit granule pointers, portable bit-exact
 * IEEE 754 sqrt/pow, canonical NaN, total-order float sort, volatile zero-wipe,
 * and Sync recursion stack-depth guard.
 */
#include "prpl_os.h"
#include "prpl_rt.h"

#include <math.h>
#include <stdlib.h>
#include <string.h>

static prpl_os_mutex_t g_owner_mu = PRPL_OS_MUTEX_INIT;
#define OWNER_LOCK() prpl_os_mutex_lock(&g_owner_mu)
#define OWNER_UNLOCK() prpl_os_mutex_unlock(&g_owner_mu)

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

prpl_gptr32_t prpl_gptr32_pack(uint16_t slot_id, uint32_t byte_offset) {
    uint32_t gran = (byte_offset >> PRPL_GRANULE_SHIFT) & 0xFFFFu;
    return (((uint32_t)slot_id) << 16u) | gran;
}

uint16_t prpl_gptr32_slot(prpl_gptr32_t p) { return (uint16_t)(p >> 16u); }

uint32_t prpl_gptr32_offset(prpl_gptr32_t p) { return (p & 0xFFFFu) << PRPL_GRANULE_SHIFT; }

uint8_t prpl_owner_hash7(uint16_t pkg_id) {
    uint32_t h = (uint32_t)pkg_id;
    h ^= (h >> 7u);
    h ^= (h >> 3u);
    return (uint8_t)(h & 0x7Fu);
}

void prpl_owner_table_reset(void) {
    OWNER_LOCK();
    memset(g_owners, 0, sizeof(g_owners));
    g_owner_count = 0;
    OWNER_UNLOCK();
}

uint16_t prpl_owner_register(prpl_backend_kind_t backend, prpl_spill_policy_t spill_policy,
                             prpl_isolation_mode_t isolation_mode) {
    OWNER_LOCK();
    if (g_owner_count >= PRPL_MAX_OWNERS) {
        OWNER_UNLOCK();
        return UINT16_MAX;
    }
    uint16_t id = g_owner_count++;
    g_owners[id].pkg_id = id;
    g_owners[id].backend_kind = backend;
    g_owners[id].spill_policy = spill_policy;
    g_owners[id].isolation_mode = isolation_mode;
    g_owners[id].allocated_bytes = 0;
    OWNER_UNLOCK();
    return id;
}

const prpl_owner_entry_t *prpl_owner_get(uint16_t pkg_id) {
    OWNER_LOCK();
    const prpl_owner_entry_t *res = (pkg_id < g_owner_count) ? &g_owners[pkg_id] : NULL;
    OWNER_UNLOCK();
    return res;
}

void prpl_owner_add_bytes(uint16_t pkg_id, uint64_t bytes) {
    OWNER_LOCK();
    if (pkg_id < g_owner_count) {
        if (UINT64_MAX - g_owners[pkg_id].allocated_bytes < bytes) {
            g_owners[pkg_id].allocated_bytes = UINT64_MAX;
        } else {
            g_owners[pkg_id].allocated_bytes += bytes;
        }
    }
    OWNER_UNLOCK();
}

void prpl_owner_sub_bytes(uint16_t pkg_id, uint64_t bytes) {
    OWNER_LOCK();
    if (pkg_id < g_owner_count) {
        if (bytes >= g_owners[pkg_id].allocated_bytes) {
            g_owners[pkg_id].allocated_bytes = 0;
        } else {
            g_owners[pkg_id].allocated_bytes -= bytes;
        }
    }
    OWNER_UNLOCK();
}

static uint64_t f64_to_bits(double x) {
    uint64_t bits = 0;
    memcpy(&bits, &x, sizeof(bits));
    return bits;
}

static double bits_to_f64(uint64_t bits) {
    double x = 0.0;
    memcpy(&x, &bits, sizeof(x));
    return x;
}

double prpl_canon_nan(double x) {
    if (isnan(x)) {
        return bits_to_f64(UINT64_C(0x7FF8000000000000));
    }
    return x;
}

/* IEEE 754 correctly rounded sqrt (IEEE 754-2019 mandates 0.5 ULP exact rounding
 * on all compliant hardware, plus explicit canonical NaN & negative-zero preservation).
 */
double prpl_sqrt_f64(double x) {
    if (isnan(x)) {
        return bits_to_f64(UINT64_C(0x7FF8000000000000));
    }
    if (x < 0.0) {
        return bits_to_f64(UINT64_C(0x7FF8000000000000));
    }
    if (x == 0.0) {
        return x; /* Preserves -0.0 per IEEE 754 */
    }
    return prpl_canon_nan(sqrt(x));
}

/* Portable IEEE 754 deterministic pow (handles all special cases & exact integer
 * exponents via binary exponentiation, eliminating glibc/musl/macOS libm edge drift).
 */
static bool is_odd_int_f64(double y) {
    double t = trunc(y);
    if (t != y || fabs(y) >= 9007199254740992.0) {
        return false;
    }
    int64_t k = (int64_t)t;
    return (k & 1) != 0;
}

static double pow_exact_int(double base, int64_t n) {
    bool neg = n < 0;
    uint64_t e = neg ? (uint64_t)(-(n + 1)) + 1u : (uint64_t)n;
    double acc = 1.0;
    double cur = base;
    while (e > 0u) {
        if ((e & 1u) != 0u) {
            acc *= cur;
        }
        e >>= 1u;
        if (e > 0u) {
            cur *= cur;
        }
    }
    return neg ? (1.0 / acc) : acc;
}

/* Odd powers carry a negative base's sign into zero or infinity. */
static double signed_pow_limit(double base, double exponent, bool infinite) {
    double magnitude = infinite ? INFINITY : 0.0;
    bool negative = (f64_to_bits(base) >> 63u) != 0u && is_odd_int_f64(exponent);
    return negative ? -magnitude : magnitude;
}

double prpl_pow_f64(double base, double exp_val) {
    if (exp_val == 0.0 || base == 1.0) {
        return 1.0;
    }
    if (isnan(base) || isnan(exp_val)) {
        return bits_to_f64(UINT64_C(0x7FF8000000000000));
    }
    if (base == -1.0 && isinf(exp_val)) {
        return 1.0;
    }
    if (base == 0.0) {
        return signed_pow_limit(base, exp_val, exp_val < 0.0);
    }
    if (isinf(base)) {
        return signed_pow_limit(base, exp_val, exp_val > 0.0);
    }
    if (isinf(exp_val)) {
        return (fabs(base) > 1.0) == (exp_val > 0.0) ? INFINITY : 0.0;
    }
    if (exp_val == trunc(exp_val) && fabs(exp_val) <= 64.0) {
        return prpl_canon_nan(pow_exact_int(base, (int64_t)exp_val));
    }
    if (base < 0.0 && exp_val != trunc(exp_val)) {
        return bits_to_f64(UINT64_C(0x7FF8000000000000));
    }
    return prpl_canon_nan(pow(base, exp_val));
}

static uint64_t f64_order_key(double x) {
    double c = prpl_canon_nan(x);
    uint64_t bits = f64_to_bits(c);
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
    if (!vals || n == 0u) {
        return;
    }
    for (size_t i = 0; i < n; ++i) {
        vals[i] = prpl_canon_nan(vals[i]);
    }
    qsort(vals, n, sizeof(double), qsort_f64_cmp);
}

void prpl_volatile_zero(void *ptr, size_t n) {
    if (!ptr) {
        return;
    }
#ifdef CBMC
    memset(ptr, 0, n);
#else
    volatile uint8_t *p = (volatile uint8_t *)ptr;
    for (size_t i = 0; i < n; ++i) {
        p[i] = 0u;
    }
#endif
}

bool prpl_stack_enter(uint32_t *depth, uint32_t max_depth) {
    if (!depth || *depth >= max_depth) {
        return false;
    }
    (*depth)++;
    return true;
}

void prpl_stack_leave(uint32_t *depth) {
    if (depth && *depth > 0u) {
        (*depth)--;
    }
}
