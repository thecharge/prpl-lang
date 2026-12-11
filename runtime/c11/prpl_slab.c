/* Tasks 8.3 & 8.5: Pure-MIT C11 `slab` allocator with SIMD-probed control bytes
 * (EMPTY|LIVE|PINNED|SPILLED + owner hash + CLOCK ref bit), `auto` selector,
 * and whole-region CLOCK cold spill (T-R / S-R via POSIX pwrite/pread).
 */
#define _POSIX_C_SOURCE 200809L
#include "prpl_rt.h"

#include <fcntl.h>
#include <string.h>
#include <time.h>
#include <unistd.h>

#if defined(__SSE2__)
#include <emmintrin.h>
#elif defined(__ARM_NEON)
#include <arm_neon.h>
#endif

static uint64_t monotonic_ns(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return ((uint64_t)ts.tv_sec * UINT64_C(1000000000)) + (uint64_t)ts.tv_nsec;
}

uint16_t prpl_slab_probe_scalar(const uint8_t ctrl16[16], uint8_t want_state) {
    uint16_t mask = 0u;
    for (uint16_t i = 0u; i < 16u; ++i) {
        if ((ctrl16[i] & 0xC0u) == (want_state & 0xC0u)) {
            mask |= (uint16_t)(1u << i);
        }
    }
    return mask;
}

uint16_t prpl_slab_probe_simd(const uint8_t ctrl16[16], uint8_t want_state) {
#if defined(__SSE2__)
    __m128i v = _mm_loadu_si128((const __m128i *)ctrl16);
    __m128i hi = _mm_and_si128(v, _mm_set1_epi8((char)0xC0u));
    __m128i target = _mm_set1_epi8((char)(want_state & 0xC0u));
    __m128i cmp = _mm_cmpeq_epi8(hi, target);
    return (uint16_t)_mm_movemask_epi8(cmp);
#elif defined(__ARM_NEON)
    uint8x16_t v = vld1q_u8(ctrl16);
    uint8x16_t hi = vandq_u8(v, vdupq_n_u8(0xC0u));
    uint8x16_t eq = vceqq_u8(hi, vdupq_n_u8((uint8_t)(want_state & 0xC0u)));
    uint8_t lane[16];
    vst1q_u8(lane, eq);
    uint16_t mask = 0u;
    for (uint16_t i = 0u; i < 16u; ++i) {
        if (lane[i] != 0u)
            mask |= (uint16_t)(1u << i);
    }
    return mask;
#else
    return prpl_slab_probe_scalar(ctrl16, want_state);
#endif
}

prpl_backend_kind_t prpl_select_backend(size_t avg_alloc_bytes, bool long_lived) {
    if (long_lived && avg_alloc_bytes <= PRPL_SLAB_SLOT_BYTES) {
        return PRPL_BACKEND_SLAB;
    }
    return PRPL_BACKEND_TREE;
}

bool prpl_slab_init(prpl_slab_t *slab, size_t ram_budget_bytes, const char *spill_path) {
    memset(slab, 0, sizeof(*slab));
    slab->ram_budget_bytes = ram_budget_bytes;
    slab->spill_fd = -1;
    if (spill_path) {
        slab->spill_fd = open(spill_path, O_RDWR | O_CREAT | O_TRUNC, 0600);
        if (slab->spill_fd < 0) {
            return false;
        }
    }
    return true;
}

static bool clock_evict_one_region(prpl_slab_t *slab) {
    if (slab->spill_fd < 0) {
        return false;
    }
    for (size_t step = 0; step < PRPL_SLAB_MAX_SLOTS * 2u; ++step) {
        size_t idx = slab->clock_hand % PRPL_SLAB_MAX_SLOTS;
        slab->clock_hand = (slab->clock_hand + 1u) % PRPL_SLAB_MAX_SLOTS;
        if ((slab->ctrl[idx] & 0xC0u) != PRPL_SLOT_LIVE) {
            continue;
        }
        if (!slab->region_paused[idx]) {
            continue;
        }
        const prpl_owner_entry_t *owner = prpl_owner_get(slab->owner_pkg[idx]);
        if (owner && owner->spill_policy == PRPL_SPILL_FORBID) {
            continue;
        }
        if (slab->ref_bit[idx]) {
            slab->ref_bit[idx] = 0u;
            continue;
        }
        uint32_t rid = slab->region_id[idx];
        uint64_t t0 = monotonic_ns();
        for (size_t i = 0; i < PRPL_SLAB_MAX_SLOTS; ++i) {
            if (slab->region_id[i] == rid && (slab->ctrl[i] & 0xC0u) == PRPL_SLOT_LIVE) {
                off_t off = (off_t)(i * PRPL_SLAB_SLOT_BYTES);
                if (pwrite(slab->spill_fd, slab->data[i], PRPL_SLAB_SLOT_BYTES, off) !=
                    (ssize_t)PRPL_SLAB_SLOT_BYTES) {
                    return false;
                }
                prpl_volatile_zero(slab->data[i], PRPL_SLAB_SLOT_BYTES);
                slab->ctrl[i] = (uint8_t)(PRPL_SLOT_SPILLED | (slab->ctrl[i] & 0x3Fu));
                slab->live_ram_bytes -= PRPL_SLAB_SLOT_BYTES;
            }
        }
        uint64_t dt = monotonic_ns() - t0;
        if (dt > slab->max_pause_ns) {
            slab->max_pause_ns = dt;
        }
        slab->spill_events++;
        return true;
    }
    return false;
}

