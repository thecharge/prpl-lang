#if defined(PRPL_NATIVE_UNIT)
extern void (*g_prpl_fault_hook)(const char *code, const char *msg, int line);
#elif defined(PRPL_NATIVE_ROOT)
void (*g_prpl_fault_hook)(const char *code, const char *msg, int line) = NULL;
#else
static void (*g_prpl_fault_hook)(const char *code, const char *msg, int line) = NULL;
#endif

static void prpl_uncaught(const char *code, const char *msg, int line) {
#ifdef PRPL_TEST_WITNESS
    const char *path = getenv(PRPL_ENV_TEST_FAULT);
    FILE *fault = path ? fopen(path, "wb") : NULL;
    if (fault) {
        int n = fprintf(fault, "%s\n%d\n%s", code, line, msg);
        if (fclose(fault) == 0 && n > 0)
            exit(2);
    }
#endif
#if !defined(PRPL_EMBEDDED_NO_STD)
    /* Keep preceding output and deferred cleanup ahead of the fault on a merged stream. */
    fflush(stdout);
#endif
    fprintf(stderr, PRPL_MSG_FAULT_LINE, code, msg, line);
    exit(2);
}

static void prpl_fault(const char *code, const char *msg, int line) {
    if (g_prpl_fault_hook) {
        g_prpl_fault_hook(code, msg, line);
        return;
    }
    prpl_uncaught(code, msg ? msg : "", line);
}

#ifndef PRPL_CALL_TLS
#if defined(__STDC_NO_THREADS__) || defined(PRPL_EMBEDDED_NO_STD) || defined(__wasm__)
#define PRPL_CALL_TLS
#else
#define PRPL_CALL_TLS _Thread_local
#endif
#endif

#if defined(PRPL_NATIVE_UNIT)
extern PRPL_CALL_TLS size_t g_prpl_call_depth;
#elif defined(PRPL_NATIVE_ROOT)
PRPL_CALL_TLS size_t g_prpl_call_depth = 0;
#else
static PRPL_CALL_TLS size_t g_prpl_call_depth = 0;
#endif

#ifndef PRPL_CALL_LIMIT
#if defined(__wasm__) || defined(PRPL_EMBEDDED_NO_STD)
#define PRPL_CALL_LIMIT 64u
#else
#define PRPL_CALL_LIMIT 512u
#endif
#endif

static inline size_t prpl_call_enter(int line) {
    size_t prev = g_prpl_call_depth;
    if (prev >= PRPL_CALL_LIMIT) {
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_CALL_DEPTH_EXCEEDED, line);
        return prev;
    }
    g_prpl_call_depth = prev + 1u;
    return prev;
}

static int64_t prpl_neg_i64(int64_t a, int line) {
    if (a == INT64_MIN) {
        prpl_fault(PRPL_CODE_F002, PRPL_MSG_WHOLE_NUMBER_OVERFLOW, line);
        return 0;
    }
    return -a;
}

static inline int64_t prpl_abs_i64(int64_t a, int line) {
    if (a == INT64_MIN) {
        prpl_fault(PRPL_CODE_F002, PRPL_MSG_WHOLE_NUMBER_OVERFLOW, line);
        return 0;
    }
    return a < 0 ? -a : a;
}

static inline int64_t prpl_add_i64(int64_t a, int64_t b, int line) {
#if (defined(__GNUC__) || defined(__clang__)) && !defined(CBMC)
    int64_t out;
    if (__builtin_expect(__builtin_add_overflow(a, b, &out), 0)) {
        prpl_fault(PRPL_CODE_F002, PRPL_MSG_WHOLE_NUMBER_OVERFLOW, line);
        return 0;
    }
    return out;
#else
    if ((b > 0 && a > INT64_MAX - b) || (b < 0 && a < INT64_MIN - b)) {
        prpl_fault(PRPL_CODE_F002, PRPL_MSG_WHOLE_NUMBER_OVERFLOW, line);
        return 0;
    }
    return a + b;
#endif
}

static inline int64_t prpl_sub_i64(int64_t a, int64_t b, int line) {
#if (defined(__GNUC__) || defined(__clang__)) && !defined(CBMC)
    int64_t out;
    if (__builtin_expect(__builtin_sub_overflow(a, b, &out), 0)) {
        prpl_fault(PRPL_CODE_F002, PRPL_MSG_WHOLE_NUMBER_OVERFLOW, line);
        return 0;
    }
    return out;
#else
    if ((b < 0 && a > INT64_MAX + b) || (b > 0 && a < INT64_MIN + b)) {
        prpl_fault(PRPL_CODE_F002, PRPL_MSG_WHOLE_NUMBER_OVERFLOW, line);
        return 0;
    }
    return a - b;
#endif
}

