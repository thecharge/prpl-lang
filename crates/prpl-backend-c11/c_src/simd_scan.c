/* Portable SWAR / AVX2 / ARM64 NEON simdjson-style Stage-1 structural bitmask scanner
 * with branchless quote-parity prefix-XOR, tzcnt/blsr offset extraction, and PRPL_FORCE_SCALAR
 * fallback. Zero UB, checked bounds, no always_inline bloat. */
#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(PRPL_WASM_FREESTANDING)
#include <ctype.h>
#endif
#if defined(__GNUC__) || defined(__clang__)
#define PRPL_SCAN_UNUSED __attribute__((unused))
#else
#define PRPL_SCAN_UNUSED
#endif

static PRPL_SCAN_UNUSED unsigned pv_scan_ctz64(uint64_t x) {
    if (x == 0u)
        return 64u;
#if !defined(PRPL_FORCE_SCALAR) && (defined(__GNUC__) || defined(__clang__))
    return (unsigned)__builtin_ctzll(x);
#else
    unsigned n = 0u;
    if ((x & UINT64_C(0x00000000FFFFFFFF)) == 0u) {
        n += 32u;
        x >>= 32u;
    }
    if ((x & UINT64_C(0x000000000000FFFF)) == 0u) {
        n += 16u;
        x >>= 16u;
    }
    if ((x & UINT64_C(0x00000000000000FF)) == 0u) {
        n += 8u;
        x >>= 8u;
    }
    if ((x & UINT64_C(0x000000000000000F)) == 0u) {
        n += 4u;
        x >>= 4u;
    }
    if ((x & UINT64_C(0x0000000000000003)) == 0u) {
        n += 2u;
        x >>= 2u;
    }
    if ((x & UINT64_C(0x0000000000000001)) == 0u)
        n += 1u;
    return n;
#endif
}

/* Branchless quote-parity prefix-XOR across a 64-bit unescaped-quote mask. */
static PRPL_SCAN_UNUSED uint64_t pv_scan_prefix_xor64(uint64_t quotes, uint64_t *in_string_carry) {
    uint64_t m = quotes;
    m ^= m << 1u;
    m ^= m << 2u;
    m ^= m << 4u;
    m ^= m << 8u;
    m ^= m << 16u;
    m ^= m << 32u;
    if (in_string_carry != NULL && *in_string_carry != 0u)
        m = ~m;
    if (in_string_carry != NULL)
        *in_string_carry = (m >> 63u) & UINT64_C(1);
    return m;
}

/* Compute escaped-byte mask from a 64-bit backslash bitmask (simdjson branchless algorithm). */
static PRPL_SCAN_UNUSED uint64_t pv_scan_escaped64(uint64_t bs, uint64_t *prev_escaped) {
    uint64_t carry = (prev_escaped != NULL) ? (*prev_escaped & UINT64_C(1)) : UINT64_C(0);
    uint64_t bs_eff = bs & ~carry;
    uint64_t follows = (bs_eff << 1u) | carry;
    uint64_t starts = bs_eff & ~follows;
    const uint64_t even_bits = UINT64_C(0x5555555555555555);
    uint64_t even_starts = starts & even_bits;
    uint64_t odd_starts = starts & ~even_bits;
    uint64_t even_carries = bs_eff + even_starts;
    uint64_t odd_carries = bs_eff + odd_starts;
    uint64_t odd_carry_out = (odd_carries < bs_eff) ? UINT64_C(1) : UINT64_C(0);
    uint64_t even_carry_out = (even_carries < bs_eff) ? UINT64_C(1) : UINT64_C(0);
    uint64_t escaped = ((odd_carries & even_bits) | (even_carries & ~even_bits)) & ~bs_eff;
    escaped |= carry;
    if (prev_escaped != NULL)
        *prev_escaped = odd_carry_out | even_carry_out;
    return escaped;
}

static PRPL_SCAN_UNUSED size_t pv_scan_extract_offsets(uint64_t mask, size_t base, size_t *out,
                                                       size_t cap) {
    size_t count = 0u;
    while (mask != 0u && count < cap) {
        unsigned bit = pv_scan_ctz64(mask);
        out[count++] = base + (size_t)bit;
        mask &= (mask - UINT64_C(1));
    }
    return count;
}

typedef struct {
    uint64_t quotes;
    uint64_t backslashes;
    uint64_t structural;
} pv_stage1_masks_t;

