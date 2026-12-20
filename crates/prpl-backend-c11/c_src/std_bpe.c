/* Pure-MIT ISO C11 std/bpe: high-throughput Hugging Face Byte-Level BPE engine.
 * Uses 256-byte LUT pre-tokenization, FNV-1a open-addressed vocab/merge/piece tables,
 * and zero-copy byte-slice caching. Zero external dependencies. */

#define PRPL_BPE_VOCAB_CAP 16384u
#define PRPL_BPE_MERGE_CAP 32768u
#define PRPL_BPE_CACHE_CAP 65536u

typedef struct {
    const char *key;
    uint32_t len;
    uint32_t hash;
    int32_t val;
    uint8_t used;
} prpl_bpe_kv;

typedef struct {
    const uint8_t *key;
    uint32_t len;
    uint32_t hash;
    uint32_t ids_off;
    uint16_t ids_len;
    uint8_t used;
} prpl_bpe_cache_slot;

static uint8_t g_bpe_tables_ready = 0u;
static char g_bpe_b2u[256][4];
static uint8_t g_bpe_b2u_len[256];
static uint8_t g_bpe_cp2b[512];
static uint8_t g_bpe_cls[256];
static uint8_t g_bpe_cont[5][256];

static prpl_bpe_kv *g_bpe_vocab = NULL;
static prpl_bpe_kv *g_bpe_merges = NULL;
static char **g_bpe_id_to_tok = NULL;
static uint32_t g_bpe_vocab_size = 0u;
static uint32_t g_bpe_max_id = 0u;

static prpl_bpe_cache_slot *g_bpe_cache = NULL;
static uint32_t g_bpe_cache_used = 0u;
static int32_t *g_bpe_ids_pool = NULL;
static size_t g_bpe_ids_len = 0u;
static size_t g_bpe_ids_cap = 0u;
static uint8_t *g_bpe_key_pool = NULL;
static size_t g_bpe_key_len = 0u;
static size_t g_bpe_key_cap = 0u;

static uint32_t prpl_bpe_fnv1a(const uint8_t *p, size_t n) {
    uint32_t h = 2166136261u;
    for (size_t i = 0u; i < n; i++) {
        h ^= (uint32_t)p[i];
        h *= 16777619u;
    }
    return h ? h : 1u;
}

static bool prpl_bpe_is_ws_byte(int b) {
    return b == 32 || b == 9 || b == 10 || b == 13 || b == 12 || b == 11;
}

static bool prpl_bpe_is_word_start(int b) {
    return (b >= 65 && b <= 90) || (b >= 97 && b <= 122) || b == 95;
}

static bool prpl_bpe_is_direct_byte(int b) {
    return (b >= 33 && b <= 126) || (b >= 161 && b <= 172) || (b >= 174 && b <= 255);
}

static void prpl_bpe_init_byte(int b, uint32_t *extra) {
    uint32_t cp = prpl_bpe_is_direct_byte(b) ? (uint32_t)b : (256u + (*extra)++);
    if (cp < 128u) {
        g_bpe_b2u[b][0] = (char)cp;
        g_bpe_b2u[b][1] = '\0';
        g_bpe_b2u_len[b] = 1u;
    } else {
        g_bpe_b2u[b][0] = (char)(192u + (cp >> 6));
        g_bpe_b2u[b][1] = (char)(128u + (cp & 63u));
        g_bpe_b2u[b][2] = '\0';
        g_bpe_b2u_len[b] = 2u;
    }
    if (cp < 512u)
        g_bpe_cp2b[cp] = (uint8_t)b;
    bool ws = prpl_bpe_is_ws_byte(b);
    bool alpha = prpl_bpe_is_word_start(b);
    bool digit = (b >= 48 && b <= 57);
    g_bpe_cls[b] = alpha ? 1u : (digit ? 2u : (ws ? 4u : 3u));
    g_bpe_cont[1][b] = (alpha || digit) ? 1u : 0u;
    g_bpe_cont[2][b] = digit ? 1u : 0u;
    g_bpe_cont[3][b] = (!ws && !alpha && !digit) ? 1u : 0u;
    g_bpe_cont[4][b] = ws ? 1u : 0u;
}