static inline int64_t prpl_mul_i64(int64_t a, int64_t b, int line) {
#if (defined(__GNUC__) || defined(__clang__)) && !defined(CBMC)
    int64_t out;
    if (__builtin_expect(__builtin_mul_overflow(a, b, &out), 0)) {
        prpl_fault(PRPL_CODE_F002, PRPL_MSG_WHOLE_NUMBER_OVERFLOW, line);
        return 0;
    }
    return out;
#else
    if ((a > 0 && b > 0 && a > INT64_MAX / b) || (a > 0 && b < 0 && b < INT64_MIN / a) ||
        (a < 0 && b > 0 && a < INT64_MIN / b) || (a < 0 && b < 0 && a < INT64_MAX / b)) {
        prpl_fault(PRPL_CODE_F002, PRPL_MSG_WHOLE_NUMBER_OVERFLOW, line);
        return 0;
    }
    return a * b;
#endif
}

static inline int64_t prpl_div_i64(int64_t a, int64_t b, int line) {
    if (b == 0) {
        prpl_fault(PRPL_CODE_F004, PRPL_MSG_DIVISION_BY_ZERO, line);
        return 0;
    }
    if (a == INT64_MIN && b == -1) {
        prpl_fault(PRPL_CODE_F002, PRPL_MSG_WHOLE_NUMBER_OVERFLOW, line);
        return 0;
    }
    return a / b;
}

static inline int64_t prpl_rem_i64(int64_t a, int64_t b, int line) {
    if (b == 0) {
        prpl_fault(PRPL_CODE_F004, PRPL_MSG_DIVISION_BY_ZERO, line);
        return 0;
    }
    if (a == INT64_MIN && b == -1)
        return 0;
    return a % b;
}

// Convert a bit pattern without implementation-defined unsigned-to-signed casts.
static int64_t prpl_pattern(uint64_t bits) {
    return bits <= (uint64_t)INT64_MAX ? (int64_t)bits : -1 - (int64_t)~bits;
}

enum prpl_bit_op { PRPL_AND, PRPL_OR, PRPL_XOR, PRPL_SHL, PRPL_SHR, PRPL_USHR };

static const char *prpl_shift_message(int limit) {
    switch (limit) {
    case 7:
        return PRPL_MSG_SHIFT_COUNT_8;
    case 15:
        return PRPL_MSG_SHIFT_COUNT_16;
    case 31:
        return PRPL_MSG_SHIFT_COUNT_32;
    case 127:
        return PRPL_MSG_SHIFT_COUNT_128;
    case 255:
        return PRPL_MSG_SHIFT_COUNT_256;
    case 511:
        return PRPL_MSG_SHIFT_COUNT_512;
    default:
        return PRPL_MSG_SHIFT_COUNT;
    }
}

static int64_t prpl_bit_i64(int64_t a, int64_t b, enum prpl_bit_op op, int limit, int line) {
    uint64_t bits = (uint64_t)a;
    if (op == PRPL_AND)
        return prpl_pattern(bits & (uint64_t)b);
    if (op == PRPL_OR)
        return prpl_pattern(bits | (uint64_t)b);
    if (op == PRPL_XOR)
        return prpl_pattern(bits ^ (uint64_t)b);
    if (b < 0 || b > limit || b >= 64) {
        prpl_fault(PRPL_CODE_F002, prpl_shift_message(limit), line);
        return 0;
    }
    if (op == PRPL_SHL)
        return prpl_pattern(bits << b);
    if (op == PRPL_SHR && a < 0)
        return prpl_pattern(~(~bits >> b));
    return prpl_pattern(bits >> b);
}

static int64_t prpl_pow_i64(int64_t base, int64_t exp, int line) {
    if (exp < 0) {
        prpl_fault(PRPL_CODE_F002, PRPL_MSG_NEGATIVE_INTEGER_EXPONENT, line);
        return 0;
    }
    int64_t acc = 1;
    while (exp > 0) {
        if ((exp & 1) != 0)
            acc = prpl_mul_i64(acc, base, line);
        exp >>= 1;
        if (exp > 0)
            base = prpl_mul_i64(base, base, line);
    }
    return acc;
}

static int64_t prpl_check_idx(int64_t idx, int64_t len, int line) {
    if (idx < 0 || idx >= len) {
        prpl_fault(PRPL_CODE_F003, PRPL_MSG_INDEX_OUT_OF_BOUNDS, line);
    }
    return idx;
}

/* Byte width of the next scalar in a NUL-terminated PRPL text value. */
static size_t prpl_utf8_width(const unsigned char *p) {
    if ((*p & 0xE0u) == 0xC0u && p[1])
        return 2;
    if ((*p & 0xF0u) == 0xE0u && p[1] && p[2])
        return 3;
    if ((*p & 0xF8u) == 0xF0u && p[1] && p[2] && p[3])
        return 4;
    return 1;
}

static size_t prpl_utf8_len(const char *s) {
    size_t count = 0;
    for (const unsigned char *p = (const unsigned char *)s; *p != '\0'; ++p) {
        if ((*p & 0xC0u) != 0x80u)
            count++;
    }
    return count;
}

static char *prpl_strdup(const char *s) {
    size_t n = strlen(s);
    char *copy = (char *)malloc(n + 1);
    if (!copy)
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_OUT_OF_MEMORY, 0);
    memcpy(copy, s, n + 1);
    return copy;
}

static void prpl_chomp(char *s) {
    size_t n = strlen(s);
    while (n > 0 && (s[n - 1] == '\n' || s[n - 1] == '\r')) {
        s[--n] = '\0';
    }
}
