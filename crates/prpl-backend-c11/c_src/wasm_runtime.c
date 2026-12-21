/* PRPL Pure-MIT Freestanding WebAssembly Runtime (tree backend, zero WASI imports) */
#include <limits.h>
#include <stdarg.h>
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

#ifndef PRId64
#define PRId64 "lld"
#endif
#ifndef PRIu64
#define PRIu64 "llu"
#endif

typedef struct {
    int kind;
} FILE;
static FILE g_prpl_stdout_f = {1};
static FILE g_prpl_stderr_f = {2};
#define stdout (&g_prpl_stdout_f)
#define stderr (&g_prpl_stderr_f)

#define PRPL_WASM_MAX_HEAP_BYTES (64u * 1024u * 1024u)
static uint8_t *g_prpl_wasm_heap_base = NULL;
static size_t g_prpl_wasm_heap_cap = 0u;
static size_t g_prpl_wasm_arena_pos = 0u;

#define PRPL_WASM_OUT_CAP 65536u
#define PRPL_WASM_ERR_CAP 16384u
static char g_prpl_out_buf[PRPL_WASM_OUT_CAP];
static uint32_t g_prpl_out_len = 0;
static char g_prpl_err_buf[PRPL_WASM_ERR_CAP];
static uint32_t g_prpl_err_len = 0;
static int32_t g_prpl_exit_code = 0;
static bool g_prpl_exited = false;

static void *prpl_fs_memset(void *dst, int c, size_t n) {
    uint8_t *p = (uint8_t *)dst;
    for (size_t i = 0; i < n; ++i)
        p[i] = (uint8_t)c;
    return dst;
}
static void *prpl_fs_memcpy(void *dst, const void *src, size_t n) {
    uint8_t *d = (uint8_t *)dst;
    const uint8_t *s = (const uint8_t *)src;
    for (size_t i = 0; i < n; ++i)
        d[i] = s[i];
    return dst;
}
static void *prpl_fs_memmove(void *dst, const void *src, size_t n) {
    uint8_t *d = (uint8_t *)dst;
    const uint8_t *s = (const uint8_t *)src;
    if (d < s) {
        for (size_t i = 0; i < n; ++i)
            d[i] = s[i];
    } else if (d > s) {
        for (size_t i = n; i > 0; --i)
            d[i - 1] = s[i - 1];
    }
    return dst;
}
static int prpl_fs_memcmp(const void *a, const void *b, size_t n) {
    const uint8_t *pa = (const uint8_t *)a;
    const uint8_t *pb = (const uint8_t *)b;
    for (size_t i = 0; i < n; ++i) {
        if (pa[i] != pb[i])
            return (int)pa[i] - (int)pb[i];
    }
    return 0;
}
#define memset prpl_fs_memset
#define memcpy prpl_fs_memcpy
#define memmove prpl_fs_memmove
#define memcmp prpl_fs_memcmp

static bool prpl_wasm_ensure_heap(size_t min_cap) {
    if (min_cap > (size_t)PRPL_WASM_MAX_HEAP_BYTES)
        return false;
    if (g_prpl_wasm_heap_cap >= min_cap)
        return true;
    size_t want_extra = min_cap - g_prpl_wasm_heap_cap;
    size_t pages = (want_extra + 65535u) / 65536u;
    if (pages < 4u)
        pages = 4u;
    size_t old_pages = (size_t)__builtin_wasm_memory_grow(0, pages);
    if (old_pages == (size_t)-1)
        return false;
    uint8_t *grown_base = (uint8_t *)(uintptr_t)(old_pages * 65536u);
    size_t grown_bytes = pages * 65536u;
    if (!g_prpl_wasm_heap_base) {
        g_prpl_wasm_heap_base = grown_base;
        g_prpl_wasm_heap_cap = grown_bytes;
    } else if (g_prpl_wasm_heap_base + g_prpl_wasm_heap_cap == grown_base) {
        g_prpl_wasm_heap_cap += grown_bytes;
    } else {
        /* External host grew memory between our calls: start a disjoint region (W1). */
        size_t need = min_cap - g_prpl_wasm_arena_pos;
        if (grown_bytes < need) {
            size_t more = ((need - grown_bytes) + 65535u) / 65536u;
            size_t p2 = (size_t)__builtin_wasm_memory_grow(0, more);
            if (p2 == (size_t)-1)
                return false;
            grown_bytes += more * 65536u;
        }
        g_prpl_wasm_heap_base = grown_base;
        g_prpl_wasm_arena_pos = 0u;
        g_prpl_wasm_heap_cap = grown_bytes;
    }
    return true;
}

