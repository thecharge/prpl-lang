// SHA-256, RFC 6234 sections 4–6. State and padding are local to the reader.
#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasi__)
#include <stdatomic.h>
#endif
static uint32_t pv_rotr32(uint32_t x, unsigned shift) { return (x >> shift) | (x << (32 - shift)); }

static const uint32_t pv_digest_k[64] = {
    0x428a2f98u, 0x71374491u, 0xb5c0fbcfu, 0xe9b5dba5u, 0x3956c25bu, 0x59f111f1u, 0x923f82a4u,
    0xab1c5ed5u, 0xd807aa98u, 0x12835b01u, 0x243185beu, 0x550c7dc3u, 0x72be5d74u, 0x80deb1feu,
    0x9bdc06a7u, 0xc19bf174u, 0xe49b69c1u, 0xefbe4786u, 0x0fc19dc6u, 0x240ca1ccu, 0x2de92c6fu,
    0x4a7484aau, 0x5cb0a9dcu, 0x76f988dau, 0x983e5152u, 0xa831c66du, 0xb00327c8u, 0xbf597fc7u,
    0xc6e00bf3u, 0xd5a79147u, 0x06ca6351u, 0x14292967u, 0x27b70a85u, 0x2e1b2138u, 0x4d2c6dfcu,
    0x53380d13u, 0x650a7354u, 0x766a0abbu, 0x81c2c92eu, 0x92722c85u, 0xa2bfe8a1u, 0xa81a664bu,
    0xc24b8b70u, 0xc76c51a3u, 0xd192e819u, 0xd6990624u, 0xf40e3585u, 0x106aa070u, 0x19a4c116u,
    0x1e376c08u, 0x2748774cu, 0x34b0bcb5u, 0x391c0cb3u, 0x4ed8aa4au, 0x5b9cca4fu, 0x682e6ff3u,
    0x748f82eeu, 0x78a5636fu, 0x84c87814u, 0x8cc70208u, 0x90befffau, 0xa4506cebu, 0xbef9a3f7u,
    0xc67178f2u};

static void pv_digest_block_scalar(uint32_t state[8], const uint8_t input[64]) {
    uint32_t words[64];
    for (size_t i = 0; i < 16; ++i) {
        const uint8_t *p = input + 4 * i;
        words[i] = ((uint32_t)p[0] << 24) | ((uint32_t)p[1] << 16) | ((uint32_t)p[2] << 8) | p[3];
    }
    for (size_t i = 16; i < 64; ++i) {
        uint32_t x = words[i - 15], y = words[i - 2];
        uint32_t lo = pv_rotr32(x, 7) ^ pv_rotr32(x, 18) ^ (x >> 3);
        uint32_t hi = pv_rotr32(y, 17) ^ pv_rotr32(y, 19) ^ (y >> 10);
        words[i] = words[i - 16] + lo + words[i - 7] + hi;
    }
    uint32_t a = state[0], b = state[1], c = state[2], d = state[3];
    uint32_t e = state[4], f = state[5], g = state[6], h = state[7];
    for (size_t i = 0; i < 64; ++i) {
        uint32_t s1 = pv_rotr32(e, 6) ^ pv_rotr32(e, 11) ^ pv_rotr32(e, 25);
        uint32_t s0 = pv_rotr32(a, 2) ^ pv_rotr32(a, 13) ^ pv_rotr32(a, 22);
        uint32_t t = h + s1 + ((e & f) ^ (~e & g)) + pv_digest_k[i] + words[i];
        uint32_t maj = (a & b) ^ (a & c) ^ (b & c);
        h = g;
        g = f;
        f = e;
        e = d + t;
        d = c;
        c = b;
        b = a;
        a = t + s0 + maj;
    }
    state[0] += a;
    state[1] += b;
    state[2] += c;
    state[3] += d;
    state[4] += e;
    state[5] += f;
    state[6] += g;
    state[7] += h;
}