static void prpl_bpe_init_tables(void) {
    if (g_bpe_tables_ready)
        return;
    uint32_t extra = 0u;
    for (int b = 0; b < 256; b++)
        prpl_bpe_init_byte(b, &extra);
    g_bpe_tables_ready = 1u;
}

static void prpl_bpe_kv_put(prpl_bpe_kv *tbl, uint32_t mask, const char *key, uint32_t len,
                            int32_t val) {
    uint32_t h = prpl_bpe_fnv1a((const uint8_t *)key, len);
    uint32_t idx = h & mask;
    while (tbl[idx].used) {
        if (tbl[idx].hash == h && tbl[idx].len == len && memcmp(tbl[idx].key, key, len) == 0) {
            tbl[idx].val = val;
            return;
        }
        idx = (idx + 1u) & mask;
    }
    char *copy = (char *)malloc(len + 1u);
    if (!copy)
        return;
    memcpy(copy, key, len);
    copy[len] = '\0';
    tbl[idx].key = copy;
    tbl[idx].len = len;
    tbl[idx].hash = h;
    tbl[idx].val = val;
    tbl[idx].used = 1u;
}

static int32_t prpl_bpe_kv_get(const prpl_bpe_kv *tbl, uint32_t mask, const char *key,
                               uint32_t len) {
    if (!tbl)
        return -1;
    uint32_t h = prpl_bpe_fnv1a((const uint8_t *)key, len);
    uint32_t idx = h & mask;
    while (tbl[idx].used) {
        if (tbl[idx].hash == h && tbl[idx].len == len && memcmp(tbl[idx].key, key, len) == 0)
            return tbl[idx].val;
        idx = (idx + 1u) & mask;
    }
    return -1;
}

static void prpl_bpe_reset(void) {
    if (g_bpe_vocab) {
        for (uint32_t i = 0u; i < PRPL_BPE_VOCAB_CAP; i++)
            free((void *)g_bpe_vocab[i].key);
        free(g_bpe_vocab);
    }
    if (g_bpe_merges) {
        for (uint32_t i = 0u; i < PRPL_BPE_MERGE_CAP; i++)
            free((void *)g_bpe_merges[i].key);
        free(g_bpe_merges);
    }
    if (g_bpe_id_to_tok) {
        for (uint32_t i = 0u; i <= g_bpe_max_id; i++)
            free(g_bpe_id_to_tok[i]);
        free(g_bpe_id_to_tok);
    }
    free(g_bpe_cache);
    g_bpe_vocab = (prpl_bpe_kv *)calloc(PRPL_BPE_VOCAB_CAP, sizeof(prpl_bpe_kv));
    g_bpe_merges = (prpl_bpe_kv *)calloc(PRPL_BPE_MERGE_CAP, sizeof(prpl_bpe_kv));
    g_bpe_cache = (prpl_bpe_cache_slot *)calloc(PRPL_BPE_CACHE_CAP, sizeof(prpl_bpe_cache_slot));
    g_bpe_id_to_tok = NULL;
    g_bpe_vocab_size = 0u;
    g_bpe_max_id = 0u;
    g_bpe_cache_used = 0u;
    g_bpe_ids_len = 0u;
    g_bpe_key_len = 0u;
}