#define PRPL_WASM_FL_BUCKETS 18u
typedef struct prpl_wasm_free_node {
    struct prpl_wasm_free_node *next;
    size_t size;
} prpl_wasm_free_node;
static prpl_wasm_free_node *g_prpl_wasm_freelist[PRPL_WASM_FL_BUCKETS];
static prpl_wasm_free_node *g_prpl_wasm_large_free = NULL;

static int prpl_wasm_fl_bucket(size_t need) {
    size_t cap = 16u;
    for (unsigned b = 0; b < PRPL_WASM_FL_BUCKETS; ++b) {
        if (need <= cap)
            return (int)b;
        cap <<= 1;
    }
    return -1;
}

static size_t prpl_wasm_fl_size(int bucket) { return (size_t)16u << (unsigned)bucket; }

static void *malloc(size_t n) {
    size_t req = (n == 0u ? 1u : n);
    if (req > (size_t)PRPL_WASM_MAX_HEAP_BYTES || req > SIZE_MAX - 16u)
        return NULL;
    size_t need = (req + 7u) & ~(size_t)7u;
    int bucket = prpl_wasm_fl_bucket(need);
    if (bucket >= 0) {
        need = prpl_wasm_fl_size(bucket);
        prpl_wasm_free_node *node = g_prpl_wasm_freelist[bucket];
        if (node) {
            g_prpl_wasm_freelist[bucket] = node->next;
            return (void *)node;
        }
    } else {
        prpl_wasm_free_node **prev = &g_prpl_wasm_large_free;
        while (*prev) {
            if ((*prev)->size >= need) {
                prpl_wasm_free_node *found = *prev;
                *prev = found->next;
                return (void *)found;
            }
            prev = &(*prev)->next;
        }
    }
    if (need > (size_t)PRPL_WASM_MAX_HEAP_BYTES - 8u)
        return NULL;
    if (g_prpl_wasm_arena_pos > (size_t)PRPL_WASM_MAX_HEAP_BYTES - need - 8u)
        return NULL;
    size_t end_pos = g_prpl_wasm_arena_pos + need + 8u;
    if (!prpl_wasm_ensure_heap(end_pos))
        return NULL;
    uint64_t *hdr = (uint64_t *)(void *)(g_prpl_wasm_heap_base + g_prpl_wasm_arena_pos);
    *hdr = (uint64_t)need;
    void *ptr = (void *)(g_prpl_wasm_heap_base + g_prpl_wasm_arena_pos + 8u);
    /* A disjoint growth resets the offset inside ensure_heap. */
    g_prpl_wasm_arena_pos += need + 8u;
    return ptr;
}
static void free(void *ptr) {
    if (!ptr)
        return;
    size_t sz = (size_t)(*(((uint64_t *)ptr) - 1));
    int bucket = prpl_wasm_fl_bucket(sz);
    if (bucket >= 0 && sz == prpl_wasm_fl_size(bucket)) {
        prpl_wasm_free_node *node = (prpl_wasm_free_node *)ptr;
        node->next = g_prpl_wasm_freelist[bucket];
        g_prpl_wasm_freelist[bucket] = node;
    } else if (sz >= sizeof(prpl_wasm_free_node)) {
        prpl_wasm_free_node *node = (prpl_wasm_free_node *)ptr;
        node->size = sz;
        node->next = g_prpl_wasm_large_free;
        g_prpl_wasm_large_free = node;
    }
}
static void *calloc(size_t cnt, size_t sz) {
    if (cnt != 0u && sz > SIZE_MAX / cnt)
        return NULL;
    size_t total = cnt * sz;
    void *p = malloc(total);
    if (p)
        prpl_fs_memset(p, 0, total);
    return p;
}
static void *realloc(void *ptr, size_t n) {
    if (!ptr)
        return malloc(n);
    uint64_t old_sz_u64 = *(((uint64_t *)ptr) - 1);
    size_t old_sz = (size_t)old_sz_u64;
    if (n <= old_sz)
        return ptr;
    void *np = malloc(n);
    if (!np)
        return NULL;
    prpl_fs_memcpy(np, ptr, old_sz);
    free(ptr);
    return np;
}
static int atexit(void (*fn)(void)) {
    (void)fn;
    return 0;
}
static char *getenv(const char *name) {
    (void)name;
    return NULL;
}
_Noreturn static void exit(int code) {
    if (!g_prpl_exited) {
        g_prpl_exit_code = (int32_t)code;
        g_prpl_exited = true;
    }
    __builtin_trap();
}

