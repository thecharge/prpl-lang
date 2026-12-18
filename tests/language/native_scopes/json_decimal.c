// Exercise the generated numeric path, including exact fallback and negative zero.
#define main prpl_program_main
#include "scopes.c"
#undef main
#include <assert.h>

static void check_number(const char *text) {
    const char *end = text;
    bool fractional = false;
    assert(pv_json_number(&end, &fractional));
    double actual = pv_json_decimal(text, end);
    double expected = strtod(text, NULL);
    assert(memcmp(&actual, &expected, sizeof(actual)) == 0);
    unsigned char window[96];
    size_t size = (size_t)(end - text);
    assert(size < sizeof(window));
    memcpy(window, text, size);
    window[size] = ',';
    prpl_json_stream s = {.data = window, .end = size, .token_cap = size};
    assert(!http_window_decimal(&s, &actual) && !s.at);
    s.end++;
    bool fast = http_window_decimal(&s, &actual);
    assert(s.at == (fast ? size : 0));
    if (fast)
        assert(memcmp(&actual, &expected, sizeof(actual)) == 0);
    if (!strcmp(text, "-0.0") || !strcmp(text, "0.1,2"))
        assert(fast);
}

static void verify_packed_prefix(void) {
    prpl_numbers numbers = {0};
    prpl_json_stream stream = {0};
    for (int i = 0; i < 2048; ++i)
        assert(http_number_append(&stream, &numbers, i * 0.125));
    assert(!numbers.wide);
    assert(http_number_append(&stream, &numbers, 0.1));
    assert(numbers.wide && http_number_at(&numbers, 2048) == 0.1);
    for (int i = 0; i < 2048; ++i)
        assert(http_number_at(&numbers, i) == i * 0.125);
    prpl_owner_reset(numbers.buffer);
}

int main(void) {
    pv_init_global_budget();
    verify_packed_prefix();
    const char *invalid[] = {"01.2,", ".1,", "-.1,", "1.,", "1.5x", "1.0e,"};
    for (size_t i = 0; i < sizeof(invalid) / sizeof(*invalid); ++i) {
        prpl_json_stream s = {
            .data = (unsigned char *)invalid[i], .end = strlen(invalid[i]), .token_cap = 16};
        double value;
        assert(!http_window_decimal(&s, &value) && !s.at);
    }
    const char *edges[] = {"-0",
                           "-0.0",
                           "0.0000000000000000000001",
                           "0.00000000000000000000001",
                           "9007199254740991.0",
                           "9007199254740992",
                           "9007199254740993",
                           "5e-324",
                           "-1E+24",
                           "1.7976931348623157e308",
                           "1e309",
                           "0.1,2"};
    for (size_t i = 0; i < sizeof(edges) / sizeof(*edges); ++i)
        check_number(edges[i]);
    uint64_t sample = 1;
    for (int i = 0; i < 100000; ++i) {
        char text[64];
        sample = sample * UINT64_C(6364136223846793005) + 1;
        snprintf(text, sizeof(text), "%s0.%0*" PRIu64, i % 2 ? "-" : "", i % 23 + 1,
                 sample >> (i % 60));
        check_number(text);
        snprintf(text, sizeof(text), "-0.%019" PRIu64 "e-%d", sample >> 1, i % 4);
        check_number(text);
    }
    puts("JSON decimal conversion agrees bit-for-bit with strtod");
}
