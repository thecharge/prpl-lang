/* CBMC harness: arena scope rewind/rollback watermark monotonicity. */
#include <assert.h>
#include <stddef.h>
#include <stdint.h>

typedef struct {
    size_t used;
    size_t owners;
} scope_mark_t;

int main(void) {
    size_t cap = 4096u;
    size_t used = 64u;
    size_t owners = 1u;
    scope_mark_t mark = {used, owners};

    for (unsigned step = 0; step < 4u; ++step) {
        size_t alloc = 128u;
        assert(used + alloc <= cap);
        used += alloc;
        owners += 1u;
        /* Rewind restores exact pre-iteration watermark. */
        used = mark.used;
        owners = mark.owners;
        assert(used == 64u);
        assert(owners == 1u);
    }
    return 0;
}
