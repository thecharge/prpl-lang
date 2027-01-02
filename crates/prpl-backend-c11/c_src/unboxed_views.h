#ifndef PRPL_PACK_ENUM_DEFINED
#define PRPL_PACK_ENUM_DEFINED
enum {
    PRPL_WIDE,
    PRPL_PACK_I8,
    PRPL_PACK_U8,
    PRPL_PACK_I16,
    PRPL_PACK_U16,
    PRPL_PACK_I32,
    PRPL_PACK_U32,
    PRPL_PACK_F32
};
#endif

typedef struct {
    const char *ptr;
    int64_t len;
} prpl_utext_t;

typedef struct {
    int64_t *data;
    int64_t len;
    const void *packed;
    uint8_t packing;
} prpl_uvec_i64_t;

static inline int64_t prpl_uvec_i64_get(prpl_uvec_i64_t vector, int64_t index) {
    if (!vector.packing)
        return vector.data[index];
    switch (vector.packing) {
    case PRPL_PACK_I8:
        return ((const int8_t *)vector.packed)[index];
    case PRPL_PACK_U8:
        return ((const uint8_t *)vector.packed)[index];
    case PRPL_PACK_I16:
        return ((const int16_t *)vector.packed)[index];
    case PRPL_PACK_U16:
        return ((const uint16_t *)vector.packed)[index];
    case PRPL_PACK_I32:
        return ((const int32_t *)vector.packed)[index];
    case PRPL_PACK_U32:
        return ((const uint32_t *)vector.packed)[index];
    default:
        return vector.data ? vector.data[index] : 0;
    }
}

typedef struct {
    prpl_utext_t *data;
    int64_t len;
} prpl_uvec_text_t;

typedef struct {
    uint32_t *values;
    uint32_t gen;
    int64_t len;
} prpl_uvec_bool_t;

static inline prpl_utext_t prpl_utext_from_cstr(const char *s) {
    prpl_utext_t t;
    t.ptr = s ? s : "";
    t.len = (int64_t)strlen(t.ptr);
    return t;
}

static __attribute__((noinline, cold)) int64_t pv_resolve_idx_slow(int64_t idx, int64_t len,
                                                                   int line) {
    int64_t r = idx < 0 ? len + idx : idx;
    if (r < 0 || r >= len) {
        char buf[96];
        snprintf(buf, sizeof(buf), PRPL_MSG_INDEX_AND_LENGTH, (long long)idx, (long long)len);
        prpl_fault(PRPL_CODE_F003, buf, line);
        return -1;
    }
    return r;
}

static inline int64_t pv_resolve_idx(int64_t idx, int64_t len, int line) {
#if defined(__GNUC__) || defined(__clang__)
    if (__builtin_expect((uint64_t)idx < (uint64_t)len, 1))
        return idx;
#else
    if ((uint64_t)idx < (uint64_t)len)
        return idx;
#endif
    return pv_resolve_idx_slow(idx, len, line);
}

static inline bool prpl_uvec_bool_at(prpl_uvec_bool_t vector, int64_t index, int line) {
    int64_t at = pv_resolve_idx(index, vector.len, line);
    return at >= 0 && vector.values[at] == vector.gen;
}

static inline int64_t prpl_uvec_i64_at(prpl_uvec_i64_t vector, int64_t index, int line) {
    int64_t at = pv_resolve_idx(index, vector.len, line);
    return at < 0 ? 0 : prpl_uvec_i64_get(vector, at);
}

static inline prpl_utext_t prpl_uvec_text_at(prpl_uvec_text_t vector, int64_t index, int line) {
    int64_t at = pv_resolve_idx(index, vector.len, line);
    return at < 0 ? (prpl_utext_t){0} : vector.data[at];
}

static inline int64_t prpl_utext_byte_at(prpl_utext_t text, int64_t index) {
    return index >= 0 && index < text.len ? (unsigned char)text.ptr[index] : 0;
}

typedef struct {
    double *data;
    int64_t len;
} prpl_uvec_f64_t;

static inline double prpl_uvec_f64_at(prpl_uvec_f64_t vector, int64_t index, int line) {
    int64_t at = pv_resolve_idx(index, vector.len, line);
    return at < 0 ? 0.0 : vector.data[at];
}

static inline int64_t prpl_umax_i64(int64_t a, int64_t b) { return b > a ? b : a; }

static inline double prpl_umax_f64(double a, double b) { return b > a ? b : a; }

static inline int64_t prpl_umin_i64(int64_t a, int64_t b) { return b < a ? b : a; }

static inline double prpl_umin_f64(double a, double b) { return b < a ? b : a; }

static inline int64_t prpl_ubits_popcount(uint64_t bits) {
#if defined(__GNUC__) || defined(__clang__)
    return (int64_t)__builtin_popcountll((unsigned long long)bits);
#else
    bits -= (bits >> 1) & UINT64_C(0x5555555555555555);
    bits = (bits & UINT64_C(0x3333333333333333)) + ((bits >> 2) & UINT64_C(0x3333333333333333));
    bits = (bits + (bits >> 4)) & UINT64_C(0x0f0f0f0f0f0f0f0f);
    return (int64_t)((bits * UINT64_C(0x0101010101010101)) >> 56);
#endif
}

static inline int64_t prpl_ubits_clz(uint64_t bits) {
    if (bits == 0)
        return 64;
#if defined(__GNUC__) || defined(__clang__)
    return (int64_t)__builtin_clzll((unsigned long long)bits);
#else
    int64_t n = 0;
    if ((bits & UINT64_C(0xffffffff00000000)) == 0) {
        n += 32;
        bits <<= 32;
    }
    if ((bits & UINT64_C(0xffff000000000000)) == 0) {
        n += 16;
        bits <<= 16;
    }
    if ((bits & UINT64_C(0xff00000000000000)) == 0) {
        n += 8;
        bits <<= 8;
    }
    if ((bits & UINT64_C(0xf000000000000000)) == 0) {
        n += 4;
        bits <<= 4;
    }
    if ((bits & UINT64_C(0xc000000000000000)) == 0) {
        n += 2;
        bits <<= 2;
    }
    if ((bits & UINT64_C(0x8000000000000000)) == 0)
        n += 1;
    return n;
#endif
}

static inline int64_t prpl_ubits_ctz(uint64_t bits) {
    if (bits == 0)
        return 64;
#if defined(__GNUC__) || defined(__clang__)
    return (int64_t)__builtin_ctzll((unsigned long long)bits);
#else
    int64_t n = 0;
    if ((bits & UINT64_C(0x00000000ffffffff)) == 0) {
        n += 32;
        bits >>= 32;
    }
    if ((bits & UINT64_C(0x000000000000ffff)) == 0) {
        n += 16;
        bits >>= 16;
    }
    if ((bits & UINT64_C(0x00000000000000ff)) == 0) {
        n += 8;
        bits >>= 8;
    }
    if ((bits & UINT64_C(0x000000000000000f)) == 0) {
        n += 4;
        bits >>= 4;
    }
    if ((bits & UINT64_C(0x0000000000000003)) == 0) {
        n += 2;
        bits >>= 2;
    }
    if ((bits & UINT64_C(0x0000000000000001)) == 0)
        n += 1;
    return n;
#endif
}
