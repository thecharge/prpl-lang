/* Exercise the exact freestanding allocator. Four live slots suffice to create two adjacent holes.
 */
#include <assert.h>
#include <stdint.h>
#ifndef PRPL_EMBEDDED_SLAB_BYTES
#define PRPL_EMBEDDED_SLAB_BYTES 128u
#endif
#include "../../crates/prpl-backend-c11/c_src/embedded_slab.c"

static void fill_and_reuse(void) {
    unsigned char *a = prpl_slot_alloc(16u);
    unsigned char *b = prpl_slot_alloc(16u);
    unsigned char *c = prpl_slot_alloc(16u);
    unsigned char *d = prpl_slot_alloc(16u);
    assert(a && b && c && d);
    assert(prpl_slab_used_bytes() == 96u);
    a[15] = 9u;
    d[0] = 11u;
    prpl_slot_release(b);
    assert(prpl_slot_alloc(32u) == NULL);
    assert(prpl_slab_used_bytes() == 96u);
    prpl_slot_release(c);
    // Reuse two adjacent holes without touching either live neighbour.
    unsigned char *merged = prpl_slot_alloc(40u);
    assert(merged == c);
    merged[39] = 4u;
    assert(a[15] == 9u && d[0] == 11u);
    assert(prpl_fixed_slab_alloc(25u) == NULL);
    assert(prpl_fixed_slab_alloc(24u) != NULL);
    assert(prpl_slab_used_bytes() == 128u);
    assert(prpl_slot_alloc(16u) == NULL);
    assert(prpl_fixed_slab_alloc(0u) == NULL);
    prpl_slot_release(merged);
    assert(prpl_slot_alloc(16u) == c);
    assert(prpl_slot_alloc(16u) == b);
    assert(a[15] == 9u && d[0] == 11u);
    prpl_slot_release(a);
    prpl_slot_release(c);
    prpl_slot_release(d);
    assert(prpl_slab_used_bytes() == 80u);
    prpl_slot_release(b);
    assert(prpl_slab_used_bytes() == 32u);
    prpl_fixed_slab_reset();
    assert(prpl_slab_used_bytes() == 0u);
}

static void scratch_rewind(void) {
    size_t before = prpl_slab_offset;
    assert(prpl_fixed_slab_alloc(0u) != NULL);
    assert(prpl_slab_used_bytes() == 16u);
    unsigned char *queued = prpl_slot_alloc(16u);
    assert(queued);
    queued[0] = 42u;
    prpl_slab_offset = before;
    unsigned char *scratch = prpl_fixed_slab_alloc(96u);
    assert(scratch);
    scratch[95] = 77u;
    assert(queued[0] == 42u);
    assert(prpl_fixed_slab_alloc(1u) == NULL);
    assert(prpl_slot_alloc(8u) == NULL);
    prpl_slot_release(queued);
    assert(prpl_fixed_slab_alloc(16u) != NULL);
    prpl_fixed_slab_reset();
}

int main(void) {
    uint64_t header = UINT64_C(0x1020304050607080);
    uint64_t copied = 0;
    assert(prpl_emb_memcpy(&copied, &header, sizeof(header)) == &copied);
    assert(copied == header);
    assert(!prpl_slot_alloc(0u) && !prpl_slot_alloc(7u));
    assert(!prpl_slot_alloc(SIZE_MAX) && !prpl_fixed_slab_alloc(SIZE_MAX));
    fill_and_reuse();
    scratch_rewind();
    assert(prpl_slot_alloc(120u) != NULL);
    assert(prpl_slab_used_bytes() == 128u);
    prpl_fixed_slab_reset();
    assert(prpl_fixed_slab_alloc(120u) != NULL);
    return 0;
}