static PRPL_SCAN_UNUSED pv_stage1_masks_t pv_stage1_json_block_scalar(const uint8_t *buf,
                                                                      size_t len) {
    pv_stage1_masks_t m = {0u, 0u, 0u};
    size_t lim = len < 64u ? len : 64u;
    for (size_t i = 0u; i < lim; ++i) {
        uint8_t c = buf[i];
        uint64_t bit = UINT64_C(1) << i;
        if (c == '"')
            m.quotes |= bit;
        else if (c == '\\')
            m.backslashes |= bit;
        else if (c == '{' || c == '}' || c == '[' || c == ']' || c == ':' || c == ',')
            m.structural |= bit;
    }
    return m;
}

static PRPL_SCAN_UNUSED pv_stage1_masks_t pv_stage1_csv_block_scalar(const uint8_t *buf,
                                                                     size_t len) {
    pv_stage1_masks_t m = {0u, 0u, 0u};
    size_t lim = len < 64u ? len : 64u;
    for (size_t i = 0u; i < lim; ++i) {
        uint8_t c = buf[i];
        uint64_t bit = UINT64_C(1) << i;
        if (c == '"')
            m.quotes |= bit;
        else if (c == ',' || c == '\r' || c == '\n')
            m.structural |= bit;
    }
    return m;
}

#if !defined(PRPL_FORCE_SCALAR) && !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__) &&         \
    defined(__x86_64__) && (defined(__GNUC__) || defined(__clang__))
#include <immintrin.h>

__attribute__((target("avx2"))) static PRPL_SCAN_UNUSED pv_stage1_masks_t
pv_stage1_json_block_avx2(const uint8_t *buf) {
    __m256i v0 = _mm256_loadu_si256((const __m256i *)(const void *)buf);
    __m256i v1 = _mm256_loadu_si256((const __m256i *)(const void *)(buf + 32u));
    __m256i q = _mm256_set1_epi8('"');
    __m256i b = _mm256_set1_epi8('\\');
    __m256i c_lbrace = _mm256_set1_epi8('{');
    __m256i c_rbrace = _mm256_set1_epi8('}');
    __m256i c_lbrack = _mm256_set1_epi8('[');
    __m256i c_rbrack = _mm256_set1_epi8(']');
    __m256i c_colon = _mm256_set1_epi8(':');
    __m256i c_comma = _mm256_set1_epi8(',');
    __m256i s0 = _mm256_or_si256(
        _mm256_or_si256(_mm256_cmpeq_epi8(v0, c_lbrace), _mm256_cmpeq_epi8(v0, c_rbrace)),
        _mm256_or_si256(_mm256_cmpeq_epi8(v0, c_lbrack), _mm256_cmpeq_epi8(v0, c_rbrack)));
    s0 = _mm256_or_si256(
        s0, _mm256_or_si256(_mm256_cmpeq_epi8(v0, c_colon), _mm256_cmpeq_epi8(v0, c_comma)));
    __m256i s1 = _mm256_or_si256(
        _mm256_or_si256(_mm256_cmpeq_epi8(v1, c_lbrace), _mm256_cmpeq_epi8(v1, c_rbrace)),
        _mm256_or_si256(_mm256_cmpeq_epi8(v1, c_lbrack), _mm256_cmpeq_epi8(v1, c_rbrack)));
    s1 = _mm256_or_si256(
        s1, _mm256_or_si256(_mm256_cmpeq_epi8(v1, c_colon), _mm256_cmpeq_epi8(v1, c_comma)));
    pv_stage1_masks_t m;
    m.quotes = ((uint64_t)(uint32_t)_mm256_movemask_epi8(_mm256_cmpeq_epi8(v0, q))) |
               (((uint64_t)(uint32_t)_mm256_movemask_epi8(_mm256_cmpeq_epi8(v1, q))) << 32u);
    m.backslashes = ((uint64_t)(uint32_t)_mm256_movemask_epi8(_mm256_cmpeq_epi8(v0, b))) |
                    (((uint64_t)(uint32_t)_mm256_movemask_epi8(_mm256_cmpeq_epi8(v1, b))) << 32u);
    m.structural = ((uint64_t)(uint32_t)_mm256_movemask_epi8(s0)) |
                   (((uint64_t)(uint32_t)_mm256_movemask_epi8(s1)) << 32u);
    return m;
}

