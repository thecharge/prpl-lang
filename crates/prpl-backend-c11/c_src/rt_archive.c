#include <inttypes.h>
#include <math.h>
#include <stdbool.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>

typedef struct {
    char *data;
    int64_t len;
} prpl_rt_text_t;

typedef struct {
    int64_t *items;
    int64_t len;
    int64_t cap;
} prpl_rt_list_t;

typedef struct {
    int64_t *fields;
    int64_t count;
} prpl_rt_rec_t;

static size_t g_prpl_rt_live_bytes = 0;
static size_t g_prpl_rt_limit_bytes = 0;

static void prpl_rt_oom(void) {
    fputs("F007: out of memory\n", stderr);
    exit(1);
}

static void prpl_rt_limit_exceeded(void) {
    fputs("F005: memory limit exceeded\n", stderr);
    exit(1);
}

static void prpl_rt_charge_bytes(size_t bytes) {
    size_t next = 0;
#if defined(__GNUC__) || defined(__clang__)
    if (__builtin_add_overflow(g_prpl_rt_live_bytes, bytes, &next)) {
        prpl_rt_oom();
    }
#else
    if (bytes > SIZE_MAX - g_prpl_rt_live_bytes) {
        prpl_rt_oom();
    }
    next = g_prpl_rt_live_bytes + bytes;
#endif
    if (g_prpl_rt_limit_bytes > 0u && next > g_prpl_rt_limit_bytes) {
        prpl_rt_limit_exceeded();
    }
    g_prpl_rt_live_bytes = next;
}

void prpl_rt_mem_limit_begin(int64_t max_bytes) {
    g_prpl_rt_live_bytes = 0u;
    g_prpl_rt_limit_bytes = max_bytes > 0 ? (size_t)max_bytes : 0u;
}

void prpl_rt_mem_limit_end(void) {
    g_prpl_rt_limit_bytes = 0u;
    g_prpl_rt_live_bytes = 0u;
}

int64_t prpl_rt_live_bytes(void) { return (int64_t)g_prpl_rt_live_bytes; }

static void *prpl_rt_alloc(size_t size) {
    size_t alloc_size = size == 0u ? 1u : size;
    prpl_rt_charge_bytes(alloc_size);
    void *ptr = malloc(alloc_size);
    if (!ptr) {
        prpl_rt_oom();
    }
    return ptr;
}

void prpl_rt_print_i64(int64_t v) { printf("%" PRId64, v); }

void prpl_rt_print_f64(double v) {
    if (isnan(v)) {
        fputs("NaN", stdout);
    } else if (isinf(v)) {
        fputs(v < 0 ? "-inf" : "inf", stdout);
    } else {
        printf("%.15g", v);
    }
}

void prpl_rt_print_bool(int64_t v) { fputs(v != 0 ? "true" : "false", stdout); }

void prpl_rt_print_str(const char *ptr, int64_t len) {
    if (ptr && len > 0) {
        (void)fwrite(ptr, 1, (size_t)len, stdout);
    }
}

void prpl_rt_print_text(void *raw) {
    prpl_rt_text_t *t = (prpl_rt_text_t *)raw;
    if (t && t->data && t->len > 0) {
        (void)fwrite(t->data, 1, (size_t)t->len, stdout);
    }
}

void prpl_rt_print_newline(void) { (void)putchar('\n'); }

enum { PRPL_RT_MIN_LIST_CAP = 4, PRPL_RT_GROWTH_FACTOR = 2 };

static size_t prpl_rt_checked_mul_size(size_t count, size_t elem_size) {
    size_t out = 0;
#if defined(__GNUC__) || defined(__clang__)
    if (__builtin_mul_overflow(count, elem_size, &out)) {
        prpl_rt_oom();
    }
    return out;
#else
    if (elem_size != 0u && count > SIZE_MAX / elem_size) {
        prpl_rt_oom();
    }
    out = count * elem_size;
    return out;
#endif
}

