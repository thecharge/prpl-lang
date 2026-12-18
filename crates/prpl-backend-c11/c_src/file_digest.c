// SHA-256, RFC 6234 sections 4–6. State and padding are local to the reader.
static uint32_t pv_rotr32(uint32_t x, unsigned shift) { return (x >> shift) | (x << (32 - shift)); }

static void pv_digest_block(uint32_t state[8], const uint8_t input[64]) {
    static const uint32_t rounds[64] = {
        0x428a2f98u, 0x71374491u, 0xb5c0fbcfu, 0xe9b5dba5u, 0x3956c25bu, 0x59f111f1u, 0x923f82a4u,
        0xab1c5ed5u, 0xd807aa98u, 0x12835b01u, 0x243185beu, 0x550c7dc3u, 0x72be5d74u, 0x80deb1feu,
        0x9bdc06a7u, 0xc19bf174u, 0xe49b69c1u, 0xefbe4786u, 0xfc19dc6u,  0x240ca1ccu, 0x2de92c6fu,
        0x4a7484aau, 0x5cb0a9dcu, 0x76f988dau, 0x983e5152u, 0xa831c66du, 0xb00327c8u, 0xbf597fc7u,
        0xc6e00bf3u, 0xd5a79147u, 0x6ca6351u,  0x14292967u, 0x27b70a85u, 0x2e1b2138u, 0x4d2c6dfcu,
        0x53380d13u, 0x650a7354u, 0x766a0abbu, 0x81c2c92eu, 0x92722c85u, 0xa2bfe8a1u, 0xa81a664bu,
        0xc24b8b70u, 0xc76c51a3u, 0xd192e819u, 0xd6990624u, 0xf40e3585u, 0x106aa070u, 0x19a4c116u,
        0x1e376c08u, 0x2748774cu, 0x34b0bcb5u, 0x391c0cb3u, 0x4ed8aa4au, 0x5b9cca4fu, 0x682e6ff3u,
        0x748f82eeu, 0x78a5636fu, 0x84c87814u, 0x8cc70208u, 0x90befffau, 0xa4506cebu, 0xbef9a3f7u,
        0xc67178f2u};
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
        uint32_t t = h + s1 + ((e & f) ^ (~e & g)) + rounds[i] + words[i];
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

static prpl_val_t pv_text_digest(const char *text) {
    uint32_t state[8];
    memcpy(state, pv_digest_initial, sizeof(state));
    size_t size = strlen(text);
    const uint8_t *bytes = (const uint8_t *)text;
    size_t at = 0;
    while (size - at >= 64) {
        pv_digest_block(state, bytes + at);
        at += 64;
    }
    uint8_t tail[64];
    memcpy(tail, bytes + at, size - at);
    pv_digest_finish(state, tail, size - at, (uint64_t)size * 8);
    return pv_digest_hex(state);
}

#if (defined(__unix__) || defined(__APPLE__)) && !defined(__wasm__) &&                             \
    !defined(PRPL_WASM_NO_FS) && !defined(PRPL_EMBEDDED_NO_STD)
#include <fcntl.h>
#include <sys/stat.h>
#include <unistd.h>

static bool pv_digest_stream(FILE *fp, uint32_t state[8]) {
    uint8_t block[64];
    uint64_t bits = 0;
    for (;;) {
        size_t used = fread(block, 1, sizeof(block), fp);
        if (ferror(fp) || used > (UINT64_MAX - bits) / 8)
            return false;
        bits += 8 * used;
        if (used == sizeof(block)) {
            pv_digest_block(state, block);
            continue;
        }
        if (!feof(fp))
            return false;
        pv_digest_finish(state, block, used, bits);
        return true;
    }
}

static prpl_val_t pv_file_digest(const char *path) {
    uint32_t state[8];
    memcpy(state, pv_digest_initial, sizeof(state));
    FILE *fp = pv_open_regular(path);
    if (!fp)
        return pv_err("IoError", PRPL_MSG_CANNOT_READ_FILE);
    bool ok = pv_digest_stream(fp, state);
    if (fclose(fp) || !ok)
        return pv_err("IoError", PRPL_MSG_CANNOT_READ_FILE);
    return pv_digest_hex(state);
}
#endif