#if defined(__x86_64__) && (defined(__GNUC__) || defined(__clang__)) && !defined(__wasm__) &&      \
    !defined(PRPL_EMBEDDED_NO_STD) && !defined(PRPL_FORCE_SCALAR)
#include <cpuid.h>
#include <immintrin.h>

static bool pv_sha256_has_hw(void) {
    static _Atomic int cached = -1;
    int v = atomic_load_explicit(&cached, memory_order_relaxed);
    if (v >= 0)
        return v != 0;
    unsigned int eax = 0, ebx = 0, ecx = 0, edx = 0;
    bool ok = false;
    if (__get_cpuid(1, &eax, &ebx, &ecx, &edx) && (ecx & (1u << 19))) {
        if (__get_cpuid_count(7, 0, &eax, &ebx, &ecx, &edx) && (ebx & (1u << 29)))
            ok = true;
    }
    atomic_store_explicit(&cached, ok ? 1 : 0, memory_order_relaxed);
    return ok;
}

__attribute__((target("sha,sse4.1"))) static void
pv_digest_blocks_hw(uint32_t state[8], const uint8_t *blocks, size_t nblocks) {
    const __m128i shuf = _mm_set_epi64x(0x0c0d0e0f08090a0bLL, 0x0405060700010203LL);
    __m128i t0 = _mm_loadu_si128((const __m128i *)(const void *)state);
    __m128i t1 = _mm_loadu_si128((const __m128i *)(const void *)(state + 4));
    t0 = _mm_shuffle_epi32(t0, 0xB1);
    t1 = _mm_shuffle_epi32(t1, 0x1B);
    __m128i s0 = _mm_alignr_epi8(t0, t1, 8);
    __m128i s1 = _mm_blend_epi16(t1, t0, 0xF0);
#define PRPL_SHA_RNDS(m, k)                                                                        \
    do {                                                                                           \
        __m128i _m = _mm_add_epi32((m), _mm_loadu_si128((const __m128i *)(const void *)(k)));      \
        s1 = _mm_sha256rnds2_epu32(s1, s0, _m);                                                    \
        _m = _mm_srli_si128(_m, 8);                                                                \
        s0 = _mm_sha256rnds2_epu32(s0, s1, _m);                                                    \
    } while (0)
#define PRPL_SHA_SCHED(m0, m1, m2, m3)                                                             \
    do {                                                                                           \
        (m0) = _mm_sha256msg1_epu32((m0), (m1));                                                   \
        (m0) = _mm_add_epi32((m0), _mm_alignr_epi8((m3), (m2), 4));                                \
        (m0) = _mm_sha256msg2_epu32((m0), (m3));                                                   \
    } while (0)
    for (size_t b = 0; b < nblocks; ++b) {
        const uint8_t *p = blocks + b * 64u;
        __m128i a0 = s0, a1 = s1;
        __m128i m0 = _mm_shuffle_epi8(_mm_loadu_si128((const __m128i *)(const void *)p), shuf);
        __m128i m1 =
            _mm_shuffle_epi8(_mm_loadu_si128((const __m128i *)(const void *)(p + 16)), shuf);
        __m128i m2 =
            _mm_shuffle_epi8(_mm_loadu_si128((const __m128i *)(const void *)(p + 32)), shuf);
        __m128i m3 =
            _mm_shuffle_epi8(_mm_loadu_si128((const __m128i *)(const void *)(p + 48)), shuf);
        for (size_t r = 0; r < 48; r += 16) {
            PRPL_SHA_RNDS(m0, pv_digest_k + r);
            PRPL_SHA_SCHED(m0, m1, m2, m3);
            PRPL_SHA_RNDS(m1, pv_digest_k + r + 4);
            PRPL_SHA_SCHED(m1, m2, m3, m0);
            PRPL_SHA_RNDS(m2, pv_digest_k + r + 8);
            PRPL_SHA_SCHED(m2, m3, m0, m1);
            PRPL_SHA_RNDS(m3, pv_digest_k + r + 12);
            PRPL_SHA_SCHED(m3, m0, m1, m2);
        }
        PRPL_SHA_RNDS(m0, pv_digest_k + 48);
        PRPL_SHA_RNDS(m1, pv_digest_k + 52);
        PRPL_SHA_RNDS(m2, pv_digest_k + 56);
        PRPL_SHA_RNDS(m3, pv_digest_k + 60);
        s0 = _mm_add_epi32(s0, a0);
        s1 = _mm_add_epi32(s1, a1);
    }
#undef PRPL_SHA_RNDS
#undef PRPL_SHA_SCHED
    t0 = _mm_shuffle_epi32(s0, 0x1B);
    t1 = _mm_shuffle_epi32(s1, 0xB1);
    s0 = _mm_blend_epi16(t0, t1, 0xF0);
    s1 = _mm_alignr_epi8(t1, t0, 8);
    _mm_storeu_si128((__m128i *)(void *)state, s0);
    _mm_storeu_si128((__m128i *)(void *)(state + 4), s1);
}
#elif defined(__aarch64__) && (defined(__GNUC__) || defined(__clang__)) && !defined(__wasm__) &&   \
    !defined(PRPL_EMBEDDED_NO_STD) && !defined(PRPL_FORCE_SCALAR)
