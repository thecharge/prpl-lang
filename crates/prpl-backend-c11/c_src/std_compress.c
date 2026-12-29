/* Pure C11 RFC 1951 DEFLATE & RFC 1952 GZIP compress/decompress (std/compress, Task 18.9). */
#if !defined(PRPL_EMBEDDED_NO_STD)

#define PRPL_DEFLATE_MAX_BITS 15
#define PRPL_DEFLATE_MAX_OUT (64U * 1024U * 1024U)

static const uint16_t prpl_len_base[29] = {3,  4,  5,  6,   7,   8,   9,   10,  11, 13,
                                           15, 17, 19, 23,  27,  31,  35,  43,  51, 59,
                                           67, 83, 99, 115, 131, 163, 195, 227, 258};
static const uint8_t prpl_len_extra[29] = {0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2,
                                           2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0};
static const uint16_t prpl_dist_base[30] = {
    1,   2,   3,   4,   5,   7,    9,    13,   17,   25,   33,   49,   65,    97,    129,
    193, 257, 385, 513, 769, 1025, 1537, 2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577};
static const uint8_t prpl_dist_extra[30] = {0, 0, 0, 0, 1, 1, 2, 2,  3,  3,  4,  4,  5,  5,  6,
                                            6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13, 13};
static const uint8_t prpl_cl_order[19] = {16, 17, 18, 0, 8,  7, 9,  6, 10, 5,
                                          11, 4,  12, 3, 13, 2, 14, 1, 15};

typedef struct {
    uint8_t *data;
    size_t len;
    size_t cap;
} prpl_byte_vec;

static bool prpl_vec_push(prpl_byte_vec *v, uint8_t b) {
    if (v->len >= v->cap) {
        size_t ncap = v->cap ? v->cap * 2 : 256;
        uint8_t *nd = (uint8_t *)realloc(v->data, ncap);
        if (!nd) {
            return false;
        }
        v->data = nd;
        v->cap = ncap;
    }
    v->data[v->len++] = b;
    return true;
}

static uint32_t prpl_crc32_ieee(const uint8_t *data, size_t len) {
    uint32_t crc = 0xffffffffU;
    for (size_t i = 0; i < len; i++) {
        crc ^= data[i];
        for (int b = 0; b < 8; b++) {
            crc = (crc >> 1) ^ (0xedb88320U & (0U - (crc & 1U)));
        }
    }
    return ~crc;
}

typedef struct {
    const uint8_t *data;
    size_t len;
    size_t pos;
    uint32_t buf;
    uint8_t nbits;
} prpl_bit_reader;

static bool prpl_br_read(prpl_bit_reader *r, uint8_t n, uint32_t *out) {
    while (r->nbits < n) {
        if (r->pos >= r->len) {
            return false;
        }
        r->buf |= ((uint32_t)r->data[r->pos++]) << r->nbits;
        r->nbits = (uint8_t)(r->nbits + 8);
    }
    uint32_t mask = n == 32 ? 0xffffffffU : ((1U << n) - 1U);
    *out = r->buf & mask;
    r->buf >>= n;
    r->nbits = (uint8_t)(r->nbits - n);
    return true;
}

typedef struct {
    uint16_t counts[PRPL_DEFLATE_MAX_BITS + 1];
    uint16_t symbols[320];
} prpl_huff;

static bool prpl_huff_build(prpl_huff *h, const uint8_t *lens, size_t n) {
    memset(h->counts, 0, sizeof(h->counts));
    for (size_t i = 0; i < n; i++) {
        if (lens[i] > PRPL_DEFLATE_MAX_BITS) {
            return false;
        }
        if (lens[i] > 0) {
            h->counts[lens[i]]++;
        }
    }
    uint16_t offs[PRPL_DEFLATE_MAX_BITS + 1];
    uint16_t total = 0;
    for (int b = 1; b <= PRPL_DEFLATE_MAX_BITS; b++) {
        offs[b] = total;
        total = (uint16_t)(total + h->counts[b]);
    }
    for (size_t s = 0; s < n; s++) {
        if (lens[s] > 0) {
            h->symbols[offs[lens[s]]++] = (uint16_t)s;
        }
    }
    return true;
}

