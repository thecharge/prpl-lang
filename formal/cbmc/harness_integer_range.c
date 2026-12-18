#include <stdbool.h>
#include <stdint.h>

#include "range_i64.c"

int64_t nondet_i64(void);
bool nondet_bool(void);

int main(void) {
    int64_t value = nondet_i64();
    int64_t lo = nondet_i64();
    int64_t hi = nondet_i64();
    bool has_lo = nondet_bool();
    bool has_hi = nondet_bool();
    bool accepted = prpl_i64_in_range(value, has_lo, lo, has_hi, hi);
    bool outside = (has_lo && value < lo) || (has_hi && value > hi);
    __CPROVER_assert(accepted == !outside, "signed range membership");
    return 0;
}
