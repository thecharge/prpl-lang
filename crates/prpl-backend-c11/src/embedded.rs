//! `--profile embedded`: `no_std` freestanding C11 backend via `zig cc` (`Task 10.2`, `R-BLD-3`).
//!
//! Guarantees:
//! - Compiles real PRPL programs (`emit_c11`) against a pure-C11 `no_std` runtime
//! - `fixed_slab` static memory only (zero `malloc`/`free`, zero spill, zero threads)
//! - Zero OS syscalls (verified via `nm -u` undefined symbol audit)
//! - Static ring-buffer telemetry (`prpl_telemetry_ring`)
//! - Targets ARM Cortex-M4 (`thumb-freestanding-eabi`), RISC-V 32 (`riscv32-freestanding-none`),
//!   and QEMU-runnable ARM / RISC-V targets (`arm-linux-musleabihf`, `riscv64-linux-musl`)

use crate::emit_c11;
use prpl_pir::{PirExpr, PirModule, PirStmt, pir_verify};
use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::fs;
use std::path::Path;
use std::process::Command;

/// Supported bare-metal embedded MCU architectures (`R-BLD-3`).
///
/// Covers Raspberry Pi RP2040 (`ArmCortexM0Plus`), STM32F4 (`ArmCortexM4`),
/// STM32H7 (`ArmCortexM7`), Espressif ESP32-C3 & WCH CH32V003 (`Riscv32Imc`),
/// and Espressif ESP32-C6 & WCH CH32V307 (`Riscv32Imac`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmbeddedArch {
    /// ARM Cortex-M0+ (Raspberry Pi RP2040, STM32G0).
    ArmCortexM0Plus,
    /// ARM Cortex-M4 (STM32F4, nRF52).
    ArmCortexM4,
    /// ARM Cortex-M7 (STM32H7, Teensy 4).
    ArmCortexM7,
    /// RISC-V 32-bit EC (WCH CH32V003 — 16 GPRs, no M extension, 2 KB SRAM).
    Riscv32Ec,
    /// RISC-V 32-bit IMC (Espressif ESP32-C3, WCH CH32V203).
    Riscv32Imc,
    /// RISC-V 32-bit IMAC (Espressif ESP32-C6, WCH CH32V307).
    Riscv32Imac,
}

impl EmbeddedArch {
    /// Parse an explicit `--mcu` or `--arch` preset name into a bare-metal [`EmbeddedArch`].
    pub fn from_mcu_name(name: &str) -> Option<Self> {
        match name.to_ascii_lowercase().as_str() {
            "rp2040" | "cortex-m0" | "cortex-m0plus" | "thumbv6m" | "stm32g0" => {
                Some(Self::ArmCortexM0Plus)
            }
            "stm32" | "stm32f4" | "cortex-m4" | "arm" | "thumbv7em" => Some(Self::ArmCortexM4),
            "stm32h7" | "cortex-m7" => Some(Self::ArmCortexM7),
            "ch32v003" | "riscv32ec" => Some(Self::Riscv32Ec),
            "esp32c3" | "esp32-c3" | "ch32v203" | "wch" | "riscv32imc" => Some(Self::Riscv32Imc),
            "esp32c6" | "esp32-c6" | "ch32v307" | "riscv32" | "riscv32imac" => {
                Some(Self::Riscv32Imac)
            }
            _ => None,
        }
    }

    /// Recommended default static `fixed_slab` RAM size for this MCU family.
    pub const fn default_slab_bytes(self) -> usize {
        match self {
            Self::Riscv32Ec => 1024,
            Self::ArmCortexM0Plus | Self::Riscv32Imc => 16 * 1024,
            Self::ArmCortexM4 | Self::Riscv32Imac => 32 * 1024,
            Self::ArmCortexM7 => 64 * 1024,
        }
    }

    /// Canonical `zig cc -target` triple for bare-metal compilation.
    pub const fn zig_target(self) -> &'static str {
        match self {
            Self::ArmCortexM0Plus | Self::ArmCortexM4 | Self::ArmCortexM7 => {
                "thumb-freestanding-eabi"
            }
            Self::Riscv32Ec | Self::Riscv32Imc | Self::Riscv32Imac => "riscv32-freestanding-none",
        }
    }

    const fn cpu_flag(self) -> &'static str {
        match self {
            Self::ArmCortexM0Plus => "-mcpu=cortex_m0plus",
            Self::ArmCortexM4 => "-mcpu=cortex_m4",
            Self::ArmCortexM7 => "-mcpu=cortex_m7",
            Self::Riscv32Ec => "-mcpu=generic_rv32+e+c",
            Self::Riscv32Imc => "-mcpu=generic_rv32+m+c",
            Self::Riscv32Imac => "-mcpu=generic_rv32+m+a+c",
        }
    }

    const fn extra_abi_flag(self) -> Option<&'static str> {
        match self {
            Self::Riscv32Ec => Some("-mabi=ilp32e"),
            _ => None,
        }
    }
}