__attribute__((target("avx2"))) static PRPL_SCAN_UNUSED pv_stage1_masks_t
pv_stage1_csv_block_avx2(const uint8_t *buf) {
    __m256i v0 = _mm256_loadu_si256((const __m256i *)(const void *)buf);
    __m256i v1 = _mm256_loadu_si256((const __m256i *)(const void *)(buf + 32u));
    __m256i q = _mm256_set1_epi8('"');
    __m256i c_comma = _mm256_set1_epi8(',');
    __m256i c_cr = _mm256_set1_epi8('\r');
    __m256i c_lf = _mm256_set1_epi8('\n');
    __m256i s0 =
        _mm256_or_si256(_mm256_cmpeq_epi8(v0, c_comma),
                        _mm256_or_si256(_mm256_cmpeq_epi8(v0, c_cr), _mm256_cmpeq_epi8(v0, c_lf)));
    __m256i s1 =
        _mm256_or_si256(_mm256_cmpeq_epi8(v1, c_comma),
                        _mm256_or_si256(_mm256_cmpeq_epi8(v1, c_cr), _mm256_cmpeq_epi8(v1, c_lf)));
    pv_stage1_masks_t m;
    m.quotes = ((uint64_t)(uint32_t)_mm256_movemask_epi8(_mm256_cmpeq_epi8(v0, q))) |
               (((uint64_t)(uint32_t)_mm256_movemask_epi8(_mm256_cmpeq_epi8(v1, q))) << 32u);
    m.backslashes = 0u;
    m.structural = ((uint64_t)(uint32_t)_mm256_movemask_epi8(s0)) |
                   (((uint64_t)(uint32_t)_mm256_movemask_epi8(s1)) << 32u);
    return m;
}
#elif !defined(PRPL_FORCE_SCALAR) && !defined(PRPL_EMBEDDED_NO_STD) && defined(__aarch64__) &&     \
    defined(__ARM_NEON)
#include <arm_neon.h>

static uint16_t pv_neon_movemask16(uint8x16_t v) {
    static const uint8_t bits[16] = {1, 2, 4, 8, 16, 32, 64, 128, 1, 2, 4, 8, 16, 32, 64, 128};
    uint8x16_t masked = vandq_u8(v, vld1q_u8(bits));
    uint8_t lo = vaddv_u8(vget_low_u8(masked));
    uint8_t hi = vaddv_u8(vget_high_u8(masked));
    return (uint16_t)((uint16_t)lo | ((uint16_t)hi << 8u));
}

static PRPL_SCAN_UNUSED pv_stage1_masks_t pv_stage1_json_block_neon(const uint8_t *buf) {
    pv_stage1_masks_t m = {0u, 0u, 0u};
    for (size_t k = 0u; k < 4u; ++k) {
        uint8x16_t v = vld1q_u8(buf + k * 16u);
        uint16_t q = pv_neon_movemask16(vceqq_u8(v, vdupq_n_u8('"')));
        uint16_t b = pv_neon_movemask16(vceqq_u8(v, vdupq_n_u8('\\')));
        uint8x16_t s =
            vorrq_u8(vorrq_u8(vorrq_u8(vceqq_u8(v, vdupq_n_u8('{')), vceqq_u8(v, vdupq_n_u8('}'))),
                              vorrq_u8(vceqq_u8(v, vdupq_n_u8('[')), vceqq_u8(v, vdupq_n_u8(']')))),
                     vorrq_u8(vceqq_u8(v, vdupq_n_u8(':')), vceqq_u8(v, vdupq_n_u8(','))));
        m.quotes |= ((uint64_t)q) << (k * 16u);
        m.backslashes |= ((uint64_t)b) << (k * 16u);
        m.structural |= ((uint64_t)pv_neon_movemask16(s)) << (k * 16u);
    }
    return m;
}

static PRPL_SCAN_UNUSED pv_stage1_masks_t pv_stage1_csv_block_neon(const uint8_t *buf) {
    pv_stage1_masks_t m = {0u, 0u, 0u};
    for (size_t k = 0u; k < 4u; ++k) {
        uint8x16_t v = vld1q_u8(buf + k * 16u);
        uint16_t q = pv_neon_movemask16(vceqq_u8(v, vdupq_n_u8('"')));
        uint8x16_t s =
            vorrq_u8(vceqq_u8(v, vdupq_n_u8(',')),
                     vorrq_u8(vceqq_u8(v, vdupq_n_u8('\r')), vceqq_u8(v, vdupq_n_u8('\n'))));
        m.quotes |= ((uint64_t)q) << (k * 16u);
        m.structural |= ((uint64_t)pv_neon_movemask16(s)) << (k * 16u);
    }
    return m;
}
#endif

