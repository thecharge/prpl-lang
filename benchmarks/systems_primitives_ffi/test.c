#include "view.h"
#include <assert.h>
#include <limits.h>
#include <stdio.h>
int main(void) {
    int8_t a[] = {-128, 127, 1, -1}, b[] = {127, -128, 1, -1};
    int32_t out = 0;
    p_view av = {2, P_I8, P_READONLY, 0, 4, 0, 4, 1, a},
           bv = {2, P_I8, P_READONLY, 0, 4, 0, 4, 1, b};
    assert(p_dot_i8(&av, &bv, &out) == 0 && out == -32510);
    av.offset = 3;
    av.stride = -1;
    bv.offset = 3;
    bv.stride = -1;
    assert(p_dot_i8(&av, &bv, &out) == 0 && out == -32510);
    av.count = UINT64_MAX;
    assert(p_dot_i8(&av, &bv, &out) != 0);
    int32_t xs[] = {0, 7, -4, 9};
    p_view v = {2, P_I32, 0, 0, sizeof xs, 0, 4, 4, xs};
    uint64_t n = 0;
    assert(p_filter_positive(&v, &v, &n) == 0 && n == 2 && xs[0] == 7 && xs[1] == 9);
    assert(p_admit_body(UINT64_MAX - 1, 1, UINT64_MAX, UINT64_MAX, &n) == 0 && n == UINT64_MAX);
    assert(p_admit_body(UINT64_MAX - 1, 2, UINT64_MAX, UINT64_MAX, &n) != 0);
    puts("C reference: signed-dot, reverse view, in-place filter, overflow and quota PASS");
}
