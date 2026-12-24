/* Pure-MIT ISO C11 std/bpe: high-throughput Hugging Face Byte-Level BPE engine.
 * Uses 256-byte LUT pre-tokenization, FNV-1a open-addressed vocab/merge/piece tables,
 * and zero-copy byte-slice caching. Zero external dependencies. */

#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__)
#define PRPL_BPE_VOCAB_CAP 16384u
#define PRPL_BPE_MERGE_CAP 32768u
#define PRPL_BPE_CACHE_CAP 32768u
#define PRPL_BPE_MAX_ENTRIES (1u << 20u)
#define PRPL_BPE_MAX_SYMBOL 510u
#define PRPL_BPE_CACHE_BYTES (1u << 20u)

typedef struct {
    const char *key;
    uint32_t len;
    uint32_t hash;
    int32_t val;
    uint8_t used;
} prpl_bpe_kv;

typedef struct {
    uint32_t key_off;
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

#define PRPL_BPE_MAX_HANDLES 16

typedef struct {
    prpl_bpe_kv *vocab;
    uint32_t vocab_cap;
    prpl_bpe_kv *merges;
    uint32_t merge_cap;
    int32_t *results;
    int32_t initial[256];
    char **id_to_tok;
    uint32_t vocab_size;
    uint32_t max_id;
    prpl_bpe_cache_slot *cache;
    uint32_t cache_used;
    int32_t *ids_pool;
    size_t ids_len;
    size_t ids_cap;
    uint8_t *key_pool;
    size_t key_len;
    size_t key_cap;
    uint8_t gpt2_contractions;
    uint8_t whole, nfc;
    bool joins_newline;
    int32_t special;
    uint8_t active;
} prpl_bpe_model;

static prpl_bpe_model g_bpe_models[PRPL_BPE_MAX_HANDLES];
static int64_t prpl_bpe_generation[PRPL_BPE_MAX_HANDLES];

static int prpl_bpe_open_slot(void) {
    for (int i = 1; i < PRPL_BPE_MAX_HANDLES; i++)
        if (!g_bpe_models[i].active &&
            prpl_bpe_generation[i] <= INT64_MAX - 2 * PRPL_BPE_MAX_HANDLES)
            return i;
    return PRPL_BPE_MAX_HANDLES;
}
#if defined(__unix__) || defined(__APPLE__)
static pthread_mutex_t g_bpe_mu = PTHREAD_MUTEX_INITIALIZER;
#define PRPL_BPE_LOCK() pthread_mutex_lock(&g_bpe_mu)
#define PRPL_BPE_UNLOCK() pthread_mutex_unlock(&g_bpe_mu)
#else
#include <stdatomic.h>
static atomic_flag g_bpe_mu = ATOMIC_FLAG_INIT;
#define PRPL_BPE_LOCK()                                                                            \
    while (atomic_flag_test_and_set(&g_bpe_mu)) {                                                  \
    }
#define PRPL_BPE_UNLOCK() atomic_flag_clear(&g_bpe_mu)
#endif

static uint32_t prpl_bpe_next_pow2(uint64_t need, uint32_t min_cap) {
    uint64_t cap = min_cap;
    while (cap < need * 2u && cap < (1ULL << 24))
        cap <<= 1u;
    return (uint32_t)cap;
}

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

static bool prpl_bpe_kv_put(prpl_bpe_kv *tbl, uint32_t mask, const char *key, uint32_t len,
                            int32_t val) {
    uint32_t h = prpl_bpe_fnv1a((const uint8_t *)key, len);
    uint32_t idx = h & mask;
    while (tbl[idx].used) {
        if (tbl[idx].hash == h && tbl[idx].len == len && memcmp(tbl[idx].key, key, len) == 0) {
            return false;
        }
        idx = (idx + 1u) & mask;
    }
    char *copy = (char *)malloc(len + 1u);
    if (!copy)
        return false;
    memcpy(copy, key, len);
    copy[len] = '\0';
    tbl[idx].key = copy;
    tbl[idx].len = len;
    tbl[idx].hash = h;
    tbl[idx].val = val;
    tbl[idx].used = 1u;
    return true;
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

static PRPL_TLS char prpl_bpe_error[96];

static bool prpl_bpe_bad(const char *path) {
    snprintf(prpl_bpe_error, sizeof(prpl_bpe_error), "%s", path);
    return false;
}

static void prpl_bpe_destroy(prpl_bpe_model *m) {
    if (m->vocab) {
        for (uint32_t i = 0u; i < m->vocab_cap; i++)
            free((void *)m->vocab[i].key);
    }
    if (m->merges) {
        for (uint32_t i = 0u; i < m->merge_cap; i++)
            free((void *)m->merges[i].key);
    }
    free(m->vocab);
    free(m->merges);
    free(m->results);
    free(m->id_to_tok);
    free(m->cache);
    free(m->ids_pool);
    free(m->key_pool);
    *m = (prpl_bpe_model){0};
}

static bool prpl_bpe_allocate(prpl_bpe_model *m, uint32_t tokens, uint32_t ranks) {
    m->vocab_cap = prpl_bpe_next_pow2(tokens, PRPL_BPE_VOCAB_CAP);
    m->merge_cap = prpl_bpe_next_pow2(ranks, PRPL_BPE_MERGE_CAP);
    m->vocab = calloc(m->vocab_cap, sizeof(*m->vocab));
    m->merges = calloc(m->merge_cap, sizeof(*m->merges));
    m->results = calloc(ranks + 1u, sizeof(*m->results));
    m->cache = calloc(PRPL_BPE_CACHE_CAP, sizeof(*m->cache));
    m->max_id = tokens - 1u;
    m->vocab_size = tokens;
    m->id_to_tok = calloc(tokens, sizeof(*m->id_to_tok));
    return m->vocab && m->merges && m->results && m->cache && m->id_to_tok;
}

static int32_t prpl_bpe_token(const prpl_bpe_model *m, const char *s, size_t n) {
    if (n > PRPL_BPE_MAX_SYMBOL)
        return -1;
    return prpl_bpe_kv_get(m->vocab, m->vocab_cap - 1u, s, (uint32_t)n);
}

static bool prpl_bpe_symbols(prpl_bpe_model *m, const prpl_vrec_t *vocab) {
    for (int64_t i = 0; i < vocab->len; i++) {
        const char *key = vocab->entries[i].key;
        prpl_val_t value = vocab->entries[i].val;
        if (value.tag != PV_INT || value.as.i < 0 || value.as.i > m->max_id)
            return false;
        int32_t id = (int32_t)value.as.i;
        size_t n = strlen(key);
        if (!n || n > PRPL_BPE_MAX_SYMBOL || m->id_to_tok[id])
            return false;
        if (n > g_bpe_b2u_len[10] && strstr(key, g_bpe_b2u[10]))
            m->joins_newline = true;
        if (!prpl_bpe_kv_put(m->vocab, m->vocab_cap - 1u, key, (uint32_t)n, id))
            return false;
        m->id_to_tok[id] = (char *)key;
    }
    return true;
}

static bool prpl_bpe_vocab(prpl_bpe_model *m, const prpl_vrec_t *vocab, bool byte_level) {
    if (!prpl_bpe_symbols(m, vocab))
        return false;
    for (uint32_t i = 0; i < m->vocab_cap; i++) {
        if (m->vocab[i].used)
            m->id_to_tok[m->vocab[i].val] = (char *)m->vocab[i].key;
    }
    for (int i = 0; i < 256; i++) {
        int32_t id = prpl_bpe_token(m, g_bpe_b2u[i], g_bpe_b2u_len[i]);
        if (id < 0 && byte_level)
            return false;
        m->initial[i] = id < 0 ? 0 : id;
    }
    return true;
}

static bool prpl_bpe_pair(prpl_val_t item, const char **left, size_t *length, const char **right) {
    if (item.tag == PV_TEXT && item.as.s) {
        const char *split = strchr(item.as.s, ' ');
        if (!split)
            return false;
        *left = item.as.s;
        *length = (size_t)(split - item.as.s);
        *right = split + 1;
        return true;
    }
    if (item.tag != PV_LIST || !item.as.list || item.as.list->len != 2)
        return false;
    prpl_val_t a = pv_at(item.as.list, 0), b = pv_at(item.as.list, 1);
    if (a.tag != PV_TEXT || b.tag != PV_TEXT)
        return false;
    *left = a.as.s;
    *length = strlen(*left);
    *right = b.as.s;
    return true;
}

static bool prpl_bpe_merge_entry(prpl_bpe_model *m, prpl_val_t item, int32_t rank) {
    const char *left, *right;
    size_t n;
    if (!prpl_bpe_pair(item, &left, &n, &right))
        return false;
    size_t k = strlen(right);
    if (n + k > PRPL_BPE_MAX_SYMBOL)
        return false;
    int32_t pair[2] = {prpl_bpe_token(m, left, n), prpl_bpe_token(m, right, k)};
    if (pair[0] < 0 || pair[1] < 0)
        return false;
    char joined[PRPL_BPE_MAX_SYMBOL];
    memcpy(joined, left, n);
    memcpy(joined + n, right, k);
    m->results[rank] = prpl_bpe_token(m, joined, n + k);
    return m->results[rank] >= 0 &&
           prpl_bpe_kv_put(m->merges, m->merge_cap - 1u, (const char *)pair, sizeof(pair), rank);
}

static prpl_val_t prpl_bpe_read_json_file(const char *path) {
    FILE *f = fopen(path, "rb");
    if (!f)
        return pv_null();
    long sz = fseek(f, 0, SEEK_END) == 0 ? ftell(f) : -1;
    if (fseek(f, 0, SEEK_SET) != 0)
        sz = -1;
    if (sz <= 0 || sz > 64 * 1024 * 1024) {
        fclose(f);
        return pv_null();
    }
    char *raw = (char *)malloc((size_t)sz + 1u);
    if (!raw || fread(raw, 1u, (size_t)sz, f) != (size_t)sz || fgetc(f) != EOF ||
        memchr(raw, 0, (size_t)sz) || !pv_utf8_valid_bytes((const uint8_t *)raw, (size_t)sz)) {
        free(raw);
        fclose(f);
        return pv_null();
    }
    fclose(f);
    raw[sz] = '\0';
    prpl_val_t raw_arg = pv_text(raw);
    prpl_val_t doc = pv_std_json("decode", 1, &raw_arg);
    free(raw);
    return doc;
}

static bool prpl_bpe_prepare(prpl_bpe_model *m, prpl_val_t root) {
    prpl_val_t type = pv_rec_get_field(root, "type");
    if (type.tag != PV_NULL && (type.tag != PV_TEXT || strcmp(type.as.s, "BPE")))
        return prpl_bpe_bad(PRPL_MSG_BPE_TYPE);
    prpl_val_t vocab = pv_rec_get_field(root, "vocab");
    if (vocab.tag != PV_REC || !vocab.as.rec || vocab.as.rec->len <= 0 ||
        vocab.as.rec->len > PRPL_BPE_MAX_ENTRIES)
        return prpl_bpe_bad(PRPL_MSG_BPE_VOCAB);
    prpl_val_t merges = pv_rec_get_field(root, "merges");
    if (merges.tag != PV_LIST || !merges.as.list || merges.as.list->len > PRPL_BPE_MAX_ENTRIES)
        return prpl_bpe_bad(PRPL_MSG_BPE_MERGES);
    if (!prpl_bpe_allocate(m, (uint32_t)vocab.as.rec->len, (uint32_t)merges.as.list->len))
        return prpl_bpe_bad(PRPL_MSG_BPE_MODEL);
    if (!prpl_bpe_vocab(m, vocab.as.rec, type.tag == PV_TEXT))
        return prpl_bpe_bad(PRPL_MSG_BPE_VOCAB);
    for (int32_t rank = 0; rank < merges.as.list->len; rank++) {
        if (!prpl_bpe_merge_entry(m, pv_at(merges.as.list, rank), rank)) {
            snprintf(prpl_bpe_error, sizeof(prpl_bpe_error), PRPL_MSG_BPE_MERGES "[%d]", rank);
            return false;
        }
    }
    return true;
}

static bool prpl_bpe_pipeline(prpl_bpe_model *m, prpl_val_t doc);

static bool prpl_bpe_candidate(prpl_bpe_model *m, prpl_val_t doc) {
    if (doc.tag != PV_REC || !doc.as.rec)
        return prpl_bpe_bad(PRPL_MSG_BPE_FILE);
    prpl_val_t model = pv_rec_get_field(doc, "model");
    prpl_val_t root = model.tag == PV_NULL ? doc : model;
    if (root.tag != PV_REC || !prpl_bpe_prepare(m, root))
        return false;
    if (!prpl_bpe_pipeline(m, doc))
        return false;
    m->active = 1;
    return true;
}

static int64_t prpl_bpe_load_slot(const char *path, bool extra) {
    prpl_bpe_error[0] = 0;
    prpl_arena_mark_t mark = prpl_arena_save();
    prpl_val_t doc = prpl_bpe_read_json_file(path);
    prpl_bpe_model candidate = {0};
    PRPL_BPE_LOCK();
    prpl_bpe_init_tables();
    PRPL_BPE_UNLOCK();
    bool valid = prpl_bpe_candidate(&candidate, doc);
    prpl_arena_rewind(mark);
    if (!valid) {
        prpl_bpe_destroy(&candidate);
        return -1;
    }
    PRPL_BPE_LOCK();
    int slot = extra ? prpl_bpe_open_slot() : 0;
    if (slot >= PRPL_BPE_MAX_HANDLES) {
        PRPL_BPE_UNLOCK();
        prpl_bpe_destroy(&candidate);
        prpl_bpe_bad(PRPL_MSG_BPE_HANDLES);
        return -1;
    }
    int64_t handle = prpl_bpe_generation[slot] + slot;
    prpl_bpe_model previous = g_bpe_models[slot];
    g_bpe_models[slot] = candidate;
    PRPL_BPE_UNLOCK();
    prpl_bpe_destroy(&previous);
    return extra ? handle : (int64_t)candidate.vocab_size;
}

static prpl_bpe_model *prpl_bpe_get_model(int64_t handle) {
    if (handle < 0)
        return NULL;
    int slot = (int)(handle % PRPL_BPE_MAX_HANDLES);
    if (prpl_bpe_generation[slot] + slot != handle || !g_bpe_models[slot].active)
        return NULL;
    return &g_bpe_models[slot];
}

static bool prpl_bpe_close(int64_t handle) {
    PRPL_BPE_LOCK();
    prpl_bpe_model *m = prpl_bpe_get_model(handle);
    if (!m || handle == 0) {
        PRPL_BPE_UNLOCK();
        return false;
    }
    prpl_bpe_model old = *m;
    *m = (prpl_bpe_model){0};
    prpl_bpe_generation[handle % PRPL_BPE_MAX_HANDLES] += PRPL_BPE_MAX_HANDLES;
    PRPL_BPE_UNLOCK();
    prpl_bpe_destroy(&old);
    return true;
}

static prpl_val_t pv_bpe_vocab_size(void) {
    PRPL_BPE_LOCK();
    int64_t n = (int64_t)g_bpe_models[0].vocab_size;
    PRPL_BPE_UNLOCK();
    return pv_int(n);
}
#endif