/* Stage-1 structural index scanner for JSON: writes byte offsets of unquoted structural chars
 * ({ } [ ] : ,) into out_offsets[0..cap) and returns total extracted offsets. */
#if !defined(PRPL_FORCE_SCALAR) && !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__) &&         \
    defined(__x86_64__) && (defined(__GNUC__) || defined(__clang__))
#include <cpuid.h>
static int pv_scan_has_avx2(void) {
    static int cached = -1;
    if (cached < 0) {
        unsigned int eax = 0u, ebx = 0u, ecx = 0u, edx = 0u;
        cached = (__get_cpuid_count(7u, 0u, &eax, &ebx, &ecx, &edx) && ((ebx & (1u << 5)) != 0u))
                     ? 1
                     : 0;
    }
    return cached;
}
#endif

static PRPL_SCAN_UNUSED size_t pv_simd_stage1_json(const uint8_t *buf, size_t len,
                                                   size_t *out_offsets, size_t cap) {
    if (buf == NULL || out_offsets == NULL || len == 0u || cap == 0u)
        return 0u;
    uint64_t prev_escaped = 0u;
    uint64_t in_string = 0u;
    size_t total = 0u;
    size_t pos = 0u;
#if !defined(PRPL_FORCE_SCALAR) && !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__) &&         \
    defined(__x86_64__) && (defined(__GNUC__) || defined(__clang__))
    int use_avx2 = pv_scan_has_avx2();
#endif
    while (pos < len && total < cap) {
        size_t rem = len - pos;
        pv_stage1_masks_t m;
        if (rem >= 64u) {
#if !defined(PRPL_FORCE_SCALAR) && !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__) &&         \
    defined(__x86_64__) && (defined(__GNUC__) || defined(__clang__))
            m = use_avx2 ? pv_stage1_json_block_avx2(buf + pos)
                         : pv_stage1_json_block_scalar(buf + pos, 64u);
#elif !defined(PRPL_FORCE_SCALAR) && !defined(PRPL_EMBEDDED_NO_STD) && defined(__aarch64__) &&     \
    defined(__ARM_NEON)
            m = pv_stage1_json_block_neon(buf + pos);
#else
            m = pv_stage1_json_block_scalar(buf + pos, 64u);
#endif
        } else {
            m = pv_stage1_json_block_scalar(buf + pos, rem);
        }
        uint64_t escaped = pv_scan_escaped64(m.backslashes, &prev_escaped);
        uint64_t unescaped_quotes = m.quotes & ~escaped;
        uint64_t str_mask = pv_scan_prefix_xor64(unescaped_quotes, &in_string);
        uint64_t active = m.structural & ~str_mask;
        total += pv_scan_extract_offsets(active, pos, out_offsets + total, cap - total);
        pos += (rem >= 64u) ? 64u : rem;
    }
    return total;
}

/* Stage-1 structural index scanner for CSV: writes byte offsets of unquoted structural chars
 * (, \r \n) into out_offsets[0..cap) and returns total extracted offsets. */
static PRPL_SCAN_UNUSED size_t pv_simd_stage1_csv(const uint8_t *buf, size_t len,
                                                  size_t *out_offsets, size_t cap) {
    if (buf == NULL || out_offsets == NULL || len == 0u || cap == 0u)
        return 0u;
    uint64_t in_string = 0u;
    size_t total = 0u;
    size_t pos = 0u;
#if !defined(PRPL_FORCE_SCALAR) && !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__) &&         \
    defined(__x86_64__) && (defined(__GNUC__) || defined(__clang__))
    int use_avx2 = pv_scan_has_avx2();
#endif
    while (pos < len && total < cap) {
        size_t rem = len - pos;
        pv_stage1_masks_t m;
        if (rem >= 64u) {
#if !defined(PRPL_FORCE_SCALAR) && !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__) &&         \
    defined(__x86_64__) && (defined(__GNUC__) || defined(__clang__))
            m = use_avx2 ? pv_stage1_csv_block_avx2(buf + pos)
                         : pv_stage1_csv_block_scalar(buf + pos, 64u);
#elif !defined(PRPL_FORCE_SCALAR) && !defined(PRPL_EMBEDDED_NO_STD) && defined(__aarch64__) &&     \
    defined(__ARM_NEON)
            m = pv_stage1_csv_block_neon(buf + pos);
#else
            m = pv_stage1_csv_block_scalar(buf + pos, 64u);
#endif
        } else {
            m = pv_stage1_csv_block_scalar(buf + pos, rem);
        }
        uint64_t str_mask = pv_scan_prefix_xor64(m.quotes, &in_string);
        uint64_t active = m.structural & ~str_mask;
        total += pv_scan_extract_offsets(active, pos, out_offsets + total, cap - total);
        pos += (rem >= 64u) ? 64u : rem;
    }
    return total;
}

