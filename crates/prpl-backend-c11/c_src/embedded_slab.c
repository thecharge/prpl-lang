#include <stddef.h>
#include <stdint.h>

static _Alignas(8) uint8_t prpl_fixed_slab[PRPL_EMBEDDED_SLAB_BYTES];
static size_t prpl_slab_offset = 0u;
// Scratch grows upward. Owned payloads grow down and survive loop scratch rewinds.
#define PRPL_SLAB_END ((size_t)PRPL_EMBEDDED_SLAB_BYTES & ~(size_t)7u)
static size_t prpl_slab_tail = PRPL_SLAB_END;

static void *prpl_emb_memcpy(void *dst, const void *src, size_t n) {
    uint8_t *d = (uint8_t *)dst;
    const uint8_t *s = (const uint8_t *)src;
    for (size_t i = 0; i < n; ++i)
        d[i] = s[i];
    return dst;
}

size_t prpl_slab_used_bytes(void) { return prpl_slab_offset + (PRPL_SLAB_END - prpl_slab_tail); }

void *prpl_fixed_slab_alloc(size_t n) {
    size_t req = (n == 0u) ? 1u : n;
    if (req > PRPL_SLAB_END - 8u)
        return NULL;
    size_t aligned = (req + 7u) & ~((size_t)7u);
    if (aligned + 8u > prpl_slab_tail - prpl_slab_offset)
        return NULL;
    uint64_t hdr = (uint64_t)aligned;
    prpl_emb_memcpy(prpl_fixed_slab + prpl_slab_offset, &hdr, sizeof(hdr));
    void *p = (void *)(prpl_fixed_slab + prpl_slab_offset + 8u);
    prpl_slab_offset += aligned + 8u;
    return p;
}
// An eight-byte header holds the span including the header. Bit zero denotes a free span.
static size_t prpl_slot_header(size_t at) {
    size_t bits;
    prpl_emb_memcpy(&bits, prpl_fixed_slab + at, sizeof(bits));
    return bits;
}

static void prpl_slot_mark(size_t at, size_t bits) {
    prpl_emb_memcpy(prpl_fixed_slab + at, &bits, sizeof(bits));
}

static size_t prpl_slot_free_end(size_t start) {
    size_t at = start;
    while (at < PRPL_SLAB_END) {
        size_t bits = prpl_slot_header(at);
        if (!(bits & 1u))
            break;
        at += bits - 1u;
    }
    return at;
}

// Owner capacities are multiples of 16. Reuse holes without moving live records.
static void *prpl_slot_alloc(size_t bytes) {
    if (!bytes || bytes > PRPL_SLAB_END - 8u || (bytes & 7u))
        return NULL;
    size_t span = bytes + 8u;
    size_t at = prpl_slab_tail;
    while (at < PRPL_SLAB_END) {
        size_t bits = prpl_slot_header(at);
        if (!(bits & 1u)) {
            at += bits;
            continue;
        }
        size_t end = prpl_slot_free_end(at);
        if (end - at >= span) {
            if (end - at > span)
                prpl_slot_mark(at + span, (end - at - span) | 1u);
            prpl_slot_mark(at, span);
            return prpl_fixed_slab + at + 8u;
        }
        at = end;
    }
    if (span > prpl_slab_tail - prpl_slab_offset)
        return NULL;
    prpl_slab_tail -= span;
    prpl_slot_mark(prpl_slab_tail, span);
    return prpl_fixed_slab + prpl_slab_tail + 8u;
}

static void prpl_slot_release(void *bytes) {
    size_t at = (size_t)((uint8_t *)bytes - prpl_fixed_slab) - 8u;
    prpl_slot_mark(at, prpl_slot_header(at) | 1u);
    if (at == prpl_slab_tail)
        prpl_slab_tail = prpl_slot_free_end(at);
}

void prpl_fixed_slab_reset(void) {
#ifdef PRPL_SPILL_FORBID
    volatile uint8_t *vp = (volatile uint8_t *)prpl_fixed_slab;
    for (size_t i = 0u; i < prpl_slab_offset; ++i)
        vp[i] = 0u;
    for (size_t i = prpl_slab_tail; i < PRPL_SLAB_END; ++i)
        vp[i] = 0u;
#endif
    prpl_slab_offset = 0u;
    prpl_slab_tail = PRPL_SLAB_END;
}