static bool prpl_huff_decode(const prpl_huff *h, prpl_bit_reader *r, uint16_t *sym) {
    int32_t code = 0, first = 0, idx = 0;
    for (int b = 1; b <= PRPL_DEFLATE_MAX_BITS; b++) {
        uint32_t bit = 0;
        if (!prpl_br_read(r, 1, &bit)) {
            return false;
        }
        code |= (int32_t)bit;
        int32_t cnt = h->counts[b];
        if (code - cnt < first) {
            *sym = h->symbols[idx + (code - first)];
            return true;
        }
        idx += cnt;
        first = (first + cnt) << 1;
        code <<= 1;
    }
    return false;
}

static bool prpl_copy_backref(prpl_bit_reader *r, const prpl_huff *dt, uint16_t sym,
                              prpl_byte_vec *out) {
    uint16_t li = (uint16_t)(sym - 257);
    uint32_t ex = 0, dex = 0;
    uint16_t di = 0;
    if (li >= 29 || !prpl_br_read(r, prpl_len_extra[li], &ex)) {
        return false;
    }
    if (!prpl_huff_decode(dt, r, &di) || di >= 30 || !prpl_br_read(r, prpl_dist_extra[di], &dex)) {
        return false;
    }
    size_t mlen = prpl_len_base[li] + ex;
    size_t dist = prpl_dist_base[di] + dex;
    if (dist == 0 || dist > out->len || out->len + mlen > PRPL_DEFLATE_MAX_OUT) {
        return false;
    }
    for (size_t k = 0; k < mlen; k++) {
        if (!prpl_vec_push(out, out->data[out->len - dist])) {
            return false;
        }
    }
    return true;
}

static bool prpl_decode_huff_block(prpl_bit_reader *r, const prpl_huff *lt, const prpl_huff *dt,
                                   prpl_byte_vec *out) {
    for (;;) {
        uint16_t sym = 0;
        if (!prpl_huff_decode(lt, r, &sym)) {
            return false;
        }
        if (sym < 256) {
            if (out->len >= PRPL_DEFLATE_MAX_OUT || !prpl_vec_push(out, (uint8_t)sym)) {
                return false;
            }
        } else if (sym == 256) {
            return true;
        } else if (!prpl_copy_backref(r, dt, sym, out)) {
            return false;
        }
    }
}

static bool prpl_expand_cl_sym(prpl_bit_reader *r, uint16_t sym, uint8_t *lens, size_t total,
                               size_t *pos) {
    if (sym <= 15) {
        lens[(*pos)++] = (uint8_t)sym;
        return true;
    }
    uint32_t rep = 0;
    uint8_t fill = 0;
    if (sym == 16) {
        if (*pos == 0 || !prpl_br_read(r, 2, &rep)) {
            return false;
        }
        rep += 3;
        fill = lens[*pos - 1];
    } else if (sym == 17) {
        if (!prpl_br_read(r, 3, &rep)) {
            return false;
        }
        rep += 3;
    } else if (sym == 18) {
        if (!prpl_br_read(r, 7, &rep)) {
            return false;
        }
        rep += 11;
    } else {
        return false;
    }
    if (*pos + rep > total) {
        return false;
    }
    memset(lens + *pos, fill, rep);
    *pos += rep;
    return true;
}

static bool prpl_read_dynamic(prpl_bit_reader *r, prpl_huff *lt, prpl_huff *dt) {
    uint32_t hlit = 0, hdist = 0, hclen = 0;
    if (!prpl_br_read(r, 5, &hlit) || !prpl_br_read(r, 5, &hdist) || !prpl_br_read(r, 4, &hclen)) {
        return false;
    }
    hlit += 257;
    hdist += 1;
    hclen += 4;
    uint8_t cl[19] = {0};
    for (uint32_t i = 0; i < hclen; i++) {
        uint32_t v = 0;
        if (!prpl_br_read(r, 3, &v)) {
            return false;
        }
        cl[prpl_cl_order[i]] = (uint8_t)v;
    }
    prpl_huff clt;
    if (!prpl_huff_build(&clt, cl, 19)) {
        return false;
    }
    uint8_t lens[320];
    size_t total = hlit + hdist, pos = 0;
    while (pos < total) {
        uint16_t sym = 0;
        if (!prpl_huff_decode(&clt, r, &sym) || !prpl_expand_cl_sym(r, sym, lens, total, &pos)) {
            return false;
        }
    }
    return prpl_huff_build(lt, lens, hlit) && prpl_huff_build(dt, lens + hlit, hdist);
}

