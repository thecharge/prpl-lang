/* Tasks 8.3 & 8.5: Pure-MIT C11 `slab` allocator with segregated size classes,
 * SIMD-probed control bytes (EMPTY|LIVE|PINNED|SPILLED + 7-bit owner hash +
 * CLOCK ref bit), `auto` selector, whole-region CLOCK cold spill (T-R / S-R),
 * and incremental compaction within bounded pause budgets.
 */
#define _POSIX_C_SOURCE 200809L
#include "prpl_os.h"
#include "prpl_rt.h"

#include <errno.h>
#include <fcntl.h>
#include <limits.h>
#include <stdlib.h>
#include <string.h>
#if !defined(_WIN32)
#include <unistd.h>
#endif

#if defined(__AVX2__)
#include <immintrin.h>
#elif defined(__SSE2__) || defined(_M_X64) || defined(_M_AMD64)
#include <emmintrin.h>
#elif defined(__ARM_NEON)
#include <arm_neon.h>
#elif defined(__wasm_simd128__)
#include <wasm_simd128.h>
#endif

static const size_t k_size_classes[PRPL_SLAB_SIZE_CLASSES] = {16u, 32u, 64u, 128u, 256u};

uint8_t prpl_slab_size_class(size_t bytes) {
    for (uint8_t i = 0u; i < PRPL_SLAB_SIZE_CLASSES; ++i) {
        if (bytes <= k_size_classes[i]) {
            return i;
        }
    }
    return PRPL_SLAB_SIZE_CLASSES - 1u;
}

size_t prpl_slab_class_bytes(uint8_t cls) {
    if (cls >= PRPL_SLAB_SIZE_CLASSES) {
        return PRPL_SLAB_SLOT_BYTES;
    }
    return k_size_classes[cls];
}

static uint64_t monotonic_ns(void) {
#ifdef CBMC
    return 100u;
#else
    return prpl_os_mono_ns();
#endif
}

static void record_pause_sample(prpl_slab_t *slab, uint64_t dt_ns) {
    if (dt_ns > slab->max_pause_ns) {
        slab->max_pause_ns = dt_ns;
    }
    size_t pos = slab->pause_sample_count % PRPL_SLAB_PAUSE_SAMPLES;
    slab->pause_samples_ns[pos] = dt_ns;
    slab->pause_sample_count++;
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
#if (defined(__SSE2__) || defined(_M_X64) || defined(_M_AMD64)) && !defined(CBMC)
    __m128i v = _mm_loadu_si128((const __m128i *)ctrl16);
    __m128i hi = _mm_and_si128(v, _mm_set1_epi8((char)0xC0u));
    __m128i target = _mm_set1_epi8((char)(want_state & 0xC0u));
    __m128i cmp = _mm_cmpeq_epi8(hi, target);
    return (uint16_t)_mm_movemask_epi8(cmp);
#elif defined(__ARM_NEON) && !defined(CBMC)
    /* Horizontal NEON bitmask reduction with zero stack spills. */
    uint8x16_t v = vld1q_u8(ctrl16);
    uint8x16_t hi = vandq_u8(v, vdupq_n_u8(0xC0u));
    uint8x16_t eq = vceqq_u8(hi, vdupq_n_u8((uint8_t)(want_state & 0xC0u)));
    static const uint8_t k_bits[16] = {1u, 2u, 4u, 8u, 16u, 32u, 64u, 128u,
                                       1u, 2u, 4u, 8u, 16u, 32u, 64u, 128u};
    uint8x16_t masked = vandq_u8(eq, vld1q_u8(k_bits));
    uint8_t lo = vaddv_u8(vget_low_u8(masked));
    uint8_t hi_b = vaddv_u8(vget_high_u8(masked));
    return (uint16_t)lo | ((uint16_t)hi_b << 8u);
#elif defined(__wasm_simd128__) && !defined(CBMC)
    v128_t v = wasm_v128_load(ctrl16);
    v128_t hi = wasm_v128_and(v, wasm_i8x16_splat((int8_t)0xC0u));
    v128_t cmp = wasm_i8x16_eq(hi, wasm_i8x16_splat((int8_t)(want_state & 0xC0u)));
    return (uint16_t)wasm_i8x16_bitmask(cmp);
#else
    return prpl_slab_probe_scalar(ctrl16, want_state);
#endif
}

