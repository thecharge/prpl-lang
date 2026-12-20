// Immutable generated edges. Lookups borrow the method and path throughout.
typedef struct {
    size_t start, end;
    int64_t route;
} prpl_route_node;
typedef struct {
    const char *key;
    size_t length, child;
} prpl_route_edge;
typedef struct {
    const prpl_route_node *nodes;
    const prpl_route_edge *edges;
} prpl_route_table;

static size_t prpl_route_find(const prpl_route_table *table, size_t parent, const char *key,
                              size_t length) {
    size_t lo = table->nodes[parent].start, hi = table->nodes[parent].end;
    while (lo < hi) {
        size_t mid = lo + (hi - lo) / 2;
        const prpl_route_edge *edge = table->edges + mid;
        int order = memcmp(key, edge->key, length < edge->length ? length : edge->length);
        if (!order && length == edge->length)
            return edge->child;
        if (order < 0 || (!order && length < edge->length))
            hi = mid;
        else
            lo = mid + 1;
    }
    return 0;
}

static const uint8_t PRPL_ROUTE_LIT_LUT[256] = {
    ['0'] = 1, ['1'] = 1, ['2'] = 1, ['3'] = 1, ['4'] = 1, ['5'] = 1, ['6'] = 1, ['7'] = 1,
    ['8'] = 1, ['9'] = 1, ['A'] = 1, ['B'] = 1, ['C'] = 1, ['D'] = 1, ['E'] = 1, ['F'] = 1,
    ['G'] = 1, ['H'] = 1, ['I'] = 1, ['J'] = 1, ['K'] = 1, ['L'] = 1, ['M'] = 1, ['N'] = 1,
    ['O'] = 1, ['P'] = 1, ['Q'] = 1, ['R'] = 1, ['S'] = 1, ['T'] = 1, ['U'] = 1, ['V'] = 1,
    ['W'] = 1, ['X'] = 1, ['Y'] = 1, ['Z'] = 1, ['a'] = 1, ['b'] = 1, ['c'] = 1, ['d'] = 1,
    ['e'] = 1, ['f'] = 1, ['g'] = 1, ['h'] = 1, ['i'] = 1, ['j'] = 1, ['k'] = 1, ['l'] = 1,
    ['m'] = 1, ['n'] = 1, ['o'] = 1, ['p'] = 1, ['q'] = 1, ['r'] = 1, ['s'] = 1, ['t'] = 1,
    ['u'] = 1, ['v'] = 1, ['w'] = 1, ['x'] = 1, ['y'] = 1, ['z'] = 1, ['-'] = 1, ['_'] = 1,
    ['~'] = 1, ['.'] = 1,
};

static inline bool prpl_route_literal(unsigned char c) { return PRPL_ROUTE_LIT_LUT[c] != 0; }

static size_t prpl_route_segment(const prpl_route_table *table, size_t parent, const char *s,
                                 size_t length) {
    if (!length || (length == 1 && *s == '.') || (length == 2 && !memcmp(s, "..", 2)))
        return 0;
    bool integer = true;
    uint64_t value = 0;
    for (size_t i = 0; i < length; ++i) {
        if (!prpl_route_literal((unsigned char)s[i]))
            return 0;
        unsigned digit = (unsigned char)s[i] - (unsigned)'0';
        if (digit > 9 || value > (UINT64_MAX - digit) / 10)
            integer = false;
        if (integer)
            value = value * 10 + digit;
    }
    size_t child = prpl_route_find(table, parent, s, length);
    if (!child && integer)
        child = prpl_route_find(table, parent, ":int", 4);
    if (!child)
        child = prpl_route_find(table, parent, ":", 1);
    return child ? child : prpl_route_find(table, parent, "*", 1);
}