#include <arm_neon.h>
#if defined(__linux__)
#include <sys/auxv.h>
#elif defined(__APPLE__)
#include <sys/sysctl.h>
#endif

static bool pv_sha256_has_hw(void) {
    static _Atomic int cached = -1;
    int v = atomic_load_explicit(&cached, memory_order_relaxed);
    if (v >= 0)
        return v != 0;
    bool ok = false;
#if defined(__linux__)
    ok = (getauxval(AT_HWCAP) & (1UL << 6)) != 0;
#elif defined(__APPLE__)
    int val = 0;
    size_t sz = sizeof(val);
    ok = (sysctlbyname("hw.optional.arm.FEAT_SHA256", &val, &sz, NULL, 0) == 0 && val != 0);
#endif
    atomic_store_explicit(&cached, ok ? 1 : 0, memory_order_relaxed);
    return ok;
}

__attribute__((target("+crypto"))) static void
pv_digest_blocks_hw(uint32_t state[8], const uint8_t *blocks, size_t nblocks) {
    uint32x4_t s0 = vld1q_u32(state);
    uint32x4_t s1 = vld1q_u32(state + 4);
#define PRPL_ARM_SHA(m, k)                                                                         \
    do {                                                                                           \
        uint32x4_t _wk = vaddq_u32((m), vld1q_u32(k));                                             \
        uint32x4_t _t = s0;                                                                        \
        s0 = vsha256hq_u32(s0, s1, _wk);                                                           \
        s1 = vsha256h2q_u32(s1, _t, _wk);                                                          \
    } while (0)
    for (size_t b = 0; b < nblocks; ++b) {
        const uint8_t *p = blocks + b * 64u;
        uint32x4_t a0 = s0, a1 = s1;
        uint32x4_t m0 = vreinterpretq_u32_u8(vrev32q_u8(vld1q_u8(p)));
        uint32x4_t m1 = vreinterpretq_u32_u8(vrev32q_u8(vld1q_u8(p + 16)));
        uint32x4_t m2 = vreinterpretq_u32_u8(vrev32q_u8(vld1q_u8(p + 32)));
        uint32x4_t m3 = vreinterpretq_u32_u8(vrev32q_u8(vld1q_u8(p + 48)));
        for (size_t r = 0; r < 48; r += 16) {
            PRPL_ARM_SHA(m0, pv_digest_k + r);
            m0 = vsha256su1q_u32(vsha256su0q_u32(m0, m1), m2, m3);
            PRPL_ARM_SHA(m1, pv_digest_k + r + 4);
            m1 = vsha256su1q_u32(vsha256su0q_u32(m1, m2), m3, m0);
            PRPL_ARM_SHA(m2, pv_digest_k + r + 8);
            m2 = vsha256su1q_u32(vsha256su0q_u32(m2, m3), m0, m1);
            PRPL_ARM_SHA(m3, pv_digest_k + r + 12);
            m3 = vsha256su1q_u32(vsha256su0q_u32(m3, m0), m1, m2);
        }
        PRPL_ARM_SHA(m0, pv_digest_k + 48);
        PRPL_ARM_SHA(m1, pv_digest_k + 52);
        PRPL_ARM_SHA(m2, pv_digest_k + 56);
        PRPL_ARM_SHA(m3, pv_digest_k + 60);
        s0 = vaddq_u32(s0, a0);
        s1 = vaddq_u32(s1, a1);
    }
#undef PRPL_ARM_SHA
    vst1q_u32(state, s0);
    vst1q_u32(state + 4, s1);
}
#else
static bool pv_sha256_has_hw(void) { return false; }
static void pv_digest_blocks_hw(uint32_t state[8], const uint8_t *blocks, size_t nblocks) {
    (void)state;
    (void)blocks;
    (void)nblocks;
}
#endif