uint32_t prpl_slab_probe32_simd(const uint8_t ctrl32[32], uint8_t want_state) {
#if defined(__AVX2__) && !defined(CBMC)
    __m256i v = _mm256_loadu_si256((const __m256i *)ctrl32);
    __m256i hi = _mm256_and_si256(v, _mm256_set1_epi8((char)0xC0u));
    __m256i cmp = _mm256_cmpeq_epi8(hi, _mm256_set1_epi8((char)(want_state & 0xC0u)));
    return (uint32_t)_mm256_movemask_epi8(cmp);
#else
    uint32_t lo = (uint32_t)prpl_slab_probe_simd(ctrl32, want_state);
    uint32_t hi = (uint32_t)prpl_slab_probe_simd(ctrl32 + 16, want_state);
    return lo | (hi << 16u);
#endif
}

prpl_backend_kind_t prpl_select_backend(size_t avg_alloc_bytes, bool long_lived) {
    if (long_lived && avg_alloc_bytes <= PRPL_SLAB_SLOT_BYTES) {
        return PRPL_BACKEND_SLAB;
    }
    return PRPL_BACKEND_TREE;
}

bool prpl_slab_init(prpl_slab_t *slab, size_t ram_budget_bytes, const char *spill_path) {
    if (!slab) {
        return false;
    }
    memset(slab, 0, sizeof(*slab));
    slab->ram_budget_bytes = ram_budget_bytes;
    slab->spill_fd = -1;
    if (spill_path) {
        if (strlen(spill_path) >= sizeof(slab->spill_path)) {
            return false;
        }
        int flags = O_RDWR | O_CREAT | O_TRUNC;
#ifdef O_NOFOLLOW
        flags |= O_NOFOLLOW;
#endif
        slab->spill_fd = open(spill_path, flags, 0600);
        if (slab->spill_fd < 0) {
            return false;
        }
        strncpy(slab->spill_path, spill_path, sizeof(slab->spill_path) - 1u);
        slab->spill_path[sizeof(slab->spill_path) - 1u] = '\0';
    }
    return true;
}

static bool live_in_region(const prpl_slab_t *slab, size_t i, uint32_t rid) {
    return slab->region_id[i] == rid && (slab->ctrl[i] & 0xC0u) == PRPL_SLOT_LIVE;
}

static bool region_forbids_spill(const prpl_slab_t *slab, uint32_t rid) {
    for (size_t i = 0; i < PRPL_SLAB_MAX_SLOTS; ++i) {
        if (slab->region_id[i] != rid)
            continue;
        if ((slab->ctrl[i] & 0xC0u) == PRPL_SLOT_PINNED)
            return true;
        if (live_in_region(slab, i, rid)) {
            const prpl_owner_entry_t *owner = prpl_owner_get(slab->owner_pkg[i]);
            if (!slab->region_paused[i] || (owner && owner->spill_policy == PRPL_SPILL_FORBID))
                return true;
        }
    }
    return false;
}

static bool transfer_slot(prpl_slab_t *slab, size_t i, bool writing) {
    size_t done = 0;
    while (done < PRPL_SLAB_SLOT_BYTES) {
        off_t off = (off_t)(i * PRPL_SLAB_SLOT_BYTES + done);
        uint8_t *ptr = slab->data[i] + done;
        size_t remaining = PRPL_SLAB_SLOT_BYTES - done;
        ssize_t n = writing ? pwrite(slab->spill_fd, ptr, remaining, off)
                            : pread(slab->spill_fd, ptr, remaining, off);
        if (n < 0 && errno == EINTR)
            continue;
        if (n <= 0)
            return false;
        done += (size_t)n;
    }
    return true;
}