static void prpl_bpe_load_vocab_rec(const prpl_vrec_t *vrec) {
    uint32_t max_id = 0u;
    for (int64_t i = 0; i < vrec->len; i++) {
        int64_t id = vrec->entries[i].val.tag == PV_INT ? vrec->entries[i].val.as.i : 0;
        if (id >= 0 && (uint32_t)id > max_id)
            max_id = (uint32_t)id;
    }
    g_bpe_max_id = max_id;
    g_bpe_id_to_tok = (char **)calloc((size_t)max_id + 1u, sizeof(char *));
    for (int64_t i = 0; i < vrec->len; i++) {
        const char *k = vrec->entries[i].key;
        int64_t id = vrec->entries[i].val.tag == PV_INT ? vrec->entries[i].val.as.i : 0;
        uint32_t klen = (uint32_t)strlen(k);
        prpl_bpe_kv_put(g_bpe_vocab, PRPL_BPE_VOCAB_CAP - 1u, k, klen, (int32_t)id);
        if (g_bpe_id_to_tok && id >= 0 && (uint32_t)id <= max_id) {
            char *dup = (char *)malloc(klen + 1u);
            if (dup) {
                memcpy(dup, k, klen + 1u);
                g_bpe_id_to_tok[(uint32_t)id] = dup;
            }
        }
        g_bpe_vocab_size++;
    }
}

static void prpl_bpe_load_merges_list(const prpl_vlist_t *mlist) {
    char pair[256];
    for (int64_t r = 0; r < mlist->len; r++) {
        prpl_val_t item = pv_coll_item(mlist, r);
        int plen = 0;
        if (item.tag == PV_LIST && item.as.list && item.as.list->len == 2) {
            const char *a = pv_to_str(pv_coll_item(item.as.list, 0));
            const char *b = pv_to_str(pv_coll_item(item.as.list, 1));
            plen = snprintf(pair, sizeof(pair), "%s %s", a, b);
        } else if (item.tag == PV_TEXT && item.as.s) {
            plen = snprintf(pair, sizeof(pair), "%s", item.as.s);
        }
        if (plen > 0 && (size_t)plen < sizeof(pair))
            prpl_bpe_kv_put(g_bpe_merges, PRPL_BPE_MERGE_CAP - 1u, pair, (uint32_t)plen,
                            (int32_t)r);
    }
}

static prpl_val_t pv_bpe_load(const char *path) {
    prpl_bpe_init_tables();
    FILE *f = fopen(path, "rb");
    if (!f)
        return pv_int(-1);
    fseek(f, 0, SEEK_END);
    long sz = ftell(f);
    fseek(f, 0, SEEK_SET);
    if (sz <= 0 || sz > 64 * 1024 * 1024) {
        fclose(f);
        return pv_int(-1);
    }
    char *raw = (char *)malloc((size_t)sz + 1u);
    if (!raw || fread(raw, 1u, (size_t)sz, f) != (size_t)sz) {
        free(raw);
        fclose(f);
        return pv_int(-1);
    }
    fclose(f);
    raw[sz] = '\0';
    prpl_val_t raw_arg = pv_text(raw);
    prpl_val_t doc = pv_std_json("decode", 1, &raw_arg);
    free(raw);
    if (doc.tag != PV_REC || !doc.as.rec)
        return pv_int(-1);
    prpl_val_t model = pv_rec_get_field(doc, "model");
    prpl_val_t root = (model.tag == PV_REC && model.as.rec) ? model : doc;
    prpl_val_t vocab = pv_rec_get_field(root, "vocab");
    prpl_val_t merges = pv_rec_get_field(root, "merges");
    if (vocab.tag != PV_REC || !vocab.as.rec || merges.tag != PV_LIST || !merges.as.list)
        return pv_int(-1);
    prpl_bpe_reset();
    prpl_bpe_load_vocab_rec(vocab.as.rec);
    prpl_bpe_load_merges_list(merges.as.list);
    return pv_int((int64_t)g_bpe_vocab_size);
}

static prpl_val_t pv_bpe_vocab_size(void) { return pv_int((int64_t)g_bpe_vocab_size); }

