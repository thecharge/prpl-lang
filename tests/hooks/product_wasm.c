/* Run the emitted program with the compiler's zero-import browser preamble. */
#include "freestanding_numbers.c"

#include "freestanding_format.c"

#include "wasm_runtime.c"

#include "freestanding_entry.h"

#include "main.c"
#undef main
#undef _c_argc
#undef _c_argv
#include "wasm_exports.c"

int64_t dot(const int8_t *a, const int8_t *b, int64_t n) { return pv_signed_product(a, b, n); }
