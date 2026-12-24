/* Compile only against the reviewed copy of speculate.c in a private directory. */
#include "checked_add.h"
#include <string.h>

static int same_results(int64_t n, int64_t first, const int64_t *reference, const int64_t *scratch,
                        const int64_t *visible) {
    for (int64_t i = 0; i < n; ++i) {
        if (i < first && scratch[i] != reference[i])
            return 0;
        if (visible[i] != (first < 0 ? reference[i] : -1))
            return 0;
    }
    return 1;
}

static int compare(int64_t n, int64_t first, int64_t second, int sign) {
    if (n <= 0 || n > 4000000)
        return 0;
    size_t bytes = (size_t)n * sizeof(int64_t);
    int64_t *a = malloc(bytes), *b = malloc(bytes), *visible = malloc(bytes);
    int64_t *reference = malloc(bytes), *scratch = malloc(bytes);
    int ok = 0;
    if (!a || !b || !visible || !reference || !scratch)
        goto done;
    for (int64_t i = 0; i < n; ++i) {
        a[i] = i * 7;
        b[i] = i ^ 91;
        visible[i] = -1;
        if (i == first || i == second) {
            a[i] = sign > 0 ? INT64_MAX : INT64_MIN;
            b[i] = sign;
        }
    }
    int64_t expected = scalar(a, b, reference, 0, n);
    int64_t actual = spec(a, b, scratch, n);
    ok = expected == first && actual == expected;
    if (actual < 0)
        memcpy(visible, scratch, bytes);
    ok = ok && same_results(n, first, reference, scratch, visible);
done:
    free(scratch);
    free(reference);
    free(visible);
    free(b);
    free(a);
    return ok;
}

int main(void) {
    const int64_t sizes[] = {1, 3, 4, BLK - 1, BLK, BLK + 1, 2 * BLK + 3, 4000000};
    unsigned checked = 0;
    for (size_t i = 0; i < sizeof(sizes) / sizeof(*sizes); ++i) {
        int64_t n = sizes[i];
        if (!compare(n, -1, -1, 1))
            return 1;
        ++checked;
        const int64_t points[] = {0, 1, n / 2, BLK - 1, BLK, BLK + 1, n - 1};
        for (size_t j = 0; j < sizeof(points) / sizeof(*points); ++j) {
            int64_t p = points[j];
            if (p >= n)
                continue;
            for (int sign = -1; sign <= 1; sign += 2) {
                if (!compare(n, p, -1, sign))
                    return 1;
                ++checked;
                if (p + 1 < n) {
                    if (!compare(n, p, p + 1, sign))
                        return 1;
                    ++checked;
                }
            }
        }
    }
    printf("%u checked replay cases\n", checked);
    return 0;
}