static void prpl_bpe_ensure_pools(size_t need_keys, size_t need_ids) {
    if (g_bpe_key_len + need_keys > g_bpe_key_cap) {
        size_t ncap = g_bpe_key_cap ? g_bpe_key_cap * 2u : 262144u;
        while (ncap < g_bpe_key_len + need_keys)
            ncap *= 2u;
        uint8_t *np = (uint8_t *)realloc(g_bpe_key_pool, ncap);
        if (np) {
            if (g_bpe_key_pool && np != g_bpe_key_pool && g_bpe_cache) {
                ptrdiff_t diff = np - g_bpe_key_pool;
                for (uint32_t i = 0u; i < PRPL_BPE_CACHE_CAP; i++)
                    if (g_bpe_cache[i].used)
                        g_bpe_cache[i].key += diff;
            }
            g_bpe_key_pool = np;
            g_bpe_key_cap = ncap;
        }
    }
    if (g_bpe_ids_len + need_ids > g_bpe_ids_cap) {
        size_t ncap = g_bpe_ids_cap ? g_bpe_ids_cap * 2u : 262144u;
        while (ncap < g_bpe_ids_len + need_ids)
            ncap *= 2u;
        int32_t *np = (int32_t *)realloc(g_bpe_ids_pool, ncap * sizeof(int32_t));
        if (np) {
            g_bpe_ids_pool = np;
            g_bpe_ids_cap = ncap;
        }
    }
}

static size_t prpl_bpe_merge_piece(const uint8_t *piece, size_t plen, int32_t *ids_out,
                                   size_t ids_cap) {
    char *syms[512];
    uint16_t slens[512];
    size_t count = plen < 512u ? plen : 512u;
    for (size_t i = 0u; i < count; i++) {
        uint8_t b = piece[i];
        uint8_t ul = g_bpe_b2u_len[b];
        syms[i] = (char *)malloc((size_t)ul + 1u);
        memcpy(syms[i], g_bpe_b2u[b], (size_t)ul + 1u);
        slens[i] = ul;
    }
    char pair[512];
    while (count >= 2u) {
        int32_t best_r = 2147483647;
        size_t best_i = count;
        for (size_t i = 0u; i + 1u < count; i++) {
            size_t tot = (size_t)slens[i] + 1u + (size_t)slens[i + 1u];
            if (tot < sizeof(pair)) {
                memcpy(pair, syms[i], slens[i]);
                pair[slens[i]] = ' ';
                memcpy(pair + slens[i] + 1u, syms[i + 1u], slens[i + 1u]);
                int32_t r =
                    prpl_bpe_kv_get(g_bpe_merges, PRPL_BPE_MERGE_CAP - 1u, pair, (uint32_t)tot);
                if (r >= 0 && r < best_r) {
                    best_r = r;
                    best_i = i;
                }
            }
        }
        if (best_i == count)
            break;
        uint16_t nl = (uint16_t)(slens[best_i] + slens[best_i + 1u]);
        char *m = (char *)malloc((size_t)nl + 1u);
        memcpy(m, syms[best_i], slens[best_i]);
        memcpy(m + slens[best_i], syms[best_i + 1u], slens[best_i + 1u]);
        m[nl] = '\0';
        free(syms[best_i]);
        free(syms[best_i + 1u]);
        syms[best_i] = m;
        slens[best_i] = nl;
        for (size_t k = best_i + 1u; k + 1u < count; k++) {
            syms[k] = syms[k + 1u];
            slens[k] = slens[k + 1u];
        }
        count--;
    }
    size_t out_n = count < ids_cap ? count : ids_cap;
    for (size_t i = 0u; i < count; i++) {
        if (i < out_n) {
            int32_t id =
                prpl_bpe_kv_get(g_bpe_vocab, PRPL_BPE_VOCAB_CAP - 1u, syms[i], (uint32_t)slens[i]);
            ids_out[i] = id >= 0 ? id : 0;
        }
        free(syms[i]);
    }
    return out_n;
}