/// Verification report for a compiled `no_std` embedded object file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct EmbeddedBuildReport {
    /// Target architecture label.
    pub target: &'static str,
    /// Compiled object size in bytes.
    pub object_bytes: usize,
    /// Configured `fixed_slab` capacity in bytes.
    pub slab_bytes: usize,
    /// Undefined OS/syscall/heap symbols found (must be empty).
    pub forbidden_symbols: Vec<String>,
    /// All undefined symbols reported by `nm -u` (compiler intrinsics only).
    pub undefined_symbols: Vec<String>,
}

const EMBEDDED_NO_STD_RUNTIME: &str = r#"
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

typedef struct { int kind; } FILE;
static FILE g_prpl_emb_stdout_f = { 1 };
static FILE g_prpl_emb_stderr_f = { 2 };
#define stdout (&g_prpl_emb_stdout_f)
#define stderr (&g_prpl_emb_stderr_f)

typedef struct {
    uint32_t span_id;
    uint32_t seq;
    uint32_t slab_used;
} prpl_ring_event_t;

static _Alignas(8) uint8_t prpl_fixed_slab[PRPL_EMBEDDED_SLAB_BYTES];
static size_t prpl_slab_offset = 0u;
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
    for (size_t i = 0; i < n; ++i) p[i] = (uint8_t)c;
    return dst;
}
static void *prpl_emb_memcpy(void *dst, const void *src, size_t n) {
    uint8_t *d = (uint8_t *)dst;
    const uint8_t *s = (const uint8_t *)src;
    for (size_t i = 0; i < n; ++i) d[i] = s[i];
    return dst;
}
static void *prpl_emb_memmove(void *dst, const void *src, size_t n) {
    uint8_t *d = (uint8_t *)dst;
    const uint8_t *s = (const uint8_t *)src;
    if (d < s) {
        for (size_t i = 0; i < n; ++i) d[i] = s[i];
    } else if (d > s) {
        for (size_t i = n; i > 0; --i) d[i - 1] = s[i - 1];
    }
    return dst;
}
static int prpl_emb_memcmp(const void *a, const void *b, size_t n) {
    const uint8_t *pa = (const uint8_t *)a;
    const uint8_t *pb = (const uint8_t *)b;
    for (size_t i = 0; i < n; ++i) {
        if (pa[i] != pb[i]) return (int)pa[i] - (int)pb[i];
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
    prpl_telemetry_ring[idx].slab_used = (uint32_t)prpl_slab_offset;
    prpl_ring_head += 1u;
}
uint32_t prpl_telemetry_count(void) { return prpl_ring_head; }
bool prpl_telemetry_read(uint32_t idx, prpl_ring_event_t *out) {
    if (!out || idx >= prpl_ring_head) return false;
    uint32_t oldest = prpl_ring_head > PRPL_EMBEDDED_RING_LEN ? (prpl_ring_head - PRPL_EMBEDDED_RING_LEN) : 0u;
    if (idx < oldest) return false;
    *out = prpl_telemetry_ring[idx & (PRPL_EMBEDDED_RING_LEN - 1u)];
    return true;
}
size_t prpl_slab_used_bytes(void) { return prpl_slab_offset; }
size_t prpl_slab_cap_bytes(void) { return (size_t)PRPL_EMBEDDED_SLAB_BYTES; }
void prpl_emb_set_trap_hook(void (*hook)(int32_t code)) { g_prpl_emb_trap_hook = hook; }

void *prpl_fixed_slab_alloc(size_t n) {
    size_t req = (n == 0u) ? 1u : n;
    if (req > (size_t)PRPL_EMBEDDED_SLAB_BYTES || req > SIZE_MAX - 16u) return NULL;
    size_t aligned = (req + 7u) & ~((size_t)7u);
    if (aligned > (size_t)PRPL_EMBEDDED_SLAB_BYTES - 8u) return NULL;
    if (prpl_slab_offset > (size_t)PRPL_EMBEDDED_SLAB_BYTES - aligned - 8u) return NULL;
    uint64_t *hdr = (uint64_t *)(void *)(prpl_fixed_slab + prpl_slab_offset);
    *hdr = (uint64_t)aligned;
    void *p = (void *)(prpl_fixed_slab + prpl_slab_offset + 8u);
    prpl_slab_offset += aligned + 8u;
    return p;
}
void prpl_fixed_slab_reset(void) {
#ifdef PRPL_SPILL_FORBID
    volatile uint8_t *vp = (volatile uint8_t *)prpl_fixed_slab;
    for (size_t i = 0u; i < prpl_slab_offset; ++i) vp[i] = 0u;
#endif
    prpl_slab_offset = 0u;
}

static void *prpl_emb_malloc(size_t n) { return prpl_fixed_slab_alloc(n); }
static void *prpl_emb_calloc(size_t cnt, size_t sz) {
    if (cnt != 0u && sz > SIZE_MAX / cnt) return NULL;
    size_t total = cnt * sz;
    void *p = prpl_fixed_slab_alloc(total);
    if (p) prpl_emb_memset(p, 0, total);
    return p;
}
static void *prpl_emb_realloc(void *ptr, size_t n) {
    if (!ptr) return prpl_fixed_slab_alloc(n);
    uint64_t old_sz_u64 = *(((uint64_t *)ptr) - 1);
    size_t old_sz = (size_t)old_sz_u64;
    if (n <= old_sz) return ptr;
    void *np = prpl_fixed_slab_alloc(n);
    if (!np) return NULL;
    prpl_emb_memcpy(np, ptr, old_sz);
    return np;
}
static void prpl_emb_free(void *ptr) { (void)ptr; }
static int prpl_emb_atexit(void (*fn)(void)) { (void)fn; return 0; }
static char *prpl_emb_getenv(const char *name) { (void)name; return NULL; }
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
    while (s && s[n] != '\0') ++n;
    return n;
}
static int prpl_emb_strcmp(const char *a, const char *b) {
    while (*a && *a == *b) { ++a; ++b; }
    return (int)(unsigned char)*a - (int)(unsigned char)*b;
}
static int prpl_emb_strncmp(const char *a, const char *b, size_t n) {
    for (size_t i = 0; i < n; ++i) {
        if (a[i] != b[i] || a[i] == '\0') return (int)(unsigned char)a[i] - (int)(unsigned char)b[i];
    }
    return 0;
}
static char *prpl_emb_strchr(const char *s, int c) {
    while (*s) {
        if (*s == (char)c) return (char *)s;
        ++s;
    }
    return c == 0 ? (char *)s : NULL;
}
static char *prpl_emb_strstr(const char *hay, const char *needle) {
    if (!*needle) return (char *)hay;
    size_t nl = prpl_emb_strlen(needle);
    for (const char *p = hay; *p; ++p) {
        if (prpl_emb_strncmp(p, needle, nl) == 0) return (char *)p;
    }
    return NULL;
}
static int64_t prpl_emb_strtoll(const char *s, char **endp, int base) {
    while (*s == ' ' || *s == '\t' || *s == '\n' || *s == '\r') ++s;
    bool neg = false;
    if (*s == '-') { neg = true; ++s; } else if (*s == '+') { ++s; }
    if (base == 0) base = 10;
    uint64_t acc = 0u;
    while (*s >= '0' && *s <= '9') { acc = acc * (uint64_t)base + (uint64_t)(*s - '0'); ++s; }
    if (endp) *endp = (char *)s;
    return neg ? -(int64_t)acc : (int64_t)acc;
}
static long prpl_emb_strtol(const char *s, char **endp, int base) {
    return (long)prpl_emb_strtoll(s, endp, base);
}
static double prpl_emb_strtod(const char *s, char **endp) {
    while (*s == ' ' || *s == '\t' || *s == '\n' || *s == '\r') ++s;
    bool neg = false;
    if (*s == '-') { neg = true; ++s; } else if (*s == '+') { ++s; }
    double val = 0.0;
    while (*s >= '0' && *s <= '9') { val = val * 10.0 + (double)(*s - '0'); ++s; }
    if (*s == '.') {
        ++s;
        double scale = 1.0;
        while (*s >= '0' && *s <= '9') { scale *= 10.0; val += (double)(*s - '0') / scale; ++s; }
    }
    if (*s == 'e' || *s == 'E') {
        ++s;
        bool eneg = false;
        if (*s == '-') { eneg = true; ++s; } else if (*s == '+') { ++s; }
        int exp = 0;
        while (*s >= '0' && *s <= '9') {
            if (exp < 400) exp = exp * 10 + (*s - '0');
            ++s;
        }
        double factor = 1.0, base10 = 10.0;
        int e = exp;
        while (e > 0) {
            if (e & 1) factor *= base10;
            base10 *= base10;
            e >>= 1;
        }
        val = eneg ? (val / factor) : (val * factor);
    }
    if (endp) *endp = (char *)s;
    return neg ? -val : val;
}
static void prpl_emb_swap_bytes(uint8_t *a, uint8_t *b, size_t n) {
    for (size_t i = 0; i < n; ++i) {
        uint8_t t = a[i];
        a[i] = b[i];
        b[i] = t;
    }
}
static void prpl_emb_qsort(void *base, size_t nmemb, size_t size, int (*cmp)(const void *, const void *)) {
    uint8_t *arr = (uint8_t *)base;
    if (size == 0u || nmemb < 2u) return;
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
#define strstr prpl_emb_strstr
#define strtoll prpl_emb_strtoll
#define strtol prpl_emb_strtol
#define strtod prpl_emb_strtod
#define qsort prpl_emb_qsort

static double prpl_emb_fabs(double x) { return x < 0.0 ? -x : x; }
static int prpl_emb_isnan(double x) { return x != x; }
static int prpl_emb_isinf(double x) { return !prpl_emb_isnan(x) && prpl_emb_isnan(x - x); }
static double prpl_emb_floor(double x) {
    if (prpl_emb_isnan(x) || prpl_emb_isinf(x) || prpl_emb_fabs(x) >= 4503599627370496.0) return x;
    int64_t t = (int64_t)x;
    return (double)t > x ? (double)(t - 1) : (double)t;
}
static double prpl_emb_ceil(double x) {
    if (prpl_emb_isnan(x) || prpl_emb_isinf(x) || prpl_emb_fabs(x) >= 4503599627370496.0) return x;
    int64_t t = (int64_t)x;
    return (double)t < x ? (double)(t + 1) : (double)t;
}
static double prpl_emb_round(double x) { return x >= 0.0 ? prpl_emb_floor(x + 0.5) : prpl_emb_ceil(x - 0.5); }
static long long prpl_emb_llround(double x) { return (long long)prpl_emb_round(x); }
static double prpl_emb_fmod(double a, double b) {
    if (b == 0.0 || prpl_emb_isnan(a) || prpl_emb_isnan(b)) return 0.0 / 0.0;
    double q = a / b;
    double trunc_q = (q >= 0.0) ? prpl_emb_floor(q) : prpl_emb_ceil(q);
    return a - trunc_q * b;
}
static double prpl_emb_sqrt(double x) {
    if (x <= 0.0) return x == 0.0 ? 0.0 : 0.0 / 0.0;
    double g = x >= 1.0 ? x : 1.0;
    for (int i = 0; i < 48; ++i) g = 0.5 * (g + x / g);
    return g;
}
static double prpl_emb_exp(double x) {
    if (x > 709.0) return 1.0 / 0.0;
    if (x < -709.0) return 0.0;
    int k = (int)prpl_emb_floor(x / 0.6931471805599453 + 0.5);
    double r = x - (double)k * 0.6931471805599453;
    double term = 1.0, sum = 1.0;
    for (int i = 1; i < 20; ++i) { term *= r / (double)i; sum += term; }
    double scale = 1.0;
    if (k > 0) { for (int i = 0; i < k; ++i) scale *= 2.0; }
    else if (k < 0) { for (int i = 0; i < -k; ++i) scale *= 0.5; }
    return sum * scale;
}
static double prpl_emb_ln(double x) {
    if (x <= 0.0) return 0.0 / 0.0;
    int k = 0;
    while (x >= 2.0) { x *= 0.5; ++k; }
    while (x < 1.0) { x *= 2.0; --k; }
    double y = (x - 1.0) / (x + 1.0);
    double y2 = y * y, term = y, sum = y;
    for (int i = 3; i <= 25; i += 2) { term *= y2; sum += term / (double)i; }
    return 2.0 * sum + (double)k * 0.6931471805599453;
}
static double prpl_emb_pow(double a, double b) {
    if (b == 0.0) return 1.0;
    double fb = prpl_emb_floor(b);
    if (b == fb && prpl_emb_fabs(b) < 1e9) {
        int64_t e = (int64_t)b;
        double acc = 1.0, base = a;
        uint64_t ue = e < 0 ? (uint64_t)(-e) : (uint64_t)e;
        while (ue > 0u) {
            if (ue & 1u) acc *= base;
            base *= base;
            ue >>= 1u;
        }
        return e < 0 ? 1.0 / acc : acc;
    }
    if (a == 0.0) return b > 0.0 ? 0.0 : 1.0 / 0.0;
    if (a < 0.0) return 0.0 / 0.0;
    return prpl_emb_exp(b * prpl_emb_ln(a));
}
static double prpl_emb_sin(double x) {
    const double two_pi = 6.28318530717958647692;
    const double pi = 3.14159265358979323846;
    x = prpl_emb_fmod(x, two_pi);
    if (x > pi) x -= two_pi;
    if (x < -pi) x += two_pi;
    double term = x, sum = x, x2 = x * x;
    for (int i = 1; i < 14; ++i) {
        term *= -x2 / (double)((2 * i) * (2 * i + 1));
        sum += term;
    }
    return sum;
}
static double prpl_emb_cos(double x) { return prpl_emb_sin(x + 1.5707963267948966); }
#define fabs prpl_emb_fabs
#define isnan prpl_emb_isnan
#define isinf prpl_emb_isinf
#define floor prpl_emb_floor
#define ceil prpl_emb_ceil
#define round prpl_emb_round
#define llround prpl_emb_llround
#define fmod prpl_emb_fmod
#define sqrt prpl_emb_sqrt
#define pow prpl_emb_pow
#define sin prpl_emb_sin
#define cos prpl_emb_cos

static void prpl_efmt_ch(char *buf, size_t cap, size_t *pos, char ch) {
    if (*pos + 1u < cap) buf[*pos] = ch;
    (*pos)++;
}
static void prpl_efmt_str(char *buf, size_t cap, size_t *pos, const char *s, int max_len) {
    if (!s) s = "(null)";
    for (int i = 0; s[i] && (max_len < 0 || i < max_len); ++i) prpl_efmt_ch(buf, cap, pos, s[i]);
}
static void prpl_efmt_u64(char *buf, size_t cap, size_t *pos, uint64_t v, unsigned base, bool upper) {
    char tmp[32];
    int n = 0;
    const char *digs = upper ? "0123456789ABCDEF" : "0123456789abcdef";
    if (v == 0u) tmp[n++] = '0';
    while (v > 0u) { tmp[n++] = digs[v % base]; v /= base; }
    while (n > 0) prpl_efmt_ch(buf, cap, pos, tmp[--n]);
}
static void prpl_efmt_f64(char *buf, size_t cap, size_t *pos, double v, int prec, bool is_g) {
    if (v < 0.0) { prpl_efmt_ch(buf, cap, pos, '-'); v = -v; }
    int p = (prec >= 0 && prec <= 9) ? prec : 6;
    uint64_t ip = (uint64_t)v;
    uint64_t scale = 1u;
    for (int i = 0; i < p; ++i) scale *= 10u;
    uint64_t fp = (uint64_t)((v - (double)ip) * (double)scale + 0.5);
    if (fp >= scale) { ip += 1u; fp -= scale; }
    prpl_efmt_u64(buf, cap, pos, ip, 10u, false);
    if (p == 0) return;
    char fbuf[16];
    for (int i = p - 1; i >= 0; --i) { fbuf[i] = (char)('0' + (fp % 10u)); fp /= 10u; }
    int flen = p;
    if (is_g) {
        while (flen > 0 && fbuf[flen - 1] == '0') --flen;
        if (flen == 0) return;
    }
    prpl_efmt_ch(buf, cap, pos, '.');
    for (int i = 0; i < flen; ++i) prpl_efmt_ch(buf, cap, pos, fbuf[i]);
}
static int prpl_emb_vsnprintf(char *buf, size_t cap, const char *fmt, va_list ap) {
    size_t pos = 0u;
    for (const char *p = fmt; *p; ++p) {
        if (*p != '%') { prpl_efmt_ch(buf, cap, &pos, *p); continue; }
        ++p;
        while (*p >= '0' && *p <= '9') ++p;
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
        if (*p == '%') { prpl_efmt_ch(buf, cap, &pos, '%'); }
        else if (*p == 'c') { prpl_efmt_ch(buf, cap, &pos, (char)va_arg(ap, int)); }
        else if (*p == 's') { prpl_efmt_str(buf, cap, &pos, va_arg(ap, const char *), prec); }
        else if (*p == 'd' || *p == 'i') {
            int64_t v = is_size ? (int64_t)va_arg(ap, ptrdiff_t) : (longs >= 2 ? va_arg(ap, long long) : (longs == 1 ? (int64_t)va_arg(ap, long) : (int64_t)va_arg(ap, int)));
            if (v < 0) { prpl_efmt_ch(buf, cap, &pos, '-'); prpl_efmt_u64(buf, cap, &pos, (uint64_t)(-(v + 1)) + 1u, 10u, false); }
            else { prpl_efmt_u64(buf, cap, &pos, (uint64_t)v, 10u, false); }
        } else if (*p == 'u' || *p == 'x' || *p == 'X') {
            uint64_t v = is_size ? (uint64_t)va_arg(ap, size_t) : (longs >= 2 ? va_arg(ap, unsigned long long) : (longs == 1 ? (uint64_t)va_arg(ap, unsigned long) : (uint64_t)va_arg(ap, unsigned int)));
            prpl_efmt_u64(buf, cap, &pos, v, (*p == 'u' ? 10u : 16u), (*p == 'X'));
        } else if (*p == 'f' || *p == 'g' || *p == 'G') {
            prpl_efmt_f64(buf, cap, &pos, va_arg(ap, double), prec, *p != 'f');
        } else if (*p == '\0') { break; }
    }
    if (cap > 0u) buf[pos < cap ? pos : cap - 1u] = '\0';
    return (int)pos;
}
static int prpl_emb_snprintf(char *buf, size_t cap, const char *fmt, ...) {
    va_list ap; va_start(ap, fmt);
    int r = prpl_emb_vsnprintf(buf, cap, fmt, ap);
    va_end(ap);
    return r;
}
static void prpl_emb_write(FILE *f, const char *s, size_t n) {
    if (g_prpl_emb_exited) return;
    char *dst = (f == stderr) ? g_prpl_emb_err : g_prpl_emb_out;
    uint32_t *len = (f == stderr) ? &g_prpl_emb_err_len : &g_prpl_emb_out_len;
    uint32_t cap = (f == stderr) ? PRPL_EMB_ERR_CAP : PRPL_EMB_OUT_CAP;
    for (size_t i = 0; i < n && *len + 1u < cap; ++i) dst[(*len)++] = s[i];
    dst[*len] = '\0';
}
static int prpl_emb_fprintf(FILE *f, const char *fmt, ...) {
    char tmp[512];
    va_list ap; va_start(ap, fmt);
    int n = prpl_emb_vsnprintf(tmp, sizeof(tmp), fmt, ap);
    va_end(ap);
    size_t wn = (size_t)n < sizeof(tmp) ? (size_t)n : sizeof(tmp) - 1u;
    prpl_emb_write(f, tmp, wn);
    return n;
}
static int prpl_emb_printf(const char *fmt, ...) {
    char tmp[512];
    va_list ap; va_start(ap, fmt);
    int n = prpl_emb_vsnprintf(tmp, sizeof(tmp), fmt, ap);
    va_end(ap);
    size_t wn = (size_t)n < sizeof(tmp) ? (size_t)n : sizeof(tmp) - 1u;
    prpl_emb_write(stdout, tmp, wn);
    return n;
}
static int prpl_emb_puts(const char *s) { prpl_emb_write(stdout, s, prpl_emb_strlen(s)); prpl_emb_write(stdout, "\n", 1u); return 0; }
static int prpl_emb_fputs(const char *s, FILE *f) { prpl_emb_write(f, s, prpl_emb_strlen(s)); return 0; }
static int prpl_emb_putchar(int c) { char ch = (char)c; prpl_emb_write(stdout, &ch, 1u); return c; }
#define vsnprintf prpl_emb_vsnprintf
#define snprintf prpl_emb_snprintf
#define fprintf prpl_emb_fprintf
#define printf prpl_emb_printf
#define puts prpl_emb_puts
#define fputs prpl_emb_fputs
#define putchar prpl_emb_putchar
"#;

const EMBEDDED_NO_STD_EXPORTS: &str = r"
const char *prpl_emb_stdout_ptr(void) { return g_prpl_emb_out; }
uint32_t prpl_emb_stdout_len(void) { return g_prpl_emb_out_len; }
const char *prpl_emb_stderr_ptr(void) { return g_prpl_emb_err; }
uint32_t prpl_emb_stderr_len(void) { return g_prpl_emb_err_len; }

int32_t prpl_embedded_run(void) {
    prpl_fixed_slab_reset();
#ifdef PRPL_VAL_RUNTIME_DEFINED
    prpl_val_rt_reset_all();
#endif
    g_prpl_fault_hook = NULL;
    prpl_ring_head = 0u;
    g_prpl_emb_out_len = 0u;
    g_prpl_emb_out[0] = '\0';
    g_prpl_emb_err_len = 0u;
    g_prpl_emb_err[0] = '\0';
    g_prpl_emb_exit = 0;
    g_prpl_emb_exited = false;
    prpl_telemetry_emit(1u);
    int rc = prpl_emb_user_main();
    prpl_telemetry_emit(2u);
#ifdef PRPL_SPILL_FORBID
    prpl_fixed_slab_reset();
#endif
    return g_prpl_emb_exited ? g_prpl_emb_exit : (int32_t)rc;
}
";

/// Public C11 ABI header emitted alongside every `--profile embedded` object (`Task 15.1`).
pub const EMBEDDED_C_HEADER: &str = r"/* PRPL Embedded no_std C11 ABI Header */
#ifndef PRPL_EMBEDDED_H
#define PRPL_EMBEDDED_H
#include <stdbool.h>
#include <stddef.h>
#include <stdint.h>

typedef struct {
    uint32_t span_id;
    uint32_t seq;
    uint32_t slab_used;
} prpl_ring_event_t;

int32_t prpl_embedded_run(void);
void prpl_emb_set_trap_hook(void (*hook)(int32_t code));
const char *prpl_emb_stdout_ptr(void);
uint32_t prpl_emb_stdout_len(void);
const char *prpl_emb_stderr_ptr(void);
uint32_t prpl_emb_stderr_len(void);
uint32_t prpl_telemetry_count(void);
bool prpl_telemetry_read(uint32_t idx, prpl_ring_event_t *out);
size_t prpl_slab_used_bytes(void);
size_t prpl_slab_cap_bytes(void);
void prpl_fixed_slab_reset(void);

#endif /* PRPL_EMBEDDED_H */
";

/// Statically verify a PIR module satisfies the `TargetProfile::Embedded` subset (`Task 15.2`):
/// forbids OS I/O builtins (`read`, `write`, `write_csv`, `env`, `sleep`), hosted `std/*` modules
/// (`http`, `db`, `fs`, `os`, `board`, `gpu`, `testing`), parallel `cap` loops, and `@stage`.
pub fn check_embedded_subset(module: &PirModule) -> Result<(), Vec<String>> {
    let mut errs = Vec::new();
    for f in &module.functions {
        if f.stage_name.is_some() {
            errs.push(format!(
                "embedded target forbids distributed @stage on function '{}'",
                f.name
            ));
        }
        check_embedded_stmts(&f.body, &mut errs);
    }
    check_embedded_stmts(&module.main_stmts, &mut errs);
    if errs.is_empty() { Ok(()) } else { Err(errs) }
}

fn check_embedded_stmts(stmts: &[PirStmt], errs: &mut Vec<String>) {
    for s in stmts {
        match s {
            PirStmt::CapFor {
                start, end, body, ..
            } => {
                errs.push("embedded target forbids parallel 'cap' loops (no threads)".to_owned());
                check_embedded_expr(start, errs);
                check_embedded_expr(end, errs);
                check_embedded_stmts(body, errs);
            }
            PirStmt::ForRange {
                start, end, body, ..
            } => {
                check_embedded_expr(start, errs);
                check_embedded_expr(end, errs);
                check_embedded_stmts(body, errs);
            }
            PirStmt::ForEach {
                cap, iter, body, ..
            } => {
                if cap.is_some() {
                    errs.push(
                        "embedded target forbids parallel 'cap' loops (no threads)".to_owned(),
                    );
                }
                check_embedded_expr(iter, errs);
                check_embedded_stmts(body, errs);
            }
            PirStmt::While { cond, body } => {
                check_embedded_expr(cond, errs);
                check_embedded_stmts(body, errs);
            }
            PirStmt::Forever { body }
            | PirStmt::ForRecordList { body, .. }
            | PirStmt::MemLimit { body, .. } => check_embedded_stmts(body, errs),
            PirStmt::LoadCsv { .. } => {
                errs.push("embedded target forbids filesystem CSV loading".to_owned());
            }
            PirStmt::AssignTarget { target, value, .. } => {
                check_embedded_expr(target, errs);
                check_embedded_expr(value, errs);
            }
            PirStmt::Let { value, .. }
            | PirStmt::LetPattern { value, .. }
            | PirStmt::Assign { value, .. }
            | PirStmt::Expr(value)
            | PirStmt::Yield(value)
            | PirStmt::Defer(value)
            | PirStmt::Return(Some(value))
            | PirStmt::Assert { cond: value, .. } => check_embedded_expr(value, errs),
            PirStmt::If {
                cond,
                then_body,
                else_body,
                ..
            } => {
                check_embedded_expr(cond, errs);
                check_embedded_stmts(then_body, errs);
                check_embedded_stmts(else_body, errs);
            }
            PirStmt::Print(parts) => {
                for p in parts {
                    if let prpl_pir::PirPrintPart::Expr(e, _) = p {
                        check_embedded_expr(e, errs);
                    }
                }
            }
            _ => {}
        }
    }
}

fn check_embedded_expr(expr: &PirExpr, errs: &mut Vec<String>) {
    match expr {
        PirExpr::Call { callee, args, .. } => {
            if matches!(
                callee.as_str(),
                "read"
                    | "read_line"
                    | "read_lines"
                    | "read_chunks"
                    | "write"
                    | "write_csv"
                    | "open"
                    | "create"
                    | "now_ns"
                    | "env"
                    | "sleep"
            ) {
                errs.push(format!("embedded target forbids OS builtin '{callee}'"));
            }
            for a in args {
                check_embedded_expr(a, errs);
            }
        }
        PirExpr::MethodCall {
            receiver,
            method,
            args,
            ..
        } => {
            if let PirExpr::Var(m, _) = receiver.as_ref()
                && matches!(
                    m.as_str(),
                    "http" | "db" | "fs" | "os" | "board" | "gpu" | "testing" | "regex"
                )
            {
                errs.push(format!(
                    "embedded target forbids hosted module '{m}.{method}'"
                ));
            }
            check_embedded_expr(receiver, errs);
            for a in args {
                check_embedded_expr(a, errs);
            }
        }
        PirExpr::Binary { left, right, .. }
        | PirExpr::Index {
            base: left,
            index: right,
            ..
        } => {
            check_embedded_expr(left, errs);
            check_embedded_expr(right, errs);
        }
        PirExpr::Unary { expr: inner, .. }
        | PirExpr::As { expr: inner, .. }
        | PirExpr::Is { expr: inner, .. }
        | PirExpr::CheckRange { expr: inner, .. }
        | PirExpr::Spread(inner) => check_embedded_expr(inner, errs),
        PirExpr::OrElse { left, fallback, .. } => {
            check_embedded_expr(left, errs);
            check_embedded_expr(fallback, errs);
        }
        PirExpr::List { items, .. } => {
            for (_, it) in items {
                check_embedded_expr(it, errs);
            }
        }
        PirExpr::Lambda { body, .. } => check_embedded_stmts(body, errs),
        PirExpr::ForExpr(st) => check_embedded_stmts(&[st.as_ref().clone()], errs),
        _ => {}
    }
}

/// Emit pure freestanding `no_std` C11 compiling the actual PRPL module against
/// `fixed_slab` static memory and static ring-buffer telemetry (`R-BLD-3`).
pub fn emit_embedded_c11(module: &PirModule, slab_bytes: usize) -> Result<String, String> {
    pir_verify(module)?;
    if let Err(errs) = check_embedded_subset(module) {
        return Err(errs.join("; "));
    }
    let cap = slab_bytes.max(1024);
    let raw_c = emit_c11(module, None)?;
    let end_marker = "#endif /* PRPL_HOSTED_INCLUDES_END */";
    let stripped = if let Some(start) = raw_c.find("#if !defined(PRPL_WASM_FREESTANDING)")
        && let Some(end_rel) = raw_c[start..].find(end_marker)
    {
        format!(
            "{}{}",
            &raw_c[..start],
            &raw_c[start + end_rel + end_marker.len()..]
        )
    } else {
        raw_c
    };
    let renamed = stripped
        .replace(
            "int main(int _c_argc, char **_c_argv) {",
            "static int prpl_emb_user_main(void) {\n    int _c_argc = 1; char *_c_argv_buf[2] = {\"prpl\", NULL}; char **_c_argv = _c_argv_buf;",
        )
        .replace("int main(void) {", "static int prpl_emb_user_main(void) {");

    let mut out = String::with_capacity(
        EMBEDDED_NO_STD_RUNTIME.len() + renamed.len() + EMBEDDED_NO_STD_EXPORTS.len() + 256,
    );
    out.push_str("/* PRPL --profile embedded (no_std, fixed_slab, zero syscalls) */\n");
    out.push_str("#define PRPL_EMBEDDED_NO_STD 1\n");
    out.push_str("#define PRPL_WASM_NO_FS 1\n");
    let _ = writeln!(out, "#define PRPL_EMBEDDED_SLAB_BYTES {cap}u");
    out.push_str(EMBEDDED_NO_STD_RUNTIME);
    out.push('\n');
    out.push_str(&renamed);
    out.push('\n');
    out.push_str(EMBEDDED_NO_STD_EXPORTS);
    Ok(out)
}

/// Compile freestanding `no_std` C11 to an ELF object for ARM Cortex-M4 or RISC-V 32 via `zig cc`,
/// and run a strict `nm -u` audit confirming zero OS syscalls, libc heap, or thread references.
pub fn compile_embedded_object(
    module: &PirModule,
    arch: EmbeddedArch,
    slab_bytes: usize,
    out_obj: &Path,
) -> Result<EmbeddedBuildReport, String> {
    let cap = slab_bytes.max(1024);
    let c_src = emit_embedded_c11(module, cap)?;
    let c_path = out_obj.with_extension("embedded.c");
    fs::write(&c_path, &c_src).map_err(|e| format!("write embedded c: {e}"))?;

    let mut cmd = Command::new("zig");
    cmd.args([
        "cc",
        "-target",
        arch.zig_target(),
        arch.cpu_flag(),
        "-std=c11",
        "-Wall",
        "-Wextra",
        "-Wno-unused-function",
        "-Werror",
        "-ffreestanding",
        "-fno-builtin",
        "-ffunction-sections",
        "-fdata-sections",
        "-Os",
        "-c",
    ]);
    if let Some(abi) = arch.extra_abi_flag() {
        cmd.arg(abi);
    }
    let out = cmd
        .arg(&c_path)
        .arg("-o")
        .arg(out_obj)
        .output()
        .map_err(|e| format!("invoke zig cc embedded: {e}"))?;
    let _ = fs::remove_file(&c_path);
    if !out.status.success() {
        return Err(format!(
            "embedded compile failed: {}",
            String::from_utf8_lossy(&out.stderr)
        ));
    }

    let obj_bytes = fs::metadata(out_obj)
        .map_err(|e| format!("stat obj: {e}"))?
        .len();
    let allowed_externs: BTreeSet<&str> = module.externs.iter().map(|e| e.name.as_str()).collect();
    let (undefined_symbols, forbidden_symbols) = audit_zero_syscalls(out_obj, &allowed_externs)?;
    if !forbidden_symbols.is_empty() {
        return Err(format!(
            "embedded binary references forbidden OS/libc symbols: {forbidden_symbols:?}"
        ));
    }
    let _ = fs::write(out_obj.with_extension("h"), EMBEDDED_C_HEADER);
    Ok(EmbeddedBuildReport {
        target: arch.zig_target(),
        object_bytes: usize::try_from(obj_bytes).unwrap_or(0),
        slab_bytes: cap,
        forbidden_symbols,
        undefined_symbols,
    })
}

fn is_allowed_compiler_intrinsic(sym: &str, allowed_externs: &BTreeSet<&str>) -> bool {
    const PREFIXES: &[&str] = &[
        "__aeabi_", "__div", "__udiv", "__mod", "__umod", "__mul", "__add", "__sub", "__fix",
        "__float", "__cmp", "__eq", "__ne", "__lt", "__le", "__gt", "__ge", "__unord", "__ashl",
        "__ashr", "__lshr", "__extend", "__trunc",
    ];
    allowed_externs.contains(sym)
        || PREFIXES.iter().any(|p| sym.starts_with(p))
        || matches!(sym, "memcpy" | "memset" | "memmove")
}

fn audit_zero_syscalls(
    obj_path: &Path,
    allowed_externs: &BTreeSet<&str>,
) -> Result<(Vec<String>, Vec<String>), String> {
    let out = Command::new("nm")
        .args(["-u"])
        .arg(obj_path)
        .output()
        .map_err(|e| format!("run nm -u: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "nm -u failed with status {:?}: {}",
            out.status.code(),
            String::from_utf8_lossy(&out.stderr)
        ));
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let mut undef = Vec::new();
    let mut forbidden = Vec::new();
    for line in text.lines() {
        let sym = line.split_whitespace().last().unwrap_or("");
        if sym.is_empty() {
            continue;
        }
        undef.push(sym.to_owned());
        if !is_allowed_compiler_intrinsic(sym, allowed_externs) {
            forbidden.push(sym.to_owned());
        }
    }
    Ok((undef, forbidden))
}