static size_t strlen(const char *s) {
    size_t n = 0;
    while (s && s[n] != '\0')
        ++n;
    return n;
}
static int strcmp(const char *a, const char *b) {
    while (*a && *a == *b) {
        ++a;
        ++b;
    }
    return (int)(unsigned char)*a - (int)(unsigned char)*b;
}
static int strncmp(const char *a, const char *b, size_t n) {
    for (size_t i = 0; i < n; ++i) {
        if (a[i] != b[i] || a[i] == '\0')
            return (int)(unsigned char)a[i] - (int)(unsigned char)b[i];
    }
    return 0;
}
static char *strchr(const char *s, int c) {
    while (*s) {
        if (*s == (char)c)
            return (char *)s;
        ++s;
    }
    return c == 0 ? (char *)s : NULL;
}
static char *strstr(const char *hay, const char *needle) {
    if (!*needle)
        return (char *)hay;
    size_t nl = strlen(needle);
    for (const char *p = hay; *p; ++p) {
        if (strncmp(p, needle, nl) == 0)
            return (char *)p;
    }
    return NULL;
}
#define strtoll prpl_fs_strtoll
#define strtod prpl_fs_strtod
static long strtol(const char *input, char **end, int base) {
    return (long)prpl_fs_strtoll(input, end, base);
}
static void prpl_fs_swap_bytes(uint8_t *a, uint8_t *b, size_t n) {
    for (size_t i = 0; i < n; ++i) {
        uint8_t t = a[i];
        a[i] = b[i];
        b[i] = t;
    }
}
static void qsort(void *base, size_t nmemb, size_t size, int (*cmp)(const void *, const void *)) {
    uint8_t *arr = (uint8_t *)base;
    if (size == 0u || nmemb < 2u)
        return;
    for (size_t i = 1; i < nmemb; ++i) {
        size_t j = i;
        while (j > 0 && cmp(arr + (j - 1u) * size, arr + j * size) > 0) {
            prpl_fs_swap_bytes(arr + (j - 1u) * size, arr + j * size, size);
            --j;
        }
    }
}

