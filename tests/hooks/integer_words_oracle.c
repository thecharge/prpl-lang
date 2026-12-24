/* Feed unsigned chunks to the C11 implementation, independent of the PRPL parser. */
#include <inttypes.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <string.h>

enum prpl_bit_op { PRPL_AND, PRPL_OR, PRPL_XOR, PRPL_SHL, PRPL_SHR, PRPL_USHR };
#include "../../crates/prpl-backend-c11/c_src/integer_words.c"

static bool read_value(prpl_word *v) {
    for (unsigned i = 0; i < v->count; ++i) {
        if (scanf("%" SCNx32, &v->limb[i]) != 1)
            return false;
    }
    return true;
}

static void field(bool valid, const prpl_word *v) {
    if (!valid) {
        printf(" !");
        return;
    }
    char text[80];
    size_t written = word_decimal(*v, text);
    if (written != strlen(text))
        printf(" bad-length");
    printf(" %s", text);
}

static void check(prpl_word a, prpl_word b) {
    prpl_word value = word_resize(a, 64, false);
    printf("%d %" PRIu64, word_compare(a, b), word_low(value));
    field(true, &a);
    value = word_complement(a);
    field(true, &value);
    const enum prpl_bit_op masks[] = {PRPL_AND, PRPL_OR, PRPL_XOR};
    for (unsigned i = 0; i < 3; ++i) {
        value = word_mask(a, b, masks[i]);
        field(true, &value);
    }
    field(word_shift(a, b, PRPL_SHL, &value), &value);
    field(word_shift(a, b, PRPL_SHR, &value), &value);
    field(word_shift(a, b, PRPL_USHR, &value), &value);
    field(word_add(a, b, false, &value), &value);
    field(word_add(a, b, true, &value), &value);
    field(word_multiply(a, b, &value), &value);
    field(word_divide(a, b, false, &value), &value);
    field(word_divide(a, b, true, &value), &value);
    field(word_power(a, b, &value), &value);
    putchar('\n');
}

int main(void) {
    unsigned width, sign;
    while (scanf("%u %u", &width, &sign) == 2) {
        if ((width != 64 && width != 128 && width != 256) || sign > 1)
            return 2;
        prpl_word a = word_zero(width, sign == 1), b = a;
        if (!read_value(&a) || !read_value(&b))
            return 2;
        check(a, b);
    }
    return feof(stdin) ? 0 : 1;
}