static bool prpl_decode_stored(prpl_bit_reader *r, prpl_byte_vec *out) {
    uint8_t drop = (uint8_t)(r->nbits % 8);
    r->buf >>= drop;
    r->nbits = (uint8_t)(r->nbits - drop);
    uint32_t l1 = 0, l2 = 0, n1 = 0, n2 = 0;
    if (!prpl_br_read(r, 8, &l1) || !prpl_br_read(r, 8, &l2) || !prpl_br_read(r, 8, &n1) ||
        !prpl_br_read(r, 8, &n2)) {
        return false;
    }
    uint16_t blen = (uint16_t)(l1 | (l2 << 8));
    uint16_t bnlen = (uint16_t)(n1 | (n2 << 8));
    if (blen != (uint16_t)(~bnlen) || out->len + blen > PRPL_DEFLATE_MAX_OUT) {
        return false;
    }
    for (uint16_t i = 0; i < blen; i++) {
        uint32_t bv = 0;
        if (!prpl_br_read(r, 8, &bv) || !prpl_vec_push(out, (uint8_t)bv)) {
            return false;
        }
    }
    return true;
}

static void prpl_build_fixed(prpl_huff *lt, prpl_huff *dt) {
    uint8_t ll[288], dl[32];
    memset(ll, 8, 144);
    memset(ll + 144, 9, 112);
    memset(ll + 256, 7, 24);
    memset(ll + 280, 8, 8);
    memset(dl, 5, 32);
    prpl_huff_build(lt, ll, 288);
    prpl_huff_build(dt, dl, 32);
}

/* Decompress raw RFC 1951 DEFLATE bytes. Caller frees *out_buf. */
static bool prpl_deflate_decompress(const uint8_t *in, size_t in_len, uint8_t **out_buf,
                                    size_t *out_len) {
    prpl_bit_reader r = {in, in_len, 0, 0, 0};
    prpl_byte_vec out = {NULL, 0, 0};
    for (;;) {
        uint32_t bfinal = 0, btype = 0;
        if (!prpl_br_read(&r, 1, &bfinal) || !prpl_br_read(&r, 2, &btype)) {
            free(out.data);
            return false;
        }
        bool ok = false;
        if (btype == 0) {
            ok = prpl_decode_stored(&r, &out);
        } else if (btype == 1 || btype == 2) {
            prpl_huff lt, dt;
            if (btype == 1) {
                prpl_build_fixed(&lt, &dt);
                ok = prpl_decode_huff_block(&r, &lt, &dt, &out);
            } else {
                ok = prpl_read_dynamic(&r, &lt, &dt) && prpl_decode_huff_block(&r, &lt, &dt, &out);
            }
        }
        if (!ok) {
            free(out.data);
            return false;
        }
        if (bfinal) {
            break;
        }
    }
    *out_buf = out.data;
    *out_len = out.len;
    return true;
}

typedef struct {
    prpl_byte_vec out;
    uint32_t buf;
    uint8_t nbits;
} prpl_bit_writer;

static bool prpl_bw_bits(prpl_bit_writer *w, uint32_t val, uint8_t n) {
    w->buf |= val << w->nbits;
    w->nbits = (uint8_t)(w->nbits + n);
    while (w->nbits >= 8) {
        if (!prpl_vec_push(&w->out, (uint8_t)(w->buf & 0xffU))) {
            return false;
        }
        w->buf >>= 8;
        w->nbits = (uint8_t)(w->nbits - 8);
    }
    return true;
}

static bool prpl_bw_msb(prpl_bit_writer *w, uint32_t val, uint8_t n) {
    uint32_t rev = 0;
    for (uint8_t i = 0; i < n; i++) {
        if ((val >> i) & 1U) {
            rev |= 1U << (n - 1 - i);
        }
    }
    return prpl_bw_bits(w, rev, n);
}

