#if defined(PRPL_NATIVE_UNIT)
extern void (*g_prpl_fault_hook)(const char *code, const char *msg, int line);
#elif defined(PRPL_NATIVE_ROOT)
void (*g_prpl_fault_hook)(const char *code, const char *msg, int line) = NULL;
#else
static void (*g_prpl_fault_hook)(const char *code, const char *msg, int line) = NULL;
#endif

static void prpl_fault(const char *code, const char *msg, int line) {
    if (g_prpl_fault_hook) {
        g_prpl_fault_hook(code, msg, line);
        return;
    }
    fprintf(stderr, PRPL_MSG_FAULT_LINE, code, msg, line);
    exit(2);
}

static int64_t prpl_neg_i64(int64_t a, int line) {
    if (a == INT64_MIN) {
        prpl_fault(PRPL_CODE_F002, PRPL_MSG_WHOLE_NUMBER_OVERFLOW, line);
        return 0;
    }
    return -a;
}

static int64_t prpl_abs_i64(int64_t a, int line) {
    if (a == INT64_MIN) {
        prpl_fault(PRPL_CODE_F002, PRPL_MSG_WHOLE_NUMBER_OVERFLOW, line);
        return 0;
    }
    return a < 0 ? -a : a;
}

static int64_t prpl_add_i64(int64_t a, int64_t b, int line) {
    if ((b > 0 && a > INT64_MAX - b) || (b < 0 && a < INT64_MIN - b)) {
        prpl_fault(PRPL_CODE_F002, PRPL_MSG_WHOLE_NUMBER_OVERFLOW, line);
    }
    return a + b;
}

static int64_t prpl_sub_i64(int64_t a, int64_t b, int line) {
    if ((b < 0 && a > INT64_MAX + b) || (b > 0 && a < INT64_MIN + b)) {
        prpl_fault(PRPL_CODE_F002, PRPL_MSG_WHOLE_NUMBER_OVERFLOW, line);
    }
    return a - b;
}

static int64_t prpl_mul_i64(int64_t a, int64_t b, int line) {
    if (a > 0 && b > 0 && a > INT64_MAX / b)
        prpl_fault(PRPL_CODE_F002, PRPL_MSG_WHOLE_NUMBER_OVERFLOW, line);
    if (a > 0 && b < 0 && b < INT64_MIN / a)
        prpl_fault(PRPL_CODE_F002, PRPL_MSG_WHOLE_NUMBER_OVERFLOW, line);
    if (a < 0 && b > 0 && a < INT64_MIN / b)
        prpl_fault(PRPL_CODE_F002, PRPL_MSG_WHOLE_NUMBER_OVERFLOW, line);
    if (a < 0 && b < 0 && a < INT64_MAX / b)
        prpl_fault(PRPL_CODE_F002, PRPL_MSG_WHOLE_NUMBER_OVERFLOW, line);
    return a * b;
}

static int64_t prpl_div_i64(int64_t a, int64_t b, int line) {
    if (b == 0)
        prpl_fault(PRPL_CODE_F004, PRPL_MSG_DIVISION_BY_ZERO, line);
    if (a == INT64_MIN && b == -1)
        prpl_fault(PRPL_CODE_F002, PRPL_MSG_WHOLE_NUMBER_OVERFLOW, line);
    return a / b;
}

static int64_t prpl_rem_i64(int64_t a, int64_t b, int line) {
    if (b == 0)
        prpl_fault(PRPL_CODE_F004, PRPL_MSG_DIVISION_BY_ZERO, line);
    if (a == INT64_MIN && b == -1)
        return 0;
    return a % b;
}

static int64_t prpl_pow_i64(int64_t base, int64_t exp, int line) {
    if (exp < 0)
        prpl_fault(PRPL_CODE_F002, PRPL_MSG_NEGATIVE_INTEGER_EXPONENT, line);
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
