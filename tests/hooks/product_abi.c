/* Call the same rank-one product adapter as a compiled array expression. */
#define main fixture_main
#include "main.c"
#undef main
#include <assert.h>
#ifdef NDEBUG
#error "Run ABI checks with assertions"
#endif
_Static_assert(sizeof(int64_t) == 8 && sizeof(int8_t) == 1 && _Alignof(int8_t) == 1,
               "Unexpected signed product ABI");

static pv_num_t vector(int64_t skip) {
    pv_num_t a = {.rank = 1,
                  .shape = {129},
                  .kind = PV_INT,
                  .packing = PRPL_PACK_I8,
                  .step = {1},
                  .offset = skip};
    a.data = pv_num_storage(&a, 129 + skip, 1);
    memset(a.data.as.list->packed, 0x80, (size_t)(129 + skip));
    assert(pv_num_bounds(&a));
    return a;
}

static void rejected(pv_num_pair *p) {
    assert(!pv_packed_vector_dot(p));
    assert(p->out.data.as.list->integers->values[0] == -5);
}

int main(void) {
    pv_num_pair p = {.a = vector(1), .b = vector(3)};
    assert(!pv_product_plan(&p, true, 1));
    pv_num_put(p.out.data.as.list, 0, pv_int(-5));
    const pv_num_t original = p.b;
    p.b.shape[0]--;
    rejected(&p);
    p.b = original;
    p.b.rank = 2;
    rejected(&p);
    p.b = original;
    for (int step = -1; step <= 2; ++step) {
        if (step == 1)
            continue;
        p.b.step[0] = step;
        rejected(&p);
    }
    p.b = original;
    p.b.offset = -1;
    rejected(&p);
    p.b.offset = 4;
    rejected(&p);
    p.b.offset = INT64_MAX;
    rejected(&p);
    p.b = original;
    p.b.data.as.list->packing = 0;
    rejected(&p);
    p.b.data.as.list->packing = PRPL_PACK_I8;
    p.a.shape[0] = p.b.shape[0] = INT64_MAX / 16384 + 1;
    rejected(&p);
    p.a.shape[0] = p.b.shape[0] = 129;
    assert(pv_packed_vector_dot(&p));
    assert(p.out.data.as.list->integers->values[0] == 129 * 16384);
    puts("10 rejected layouts and a repaired product");
    return 0;
}
