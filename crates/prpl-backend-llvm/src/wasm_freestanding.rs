//! Pure-MIT freestanding ISO C11 `tree`-arena shim for `wasm32-unknown-unknown`
//! (`Task 10.1`, `R-BLD-2`).
//!
//! Compiles full `emit_c11` PRPL programs into zero-import standalone WebAssembly
//! binaries that execute natively in any browser via `WebAssembly.instantiate(bytes, {})`.

/// Self-contained freestanding C11 runtime header implementing a 4 MiB `tree` bump
/// arena, captured stdout/stderr buffers, string/sort/math primitives, and `printf`/`snprintf`.
pub const PRPL_WASM_FREESTANDING_PREAMBLE: &str = r#"/* PRPL Pure-MIT Freestanding WebAssembly Runtime (tree backend, zero WASI imports) */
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

typedef struct { int kind; } FILE;
static FILE g_prpl_stdout_f = { 1 };
static FILE g_prpl_stderr_f = { 2 };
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
    for (size_t i = 0; i < n; ++i) p[i] = (uint8_t)c;
    return dst;
}
static void *prpl_fs_memcpy(void *dst, const void *src, size_t n) {
    uint8_t *d = (uint8_t *)dst;
    const uint8_t *s = (const uint8_t *)src;
    for (size_t i = 0; i < n; ++i) d[i] = s[i];
    return dst;
}
static void *prpl_fs_memmove(void *dst, const void *src, size_t n) {
    uint8_t *d = (uint8_t *)dst;
    const uint8_t *s = (const uint8_t *)src;
    if (d < s) {
        for (size_t i = 0; i < n; ++i) d[i] = s[i];
    } else if (d > s) {
        for (size_t i = n; i > 0; --i) d[i - 1] = s[i - 1];
    }
    return dst;
}
static int prpl_fs_memcmp(const void *a, const void *b, size_t n) {
    const uint8_t *pa = (const uint8_t *)a;
    const uint8_t *pb = (const uint8_t *)b;
    for (size_t i = 0; i < n; ++i) {
        if (pa[i] != pb[i]) return (int)pa[i] - (int)pb[i];
    }
    return 0;
}
#define memset prpl_fs_memset
#define memcpy prpl_fs_memcpy
#define memmove prpl_fs_memmove
#define memcmp prpl_fs_memcmp

static bool prpl_wasm_ensure_heap(size_t min_cap) {
    if (min_cap > (size_t)PRPL_WASM_MAX_HEAP_BYTES) return false;
    if (g_prpl_wasm_heap_cap >= min_cap) return true;
    size_t want_extra = min_cap - g_prpl_wasm_heap_cap;
    size_t pages = (want_extra + 65535u) / 65536u;
    if (pages < 4u) pages = 4u;
    size_t old_pages = (size_t)__builtin_wasm_memory_grow(0, pages);
    if (old_pages == (size_t)-1) return false;
    if (!g_prpl_wasm_heap_base) {
        g_prpl_wasm_heap_base = (uint8_t *)(uintptr_t)(old_pages * 65536u);
    }
    g_prpl_wasm_heap_cap += pages * 65536u;
    return true;
}

static void *malloc(size_t n) {
    size_t req = (n == 0u ? 1u : n);
    if (req > (size_t)PRPL_WASM_MAX_HEAP_BYTES || req > SIZE_MAX - 16u) return NULL;
    size_t need = (req + 7u) & ~(size_t)7u;
    if (need > (size_t)PRPL_WASM_MAX_HEAP_BYTES - 8u) return NULL;
    if (g_prpl_wasm_arena_pos > (size_t)PRPL_WASM_MAX_HEAP_BYTES - need - 8u) return NULL;
    size_t end_pos = g_prpl_wasm_arena_pos + need + 8u;
    if (!prpl_wasm_ensure_heap(end_pos)) return NULL;
    uint64_t *hdr = (uint64_t *)(void *)(g_prpl_wasm_heap_base + g_prpl_wasm_arena_pos);
    *hdr = (uint64_t)need;
    void *ptr = (void *)(g_prpl_wasm_heap_base + g_prpl_wasm_arena_pos + 8u);
    g_prpl_wasm_arena_pos = end_pos;
    return ptr;
}
static void *calloc(size_t cnt, size_t sz) {
    if (cnt != 0u && sz > SIZE_MAX / cnt) return NULL;
    size_t total = cnt * sz;
    void *p = malloc(total);
    if (p) prpl_fs_memset(p, 0, total);
    return p;
}
static void *realloc(void *ptr, size_t n) {
    if (!ptr) return malloc(n);
    uint64_t old_sz_u64 = *(((uint64_t *)ptr) - 1);
    size_t old_sz = (size_t)old_sz_u64;
    if (n <= old_sz) return ptr;
    void *np = malloc(n);
    if (!np) return NULL;
    prpl_fs_memcpy(np, ptr, old_sz);
    return np;
}
static void free(void *ptr) { (void)ptr; }
static int atexit(void (*fn)(void)) { (void)fn; return 0; }
static char *getenv(const char *name) { (void)name; return NULL; }
_Noreturn static void exit(int code) {
    if (!g_prpl_exited) {
        g_prpl_exit_code = (int32_t)code;
        g_prpl_exited = true;
    }
    __builtin_trap();
}

