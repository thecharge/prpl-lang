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

static bool prpl_route_literal(unsigned char c) {
    return (c >= 'A' && c <= 'Z') || (c >= 'a' && c <= 'z') || (c >= '0' && c <= '9') || c == '-' ||
           c == '_' || c == '~' || c == '.';
}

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

static prpl_val_t prpl_route_lookup(const prpl_route_table *tables, size_t count,
                                    const prpl_val_t *args) {
    if (args[0].tag != PV_INT || (uint64_t)args[0].as.i >= count || args[1].tag != PV_TEXT ||
        args[2].tag != PV_TEXT)
        return pv_int(-1);
    const prpl_route_table *table = tables + args[0].as.i;
    const char *path = args[2].as.s, *method = args[1].as.s;
    if (*path != '/')
        return pv_int(-1);
    size_t parent = prpl_route_find(table, 0, method, strlen(method));
    ++path;
    while (parent && *path) {
        const char *start = path;
        while (*path && *path != '/')
            ++path;
        int64_t catchall_route = -1;
        parent = prpl_route_step(table, parent, start, (size_t)(path - start), &catchall_route);
        if (!parent)
            return pv_int(catchall_route);
        if (*path && !*++path)
            return pv_int(-1);
    }
    return pv_int(parent ? table->nodes[parent].route : -1);
}