static int64_t prpl_rt_checked_add_len(int64_t a, int64_t b) {
    if (a < 0) {
        a = 0;
    }
    if (b < 0) {
        b = 0;
    }
    int64_t total = 0;
#if defined(__GNUC__) || defined(__clang__)
    if (__builtin_add_overflow(a, b, &total)) {
        prpl_rt_oom();
    }
#else
    if (a > INT64_MAX - b) {
        prpl_rt_oom();
    }
    total = a + b;
#endif
    if ((uint64_t)total >= SIZE_MAX) {
        prpl_rt_oom();
    }
    return total;
}

static int64_t prpl_rt_checked_mul_i64(int64_t a, int64_t b) {
    int64_t out = 0;
#if defined(__GNUC__) || defined(__clang__)
    if (__builtin_mul_overflow(a, b, &out)) {
        fputs("F002: integer overflow\n", stderr);
        exit(1);
    }
    return out;
#else
    if ((a > 0 && b > 0 && a > INT64_MAX / b) || (a > 0 && b < 0 && b < INT64_MIN / a) ||
        (a < 0 && b > 0 && a < INT64_MIN / b) || (a < 0 && b < 0 && a < INT64_MAX / b)) {
        fputs("F002: integer overflow\n", stderr);
        exit(1);
    }
    out = a * b;
    return out;
#endif
}

void *prpl_rt_text_new(const char *ptr, int64_t len) {
    if (len < 0) {
        len = 0;
    }
    if ((uint64_t)len >= SIZE_MAX) {
        prpl_rt_oom();
    }
    prpl_rt_text_t *t = (prpl_rt_text_t *)prpl_rt_alloc(sizeof(prpl_rt_text_t));
    char *buf = (char *)prpl_rt_alloc((size_t)len + 1u);
    if (ptr && len > 0) {
        memcpy(buf, ptr, (size_t)len);
    }
    buf[len] = '\0';
    t->data = buf;
    t->len = len;
    return t;
}

void *prpl_rt_text_concat(void *a_raw, void *b_raw) {
    prpl_rt_text_t *a = (prpl_rt_text_t *)a_raw;
    prpl_rt_text_t *b = (prpl_rt_text_t *)b_raw;
    int64_t alen = (a && a->len > 0) ? a->len : 0;
    int64_t blen = (b && b->len > 0) ? b->len : 0;
    int64_t total = prpl_rt_checked_add_len(alen, blen);
    prpl_rt_text_t *out = (prpl_rt_text_t *)prpl_rt_alloc(sizeof(prpl_rt_text_t));
    char *buf = (char *)prpl_rt_alloc((size_t)total + 1u);
    if (alen > 0 && a->data) {
        memcpy(buf, a->data, (size_t)alen);
    }
    if (blen > 0 && b->data) {
        memcpy(buf + alen, b->data, (size_t)blen);
    }
    buf[total] = '\0';
    out->data = buf;
    out->len = total;
    return out;
}

void *prpl_rt_text_from_i64(int64_t v) {
    char buf[32];
    int n = snprintf(buf, sizeof(buf), "%" PRId64, v);
    return prpl_rt_text_new(buf, n > 0 ? (int64_t)n : 0);
}

void *prpl_rt_text_from_f64(double v) {
    char buf[64];
    int n = 0;
    if (isnan(v)) {
        return prpl_rt_text_new("NaN", 3);
    }
    if (isinf(v)) {
        return v < 0 ? prpl_rt_text_new("-inf", 4) : prpl_rt_text_new("inf", 3);
    }
    n = snprintf(buf, sizeof(buf), "%.15g", v);
    return prpl_rt_text_new(buf, n > 0 ? (int64_t)n : 0);
}

void *prpl_rt_text_from_bool(int64_t v) {
    return v != 0 ? prpl_rt_text_new("true", 4) : prpl_rt_text_new("false", 5);
}

int64_t prpl_rt_text_byte_len(void *raw) {
    prpl_rt_text_t *t = (prpl_rt_text_t *)raw;
    return t ? t->len : 0;
}