static size_t strlen(const char *s) {
    size_t n = 0;
    while (s && s[n] != '\0') ++n;
    return n;
}
static int strcmp(const char *a, const char *b) {
    while (*a && *a == *b) { ++a; ++b; }
    return (int)(unsigned char)*a - (int)(unsigned char)*b;
}
static int strncmp(const char *a, const char *b, size_t n) {
    for (size_t i = 0; i < n; ++i) {
        if (a[i] != b[i] || a[i] == '\0') return (int)(unsigned char)a[i] - (int)(unsigned char)b[i];
    }
    return 0;
}
static char *strchr(const char *s, int c) {
    while (*s) {
        if (*s == (char)c) return (char *)s;
        ++s;
    }
    return c == 0 ? (char *)s : NULL;
}
static char *strstr(const char *hay, const char *needle) {
    if (!*needle) return (char *)hay;
    size_t nl = strlen(needle);
    for (const char *p = hay; *p; ++p) {
        if (strncmp(p, needle, nl) == 0) return (char *)p;
    }
    return NULL;
}
static int64_t strtoll(const char *s, char **endp, int base) {
    while (*s == ' ' || *s == '\t' || *s == '\n' || *s == '\r') ++s;
    bool neg = false;
    if (*s == '-') { neg = true; ++s; } else if (*s == '+') { ++s; }
    if (base == 0) {
        if (s[0] == '0' && (s[1] == 'x' || s[1] == 'X')) { base = 16; s += 2; }
        else base = 10;
    }
    uint64_t acc = 0;
    while (*s) {
        int d = -1;
        if (*s >= '0' && *s <= '9') d = *s - '0';
        else if (*s >= 'a' && *s <= 'f') d = 10 + (*s - 'a');
        else if (*s >= 'A' && *s <= 'F') d = 10 + (*s - 'A');
        if (d < 0 || d >= base) break;
        acc = acc * (uint64_t)base + (uint64_t)d;
        ++s;
    }
    if (endp) *endp = (char *)s;
    return neg ? -(int64_t)acc : (int64_t)acc;
}
static long strtol(const char *s, char **endp, int base) {
    return (long)strtoll(s, endp, base);
}
static double strtod(const char *s, char **endp) {
    while (*s == ' ' || *s == '\t' || *s == '\n' || *s == '\r') ++s;
    bool neg = false;
    if (*s == '-') { neg = true; ++s; } else if (*s == '+') { ++s; }
    uint64_t mant = 0;
    int digs = 0;
    int exp10 = 0;
    while (*s >= '0' && *s <= '9') {
        if (digs < 18) { mant = mant * 10u + (uint64_t)(*s - '0'); ++digs; }
        else { ++exp10; }
        ++s;
    }
    if (*s == '.') {
        ++s;
        while (*s >= '0' && *s <= '9') {
            if (digs < 18) { mant = mant * 10u + (uint64_t)(*s - '0'); ++digs; --exp10; }
            ++s;
        }
    }
    if (*s == 'e' || *s == 'E') {
        ++s;
        bool eneg = false;
        if (*s == '-') { eneg = true; ++s; } else if (*s == '+') { ++s; }
        int ev = 0;
        while (*s >= '0' && *s <= '9') {
            if (ev < 400) ev = ev * 10 + (*s - '0');
            ++s;
        }
        exp10 += eneg ? -ev : ev;
    }
    if (exp10 > 400) exp10 = 400;
    if (exp10 < -400) exp10 = -400;
    double val = (double)mant;
    int eabs = exp10 < 0 ? -exp10 : exp10;
    double p10 = 1.0, b10 = 10.0;
    while (eabs > 0) {
        if (eabs & 1) p10 *= b10;
        b10 *= b10;
        eabs >>= 1;
    }
    if (exp10 > 0) val *= p10;
    else if (exp10 < 0) val /= p10;
    if (endp) *endp = (char *)s;
    return neg ? -val : val;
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
    if (size == 0u || nmemb < 2u) return;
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
    if (isnan(x) || isinf(x) || fabs(x) >= 4503599627370496.0) return x;
    int64_t t = (int64_t)x;
    return (double)t > x ? (double)(t - 1) : (double)t;
}
static double ceil(double x) {
    if (isnan(x) || isinf(x) || fabs(x) >= 4503599627370496.0) return x;
    int64_t t = (int64_t)x;
    return (double)t < x ? (double)(t + 1) : (double)t;
}
static double round(double x) { return x >= 0.0 ? floor(x + 0.5) : ceil(x - 0.5); }
static long long llround(double x) { return (long long)round(x); }
static double fmod(double a, double b) {
    if (b == 0.0 || isnan(a) || isnan(b)) return 0.0 / 0.0;
    double q = a / b;
    double trunc_q = (q >= 0.0) ? floor(q) : ceil(q);
    return a - trunc_q * b;
}
static double sqrt(double x) {
    if (x < 0.0) return 0.0 / 0.0;
    if (x == 0.0 || isnan(x) || isinf(x)) return x;
    double g = x >= 1.0 ? x : 1.0;
    for (int i = 0; i < 64; ++i) g = 0.5 * (g + x / g);
    return g;
}
static double prpl_fs_exp(double x) {
    double sum = 1.0, term = 1.0;
    for (int i = 1; i < 40; ++i) {
        term *= x / (double)i;
        sum += term;
        if (fabs(term) < 1e-16) break;
    }
    return sum;
}
static double prpl_fs_log(double x) {
    if (x <= 0.0) return x == 0.0 ? -1.0 / 0.0 : 0.0 / 0.0;
    int k = 0;
    while (x >= 2.0) { x *= 0.5; ++k; }
    while (x < 1.0) { x *= 2.0; --k; }
    double y = (x - 1.0) / (x + 1.0);
    double y2 = y * y, acc = 0.0, num = y;
    for (int i = 1; i < 40; i += 2) {
        acc += num / (double)i;
        num *= y2;
    }
    return 2.0 * acc + (double)k * 0.69314718055994530942;
}
static double pow(double a, double b) {
    if (b == 0.0) return 1.0;
    if (a == 0.0) return b > 0.0 ? 0.0 : 1.0 / 0.0;
    int64_t bi = (int64_t)b;
    if ((double)bi == b) {
        bool neg = bi < 0;
        uint64_t e = neg ? (uint64_t)(-bi) : (uint64_t)bi;
        double acc = 1.0, base = a;
        while (e > 0) {
            if (e & 1u) acc *= base;
            base *= base;
            e >>= 1;
        }
        return neg ? 1.0 / acc : acc;
    }
    if (a < 0.0) return 0.0 / 0.0;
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

static void prpl_fmt_ch(char *buf, size_t cap, size_t *pos, char ch) {
    if (*pos + 1 < cap) buf[*pos] = ch;
    (*pos)++;
}
static void prpl_fmt_str(char *buf, size_t cap, size_t *pos, const char *s, int max_len) {
    if (!s) s = "(null)";
    for (int i = 0; s[i] && (max_len < 0 || i < max_len); ++i) {
        prpl_fmt_ch(buf, cap, pos, s[i]);
    }
}
static void prpl_fmt_u64(char *buf, size_t cap, size_t *pos, uint64_t v, unsigned base, bool upper, int width, bool zero_pad) {
    char tmp[32];
    int n = 0;
    const char *digs = upper ? "0123456789ABCDEF" : "0123456789abcdef";
    if (v == 0) tmp[n++] = '0';
    while (v > 0) { tmp[n++] = digs[v % base]; v /= base; }
    for (int i = n; i < width; ++i) prpl_fmt_ch(buf, cap, pos, zero_pad ? '0' : ' ');
    while (n > 0) prpl_fmt_ch(buf, cap, pos, tmp[--n]);
}
static void prpl_fmt_f64(char *buf, size_t cap, size_t *pos, double v, int prec, bool is_g) {
    if (isnan(v)) { prpl_fmt_str(buf, cap, pos, "nan", -1); return; }
    if (v < 0.0) { prpl_fmt_ch(buf, cap, pos, '-'); v = -v; }
    if (isinf(v)) { prpl_fmt_str(buf, cap, pos, "inf", -1); return; }
    int p = prec >= 0 ? prec : 6;
    uint64_t ip = (uint64_t)v;
    int frac_digits = p;
    if (is_g) {
        int idigs = 0;
        uint64_t tmp = ip;
        while (tmp > 0) { ++idigs; tmp /= 10u; }
        frac_digits = p > idigs ? (p - idigs) : 0;
    }
    if (frac_digits > 17) frac_digits = 17;
    double rem = v - (double)ip;
    uint64_t scale = 1;
    for (int i = 0; i < frac_digits; ++i) scale *= 10u;
    uint64_t fp = (uint64_t)(rem * (double)scale + 0.5);
    if (fp >= scale) { ip += 1u; fp -= scale; }
    prpl_fmt_u64(buf, cap, pos, ip, 10u, false, 0, false);
    if (frac_digits == 0) return;
    char fbuf[20];
    for (int i = frac_digits - 1; i >= 0; --i) { fbuf[i] = (char)('0' + (fp % 10u)); fp /= 10u; }
    int flen = frac_digits;
    if (is_g) {
        while (flen > 0 && fbuf[flen - 1] == '0') --flen;
        if (flen == 0) return;
    }
    prpl_fmt_ch(buf, cap, pos, '.');
    for (int i = 0; i < flen; ++i) prpl_fmt_ch(buf, cap, pos, fbuf[i]);
}
static int vsnprintf(char *buf, size_t cap, const char *fmt, va_list ap) {
    size_t pos = 0;
    for (const char *p = fmt; *p; ++p) {
        if (*p != '%') { prpl_fmt_ch(buf, cap, &pos, *p); continue; }
        ++p;
        bool zero_pad = false;
        if (*p == '0') { zero_pad = true; ++p; }
        int width = 0;
        while (*p >= '0' && *p <= '9') { width = width * 10 + (*p - '0'); ++p; }
        int prec = -1;
        if (*p == '.') {
            ++p;
            if (*p == '*') { prec = va_arg(ap, int); ++p; }
            else { prec = 0; while (*p >= '0' && *p <= '9') { prec = prec * 10 + (*p - '0'); ++p; } }
        }
        int longs = 0;
        bool is_size = false;
        while (*p == 'l' || *p == 'z') {
            if (*p == 'z') is_size = true;
            else longs += 1;
            ++p;
        }
        if (*p == '%') { prpl_fmt_ch(buf, cap, &pos, '%'); }
        else if (*p == 'c') { prpl_fmt_ch(buf, cap, &pos, (char)va_arg(ap, int)); }
        else if (*p == 's') { prpl_fmt_str(buf, cap, &pos, va_arg(ap, const char *), prec); }
        else if (*p == 'd' || *p == 'i') {
            int64_t v = is_size ? (int64_t)va_arg(ap, ptrdiff_t) : (longs >= 2 ? va_arg(ap, long long) : (longs == 1 ? (int64_t)va_arg(ap, long) : (int64_t)va_arg(ap, int)));
            if (v < 0) { prpl_fmt_ch(buf, cap, &pos, '-'); prpl_fmt_u64(buf, cap, &pos, (uint64_t)(-(v + 1)) + 1u, 10u, false, width > 0 ? width - 1 : 0, zero_pad); }
            else { prpl_fmt_u64(buf, cap, &pos, (uint64_t)v, 10u, false, width, zero_pad); }
        } else if (*p == 'u' || *p == 'x' || *p == 'X') {
            uint64_t v = is_size ? (uint64_t)va_arg(ap, size_t) : (longs >= 2 ? va_arg(ap, unsigned long long) : (longs == 1 ? (uint64_t)va_arg(ap, unsigned long) : (uint64_t)va_arg(ap, unsigned int)));
            prpl_fmt_u64(buf, cap, &pos, v, (*p == 'u' ? 10u : 16u), (*p == 'X'), width, zero_pad);
        } else if (*p == 'f' || *p == 'g' || *p == 'G') {
            prpl_fmt_f64(buf, cap, &pos, va_arg(ap, double), prec, *p != 'f');
        } else if (*p == '\0') { break; }
    }
    if (cap > 0) buf[pos < cap ? pos : cap - 1] = '\0';
    return (int)pos;
}
static int snprintf(char *buf, size_t cap, const char *fmt, ...) {
    va_list ap; va_start(ap, fmt);
    int r = vsnprintf(buf, cap, fmt, ap);
    va_end(ap);
    return r;
}
static void prpl_write_stream(FILE *f, const char *s, size_t n) {
    if (g_prpl_exited) return;
    char *dst = (f == stderr) ? g_prpl_err_buf : g_prpl_out_buf;
    uint32_t *len = (f == stderr) ? &g_prpl_err_len : &g_prpl_out_len;
    uint32_t cap = (f == stderr) ? PRPL_WASM_ERR_CAP : PRPL_WASM_OUT_CAP;
    for (size_t i = 0; i < n && *len + 1 < cap; ++i) dst[(*len)++] = s[i];
    dst[*len] = '\0';
}
static int fprintf(FILE *f, const char *fmt, ...) {
    char tmp[4096];
    va_list ap; va_start(ap, fmt);
    int n = vsnprintf(tmp, sizeof(tmp), fmt, ap);
    va_end(ap);
    size_t wn = (size_t)n < sizeof(tmp) ? (size_t)n : sizeof(tmp) - 1;
    prpl_write_stream(f, tmp, wn);
    return n;
}
static int printf(const char *fmt, ...) {
    char tmp[4096];
    va_list ap; va_start(ap, fmt);
    int n = vsnprintf(tmp, sizeof(tmp), fmt, ap);
    va_end(ap);
    size_t wn = (size_t)n < sizeof(tmp) ? (size_t)n : sizeof(tmp) - 1;
    prpl_write_stream(stdout, tmp, wn);
    return n;
}
static int puts(const char *s) { prpl_write_stream(stdout, s, strlen(s)); prpl_write_stream(stdout, "\n", 1); return 0; }
static int fputs(const char *s, FILE *f) { prpl_write_stream(f, s, strlen(s)); return 0; }
static int putchar(int c) { char ch = (char)c; prpl_write_stream(stdout, &ch, 1); return c; }
static int fflush(FILE *f) { (void)f; return 0; }
"#;

/// Appended after the emitted C11 program in freestanding browser mode to export
/// `prpl_main` and captured stdout/stderr buffer accessors.
pub const PRPL_WASM_FREESTANDING_EXPORTS: &str = r"
const char *prpl_stdout_ptr(void) { return g_prpl_out_buf; }
uint32_t prpl_stdout_len(void) { return g_prpl_out_len; }
const char *prpl_stderr_ptr(void) { return g_prpl_err_buf; }
uint32_t prpl_stderr_len(void) { return g_prpl_err_len; }
int32_t prpl_exit_code(void) { return g_prpl_exit_code; }

int32_t prpl_main(void) {
    g_prpl_wasm_arena_pos = 0;
#ifdef PRPL_VAL_RUNTIME_DEFINED
    prpl_val_rt_reset_all();
#endif
    g_prpl_fault_hook = NULL;
    g_prpl_out_len = 0;
    g_prpl_out_buf[0] = '\0';
    g_prpl_err_len = 0;
    g_prpl_err_buf[0] = '\0';
    g_prpl_exit_code = 0;
    g_prpl_exited = false;
    int rc = prpl_user_main();
    return g_prpl_exited ? g_prpl_exit_code : (int32_t)rc;
}
";

/// Rewrite `int main(...)` in generated C11 into `static int prpl_user_main(void)` and
/// wrap with the freestanding `tree`-arena preamble & exported browser entry points.
pub fn wrap_freestanding_c11(emitted_c: &str) -> String {
    let renamed = emitted_c
        .replace(
            "int main(int _c_argc, char **_c_argv) {",
            "static int prpl_user_main(void) {\n    int _c_argc = 1; char *_c_argv_buf[2] = {\"prpl\", NULL}; char **_c_argv = _c_argv_buf;",
        )
        .replace("int main(void) {", "static int prpl_user_main(void) {");
    let mut out = String::with_capacity(
        PRPL_WASM_FREESTANDING_PREAMBLE.len()
            + renamed.len()
            + PRPL_WASM_FREESTANDING_EXPORTS.len()
            + 32,
    );
    out.push_str(PRPL_WASM_FREESTANDING_PREAMBLE);
    out.push('\n');
    out.push_str(&renamed);
    out.push('\n');
    out.push_str(PRPL_WASM_FREESTANDING_EXPORTS);
    out
}