static void pv_digest_blocks(uint32_t state[8], const uint8_t *blocks, size_t nblocks) {
    if (nblocks == 0u)
        return;
    if (pv_sha256_has_hw()) {
        pv_digest_blocks_hw(state, blocks, nblocks);
        return;
    }
    for (size_t i = 0; i < nblocks; ++i)
        pv_digest_block_scalar(state, blocks + i * 64u);
}

static void pv_digest_block(uint32_t state[8], const uint8_t input[64]) {
    pv_digest_blocks(state, input, 1u);
}

static const uint32_t pv_digest_initial[8] = {0x6a09e667u, 0xbb67ae85u, 0x3c6ef372u, 0xa54ff53au,
                                              0x510e527fu, 0x9b05688cu, 0x1f83d9abu, 0x5be0cd19u};

static void pv_digest_finish(uint32_t state[8], uint8_t block[64], size_t used, uint64_t bits) {
    block[used++] = 0x80;
    memset(block + used, 0, 64u - used);
    if (used > 56) {
        pv_digest_block(state, block);
        memset(block, 0, 56);
    }
    for (size_t i = 0; i < 8; ++i)
        block[63 - i] = (uint8_t)(bits >> (8 * i));
    pv_digest_block(state, block);
}

static prpl_val_t pv_digest_hex(const uint32_t state[8]) {
    const char *hex = "0123456789abcdef";
    char *result = prpl_rt_alloc(65);
    for (size_t i = 0; i < 64; ++i)
        result[i] = hex[(state[i / 8] >> (28 - 4 * (i % 8))) & 15u];
    result[64] = 0;
    return pv_text(result);
}

static prpl_val_t pv_text_digest(const char *text, size_t size) {
    uint32_t state[8];
    memcpy(state, pv_digest_initial, sizeof(state));
    const uint8_t *bytes = (const uint8_t *)text;
    size_t nblocks = size / 64u;
    if (nblocks > 0u)
        pv_digest_blocks(state, bytes, nblocks);
    size_t at = nblocks * 64u;
    uint8_t tail[64];
    memcpy(tail, bytes + at, size - at);
    pv_digest_finish(state, tail, size - at, (uint64_t)size * 8);
    return pv_digest_hex(state);
}

#if (defined(__unix__) || defined(__APPLE__) || defined(_WIN32)) && !defined(__wasm__) &&          \
    !defined(PRPL_WASM_NO_FS) && !defined(PRPL_EMBEDDED_NO_STD)
#if !defined(_WIN32)
#include <fcntl.h>
#include <sys/stat.h>
#include <unistd.h>
#endif