int64_t prpl_rt_text_byte_at(void *raw, int64_t idx) {
    prpl_rt_text_t *t = (prpl_rt_text_t *)raw;
    if (!t || idx < 0 || idx >= t->len) {
        fputs("F003: index out of bounds\n", stderr);
        exit(1);
    }
    return (int64_t)(unsigned char)t->data[idx];
}

void *prpl_rt_text_slice(void *raw, int64_t start, int64_t end) {
    prpl_rt_text_t *t = (prpl_rt_text_t *)raw;
    if (!t) {
        return prpl_rt_text_new("", 0);
    }
    if (start < 0) {
        start = 0;
    }
    if (end > t->len) {
        end = t->len;
    }
    if (start >= end) {
        return prpl_rt_text_new("", 0);
    }
    return prpl_rt_text_new(t->data + start, end - start);
}

int64_t prpl_rt_text_eq(void *a_raw, void *b_raw) {
    prpl_rt_text_t *a = (prpl_rt_text_t *)a_raw;
    prpl_rt_text_t *b = (prpl_rt_text_t *)b_raw;
    if (a == b) {
        return 1;
    }
    if (!a || !b || a->len != b->len) {
        return 0;
    }
    return memcmp(a->data, b->data, (size_t)a->len) == 0 ? 1 : 0;
}

int64_t prpl_rt_text_len(void *raw) {
    prpl_rt_text_t *t = (prpl_rt_text_t *)raw;
    if (!t) {
        return 0;
    }
    int64_t count = 0;
    for (int64_t i = 0; i < t->len; ++i) {
        if (((unsigned char)t->data[i] & 0xC0u) != 0x80u) {
            count++;
        }
    }
    return count;
}

void *prpl_rt_list_new(int64_t cap) {
    if (cap < PRPL_RT_MIN_LIST_CAP) {
        cap = PRPL_RT_MIN_LIST_CAP;
    }
    if ((uint64_t)cap > SIZE_MAX) {
        prpl_rt_oom();
    }
    size_t bytes = prpl_rt_checked_mul_size((size_t)cap, sizeof(int64_t));
    prpl_rt_list_t *list = (prpl_rt_list_t *)prpl_rt_alloc(sizeof(prpl_rt_list_t));
    list->items = (int64_t *)prpl_rt_alloc(bytes);
    list->len = 0;
    list->cap = cap;
    return list;
}

void prpl_rt_list_push(void *raw, int64_t elem) {
    prpl_rt_list_t *list = (prpl_rt_list_t *)raw;
    if (!list) {
        return;
    }
    if (list->len >= list->cap) {
        if (list->cap <= 0 || list->cap > INT64_MAX / PRPL_RT_GROWTH_FACTOR) {
            prpl_rt_oom();
        }
        int64_t next_cap = list->cap * PRPL_RT_GROWTH_FACTOR;
        if ((uint64_t)next_cap > SIZE_MAX) {
            prpl_rt_oom();
        }
        size_t old_bytes = prpl_rt_checked_mul_size((size_t)list->cap, sizeof(int64_t));
        size_t bytes = prpl_rt_checked_mul_size((size_t)next_cap, sizeof(int64_t));
        if (bytes > old_bytes) {
            prpl_rt_charge_bytes(bytes - old_bytes);
        }
        int64_t *next = (int64_t *)realloc(list->items, bytes);
        if (!next) {
            prpl_rt_oom();
        }
        list->items = next;
        list->cap = next_cap;
    }
    list->items[list->len++] = elem;
}

int64_t prpl_rt_list_len(void *raw) {
    prpl_rt_list_t *list = (prpl_rt_list_t *)raw;
    return list ? list->len : 0;
}

int64_t prpl_rt_list_get(void *raw, int64_t idx) {
    prpl_rt_list_t *list = (prpl_rt_list_t *)raw;
    if (!list || idx < 0 || idx >= list->len) {
        fputs("F003: index out of bounds\n", stderr);
        exit(1);
    }
    return list->items[idx];
}

