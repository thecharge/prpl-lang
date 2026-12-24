/* Feed binary64 bit patterns to the shared display and JSON formatter on a sanitized host. */
#include <assert.h>
#include <math.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

#define PRPL_WASM_FREESTANDING 1
#include "../../crates/prpl-backend-c11/c_src/wasm_digits.c"

int main(void) {
    double value;
    while (fread(&value, sizeof(value), 1, stdin)) {
        assert(isfinite(value));
        char digits[330];
        pv_render_digits(value, false, digits);
        puts(digits);
        pv_render_digits(value, true, digits);
        puts(digits);
    }
    return ferror(stdin) ? 1 : 0;
}