static bool prpl_bw_fixed_lit(prpl_bit_writer *w, uint16_t sym) {
    if (sym <= 143) {
        return prpl_bw_msb(w, 0x30U + sym, 8);
    }
    if (sym <= 255) {
        return prpl_bw_msb(w, 0x190U + (sym - 144U), 9);
    }
    if (sym <= 279) {
        return prpl_bw_msb(w, sym - 256U, 7);
    }
    return prpl_bw_msb(w, 0xc0U + (sym - 280U), 8);
}

/* Compress raw bytes using RFC 1951 DEFLATE (fixed Huffman). Caller frees *out_buf. */
static bool prpl_deflate_compress(const uint8_t *in, size_t in_len, uint8_t **out_buf,
                                  size_t *out_len) {
    prpl_bit_writer w = {{NULL, 0, 0}, 0, 0};
    if (!prpl_bw_bits(&w, 1, 1) || !prpl_bw_bits(&w, 1, 2)) {
        free(w.out.data);
        return false;
    }
    for (size_t i = 0; i < in_len; i++) {
        if (!prpl_bw_fixed_lit(&w, in[i])) {
            free(w.out.data);
            return false;
        }
    }
    if (!prpl_bw_fixed_lit(&w, 256)) {
        free(w.out.data);
        return false;
    }
    if (w.nbits > 0 && !prpl_vec_push(&w.out, (uint8_t)(w.buf & 0xffU))) {
        free(w.out.data);
        return false;
    }
    *out_buf = w.out.data;
    *out_len = w.out.len;
    return true;
}

/* Compress bytes into RFC 1952 GZIP stream. Caller frees *out_buf. */
static bool prpl_gzip_compress(const uint8_t *in, size_t in_len, uint8_t **out_buf,
                               size_t *out_len) {
    uint8_t *def = NULL;
    size_t def_len = 0;
    if (!prpl_deflate_compress(in, in_len, &def, &def_len)) {
        return false;
    }
    size_t total = 10 + def_len + 8;
    uint8_t *gz = (uint8_t *)malloc(total);
    if (!gz) {
        free(def);
        return false;
    }
    const uint8_t hdr[10] = {0x1f, 0x8b, 0x08, 0x00, 0, 0, 0, 0, 0, 0xff};
    memcpy(gz, hdr, 10);
    memcpy(gz + 10, def, def_len);
    free(def);
    uint32_t crc = prpl_crc32_ieee(in, in_len);
    uint32_t isz = (uint32_t)in_len;
    for (int i = 0; i < 4; i++) {
        gz[10 + def_len + i] = (uint8_t)((crc >> (8 * i)) & 0xffU);
        gz[14 + def_len + i] = (uint8_t)((isz >> (8 * i)) & 0xffU);
    }
    *out_buf = gz;
    *out_len = total;
    return true;
}

static bool prpl_skip_gzip_hdr(const uint8_t *in, size_t in_len, size_t *pos_out) {
    if (in_len < 18 || in[0] != 0x1f || in[1] != 0x8b || in[2] != 0x08) {
        return false;
    }
    uint8_t flg = in[3];
    size_t pos = 10;
    if (flg & 0x04) {
        if (pos + 2 > in_len) {
            return false;
        }
        pos += 2 + ((size_t)in[pos] | ((size_t)in[pos + 1] << 8));
    }
    if (flg & 0x08) {
        while (pos < in_len && in[pos] != 0) {
            pos++;
        }
        pos++;
    }
    if (flg & 0x10) {
        while (pos < in_len && in[pos] != 0) {
            pos++;
        }
        pos++;
    }
    if (flg & 0x02) {
        pos += 2;
    }
    if (pos + 8 > in_len) {
        return false;
    }
    *pos_out = pos;
    return true;
}