static const int32_t *prpl_bpe_lookup_or_cache(const uint8_t *piece, size_t plen, int32_t *tmp_ids,
                                               size_t *out_n) {
    const uint32_t mask = PRPL_BPE_CACHE_CAP - 1u;
    uint32_t h = prpl_bpe_fnv1a(piece, plen);
    uint32_t idx = h & mask;
    if (g_bpe_cache) {
        while (g_bpe_cache[idx].used) {
            if (g_bpe_cache[idx].hash == h && g_bpe_cache[idx].len == (uint32_t)plen &&
                memcmp(g_bpe_cache[idx].key, piece, plen) == 0) {
                *out_n = g_bpe_cache[idx].ids_len;
                return g_bpe_ids_pool + g_bpe_cache[idx].ids_off;
            }
            idx = (idx + 1u) & mask;
        }
    }
    size_t n = prpl_bpe_merge_piece(piece, plen, tmp_ids, 512u);
    *out_n = n;
    if (!g_bpe_cache || g_bpe_cache_used >= (PRPL_BPE_CACHE_CAP * 3u) / 4u || plen > 256u)
        return tmp_ids;
    prpl_bpe_ensure_pools(plen, n);
    if (!g_bpe_key_pool || !g_bpe_ids_pool)
        return tmp_ids;
    uint8_t *kp = g_bpe_key_pool + g_bpe_key_len;
    memcpy(kp, piece, plen);
    g_bpe_key_len += plen;
    uint32_t ioff = (uint32_t)g_bpe_ids_len;
    memcpy(g_bpe_ids_pool + ioff, tmp_ids, n * sizeof(int32_t));
    g_bpe_ids_len += n;
    g_bpe_cache[idx].key = kp;
    g_bpe_cache[idx].len = (uint32_t)plen;
    g_bpe_cache[idx].hash = h;
    g_bpe_cache[idx].ids_off = ioff;
    g_bpe_cache[idx].ids_len = (uint16_t)n;
    g_bpe_cache[idx].used = 1u;
    g_bpe_cache_used++;
    return g_bpe_ids_pool + ioff;
}

static void prpl_bpe_encode_span(const uint8_t *bs, size_t n, int32_t **out_buf, size_t *out_len,
                                 size_t *out_cap) {
    size_t pos = 0u;
    int32_t tmp_ids[512];
    while (pos < n) {
        size_t body =
            (bs[pos] == 32u && pos + 1u < n && g_bpe_cls[bs[pos + 1u]] != 4u) ? pos + 1u : pos;
        uint8_t cls = g_bpe_cls[bs[body]];
        size_t end = body + 1u;
        const uint8_t *cont = g_bpe_cont[cls];
        while (end < n && cont[bs[end]])
            end++;
        size_t src_n = 0u;
        const int32_t *src_ids = prpl_bpe_lookup_or_cache(bs + pos, end - pos, tmp_ids, &src_n);
        if (*out_len + src_n + 2u > *out_cap) {
            size_t ncap = *out_cap ? *out_cap * 2u : 1024u;
            while (ncap < *out_len + src_n + 2u)
                ncap *= 2u;
            *out_buf = (int32_t *)realloc(*out_buf, ncap * sizeof(int32_t));
            *out_cap = ncap;
        }
        memcpy(*out_buf + *out_len, src_ids, src_n * sizeof(int32_t));
        *out_len += src_n;
        pos = end;
    }
}

static prpl_val_t prpl_bpe_ids_to_vlist(const int32_t *ids, size_t n) {
    prpl_val_t out = pv_list_new();
    if (n == 0u)
        return out;
    prpl_vlist_t *l = out.as.list;
    l->items = (prpl_val_t *)prpl_rt_alloc(n * sizeof(prpl_val_t));
    l->cap = (int64_t)n;
    l->len = (int64_t)n;
    for (size_t i = 0u; i < n; i++)
        l->items[i] = pv_int((int64_t)ids[i]);
    return out;
}

static prpl_val_t pv_bpe_encode(const char *input) {
    prpl_bpe_init_tables();
    size_t n = input ? strlen(input) : 0u;
    if (n == 0u)
        return pv_list_new();
    size_t cap = n / 2u + 64u;
    size_t len = 0u;
    int32_t *buf = (int32_t *)malloc(cap * sizeof(int32_t));
    prpl_bpe_encode_span((const uint8_t *)input, n, &buf, &len, &cap);
    prpl_val_t res = prpl_bpe_ids_to_vlist(buf, len);
    free(buf);
    return res;
}

