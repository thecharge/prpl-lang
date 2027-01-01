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

#ifndef PRPL_EMBEDDED_RING_LEN
#define PRPL_EMBEDDED_RING_LEN 32u
#endif
#ifndef PRPL_EMB_OUT_CAP
#define PRPL_EMB_OUT_CAP 4096u
#endif
#ifndef PRPL_EMB_ERR_CAP
#define PRPL_EMB_ERR_CAP 1024u
#endif

typedef struct {
    int kind;
} FILE;
static FILE g_prpl_emb_stdout_f = {1};
static FILE g_prpl_emb_stderr_f = {2};
#define stdout (&g_prpl_emb_stdout_f)
#define stderr (&g_prpl_emb_stderr_f)

typedef struct {
    uint32_t span_id;
    uint32_t seq;
    uint32_t slab_used;
} prpl_ring_event_t;

static prpl_ring_event_t prpl_telemetry_ring[PRPL_EMBEDDED_RING_LEN];
static uint32_t prpl_ring_head = 0u;

static char g_prpl_emb_out[PRPL_EMB_OUT_CAP];
static uint32_t g_prpl_emb_out_len = 0u;
static char g_prpl_emb_err[PRPL_EMB_ERR_CAP];
static uint32_t g_prpl_emb_err_len = 0u;
static int32_t g_prpl_emb_exit = 0;
static bool g_prpl_emb_exited = false;
static void (*g_prpl_emb_trap_hook)(int32_t code) = NULL;