int prpl_slab_alloc(prpl_slab_t *slab, uint16_t owner_pkg, uint32_t region_id, const void *payload,
                    size_t len, bool pinned) {
    if (len > PRPL_SLAB_SLOT_BYTES) {
        return -1;
    }
    while (slab->live_ram_bytes + PRPL_SLAB_SLOT_BYTES > slab->ram_budget_bytes) {
        if (!clock_evict_one_region(slab)) {
            return -1;
        }
    }
    for (size_t base = 0; base < PRPL_SLAB_MAX_SLOTS; base += 16u) {
        uint16_t empty_mask = prpl_slab_probe_simd(&slab->ctrl[base], PRPL_SLOT_EMPTY);
        if (empty_mask != 0u) {
            for (size_t bit = 0; bit < 16u; ++bit) {
                if ((empty_mask & (1u << bit)) != 0u) {
                    size_t idx = base + bit;
                    uint8_t state = pinned ? PRPL_SLOT_PINNED : PRPL_SLOT_LIVE;
                    slab->ctrl[idx] = (uint8_t)(state | (uint8_t)(owner_pkg & 0x3Fu));
                    slab->ref_bit[idx] = 1u;
                    slab->owner_pkg[idx] = owner_pkg;
                    slab->region_id[idx] = region_id;
                    slab->region_paused[idx] = false;
                    if (payload && len > 0u) {
                        memcpy(slab->data[idx], payload, len);
                    }
                    slab->live_ram_bytes += PRPL_SLAB_SLOT_BYTES;
                    prpl_owner_add_bytes(owner_pkg, PRPL_SLAB_SLOT_BYTES);
                    return (int)idx;
                }
            }
        }
    }
    return -1;
}

void prpl_slab_pause_region(prpl_slab_t *slab, uint32_t region_id) {
    for (size_t i = 0; i < PRPL_SLAB_MAX_SLOTS; ++i) {
        if (slab->region_id[i] == region_id) {
            slab->region_paused[i] = true;
        }
    }
}

bool prpl_slab_read(prpl_slab_t *slab, int slot_idx, void *out_buf, size_t len) {
    if (slot_idx < 0 || (size_t)slot_idx >= PRPL_SLAB_MAX_SLOTS || len > PRPL_SLAB_SLOT_BYTES) {
        return false;
    }
    size_t idx = (size_t)slot_idx;
    uint8_t state = slab->ctrl[idx] & 0xC0u;
    if (state == PRPL_SLOT_EMPTY) {
        return false;
    }
    if (state == PRPL_SLOT_SPILLED) {
        if (slab->spill_fd < 0) {
            return false;
        }
        uint32_t rid = slab->region_id[idx];
        uint64_t t0 = monotonic_ns();
        for (size_t i = 0; i < PRPL_SLAB_MAX_SLOTS; ++i) {
            if (slab->region_id[i] == rid && (slab->ctrl[i] & 0xC0u) == PRPL_SLOT_SPILLED) {
                off_t off = (off_t)(i * PRPL_SLAB_SLOT_BYTES);
                if (pread(slab->spill_fd, slab->data[i], PRPL_SLAB_SLOT_BYTES, off) !=
                    (ssize_t)PRPL_SLAB_SLOT_BYTES) {
                    return false;
                }
                slab->ctrl[i] = (uint8_t)(PRPL_SLOT_LIVE | (slab->ctrl[i] & 0x3Fu));
                slab->ref_bit[i] = 1u;
                slab->region_paused[i] = false;
                slab->live_ram_bytes += PRPL_SLAB_SLOT_BYTES;
            }
        }
        uint64_t dt = monotonic_ns() - t0;
        if (dt > slab->max_pause_ns) {
            slab->max_pause_ns = dt;
        }
        slab->reload_events++;
    }
    slab->ref_bit[idx] = 1u;
    memcpy(out_buf, slab->data[idx], len);
    return true;
}

void prpl_slab_free_region(prpl_slab_t *slab, uint32_t region_id) {
    for (size_t i = 0; i < PRPL_SLAB_MAX_SLOTS; ++i) {
        if (slab->region_id[i] == region_id && (slab->ctrl[i] & 0xC0u) != PRPL_SLOT_EMPTY) {
            const prpl_owner_entry_t *owner = prpl_owner_get(slab->owner_pkg[i]);
            if (owner && owner->spill_policy == PRPL_SPILL_FORBID) {
                prpl_volatile_zero(slab->data[i], PRPL_SLAB_SLOT_BYTES);
            }
            if ((slab->ctrl[i] & 0xC0u) != PRPL_SLOT_SPILLED) {
                slab->live_ram_bytes -= PRPL_SLAB_SLOT_BYTES;
            }
            slab->ctrl[i] = PRPL_SLOT_EMPTY;
            slab->ref_bit[i] = 0u;
            slab->region_id[i] = 0u;
            slab->region_paused[i] = false;
        }
    }
}

void prpl_slab_destroy(prpl_slab_t *slab) {
    if (slab->spill_fd >= 0) {
        close(slab->spill_fd);
        slab->spill_fd = -1;
    }
}