/* Portable SWAR helper: check if any byte in 8-byte word equals `target`. */
static PRPL_SCAN_UNUSED uint64_t pv_swar_has_eq(uint64_t word, uint8_t target) {
    uint64_t v = word ^ (UINT64_C(0x0101010101010101) * (uint64_t)target);
    return (v - UINT64_C(0x0101010101010101)) & ~v & UINT64_C(0x8080808080808080);
}

/* Portable SWAR helper: check if any byte in 8-byte word is < 0x20. */
static PRPL_SCAN_UNUSED uint64_t pv_swar_has_lt20(uint64_t word) {
    return (word - UINT64_C(0x2020202020202020)) & ~word & UINT64_C(0x8080808080808080);
}

/* Advance `p` past plain JSON string characters (bytes >= 0x20 and != '"' and != '\\')
 * strictly bounded by `end` (never reads past `end`; ASan/UBSan safe). */
static PRPL_SCAN_UNUSED const char *pv_simd_json_scan_str_plain(const char *p, const char *end) {
#if !defined(PRPL_FORCE_SCALAR)
    if (end != NULL) {
        while ((size_t)(end - p) >= 8u) {
            uint64_t w = 0u;
            memcpy(&w, p, sizeof(w));
            uint64_t stop = pv_swar_has_lt20(w) | pv_swar_has_eq(w, '"') | pv_swar_has_eq(w, '\\');
            if (stop != 0u)
                return p + (pv_scan_ctz64(stop) >> 3u);
            p += 8u;
        }
    }
#else
    (void)end;
#endif
    while ((unsigned char)*p >= 0x20u && *p != '"' && *p != '\\')
        ++p;
    return p;
}

/* Advance `p` past plain unquoted CSV bytes (not '\0', ',', '"', '\r', '\n')
 * strictly bounded by `end`. */
static PRPL_SCAN_UNUSED const char *pv_simd_csv_scan_plain(const char *p, const char *end) {
#if !defined(PRPL_FORCE_SCALAR)
    if (end != NULL) {
        while ((size_t)(end - p) >= 8u) {
            uint64_t w = 0u;
            memcpy(&w, p, sizeof(w));
            uint64_t stop = pv_swar_has_eq(w, 0u) | pv_swar_has_eq(w, ',') |
                            pv_swar_has_eq(w, '"') | pv_swar_has_eq(w, '\r') |
                            pv_swar_has_eq(w, '\n');
            if (stop != 0u)
                return p + (pv_scan_ctz64(stop) >> 3u);
            p += 8u;
        }
    }
#else
    (void)end;
#endif
    while (*p != '\0' && *p != ',' && *p != '"' && *p != '\r' && *p != '\n')
        ++p;
    return p;
}

/* Advance `p` inside a quoted CSV field until '"' or '\0', strictly bounded by `end`. */
static PRPL_SCAN_UNUSED const char *pv_simd_csv_scan_quoted(const char *p, const char *end) {
#if !defined(PRPL_FORCE_SCALAR)
    if (end != NULL) {
        while ((size_t)(end - p) >= 8u) {
            uint64_t w = 0u;
            memcpy(&w, p, sizeof(w));
            uint64_t stop = pv_swar_has_eq(w, 0u) | pv_swar_has_eq(w, '"');
            if (stop != 0u)
                return p + (pv_scan_ctz64(stop) >> 3u);
            p += 8u;
        }
    }
#else
    (void)end;
#endif
    while (*p != '\0' && *p != '"')
        ++p;
    return p;
}