static void *prpl_emb_memset(void *dst, int c, size_t n) {
    uint8_t *p = (uint8_t *)dst;
    for (size_t i = 0; i < n; ++i)
        p[i] = (uint8_t)c;
    return dst;
}
static void *prpl_emb_memmove(void *dst, const void *src, size_t n) {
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
static int prpl_emb_memcmp(const void *a, const void *b, size_t n) {
    const uint8_t *pa = (const uint8_t *)a;
    const uint8_t *pb = (const uint8_t *)b;
    for (size_t i = 0; i < n; ++i) {
        if (pa[i] != pb[i])
            return (int)pa[i] - (int)pb[i];
    }
    return 0;
}
#define memset prpl_emb_memset
#define memcpy prpl_emb_memcpy
#define memmove prpl_emb_memmove
#define memcmp prpl_emb_memcmp

void prpl_telemetry_emit(uint32_t span_id) {
    uint32_t idx = prpl_ring_head & (PRPL_EMBEDDED_RING_LEN - 1u);
    prpl_telemetry_ring[idx].span_id = span_id;
    prpl_telemetry_ring[idx].seq = prpl_ring_head;
    prpl_telemetry_ring[idx].slab_used = (uint32_t)prpl_slab_used_bytes();
    prpl_ring_head += 1u;
}
uint32_t prpl_telemetry_count(void) { return prpl_ring_head; }
bool prpl_telemetry_read(uint32_t idx, prpl_ring_event_t *out) {
    if (!out || idx >= prpl_ring_head)
        return false;
    uint32_t oldest =
        prpl_ring_head > PRPL_EMBEDDED_RING_LEN ? (prpl_ring_head - PRPL_EMBEDDED_RING_LEN) : 0u;
    if (idx < oldest)
        return false;
    *out = prpl_telemetry_ring[idx & (PRPL_EMBEDDED_RING_LEN - 1u)];
    return true;
}
size_t prpl_slab_cap_bytes(void) { return (size_t)PRPL_EMBEDDED_SLAB_BYTES; }
void prpl_emb_set_trap_hook(void (*hook)(int32_t code)) { g_prpl_emb_trap_hook = hook; }

static void *prpl_emb_malloc(size_t n) { return prpl_fixed_slab_alloc(n); }
static void *prpl_emb_calloc(size_t cnt, size_t sz) {
    if (cnt != 0u && sz > SIZE_MAX / cnt)
        return NULL;
    size_t total = cnt * sz;
    void *p = prpl_fixed_slab_alloc(total);
    if (p)
        prpl_emb_memset(p, 0, total);
    return p;
}
static void *prpl_emb_realloc(void *ptr, size_t n) {
    if (!ptr)
        return prpl_fixed_slab_alloc(n);
    uint64_t old_sz_u64;
    prpl_emb_memcpy(&old_sz_u64, (const uint8_t *)ptr - 8u, sizeof(old_sz_u64));
    size_t old_sz = (size_t)old_sz_u64;
    if (n <= old_sz)
        return ptr;
    void *np = prpl_fixed_slab_alloc(n);
    if (!np)
        return NULL;
    prpl_emb_memcpy(np, ptr, old_sz);
    return np;
}
static void prpl_emb_free(void *ptr) { (void)ptr; }
static int prpl_emb_atexit(void (*fn)(void)) {
    (void)fn;
    return 0;
}
static char *prpl_emb_getenv(const char *name) {
    (void)name;
    return NULL;
}
_Noreturn static void prpl_emb_exit(int code) {
    if (!g_prpl_emb_exited) {
        g_prpl_emb_exit = (int32_t)code;
        g_prpl_emb_exited = true;
    }
    if (g_prpl_emb_trap_hook) {
        g_prpl_emb_trap_hook((int32_t)code);
    }
    __builtin_trap();
}
#define malloc prpl_emb_malloc
#define calloc prpl_emb_calloc
#define realloc prpl_emb_realloc
#define free prpl_emb_free
#define atexit prpl_emb_atexit
#define getenv prpl_emb_getenv
#define exit prpl_emb_exit

static size_t prpl_emb_strlen(const char *s) {
    size_t n = 0u;
    while (s && s[n] != '\0')
        ++n;
    return n;
}
static int prpl_emb_strcmp(const char *a, const char *b) {
    while (*a && *a == *b) {
        ++a;
        ++b;
    }
    return (int)(unsigned char)*a - (int)(unsigned char)*b;
}
static int prpl_emb_strncmp(const char *a, const char *b, size_t n) {
    for (size_t i = 0; i < n; ++i) {
        if (a[i] != b[i] || a[i] == '\0')
            return (int)(unsigned char)a[i] - (int)(unsigned char)b[i];
    }
    return 0;
}
static char *prpl_emb_strchr(const char *s, int c) {
    while (*s) {
        if (*s == (char)c)
            return (char *)s;
        ++s;
    }
    return c == 0 ? (char *)s : NULL;
}
static size_t prpl_emb_strcspn(const char *s, const char *reject) {
    size_t n = 0u;
    while (s && s[n] != '\0') {
        if (prpl_emb_strchr(reject, (unsigned char)s[n]) != NULL)
            break;
        ++n;
    }
    return n;
}
static size_t prpl_emb_strspn(const char *s, const char *accept) {
    size_t n = 0u;
    while (s && s[n] != '\0') {
        if (prpl_emb_strchr(accept, (unsigned char)s[n]) == NULL)
            break;
        ++n;
    }
    return n;
}
static int prpl_emb_isspace(int c) {
    return c == ' ' || c == '\t' || c == '\n' || c == '\r' || c == '\f' || c == '\v';
}
static int prpl_emb_isdigit(int c) { return c >= '0' && c <= '9'; }
static int prpl_emb_isalpha(int c) { return (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z'); }
static int prpl_emb_isalnum(int c) { return prpl_emb_isalpha(c) || prpl_emb_isdigit(c); }
static int prpl_emb_tolower(int c) { return (c >= 'A' && c <= 'Z') ? (c + 32) : c; }
static int prpl_emb_toupper(int c) { return (c >= 'a' && c <= 'z') ? (c - 32) : c; }
static char *prpl_emb_strstr(const char *hay, const char *needle) {
    if (!*needle)
        return (char *)hay;
    size_t nl = prpl_emb_strlen(needle);
    for (const char *p = hay; *p; ++p) {
        if (prpl_emb_strncmp(p, needle, nl) == 0)
            return (char *)p;
    }
    return NULL;
}
#define prpl_emb_strtoll prpl_fs_strtoll
#define prpl_emb_strtod prpl_fs_strtod
static long prpl_emb_strtol(const char *input, char **end, int base) {
    return (long)prpl_fs_strtoll(input, end, base);
}
static void prpl_emb_swap_bytes(uint8_t *a, uint8_t *b, size_t n) {
    for (size_t i = 0; i < n; ++i) {
        uint8_t t = a[i];
        a[i] = b[i];
        b[i] = t;
    }
}
static void prpl_emb_qsort(void *base, size_t nmemb, size_t size,
                           int (*cmp)(const void *, const void *)) {
    uint8_t *arr = (uint8_t *)base;
    if (size == 0u || nmemb < 2u)
        return;
    for (size_t i = 1; i < nmemb; ++i) {
        size_t j = i;
        while (j > 0 && cmp(arr + (j - 1u) * size, arr + j * size) > 0) {
            prpl_emb_swap_bytes(arr + (j - 1u) * size, arr + j * size, size);
            --j;
        }
    }
}
#define strlen prpl_emb_strlen
#define strcmp prpl_emb_strcmp
#define strncmp prpl_emb_strncmp
#define strchr prpl_emb_strchr
#define strcspn prpl_emb_strcspn
#define strspn prpl_emb_strspn
#define strstr prpl_emb_strstr
#define isspace prpl_emb_isspace
#define isdigit prpl_emb_isdigit
#define isalpha prpl_emb_isalpha
#define isalnum prpl_emb_isalnum
#define tolower prpl_emb_tolower
#define toupper prpl_emb_toupper
#define strtoll prpl_emb_strtoll
#define strtol prpl_emb_strtol
#define strtod prpl_emb_strtod
#define qsort prpl_emb_qsort

static double prpl_emb_fabs(double x) { return x < 0.0 ? -x : x; }
static float prpl_emb_fabsf(float x) { return x < 0.0f ? -x : x; }
static int prpl_emb_isnan(double x) { return x != x; }
static int prpl_emb_isinf(double x) { return !prpl_emb_isnan(x) && prpl_emb_isnan(x - x); }
static int prpl_emb_isfinite(double x) { return !prpl_emb_isnan(x) && !prpl_emb_isinf(x); }
static double prpl_emb_floor(double x) {
    if (x == 0.0 || prpl_emb_isnan(x) || prpl_emb_isinf(x) ||
        prpl_emb_fabs(x) >= 4503599627370496.0)
        return x;
    int64_t t = (int64_t)x;
    return (double)t > x ? (double)(t - 1) : (double)t;
}
static double prpl_emb_ceil(double x) {
    if (x == 0.0 || prpl_emb_isnan(x) || prpl_emb_isinf(x) ||
        prpl_emb_fabs(x) >= 4503599627370496.0)
        return x;
    int64_t t = (int64_t)x;
    return (double)t < x ? (double)(t + 1) : (double)t;
}
static double prpl_emb_round(double x) {
    if (x == 0.0 || prpl_emb_isnan(x) || prpl_emb_isinf(x) ||
        prpl_emb_fabs(x) >= 4503599627370496.0)
        return x;
    if (x > 0.0) {
        double f = prpl_emb_floor(x);
        return (x - f >= 0.5) ? (f + 1.0) : f;
    }
    double c = prpl_emb_ceil(x);
    return (c - x >= 0.5) ? (c - 1.0) : c;
}
static long long prpl_emb_llround(double x) { return (long long)prpl_emb_round(x); }
static double prpl_emb_fmod(double a, double b) {
    if (b == 0.0 || prpl_emb_isnan(a) || prpl_emb_isnan(b) || prpl_emb_isinf(a))
        return 0.0 / 0.0;
    if (prpl_emb_isinf(b))
        return a;
    double abs_a = prpl_emb_fabs(a);
    double abs_b = prpl_emb_fabs(b);
    if (abs_a < abs_b)
        return a;
    while (abs_a >= abs_b) {
        double scaled = abs_b;
        while (scaled <= abs_a * 0.5)
            scaled *= 2.0;
        abs_a -= scaled;
    }
    return a < 0.0 ? -abs_a : abs_a;
}
static double prpl_emb_sqrt(double x) {
    if (x <= 0.0)
        return x == 0.0 ? x : 0.0 / 0.0;
    if (prpl_emb_isinf(x) || prpl_emb_isnan(x))
        return x;
    uint64_t bits = 0u;
    memcpy(&bits, &x, sizeof(bits));
    int exp = (int)((bits >> 52u) & 0x7FFu) - 1023;
    int half = (exp >= 0) ? (exp / 2) : ((exp - 1) / 2);
    uint64_t guess_bits = ((uint64_t)(half + 1023) << 52u) | (bits & UINT64_C(0x000FFFFFFFFFFFFF));
    double g = 0.0;
    memcpy(&g, &guess_bits, sizeof(g));
    if (g <= 0.0)
        g = 1.0;
    for (int i = 0; i < 8; ++i)
        g = 0.5 * (g + x / g);
    return g;
}
static double prpl_emb_exp(double x) {
    if (x > 709.0)
        return 1.0 / 0.0;
    if (x < -709.0)
        return 0.0;
    int k = (int)prpl_emb_floor(x / 0.6931471805599453 + 0.5);
    double r = x - (double)k * 0.6931471805599453;
    double term = 1.0, sum = 1.0;
    for (int i = 1; i < 20; ++i) {
        term *= r / (double)i;
        sum += term;
    }
    double scale = 1.0;
    if (k > 0) {
        for (int i = 0; i < k; ++i)
            scale *= 2.0;
    } else if (k < 0) {
        for (int i = 0; i < -k; ++i)
            scale *= 0.5;
    }
    return sum * scale;
}
static double prpl_emb_ln(double x) {
    if (x <= 0.0)
        return 0.0 / 0.0;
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
    double y2 = y * y, term = y, sum = y;
    for (int i = 3; i <= 25; i += 2) {
        term *= y2;
        sum += term / (double)i;
    }
    return 2.0 * sum + (double)k * 0.6931471805599453;
}
static double prpl_emb_pow(double a, double b) {
    if (b == 0.0)
        return 1.0;
    double fb = prpl_emb_floor(b);
    if (b == fb && prpl_emb_fabs(b) < 1e9) {
        int64_t e = (int64_t)b;
        double acc = 1.0, base = a;
        uint64_t ue = e < 0 ? (uint64_t)(-e) : (uint64_t)e;
        while (ue > 0u) {
            if (ue & 1u)
                acc *= base;
            base *= base;
            ue >>= 1u;
        }
        return e < 0 ? 1.0 / acc : acc;
    }
    if (a == 0.0)
        return b > 0.0 ? 0.0 : 1.0 / 0.0;
    if (a < 0.0)
        return 0.0 / 0.0;
    return prpl_emb_exp(b * prpl_emb_ln(a));
}
static double prpl_emb_sin(double x) {
    const double two_pi = 6.28318530717958647692;
    const double pi = 3.14159265358979323846;
    x = prpl_emb_fmod(x, two_pi);
    if (x > pi)
        x -= two_pi;
    if (x < -pi)
        x += two_pi;
    double term = x, sum = x, x2 = x * x;
    for (int i = 1; i < 14; ++i) {
        term *= -x2 / (double)((2 * i) * (2 * i + 1));
        sum += term;
    }
    return sum;
}
static double prpl_emb_cos(double x) { return prpl_emb_sin(x + 1.5707963267948966); }
#define fabs prpl_emb_fabs
#define fabsf prpl_emb_fabsf
#define isnan prpl_emb_isnan
#define isinf prpl_emb_isinf
#define isfinite prpl_emb_isfinite
#define floor prpl_emb_floor
#define ceil prpl_emb_ceil
#define round prpl_emb_round
#define llround prpl_emb_llround
#define fmod prpl_emb_fmod
#define sqrt prpl_emb_sqrt
#define pow prpl_emb_pow
#define sin prpl_emb_sin
#define cos prpl_emb_cos

#define prpl_emb_vsnprintf prpl_fs_vsnprintf
static int prpl_emb_snprintf(char *buf, size_t cap, const char *fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    int r = prpl_emb_vsnprintf(buf, cap, fmt, ap);
    va_end(ap);
    return r;
}
static void prpl_emb_write(FILE *f, const char *s, size_t n) {
    if (g_prpl_emb_exited)
        return;
    char *dst = (f == stderr) ? g_prpl_emb_err : g_prpl_emb_out;
    uint32_t *len = (f == stderr) ? &g_prpl_emb_err_len : &g_prpl_emb_out_len;
    uint32_t cap = (f == stderr) ? PRPL_EMB_ERR_CAP : PRPL_EMB_OUT_CAP;
    for (size_t i = 0; i < n && *len + 1u < cap; ++i)
        dst[(*len)++] = s[i];
    dst[*len] = '\0';
}
static int prpl_emb_vwrite_fmt(FILE *f, const char *fmt, va_list ap) {
    if (g_prpl_emb_exited)
        return 0;
    char *dst = (f == stderr) ? g_prpl_emb_err : g_prpl_emb_out;
    uint32_t *len = (f == stderr) ? &g_prpl_emb_err_len : &g_prpl_emb_out_len;
    uint32_t cap = (f == stderr) ? PRPL_EMB_ERR_CAP : PRPL_EMB_OUT_CAP;
    if (*len + 1u >= cap)
        return 0;
    size_t avail = (size_t)(cap - *len);
    int n = prpl_emb_vsnprintf(dst + *len, avail, fmt, ap);
    if (n > 0) {
        size_t wn = (size_t)n < avail ? (size_t)n : avail - 1u;
        *len += (uint32_t)wn;
        dst[*len] = '\0';
    }
    return n;
}
static int prpl_emb_fprintf(FILE *f, const char *fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    int n = prpl_emb_vwrite_fmt(f, fmt, ap);
    va_end(ap);
    return n;
}
static int prpl_emb_printf(const char *fmt, ...) {
    va_list ap;
    va_start(ap, fmt);
    int n = prpl_emb_vwrite_fmt(stdout, fmt, ap);
    va_end(ap);
    return n;
}
static int prpl_emb_puts(const char *s) {
    prpl_emb_write(stdout, s, prpl_emb_strlen(s));
    prpl_emb_write(stdout, "\n", 1u);
    return 0;
}
static int prpl_emb_fputs(const char *s, FILE *f) {
    prpl_emb_write(f, s, prpl_emb_strlen(s));
    return 0;
}
static int prpl_emb_putchar(int c) {
    char ch = (char)c;
    prpl_emb_write(stdout, &ch, 1u);
    return c;
}
#define vsnprintf prpl_emb_vsnprintf
#define snprintf prpl_emb_snprintf
#define fprintf prpl_emb_fprintf
#define printf prpl_emb_printf
#define puts prpl_emb_puts
#define fputs prpl_emb_fputs
#define putchar prpl_emb_putchar