/* Decompress RFC 1952 GZIP stream with CRC-32 and ISIZE verification. Caller frees *out_buf. */
static bool prpl_gzip_decompress(const uint8_t *in, size_t in_len, uint8_t **out_buf,
                                 size_t *out_len) {
    size_t pos = 0;
    if (!prpl_skip_gzip_hdr(in, in_len, &pos)) {
        return false;
    }
    size_t tr = in_len - 8;
    if (!prpl_deflate_decompress(in + pos, tr - pos, out_buf, out_len)) {
        return false;
    }
    uint32_t want_crc = (uint32_t)in[tr] | ((uint32_t)in[tr + 1] << 8) |
                        ((uint32_t)in[tr + 2] << 16) | ((uint32_t)in[tr + 3] << 24);
    uint32_t want_sz = (uint32_t)in[tr + 4] | ((uint32_t)in[tr + 5] << 8) |
                       ((uint32_t)in[tr + 6] << 16) | ((uint32_t)in[tr + 7] << 24);
    if (prpl_crc32_ieee(*out_buf, *out_len) != want_crc || (uint32_t)(*out_len) != want_sz) {
        free(*out_buf);
        *out_buf = NULL;
        *out_len = 0;
        return false;
    }
    return true;
}

static prpl_val_t pv_compress_hex_decode_op(const char *hex, bool is_gzip) {
    size_t hlen = strlen(hex);
    if ((hlen & 1u) != 0u) {
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    size_t max_in = hlen / 2u + 1u;
    uint8_t *raw = (uint8_t *)malloc(max_in);
    if (!raw) {
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    size_t raw_len = 0;
    if (!pv_crypto_from_hex(hex, raw, max_in, &raw_len)) {
        free(raw);
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    uint8_t *out = NULL;
    size_t out_len = 0;
    bool ok = is_gzip ? prpl_gzip_decompress(raw, raw_len, &out, &out_len)
                      : prpl_deflate_decompress(raw, raw_len, &out, &out_len);
    free(raw);
    if (!ok) {
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    }
    char *buf = (char *)prpl_rt_alloc(out_len + 1u);
    if (out_len > 0u && out) {
        memcpy(buf, out, out_len);
    }
    buf[out_len] = '\0';
    free(out);
    return pv_text_n(buf, out_len);
}

static uint64_t prpl_xxh64_rotl(uint64_t x, unsigned r) { return (x << r) | (x >> (64u - r)); }

static uint64_t prpl_xxh64_le64(const uint8_t *p) {
    return (uint64_t)p[0] | ((uint64_t)p[1] << 8) | ((uint64_t)p[2] << 16) |
           ((uint64_t)p[3] << 24) | ((uint64_t)p[4] << 32) | ((uint64_t)p[5] << 40) |
           ((uint64_t)p[6] << 48) | ((uint64_t)p[7] << 56);
}

static uint32_t prpl_xxh64_le32(const uint8_t *p) {
    return (uint32_t)p[0] | ((uint32_t)p[1] << 8) | ((uint32_t)p[2] << 16) | ((uint32_t)p[3] << 24);
}

static uint64_t prpl_xxh64_round(uint64_t acc, uint64_t in) {
    acc += in * UINT64_C(0xC2B2AE3D27D4EB4F);
    acc = prpl_xxh64_rotl(acc, 31u);
    return acc * UINT64_C(0x9E3779B185EBCA87);
}

static uint64_t prpl_xxh64_merge(uint64_t acc, uint64_t val) {
    acc ^= prpl_xxh64_round(0u, val);
    return acc * UINT64_C(0x9E3779B185EBCA87) + UINT64_C(0x85EBCA77C2B2AE63);
}

static uint64_t prpl_xxh64(const uint8_t *data, size_t len) {
    const uint64_t p1 = UINT64_C(0x9E3779B185EBCA87);
    const uint64_t p2 = UINT64_C(0xC2B2AE3D27D4EB4F);
    const uint64_t p3 = UINT64_C(0x165667B19E3779F9);
    const uint64_t p4 = UINT64_C(0x85EBCA77C2B2AE63);
    const uint64_t p5 = UINT64_C(0x27D4EB2F165667C5);
    size_t i = 0;
    uint64_t h;
    if (len >= 32u) {
        uint64_t v1 = p1 + p2, v2 = p2, v3 = 0u, v4 = 0u - p1;
        while (i + 32u <= len) {
            v1 = prpl_xxh64_round(v1, prpl_xxh64_le64(data + i));
            v2 = prpl_xxh64_round(v2, prpl_xxh64_le64(data + i + 8u));
            v3 = prpl_xxh64_round(v3, prpl_xxh64_le64(data + i + 16u));
            v4 = prpl_xxh64_round(v4, prpl_xxh64_le64(data + i + 24u));
            i += 32u;
        }
        h = prpl_xxh64_rotl(v1, 1u) + prpl_xxh64_rotl(v2, 7u) + prpl_xxh64_rotl(v3, 12u) +
            prpl_xxh64_rotl(v4, 18u);
        h = prpl_xxh64_merge(h, v1);
        h = prpl_xxh64_merge(h, v2);
        h = prpl_xxh64_merge(h, v3);
        h = prpl_xxh64_merge(h, v4);
    } else {
        h = p5;
    }
    h += (uint64_t)len;
    while (i + 8u <= len) {
        h ^= prpl_xxh64_round(0u, prpl_xxh64_le64(data + i));
        h = prpl_xxh64_rotl(h, 27u) * p1 + p4;
        i += 8u;
    }
    if (i + 4u <= len) {
        h ^= (uint64_t)prpl_xxh64_le32(data + i) * p1;
        h = prpl_xxh64_rotl(h, 23u) * p2 + p3;
        i += 4u;
    }
    while (i < len) {
        h ^= (uint64_t)data[i] * p5;
        h = prpl_xxh64_rotl(h, 11u) * p1;
        i++;
    }
    h ^= h >> 33u;
    h *= p2;
    h ^= h >> 29u;
    h *= p3;
    return h ^ (h >> 32u);
}

static bool prpl_zstd_push_bytes(uint8_t **buf, size_t *len, size_t *cap, const uint8_t *src,
                                 size_t n) {
    if (*len + n > *cap) {
        size_t nc = *cap ? *cap * 2u : 256u;
        while (nc < *len + n)
            nc *= 2u;
        uint8_t *nb = (uint8_t *)realloc(*buf, nc);
        if (!nb)
            return false;
        *buf = nb;
        *cap = nc;
    }
    if (n > 0u)
        memcpy(*buf + *len, src, n);
    *len += n;
    return true;
}

static bool prpl_zstd_has_run8(const uint8_t *in, size_t end, size_t max_end) {
    if (end + 8u > max_end)
        return false;
    for (size_t k = 1u; k < 8u; k++) {
        if (in[end + k] != in[end])
            return false;
    }
    return true;
}

static bool prpl_zstd_emit_chunk(const uint8_t *in, size_t in_len, size_t *pos_io, uint8_t **buf,
                                 size_t *len, size_t *cap) {
    size_t pos = *pos_io;
    size_t max_end = (pos + 131072u < in_len) ? (pos + 131072u) : in_len;
    uint8_t b0 = in[pos];
    size_t run = 1u;
    while (pos + run < max_end && in[pos + run] == b0)
        run++;
    if (run >= 8u) {
        uint32_t last = (pos + run >= in_len) ? 1u : 0u;
        uint32_t h = last | (1u << 1u) | ((uint32_t)run << 3u);
        uint8_t bh[4] = {(uint8_t)h, (uint8_t)(h >> 8u), (uint8_t)(h >> 16u), b0};
        *pos_io = pos + run;
        return prpl_zstd_push_bytes(buf, len, cap, bh, 4u);
    }
    size_t end = pos + run;
    while (end < max_end && !prpl_zstd_has_run8(in, end, max_end))
        end++;
    uint32_t last = (end >= in_len) ? 1u : 0u;
    uint32_t h = last | ((uint32_t)(end - pos) << 3u);
    uint8_t bh[3] = {(uint8_t)h, (uint8_t)(h >> 8u), (uint8_t)(h >> 16u)};
    *pos_io = end;
    return prpl_zstd_push_bytes(buf, len, cap, bh, 3u) &&
           prpl_zstd_push_bytes(buf, len, cap, in + pos, end - pos);
}

static bool prpl_zstd_compress(const uint8_t *in, size_t in_len, uint8_t **out, size_t *out_len) {
    uint8_t *buf = NULL;
    size_t len = 0u, cap = 0u;
    uint8_t hdr[9] = {0x28u,
                      0xb5u,
                      0x2fu,
                      0xfdu,
                      0xa4u,
                      (uint8_t)(in_len & 0xffu),
                      (uint8_t)((in_len >> 8u) & 0xffu),
                      (uint8_t)((in_len >> 16u) & 0xffu),
                      (uint8_t)((in_len >> 24u) & 0xffu)};
    if (!prpl_zstd_push_bytes(&buf, &len, &cap, hdr, 9u))
        return false;
    bool ok = true;
    if (in_len == 0u) {
        uint8_t bh[3] = {1u, 0u, 0u};
        ok = prpl_zstd_push_bytes(&buf, &len, &cap, bh, 3u);
    } else {
        size_t pos = 0u;
        while (ok && pos < in_len)
            ok = prpl_zstd_emit_chunk(in, in_len, &pos, &buf, &len, &cap);
    }
    uint32_t csum = (uint32_t)prpl_xxh64(in, in_len);
    uint8_t cs[4] = {(uint8_t)csum, (uint8_t)(csum >> 8u), (uint8_t)(csum >> 16u),
                     (uint8_t)(csum >> 24u)};
    if (!ok || !prpl_zstd_push_bytes(&buf, &len, &cap, cs, 4u)) {
        free(buf);
        return false;
    }
    *out = buf;
    *out_len = len;
    return true;
}

static bool prpl_zstd_parse_hdr(const uint8_t *in, size_t in_len, size_t *pos_out, bool *has_exp,
                                uint64_t *exp_len, bool *has_csum) {
    static const size_t kDictBytes[4] = {0u, 1u, 2u, 4u};
    if (in_len < 5u || in[0] != 0x28u || in[1] != 0xb5u || in[2] != 0x2fu || in[3] != 0xfdu)
        return false;
    uint8_t fhd = in[4];
    uint8_t fcs_flag = (fhd >> 6u) & 3u;
    bool single_seg = (fhd & 0x20u) != 0u;
    *has_csum = (fhd & 0x04u) != 0u;
    size_t pos = (single_seg ? 5u : 6u) + kDictBytes[fhd & 3u];
    const size_t fcs_table[4] = {single_seg ? 1u : 0u, 2u, 4u, 8u};
    size_t fcs_size = fcs_table[fcs_flag];
    if (pos + fcs_size > in_len)
        return false;
    *has_exp = fcs_size > 0u;
    *exp_len = 0u;
    if (fcs_size == 1u)
        *exp_len = in[pos];
    else if (fcs_size == 2u)
        *exp_len = (uint64_t)(in[pos] | ((uint16_t)in[pos + 1u] << 8u)) + 256u;
    else if (fcs_size == 4u)
        *exp_len = prpl_xxh64_le32(in + pos);
    else if (fcs_size == 8u)
        *exp_len = prpl_xxh64_le64(in + pos);
    *pos_out = pos + fcs_size;
    return true;
}

static bool prpl_zstd_push_rle(uint8_t **buf, size_t *len, size_t *cap, uint8_t v, size_t bsize) {
    if (*len + bsize > *cap) {
        size_t nc = *cap ? *cap * 2u : 256u;
        while (nc < *len + bsize)
            nc *= 2u;
        uint8_t *nb = (uint8_t *)realloc(*buf, nc);
        if (!nb)
            return false;
        *buf = nb;
        *cap = nc;
    }
    if (bsize > 0u)
        memset(*buf + *len, v, bsize);
    *len += bsize;
    return true;
}

static bool prpl_zstd_read_block(const uint8_t *in, size_t in_len, size_t *pos_io, uint8_t **buf,
                                 size_t *len, size_t *cap, bool *last_out) {
    size_t pos = *pos_io;
    if (pos + 3u > in_len)
        return false;
    uint32_t bh =
        (uint32_t)in[pos] | ((uint32_t)in[pos + 1u] << 8u) | ((uint32_t)in[pos + 2u] << 16u);
    pos += 3u;
    *last_out = (bh & 1u) != 0u;
    uint32_t btype = (bh >> 1u) & 3u;
    size_t bsize = (size_t)(bh >> 3u);
    if (*len + bsize > 64u * 1024u * 1024u)
        return false;
    if (btype == 0u) {
        if (pos + bsize > in_len || !prpl_zstd_push_bytes(buf, len, cap, in + pos, bsize))
            return false;
        *pos_io = pos + bsize;
        return true;
    }
    if (btype == 1u && pos < in_len) {
        *pos_io = pos + 1u;
        return prpl_zstd_push_rle(buf, len, cap, in[pos], bsize);
    }
    return false;
}

static bool prpl_zstd_decompress(const uint8_t *in, size_t in_len, uint8_t **out, size_t *out_len) {
    size_t pos = 0u;
    bool has_exp = false, has_csum = false;
    uint64_t exp_len = 0u;
    if (!prpl_zstd_parse_hdr(in, in_len, &pos, &has_exp, &exp_len, &has_csum))
        return false;
    uint8_t *buf = NULL;
    size_t len = 0u, cap = 0u;
    bool last = false;
    while (!last) {
        if (!prpl_zstd_read_block(in, in_len, &pos, &buf, &len, &cap, &last)) {
            free(buf);
            return false;
        }
    }
    bool bad_len = has_exp && (uint64_t)len != exp_len;
    bool bad_csum = has_csum && (pos + 4u > in_len ||
                                 (uint32_t)prpl_xxh64(buf, len) != prpl_xxh64_le32(in + pos));
    if (bad_len || bad_csum) {
        free(buf);
        return false;
    }
    *out = buf;
    *out_len = len;
    return true;
}

static prpl_val_t pv_zstd_hex_decompress(const char *a0) {
    size_t hlen = strlen(a0);
    if ((hlen & 1u) != 0u || hlen == 0u)
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    size_t raw_len = hlen / 2u;
    uint8_t *raw = (uint8_t *)malloc(raw_len);
    if (!raw)
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    for (size_t i = 0; i < raw_len; i++) {
        int hi = pv_hex_nibble(a0[2u * i]);
        int lo = pv_hex_nibble(a0[2u * i + 1u]);
        if (hi < 0 || lo < 0) {
            free(raw);
            return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
        }
        raw[i] = (uint8_t)((hi << 4) | lo);
    }
    uint8_t *out = NULL;
    size_t out_len = 0u;
    bool ok = prpl_zstd_decompress(raw, raw_len, &out, &out_len);
    free(raw);
    if (!ok)
        return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
    char *buf = (char *)prpl_rt_alloc(out_len + 1u);
    if (out_len > 0u && out)
        memcpy(buf, out, out_len);
    buf[out_len] = '\0';
    free(out);
    return pv_text_n(buf, out_len);
}

static prpl_val_t pv_std_compress(const char *method, int argc, const prpl_val_t *argv) {
    const char *a0 = argc > 0 ? pv_to_str(argv[0]) : "";
    if (strcmp(method, "deflate") == 0 || strcmp(method, "gzip") == 0 ||
        strcmp(method, "zstd_compress") == 0) {
        uint8_t *out = NULL;
        size_t out_len = 0;
        size_t in_len = (argc > 0 && argv[0].tag == PV_TEXT) ? pv_text_bytes(argv[0]) : strlen(a0);
        bool ok = strcmp(method, "gzip") == 0
                      ? prpl_gzip_compress((const uint8_t *)a0, in_len, &out, &out_len)
                  : strcmp(method, "zstd_compress") == 0
                      ? prpl_zstd_compress((const uint8_t *)a0, in_len, &out, &out_len)
                      : prpl_deflate_compress((const uint8_t *)a0, in_len, &out, &out_len);
        if (!ok)
            return pv_err("ValidationError", PRPL_MSG_INVALID_CRYPTO_LEN);
        prpl_val_t res = pv_crypto_to_hex(out, out_len);
        free(out);
        return res;
    }
    if (strcmp(method, "inflate") == 0)
        return pv_compress_hex_decode_op(a0, false);
    if (strcmp(method, "gunzip") == 0)
        return pv_compress_hex_decode_op(a0, true);
    if (strcmp(method, "zstd_decompress") == 0)
        return pv_zstd_hex_decompress(a0);
    return pv_null();
}
#endif
