/* Section 20 Track 1 (Task 20.4): Real std_regex_engine.c + regex_match.c Parity & 128 MB Bench. */
#define _POSIX_C_SOURCE 200809L
#include <assert.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <time.h>

#define PRPL_CODE_F008 "F008"
#define PRPL_MSG_ALLOCATION_SIZE_OVERFLOW "allocation size overflow"
#define PRPL_MSG_LIST_CAPACITY_OVERFLOW "list capacity overflow"
#define PRPL_RX_MAX_STATES 512
#define PRPL_RX_MAX_DEPTH 64
static void prpl_fault(const char *code, const char *msg, int line) {
    (void)code;
    (void)msg;
    (void)line;
}
#include "../../crates/prpl-backend-c11/c_src/arena_prelude.c"
static void pv_mem_account(int64_t bytes) { (void)bytes; }
static void pv_mem_release(int64_t bytes) { (void)bytes; }

static size_t pv_utf8_step(const uint8_t *buf, size_t len, size_t pos) {
    uint8_t b = buf[pos];
    if (b < 0x80u)
        return 1u;
    if ((b & 0xE0u) == 0xC0u && pos + 1u < len)
        return 2u;
    if ((b & 0xF0u) == 0xE0u && pos + 2u < len)
        return 3u;
    if ((b & 0xF8u) == 0xF0u && pos + 3u < len)
        return 4u;
    return 1u;
}

/* clang-format off */
#include "regex_alphabet.inc"
#include "../../crates/prpl-backend-c11/c_src/std_regex_engine.c"
#include "../../crates/prpl-backend-c11/c_src/regex_match.c"
/* clang-format on */

static double now_ms(void) {
    struct timespec ts;
    clock_gettime(CLOCK_MONOTONIC, &ts);
    return (double)ts.tv_sec * 1000.0 + (double)ts.tv_nsec / 1e6;
}

static void check_parity_case(const char *pat, bool icase, const char *hay, bool expect_bp) {
    prpl_rx_prog_t *prog = prpl_rx_new(pat);
    assert(prog != NULL);
    assert(prpl_rx_compile(prog, pat, icase, false));
    assert(prog->bp_ok == expect_bp);
    prpl_rx_vm_t vm = {0};
    const uint8_t *buf = (const uint8_t *)hay;
    size_t len = strlen(hay);
    bool fast = prpl_rx_match_line(prog, &vm, buf, len);
    bool ref = prpl_rx_scan(prog, &vm, buf, len, 0u, false, false, NULL, NULL, NULL);
    assert(fast == ref);
    free(prog);
}

static void run_parity_suite(void) {
    check_parity_case("ERROR|FATAL|PANIC", false, "all ok FATAL happened", true);
    check_parity_case("ERROR|FATAL|PANIC", false, "all ok info only", true);
    check_parity_case("[A-Z]{4}_[0-9]{3}", false, "prefix WARN_404 suffix", true);
    check_parity_case("[A-Z]{4}_[0-9]{3}", false, "prefix warn_404 suffix", true);
    check_parity_case("(alpha|beta|gamma)[0-9]+", false, "xxbeta99yy", true);
    check_parity_case("[a-z]+[0-9]+", false, "zzz001", true);
    check_parity_case("ERROR|FATAL|PANIC", false,
                      "\xc3\xa9\xf0\x9f\xa4\x96"
                      "FATAL!",
                      true);
    check_parity_case("a*", false, "bbb", true);
    check_parity_case("[a-f][0-9]", true, "xxB7yy", true);
    /* Ineligible cases must cleanly fall back (bp_ok == false) and still match parity. */
    check_parity_case("^ERROR$", false, "ERROR", false);
    check_parity_case("[^a-z]+", false, "abc123", false);
    check_parity_case("kelvin|sigma", true, "KELVIN", false);
}

static void run_bench_128mb(void) {
    const size_t size = 128u * 1024u * 1024u;
    uint8_t *hay = (uint8_t *)malloc(size);
    assert(hay != NULL);
    const char *fill = "info: request ok latency=12ms user=alice path=/healthz status=200\n";
    size_t flen = strlen(fill);
    for (size_t off = 0; off < size; off += flen) {
        size_t chunk = (size - off < flen) ? (size - off) : flen;
        memcpy(hay + off, fill, chunk);
    }
    const char *tail = "FATAL_ERR_9999";
    memcpy(hay + size - 64u, tail, strlen(tail));

    prpl_rx_vm_t vm = {0};

    /* 1. Required-literal SIMD fast path (< 100 ms on 128 MB). */
    prpl_rx_prog_t *p_lit = prpl_rx_new("FATAL_ERR_[0-9]+");
    assert(p_lit && prpl_rx_compile(p_lit, "FATAL_ERR_[0-9]+", false, false));
    assert(p_lit->lit_len >= 10u);
    double t0 = now_ms();
    bool m_lit = prpl_rx_match_line(p_lit, &vm, hay, size);
    double lit_ms = now_ms() - t0;
    assert(m_lit);

    /* 2. Bit-parallel fallback without required literal (< 300 ms on 128 MB). */
    prpl_rx_prog_t *p_bp = prpl_rx_new("ERROR|FATAL|PANIC");
    assert(p_bp && prpl_rx_compile(p_bp, "ERROR|FATAL|PANIC", false, false));
    assert(p_bp->lit_len == 0u && p_bp->bp_ok);
    double t1 = now_ms();
    bool m_bp = prpl_rx_match_line(p_bp, &vm, hay, size);
    double bp_ms = now_ms() - t1;
    assert(m_bp);

    printf("REGEX_BENCH_MS simd=%.2f bitpar=%.2f\n", lit_ms, bp_ms);
    free(p_lit);
    free(p_bp);
    free(hay);
}

int main(int argc, char **argv) {
    run_parity_suite();
    if (argc > 1 && strcmp(argv[1], "--bench") == 0) {
        run_bench_128mb();
    } else {
        printf("REGEX_PARITY_OK\n");
    }
    return 0;
}