static double fabs(double x) { return x < 0.0 ? -x : x; }
static int isnan(double x) { return x != x; }
static int isinf(double x) { return !isnan(x) && isnan(x - x); }
static double floor(double x) {
    if (isnan(x) || isinf(x) || fabs(x) >= 4503599627370496.0)
        return x;
    int64_t t = (int64_t)x;
    return (double)t > x ? (double)(t - 1) : (double)t;
}
static double ceil(double x) {
    if (isnan(x) || isinf(x) || fabs(x) >= 4503599627370496.0)
        return x;
    int64_t t = (int64_t)x;
    return (double)t < x ? (double)(t + 1) : (double)t;
}
static double round(double x) { return x >= 0.0 ? floor(x + 0.5) : ceil(x - 0.5); }
static long long llround(double x) { return (long long)round(x); }
static double fmod(double a, double b) {
    if (b == 0.0 || isnan(a) || isnan(b))
        return 0.0 / 0.0;
    double q = a / b;
    double trunc_q = (q >= 0.0) ? floor(q) : ceil(q);
    return a - trunc_q * b;
}
static double sqrt(double x) {
    if (x < 0.0)
        return 0.0 / 0.0;
    if (x == 0.0 || isnan(x) || isinf(x))
        return x;
    double g = x >= 1.0 ? x : 1.0;
    for (int i = 0; i < 64; ++i)
        g = 0.5 * (g + x / g);
    return g;
}
static double prpl_fs_exp(double x) {
    double sum = 1.0, term = 1.0;
    for (int i = 1; i < 40; ++i) {
        term *= x / (double)i;
        sum += term;
        if (fabs(term) < 1e-16)
            break;
    }
    return sum;
}
static double prpl_fs_log(double x) {
    if (x <= 0.0)
        return x == 0.0 ? -1.0 / 0.0 : 0.0 / 0.0;
    int k = 0;
    while (x >= 2.0) {
        x *= 0.5;
        ++k;
    }
    while (x < 1.0) {
        x *= 2.0;
        --k;
    }
    double y = (x - 1.0) / (x + 1.0);
    double y2 = y * y, acc = 0.0, num = y;
    for (int i = 1; i < 40; i += 2) {
        acc += num / (double)i;
        num *= y2;
    }
    return 2.0 * acc + (double)k * 0.69314718055994530942;
}
static double pow(double a, double b) {
    if (b == 0.0)
        return 1.0;
    if (a == 0.0)
        return b > 0.0 ? 0.0 : 1.0 / 0.0;
    int64_t bi = (int64_t)b;
    if ((double)bi == b) {
        bool neg = bi < 0;
        uint64_t e = neg ? (uint64_t)(-bi) : (uint64_t)bi;
        double acc = 1.0, base = a;
        while (e > 0) {
            if (e & 1u)
                acc *= base;
            base *= base;
            e >>= 1;
        }
        return neg ? 1.0 / acc : acc;
    }
    if (a < 0.0)
        return 0.0 / 0.0;
    return prpl_fs_exp(b * prpl_fs_log(a));
}
static double sin(double x) {
    const double two_pi = 6.28318530717958647692;
    x = fmod(x, two_pi);
    double term = x, sum = x, x2 = x * x;
    for (int i = 1; i < 20; ++i) {
        term *= -x2 / (double)((2 * i) * (2 * i + 1));
        sum += term;
    }
    return sum;
}
static double cos(double x) { return sin(x + 1.57079632679489661923); }

#define vsnprintf prpl_fs_vsnprintf
static int snprintf(char *buf, size_t cap, const char *fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    int r = vsnprintf(buf, cap, fmt, ap);
    va_end(ap);
    return r;
}
static void prpl_write_stream(FILE *f, const char *s, size_t n) {
    if (g_prpl_exited)
        return;
    char *dst = (f == stderr) ? g_prpl_err_buf : g_prpl_out_buf;
    uint32_t *len = (f == stderr) ? &g_prpl_err_len : &g_prpl_out_len;
    uint32_t cap = (f == stderr) ? PRPL_WASM_ERR_CAP : PRPL_WASM_OUT_CAP;
    for (size_t i = 0; i < n && *len + 1 < cap; ++i)
        dst[(*len)++] = s[i];
    dst[*len] = '\0';
}
static int fprintf(FILE *f, const char *fmt, ...) {
    char tmp[4096];
    va_list ap;
    va_start(ap, fmt);
    int n = vsnprintf(tmp, sizeof(tmp), fmt, ap);
    va_end(ap);
    size_t wn = (size_t)n < sizeof(tmp) ? (size_t)n : sizeof(tmp) - 1;
    prpl_write_stream(f, tmp, wn);
    return n;
}
static int printf(const char *fmt, ...) {
    char tmp[4096];
    va_list ap;
    va_start(ap, fmt);
    int n = vsnprintf(tmp, sizeof(tmp), fmt, ap);
    va_end(ap);
    size_t wn = (size_t)n < sizeof(tmp) ? (size_t)n : sizeof(tmp) - 1;
    prpl_write_stream(stdout, tmp, wn);
    return n;
}
static int puts(const char *s) {
    prpl_write_stream(stdout, s, strlen(s));
    prpl_write_stream(stdout, "\n", 1);
    return 0;
}
static int fputs(const char *s, FILE *f) {
    prpl_write_stream(f, s, strlen(s));
    return 0;
}
static int putchar(int c) {
    char ch = (char)c;
    prpl_write_stream(stdout, &ch, 1);
    return c;
}
static int fflush(FILE *f) {
    (void)f;
    return 0;
}
