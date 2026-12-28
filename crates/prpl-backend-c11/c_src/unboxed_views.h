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