static bool spill_region(prpl_slab_t *slab, uint32_t rid) {
    uint64_t t0 = monotonic_ns();
    /* A failed write must leave the entire live region readable. */
    for (size_t i = 0; i < PRPL_SLAB_MAX_SLOTS; ++i) {
        if (live_in_region(slab, i, rid) && !transfer_slot(slab, i, true))
            return false;
    }
    for (size_t i = 0; i < PRPL_SLAB_MAX_SLOTS; ++i) {
        if (live_in_region(slab, i, rid)) {
            prpl_volatile_zero(slab->data[i], PRPL_SLAB_SLOT_BYTES);
            slab->ctrl[i] = (uint8_t)(PRPL_SLOT_SPILLED | (slab->ctrl[i] & 0x3Fu));
            size_t cls_bytes = prpl_slab_class_bytes(slab->size_class[i]);
            if (slab->live_ram_bytes >= cls_bytes) {
                slab->live_ram_bytes -= cls_bytes;
            } else {
                slab->live_ram_bytes = 0;
            }
        }
    }
    record_pause_sample(slab, monotonic_ns() - t0);
    slab->spill_events++;
    return true;
}

static bool clock_evict_one_region(prpl_slab_t *slab, uint32_t active) {
    if (slab->spill_fd < 0) {
        return false;
    }
    for (size_t step = 0; step < PRPL_SLAB_MAX_SLOTS * 2u; ++step) {
        size_t idx = slab->clock_hand % PRPL_SLAB_MAX_SLOTS;
        slab->clock_hand = (slab->clock_hand + 1u) % PRPL_SLAB_MAX_SLOTS;
        if ((slab->ctrl[idx] & 0xC0u) != PRPL_SLOT_LIVE) {
            continue;
        }
        if (!slab->region_paused[idx] || slab->region_id[idx] == active) {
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
        if (region_forbids_spill(slab, rid)) {
            continue;
        }
        return spill_region(slab, rid);
    }
    return false;
}

static size_t vacant_slot(const prpl_slab_t *slab) {
    for (size_t base = 0; base < PRPL_SLAB_MAX_SLOTS; base += 16u) {
        uint16_t empty = prpl_slab_probe_simd(&slab->ctrl[base], PRPL_SLOT_EMPTY);
        if (!empty)
            continue;
        for (size_t bit = 0; bit < 16u; ++bit) {
            if (empty & (1u << bit))
                return base + bit;
        }
    }
    return PRPL_SLAB_MAX_SLOTS;
}

static size_t vacant_handle(const prpl_slab_t *slab, size_t preferred) {
    for (size_t i = 0; i < PRPL_SLAB_MAX_SLOTS; ++i) {
        size_t h = (preferred + i) % PRPL_SLAB_MAX_SLOTS;
        /* A retired handle must never wrap around to its first generation. */
        if (!slab->handle_active[h] && slab->generation[h] <= (INT_MAX - h) / PRPL_SLAB_MAX_SLOTS)
            return h;
    }
    return PRPL_SLAB_MAX_SLOTS;
}

int prpl_slab_alloc(prpl_slab_t *slab, uint16_t owner_pkg, uint32_t region_id, const void *payload,
                    size_t len, bool pinned) {
    if (!slab || len > PRPL_SLAB_SLOT_BYTES)
        return -1;
    uint8_t cls = prpl_slab_size_class(len);
    size_t charge = prpl_slab_class_bytes(cls);
    size_t idx = vacant_slot(slab);
    size_t handle = vacant_handle(slab, idx);
    if (idx == PRPL_SLAB_MAX_SLOTS || handle == PRPL_SLAB_MAX_SLOTS ||
        charge > slab->ram_budget_bytes)
        return -1;
    if (slab->spill_events != slab->reload_events) {
        for (size_t i = 0; i < PRPL_SLAB_MAX_SLOTS; ++i) {
            if (slab->region_id[i] == region_id && (slab->ctrl[i] & 0xC0u) == PRPL_SLOT_SPILLED)
                return -1;
        }
    }
    while (slab->live_ram_bytes > slab->ram_budget_bytes - charge) {
        if (!clock_evict_one_region(slab, region_id))
            return -1;
    }
    uint8_t state = pinned ? PRPL_SLOT_PINNED : PRPL_SLOT_LIVE;
    uint8_t h7 = prpl_owner_hash7(owner_pkg);
    slab->ctrl[idx] = (uint8_t)(state | (h7 & 0x3Fu));
    slab->owner_hash7[idx] = h7;
    slab->ref_bit[idx] = 1u;
    slab->size_class[idx] = cls;
    slab->owner_pkg[idx] = owner_pkg;
    slab->region_id[idx] = region_id;
    slab->region_paused[idx] = false;
    memset(slab->data[idx], 0, PRPL_SLAB_SLOT_BYTES);
    if (payload && len > 0u)
        memcpy(slab->data[idx], payload, len);
    slab->live_ram_bytes += charge;
    prpl_owner_add_bytes(owner_pkg, (uint64_t)charge);
    slab->handle_active[handle] = 1u;
    slab->handle_to_slot[handle] = (uint16_t)idx;
    slab->slot_to_handle[idx] = (uint16_t)handle;
    return (int)(slab->generation[handle] * PRPL_SLAB_MAX_SLOTS + handle);
}

void prpl_slab_pause_region(prpl_slab_t *slab, uint32_t region_id) {
    if (!slab) {
        return;
    }
    for (size_t i = 0; i < PRPL_SLAB_MAX_SLOTS; ++i) {
        if (slab->region_id[i] == region_id && (slab->ctrl[i] & 0xC0u) != PRPL_SLOT_EMPTY) {
            slab->region_paused[i] = true;
        }
    }
}

static bool cold_slot(const prpl_slab_t *slab, size_t i, uint32_t rid) {
    return slab->region_id[i] == rid && (slab->ctrl[i] & 0xC0u) == PRPL_SLOT_SPILLED;
}

static bool read_region(prpl_slab_t *slab, uint32_t rid) {
    for (size_t i = 0; i < PRPL_SLAB_MAX_SLOTS; ++i) {
        if (!cold_slot(slab, i, rid) || transfer_slot(slab, i, false))
            continue;
        for (size_t j = 0; j <= i; ++j) {
            if (cold_slot(slab, j, rid))
                prpl_volatile_zero(slab->data[j], PRPL_SLAB_SLOT_BYTES);
        }
        return false;
    }
    return true;
}

static bool prpl_slab_reload_region(prpl_slab_t *slab, uint32_t rid) {
    if (slab->spill_fd < 0)
        return false;
    size_t need = 0u;
    for (size_t i = 0; i < PRPL_SLAB_MAX_SLOTS; ++i) {
        if (slab->region_id[i] == rid && (slab->ctrl[i] & 0xC0u) == PRPL_SLOT_SPILLED) {
            need += prpl_slab_class_bytes(slab->size_class[i]);
        }
    }
    if (need > slab->ram_budget_bytes)
        return false;
    while (slab->live_ram_bytes > slab->ram_budget_bytes - need) {
        if (!clock_evict_one_region(slab, rid))
            return false;
    }
    uint64_t t0 = monotonic_ns();
    if (!read_region(slab, rid))
        return false;
    for (size_t i = 0; i < PRPL_SLAB_MAX_SLOTS; ++i) {
        if (cold_slot(slab, i, rid)) {
            slab->ctrl[i] = (uint8_t)(PRPL_SLOT_LIVE | (slab->ctrl[i] & 0x3Fu));
            slab->ref_bit[i] = 1u;
            slab->region_paused[i] = false;
            slab->live_ram_bytes += prpl_slab_class_bytes(slab->size_class[i]);
        }
    }
    record_pause_sample(slab, monotonic_ns() - t0);
    slab->reload_events++;
    return true;
}

bool prpl_slab_read(prpl_slab_t *slab, int slot_idx, void *out_buf, size_t len) {
    if (!slab || !out_buf || slot_idx < 0 || len > PRPL_SLAB_SLOT_BYTES) {
        return false;
    }
    size_t handle = (size_t)slot_idx % PRPL_SLAB_MAX_SLOTS;
    if (!slab->handle_active[handle] ||
        (size_t)slot_idx / PRPL_SLAB_MAX_SLOTS != slab->generation[handle]) {
        return false;
    }
    size_t idx = (size_t)slab->handle_to_slot[handle];
    uint8_t state = slab->ctrl[idx] & 0xC0u;
    if (state == PRPL_SLOT_EMPTY) {
        return false;
    }
    if (state == PRPL_SLOT_SPILLED && !prpl_slab_reload_region(slab, slab->region_id[idx])) {
        return false;
    }
    slab->ref_bit[idx] = 1u;
    memcpy(out_buf, slab->data[idx], len);
    return true;
}

/* Incremental compaction: relocates at most `max_moves` non-pinned LIVE slots
 * into lower empty slots in bounded time, recording the pause sample (Task 8.5).
 */
size_t prpl_slab_compact_step(prpl_slab_t *slab, size_t max_moves) {
    if (!slab || max_moves == 0u) {
        return 0u;
    }
    uint64_t t0 = monotonic_ns();
    size_t moves = 0u;
    size_t lo = 0u;
    size_t hi = PRPL_SLAB_MAX_SLOTS;
    while (moves < max_moves && lo < hi) {
        while (lo < hi && (slab->ctrl[lo] & 0xC0u) != PRPL_SLOT_EMPTY) {
            lo++;
        }
        while (hi > lo && (slab->ctrl[hi - 1u] & 0xC0u) != PRPL_SLOT_LIVE) {
            hi--;
        }
        if (lo >= hi) {
            break;
        }
        size_t src = hi - 1u;
        slab->ctrl[lo] = slab->ctrl[src];
        slab->owner_hash7[lo] = slab->owner_hash7[src];
        slab->ref_bit[lo] = slab->ref_bit[src];
        slab->size_class[lo] = slab->size_class[src];
        slab->owner_pkg[lo] = slab->owner_pkg[src];
        slab->region_id[lo] = slab->region_id[src];
        slab->region_paused[lo] = slab->region_paused[src];
        uint16_t moved_handle = slab->slot_to_handle[src];
        slab->slot_to_handle[lo] = moved_handle;
        slab->handle_to_slot[moved_handle] = (uint16_t)lo;
        memcpy(slab->data[lo], slab->data[src], PRPL_SLAB_SLOT_BYTES);

        const prpl_owner_entry_t *owner = prpl_owner_get(slab->owner_pkg[src]);
        if (owner && owner->spill_policy == PRPL_SPILL_FORBID) {
            prpl_volatile_zero(slab->data[src], PRPL_SLAB_SLOT_BYTES);
        }
        slab->ctrl[src] = PRPL_SLOT_EMPTY;
        slab->owner_hash7[src] = 0u;
        slab->ref_bit[src] = 0u;
        slab->size_class[src] = 0u;
        slab->owner_pkg[src] = 0u;
        slab->region_id[src] = 0u;
        slab->region_paused[src] = false;
        lo++;
        hi--;
        moves++;
    }
    if (moves > 0u) {
        slab->compact_moves += moves;
        record_pause_sample(slab, monotonic_ns() - t0);
    }
    return moves;
}

static int cmp_u64(const void *a, const void *b) {
    uint64_t x = *(const uint64_t *)a;
    uint64_t y = *(const uint64_t *)b;
    return (x < y) ? -1 : (x > y ? 1 : 0);
}

uint64_t prpl_slab_pause_percentile_ns(const prpl_slab_t *slab, unsigned pct_x10) {
    if (!slab || slab->pause_sample_count == 0u) {
        return 0u;
    }
    size_t n = slab->pause_sample_count < PRPL_SLAB_PAUSE_SAMPLES ? slab->pause_sample_count
                                                                  : PRPL_SLAB_PAUSE_SAMPLES;
    uint64_t tmp[PRPL_SLAB_PAUSE_SAMPLES];
    memcpy(tmp, slab->pause_samples_ns, n * sizeof(uint64_t));
    qsort(tmp, n, sizeof(uint64_t), cmp_u64);
    if (pct_x10 >= 1000u) {
        return tmp[n - 1u];
    }
    size_t idx = (size_t)(((uint64_t)(n - 1u) * (uint64_t)pct_x10) / 1000u);
    return tmp[idx];
}

void prpl_slab_free_region(prpl_slab_t *slab, uint32_t region_id) {
    if (!slab) {
        return;
    }
    for (size_t i = 0; i < PRPL_SLAB_MAX_SLOTS; ++i) {
        if (slab->region_id[i] == region_id && (slab->ctrl[i] & 0xC0u) != PRPL_SLOT_EMPTY) {
            const prpl_owner_entry_t *owner = prpl_owner_get(slab->owner_pkg[i]);
            size_t cls_bytes = prpl_slab_class_bytes(slab->size_class[i]);
            if (owner && owner->spill_policy == PRPL_SPILL_FORBID) {
                prpl_volatile_zero(slab->data[i], cls_bytes);
            }
            if ((slab->ctrl[i] & 0xC0u) == PRPL_SLOT_SPILLED && slab->spill_fd >= 0) {
                uint8_t zeros[PRPL_SLAB_SLOT_BYTES];
                memset(zeros, 0, sizeof(zeros));
                off_t off = (off_t)(i * PRPL_SLAB_SLOT_BYTES);
                ssize_t w = pwrite(slab->spill_fd, zeros, sizeof(zeros), off);
                (void)w;
            }
            if ((slab->ctrl[i] & 0xC0u) != PRPL_SLOT_SPILLED) {
                if (slab->live_ram_bytes >= cls_bytes) {
                    slab->live_ram_bytes -= cls_bytes;
                } else {
                    slab->live_ram_bytes = 0;
                }
            }
            prpl_owner_sub_bytes(slab->owner_pkg[i], (uint64_t)cls_bytes);
            uint16_t h = slab->slot_to_handle[i];
            slab->handle_active[h] = 0u;
            ++slab->generation[h];
            slab->handle_to_slot[h] = 0u;
            slab->slot_to_handle[i] = 0u;
            slab->ctrl[i] = PRPL_SLOT_EMPTY;
            slab->owner_hash7[i] = 0u;
            slab->ref_bit[i] = 0u;
            slab->size_class[i] = 0u;
            slab->owner_pkg[i] = 0u;
            slab->region_id[i] = 0u;
            slab->region_paused[i] = false;
        }
    }
}

void prpl_slab_destroy(prpl_slab_t *slab) {
    if (!slab) {
        return;
    }
    for (size_t i = 0; i < PRPL_SLAB_MAX_SLOTS; ++i) {
        if ((slab->ctrl[i] & 0xC0u) != PRPL_SLOT_EMPTY) {
            prpl_owner_sub_bytes(slab->owner_pkg[i], prpl_slab_class_bytes(slab->size_class[i]));
            slab->handle_active[slab->slot_to_handle[i]] = 0;
            prpl_volatile_zero(slab->data[i], PRPL_SLAB_SLOT_BYTES);
            slab->ctrl[i] = PRPL_SLOT_EMPTY;
        }
    }
    slab->live_ram_bytes = 0;
    if (slab->spill_fd >= 0) {
        while (ftruncate(slab->spill_fd, 0) < 0 && errno == EINTR) {
            /* Finish truncating after an interrupted system call. */
        }
        close(slab->spill_fd);
        slab->spill_fd = -1;
    }
    if (slab->spill_path[0] != '\0') {
        (void)unlink(slab->spill_path);
        slab->spill_path[0] = '\0';
    }
}