static bool prpl_route_valid_tail(const char *path) {
    while (*path) {
        const char *start = path;
        while (*path && *path != '/')
            ++path;
        size_t len = (size_t)(path - start);
        if (!len || (len == 1 && *start == '.') || (len == 2 && !memcmp(start, "..", 2)))
            return false;
        for (size_t i = 0; i < len; ++i)
            if (!prpl_route_literal((unsigned char)start[i]))
                return false;
        if (*path && !*++path)
            return false;
    }
    return true;
}

static size_t prpl_route_step(const prpl_route_table *table, size_t parent, const char *start,
                              size_t len, int64_t *catchall_route) {
    size_t next = prpl_route_segment(table, parent, start, len);
    if (next)
        return next;
    size_t catchall = prpl_route_find(table, parent, "**", 2);
    if (catchall && prpl_route_valid_tail(start))
        *catchall_route = table->nodes[catchall].route;
    return 0;
}

#define PRPL_ROUTE_CACHE_SLOTS 64u
typedef struct {
    const prpl_route_table *table;
    uint32_t mlen;
    uint32_t plen;
    int64_t route;
    char method[12];
    char path[96];
} prpl_route_cache_entry;

static PRPL_TLS prpl_route_cache_entry g_prpl_route_cache[PRPL_ROUTE_CACHE_SLOTS];

static uint32_t prpl_route_hash(const prpl_route_table *table, const char *m, size_t ml,
                                const char *p, size_t pl) {
    uint64_t h = UINT64_C(14695981039346656037) ^ (uintptr_t)table;
    for (size_t i = 0; i < ml; ++i)
        h = (h ^ (uint8_t)m[i]) * UINT64_C(1099511628211);
    for (size_t i = 0; i < pl; ++i)
        h = (h ^ (uint8_t)p[i]) * UINT64_C(1099511628211);
    return (uint32_t)((h ^ (h >> 32)) & (PRPL_ROUTE_CACHE_SLOTS - 1u));
}

static int64_t prpl_route_walk(const prpl_route_table *table, const char *method, size_t mlen,
                               const char *path) {
    size_t parent = prpl_route_find(table, 0, method, mlen);
    ++path;
    while (parent && *path) {
        const char *start = path;
        while (*path && *path != '/')
            ++path;
        int64_t catchall_route = -1;
        parent = prpl_route_step(table, parent, start, (size_t)(path - start), &catchall_route);
        if (!parent)
            return catchall_route;
        if (*path && !*++path)
            return -1;
    }
    return parent ? table->nodes[parent].route : -1;
}

static prpl_val_t prpl_route_lookup(const prpl_route_table *tables, size_t count,
                                    const prpl_val_t *args) {
    if (args[0].tag != PV_INT || (uint64_t)args[0].as.i >= count || args[1].tag != PV_TEXT ||
        args[2].tag != PV_TEXT)
        return pv_int(-1);
    const prpl_route_table *table = tables + args[0].as.i;
    const char *path = args[2].as.s, *method = args[1].as.s;
    if (*path != '/')
        return pv_int(-1);
    size_t mlen = strlen(method), plen = strlen(path);
    if (mlen < sizeof(g_prpl_route_cache[0].method) && plen < sizeof(g_prpl_route_cache[0].path)) {
        uint32_t slot = prpl_route_hash(table, method, mlen, path, plen);
        prpl_route_cache_entry *e = &g_prpl_route_cache[slot];
        if (e->table == table && e->mlen == (uint32_t)mlen && e->plen == (uint32_t)plen &&
            memcmp(e->method, method, mlen) == 0 && memcmp(e->path, path, plen) == 0)
            return pv_int(e->route);
        int64_t route = prpl_route_walk(table, method, mlen, path);
        e->table = table;
        e->mlen = (uint32_t)mlen;
        e->plen = (uint32_t)plen;
        e->route = route;
        memcpy(e->method, method, mlen + 1u);
        memcpy(e->path, path, plen + 1u);
        return pv_int(route);
    }
    return pv_int(prpl_route_walk(table, method, mlen, path));
}