static prpl_val_t pv_bpe_encode_flat(const char *joined, const char *sep) {
    prpl_bpe_init_tables();
    size_t n = joined ? strlen(joined) : 0u;
    if (n == 0u)
        return pv_list_new();
    uint8_t sbyte = (sep && sep[0]) ? (uint8_t)sep[0] : 0u;
    size_t cap = n / 2u + 256u;
    size_t len = 0u;
    int32_t *buf = (int32_t *)malloc(cap * sizeof(int32_t));
    const uint8_t *p = (const uint8_t *)joined;
    size_t start = 0u;
    for (size_t i = 0u; i <= n; i++) {
        if (i == n || (sbyte != 0u && p[i] == sbyte)) {
            if (start > 0u) {
                if (len + 2u > cap) {
                    cap *= 2u;
                    buf = (int32_t *)realloc(buf, cap * sizeof(int32_t));
                }
                buf[len++] = -1;
            }
            if (i > start)
                prpl_bpe_encode_span(p + start, i - start, &buf, &len, &cap);
            start = i + 1u;
        }
    }
    prpl_val_t res = prpl_bpe_ids_to_vlist(buf, len);
    free(buf);
    return res;
}

static prpl_val_t pv_bpe_decode(prpl_val_t ids_val) {
    prpl_bpe_init_tables();
    if (ids_val.tag != PV_LIST || !ids_val.as.list || !g_bpe_id_to_tok)
        return pv_text("");
    const prpl_vlist_t *l = ids_val.as.list;
    size_t cap = (size_t)l->len * 4u + 64u;
    uint8_t *out = (uint8_t *)prpl_rt_alloc(cap);
    size_t olen = 0u;
    for (int64_t i = 0; i < l->len; i++) {
        prpl_val_t v = pv_coll_item(l, i);
        int64_t id = v.tag == PV_INT ? v.as.i : -1;
        if (id < 0 || (uint32_t)id > g_bpe_max_id || !g_bpe_id_to_tok[(uint32_t)id])
            continue;
        const uint8_t *tok = (const uint8_t *)g_bpe_id_to_tok[(uint32_t)id];
        for (size_t j = 0u; tok[j];) {
            if (olen + 4u >= cap) {
                size_t ncap = cap * 2u;
                uint8_t *no = (uint8_t *)prpl_rt_alloc(ncap);
                memcpy(no, out, olen);
                out = no;
                cap = ncap;
            }
            uint8_t b1 = tok[j];
            if (b1 < 128u) {
                out[olen++] = g_bpe_cp2b[b1];
                j++;
            } else if (tok[j + 1u]) {
                uint32_t cp = ((uint32_t)(b1 - 192u) << 6) | (uint32_t)(tok[j + 1u] - 128u);
                out[olen++] = cp < 512u ? g_bpe_cp2b[cp] : (uint8_t)'?';
                j += 2u;
            } else {
                j++;
            }
        }
    }
    out[olen] = 0u;
    return pv_text((char *)out);
}

static prpl_val_t pv_std_bpe(const char *func, int argc, const prpl_val_t *argv) {
    if (strcmp(func, "load") == 0 && argc >= 1)
        return pv_bpe_load(pv_to_str(argv[0]));
    if (strcmp(func, "vocab_size") == 0)
        return pv_bpe_vocab_size();
    if (strcmp(func, "encode") == 0 && argc >= 1)
        return pv_bpe_encode(pv_to_str(argv[0]));
    if (strcmp(func, "encode_flat") == 0 && argc >= 2)
        return pv_bpe_encode_flat(pv_to_str(argv[0]), pv_to_str(argv[1]));
    if (strcmp(func, "decode") == 0 && argc >= 1)
        return pv_bpe_decode(argv[0]);
    return pv_null();
}
