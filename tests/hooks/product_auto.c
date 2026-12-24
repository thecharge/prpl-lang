/* Compiled separately with host vectorization enabled. */
#include <stdint.h>
int64_t auto_product(const int8_t *x, const int8_t *y, int64_t n) {
    int64_t result = 0;
    for (int64_t i = 0; i < n; ++i)
        result += x[i] * y[i];
    return result;
}