static bool pv_digest_feed(uint32_t state[8], uint8_t tail[64], size_t *tail_len, uint64_t *bits,
                           const uint8_t *buf, size_t got) {
    if (got > (UINT64_MAX - *bits) / 8u)
        return false;
    *bits += 8u * (uint64_t)got;
    size_t off = 0u;
    if (*tail_len > 0u) {
        size_t need = 64u - *tail_len;
        size_t take = got < need ? got : need;
        memcpy(tail + *tail_len, buf, take);
        *tail_len += take;
        off += take;
        if (*tail_len == 64u) {
            pv_digest_blocks(state, tail, 1u);
            *tail_len = 0u;
        }
    }
    size_t rem = got - off;
    size_t nblocks = rem / 64u;
    if (nblocks > 0u) {
        pv_digest_blocks(state, buf + off, nblocks);
        off += nblocks * 64u;
    }
    rem = got - off;
    if (rem > 0u) {
        memcpy(tail, buf + off, rem);
        *tail_len = rem;
    }
    return true;
}

#if !defined(_WIN32)
static bool pv_digest_fd(int fd, uint32_t state[8]) {
    enum { PV_SHA_BUF = 131072u };
    uint8_t stack_buf[4096];
    uint8_t *heap_buf = (uint8_t *)malloc(PV_SHA_BUF);
    uint8_t *buf = heap_buf ? heap_buf : stack_buf;
    size_t cap = heap_buf ? PV_SHA_BUF : sizeof(stack_buf);
    uint8_t tail[64];
    size_t tail_len = 0u;
    uint64_t bits = 0u;
    bool ok = true;
    for (;;) {
        ssize_t n = read(fd, buf, cap);
        if (n < 0) {
            if (errno == EINTR)
                continue;
            ok = false;
            break;
        }
        if (n == 0)
            break;
        if (!pv_digest_feed(state, tail, &tail_len, &bits, buf, (size_t)n)) {
            ok = false;
            break;
        }
    }
    free(heap_buf);
    if (ok)
        pv_digest_finish(state, tail, tail_len, bits);
    return ok;
}
#endif

static bool pv_digest_stream(FILE *fp, uint32_t state[8]) {
#if !defined(_WIN32)
    int fd = fileno(fp);
    if (fd >= 0)
        return pv_digest_fd(fd, state);
#endif
    enum { PV_SHA_BUF = 131072u };
    uint8_t stack_buf[4096];
    uint8_t *heap_buf = (uint8_t *)malloc(PV_SHA_BUF);
    uint8_t *buf = heap_buf ? heap_buf : stack_buf;
    size_t cap = heap_buf ? PV_SHA_BUF : sizeof(stack_buf);
    uint8_t tail[64];
    size_t tail_len = 0u;
    uint64_t bits = 0u;
    bool ok = true;
    for (;;) {
        size_t got = fread(buf, 1u, cap, fp);
        if (ferror(fp)) {
            ok = false;
            break;
        }
        if (got > 0u && !pv_digest_feed(state, tail, &tail_len, &bits, buf, got)) {
            ok = false;
            break;
        }
        if (got < cap) {
            if (!feof(fp))
                ok = false;
            break;
        }
    }
    free(heap_buf);
    if (ok)
        pv_digest_finish(state, tail, tail_len, bits);
    return ok;
}

static prpl_val_t pv_file_digest(const char *path) {
    uint32_t state[8];
    memcpy(state, pv_digest_initial, sizeof(state));
#if defined(_WIN32)
    FILE *fp = fopen(path, "rb");
#else
    FILE *fp = pv_open_regular(path);
#endif
    if (!fp)
        return pv_err("IoError", PRPL_MSG_CANNOT_READ_FILE);
    bool ok = pv_digest_stream(fp, state);
    if (fclose(fp) || !ok)
        return pv_err("IoError", PRPL_MSG_CANNOT_READ_FILE);
    return pv_digest_hex(state);
}
#endif