void prpl_rt_list_set(void *raw, int64_t idx, int64_t val) {
    prpl_rt_list_t *list = (prpl_rt_list_t *)raw;
    if (!list || idx < 0 || idx >= list->len) {
        fputs("F003: index out of bounds\n", stderr);
        exit(1);
    }
    list->items[idx] = val;
}

void *prpl_rt_args_init(int32_t argc, char **argv) {
    int64_t count = argc > 1 ? (int64_t)(argc - 1) : 0;
    void *list = prpl_rt_list_new(count > 4 ? count : 4);
    for (int32_t i = 1; i < argc; ++i) {
        const char *arg = argv[i] ? argv[i] : "";
        void *txt = prpl_rt_text_new(arg, (int64_t)strlen(arg));
        prpl_rt_list_push(list, (int64_t)(uintptr_t)txt);
    }
    return list;
}

void *prpl_rt_rec_new(int64_t field_count) {
    if (field_count < 0) {
        field_count = 0;
    }
    int64_t alloc_count = field_count > 0 ? field_count : 1;
    if ((uint64_t)alloc_count > SIZE_MAX) {
        prpl_rt_oom();
    }
    size_t fields_bytes = prpl_rt_checked_mul_size((size_t)alloc_count, sizeof(int64_t));
    prpl_rt_charge_bytes(fields_bytes);
    prpl_rt_rec_t *rec = (prpl_rt_rec_t *)prpl_rt_alloc(sizeof(prpl_rt_rec_t));
    rec->fields = (int64_t *)calloc((size_t)alloc_count, sizeof(int64_t));
    if (!rec->fields) {
        prpl_rt_oom();
    }
    rec->count = field_count;
    return rec;
}

int64_t prpl_rt_rec_get(void *raw, int64_t slot) {
    prpl_rt_rec_t *rec = (prpl_rt_rec_t *)raw;
    if (!rec || slot < 0 || slot >= rec->count) {
        fputs("F003: field slot out of bounds\n", stderr);
        exit(1);
    }
    return rec->fields[slot];
}

void prpl_rt_rec_set(void *raw, int64_t slot, int64_t val) {
    prpl_rt_rec_t *rec = (prpl_rt_rec_t *)raw;
    if (!rec || slot < 0 || slot >= rec->count) {
        fputs("F003: field slot out of bounds\n", stderr);
        exit(1);
    }
    rec->fields[slot] = val;
}

void prpl_rt_assert(int64_t cond, const char *msg, int64_t len) {
    if (cond == 0) {
        fputs("F001: ", stderr);
        if (msg && len > 0) {
            (void)fwrite(msg, 1, (size_t)len, stderr);
        }
        fputc('\n', stderr);
        exit(1);
    }
}

void prpl_rt_exit(int64_t code, void *msg_raw) {
    prpl_rt_text_t *msg = (prpl_rt_text_t *)msg_raw;
    if (msg && msg->data && msg->len > 0) {
        (void)fwrite(msg->data, 1, (size_t)msg->len, stderr);
        fputc('\n', stderr);
    }
    exit((int)code);
}

int64_t prpl_rt_pow_i64(int64_t base, int64_t exp) {
    if (exp < 0) {
        fputs("F002: negative exponent\n", stderr);
        exit(1);
    }
    int64_t result = 1;
    int64_t cur = base;
    uint64_t e = (uint64_t)exp;
    while (e > 0) {
        if (e & 1u) {
            result = prpl_rt_checked_mul_i64(result, cur);
        }
        e >>= 1u;
        if (e > 0) {
            cur = prpl_rt_checked_mul_i64(cur, cur);
        }
    }
    return result;
}

double prpl_rt_pow_f64(double base, double exp) { return pow(base, exp); }

double prpl_rt_math_sqrt(double x) { return sqrt(x); }

double prpl_rt_math_abs_f64(double x) { return fabs(x); }

double prpl_rt_math_floor(double x) { return floor(x); }

double prpl_rt_math_ceil(double x) { return ceil(x); }

double prpl_rt_math_sin(double x) { return sin(x); }

double prpl_rt_math_cos(double x) { return cos(x); }
