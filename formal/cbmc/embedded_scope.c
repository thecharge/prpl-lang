/* CBMC harness: prove zero SRAM leak on prpl_scope_end and zero NULL deref under OOM without
 * setjmp. */
#include <assert.h>
#include <stddef.h>
#include <stdint.h>

#ifndef PRPL_EMBEDDED_SLAB_BYTES
#define PRPL_EMBEDDED_SLAB_BYTES 256u
#endif
#include "../../crates/prpl-backend-c11/c_src/embedded_slab.c"

typedef struct {
    size_t saved_offset;
    int oom_seen;
} prpl_cbmc_scope_t;

static prpl_cbmc_scope_t prpl_scope_begin(void) {
    prpl_cbmc_scope_t s;
    s.saved_offset = prpl_slab_offset;
    s.oom_seen = 0;
    return s;
}

static void prpl_scope_end(prpl_cbmc_scope_t s) { prpl_slab_offset = s.saved_offset; }

static unsigned char *prpl_scope_alloc(prpl_cbmc_scope_t *scope, size_t bytes) {
    unsigned char *ptr = prpl_fixed_slab_alloc(bytes);
    if (ptr == NULL) {
        scope->oom_seen = 1;
    }
    return ptr;
}

static void verify_nested_scope_zero_leak(void) {
    prpl_fixed_slab_reset();
    size_t base_used = prpl_slab_used_bytes();
    assert(base_used == 0u);

    prpl_cbmc_scope_t outer = prpl_scope_begin();
    unsigned char *a = prpl_scope_alloc(&outer, 32u);
    assert(a != NULL);
    a[0] = 0x5Au;
    a[31] = 0xA5u;
    size_t outer_used = prpl_slab_used_bytes();
    assert(outer_used >= 32u);

    prpl_cbmc_scope_t inner = prpl_scope_begin();
    unsigned char *b = prpl_scope_alloc(&inner, 64u);
    assert(b != NULL);
    b[0] = 0x11u;
    b[63] = 0x22u;
    assert(prpl_slab_used_bytes() > outer_used);

    prpl_scope_end(inner);
    assert(prpl_slab_used_bytes() == outer_used);
    assert(a[0] == 0x5Au && a[31] == 0xA5u);

    prpl_scope_end(outer);
    assert(prpl_slab_used_bytes() == base_used);
}

static void verify_oom_no_null_deref_without_setjmp(void) {
    prpl_fixed_slab_reset();
    prpl_cbmc_scope_t scope = prpl_scope_begin();

    unsigned char *first = prpl_scope_alloc(&scope, 192u);
    assert(first != NULL);
    first[0] = 1u;
    first[191] = 2u;

    /* Exceed remaining slab without setjmp: must return NULL and record oom_seen. */
    unsigned char *overflow = prpl_scope_alloc(&scope, 128u);
    assert(overflow == NULL);
    assert(scope.oom_seen == 1);

    /* Guarded write: never dereference NULL. */
    if (overflow != NULL) {
        overflow[0] = 0xFFu;
    }

    /* Existing live allocation remains intact and scope rewind reclaims all SRAM. */
    assert(first[0] == 1u && first[191] == 2u);
    prpl_scope_end(scope);
    assert(prpl_slab_used_bytes() == 0u);
}

int main(void) {
    verify_nested_scope_zero_leak();
    verify_oom_no_null_deref_without_setjmp();
    return 0;
}
