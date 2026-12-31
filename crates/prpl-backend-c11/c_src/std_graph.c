/* Pure-MIT ISO C11 std/graph runtime: freestanding-safe arena-backed hypergraph
 * and dual-orientation CSR packing (O(1) arena reset under mem.limit, zero leaks). */

typedef struct {
    const char **keys;
    int64_t *slots;
    size_t cap;
} pv_graph_idx_t;

static uint32_t pv_graph_hash(const char *s) {
    uint32_t h = 2166136261u;
    for (; s && *s; s++) {
        h ^= (uint8_t)*s;
        h *= 16777619u;
    }
    return h;
}

static pv_graph_idx_t pv_graph_idx_build(const prpl_vlist_t *nodes) {
    pv_graph_idx_t idx = {NULL, NULL, 0};
    int64_t n = nodes ? nodes->len : 0;
    if (n <= 0)
        return idx;
    size_t cap = 8;
    while (cap < (size_t)n * 2u)
        cap *= 2u;
    idx.keys = (const char **)prpl_rt_alloc((size_t)n * sizeof(const char *));
    idx.slots = (int64_t *)prpl_rt_alloc(cap * sizeof(int64_t));
    idx.cap = cap;
    for (size_t i = 0; i < cap; i++)
        idx.slots[i] = -1;
    size_t mask = cap - 1u;
    for (int64_t i = 0; i < n; i++) {
        const char *k = pv_to_str(pv_at(nodes, i));
        idx.keys[i] = k;
        size_t pos = pv_graph_hash(k) & mask;
        while (idx.slots[pos] >= 0) {
            if (strcmp(idx.keys[idx.slots[pos]], k) == 0)
                break;
            pos = (pos + 1u) & mask;
        }
        if (idx.slots[pos] < 0)
            idx.slots[pos] = i;
    }
    return idx;
}

static int64_t pv_graph_idx_find(const pv_graph_idx_t *idx, const char *key) {
    if (!idx || idx->cap == 0 || !key)
        return -1;
    size_t mask = idx->cap - 1u;
    size_t pos = pv_graph_hash(key) & mask;
    while (idx->slots[pos] >= 0) {
        int64_t ord = idx->slots[pos];
        if (strcmp(idx->keys[ord], key) == 0)
            return ord;
        pos = (pos + 1u) & mask;
    }
    return -1;
}

static const prpl_vlist_t *pv_graph_field_list(const prpl_vrec_t *r, const char *field) {
    if (!r)
        return NULL;
    int64_t pos = pv_rec_position(r, field);
    if (pos < 0 || r->entries[pos].val.tag != PV_LIST)
        return NULL;
    return r->entries[pos].val.as.list;
}

static const prpl_vlist_t *pv_graph_edge_nodes(prpl_val_t edge) {
    if (edge.tag != PV_REC)
        return NULL;
    return pv_graph_field_list(edge.as.rec, "nodes");
}

static prpl_val_t pv_graph_clone_list(const prpl_vlist_t *src) {
    prpl_val_t out = pv_list_new();
    for (int64_t i = 0; src && i < src->len; i++)
        pv_list_push_mut(out.as.list, pv_at(src, i));
    return out;
}

static prpl_val_t pv_graph_make(prpl_val_t nodes, prpl_val_t edges) {
    prpl_val_t rec = pv_rec_new();
    pv_rec_set_mut(rec.as.rec, prpl_rt_strdup("nodes"), nodes);
    pv_rec_set_mut(rec.as.rec, prpl_rt_strdup("edges"), edges);
    /* Newly constructed graph exclusively owns its fresh nodes and edges lists. */
    if (nodes.tag == PV_LIST && nodes.as.list)
        nodes.as.list->shared = false;
    if (edges.tag == PV_LIST && edges.as.list)
        edges.as.list->shared = false;
    return rec;
}

static int pv_graph_str_cmp(const void *a, const void *b) {
    const char *sa = *(const char *const *)a;
    const char *sb = *(const char *const *)b;
    return strcmp(sa, sb);
}

static prpl_val_t pv_graph_sorted_unique(const char **arr, int64_t count) {
    prpl_val_t out = pv_list_new();
    if (count <= 0)
        return out;
    qsort(arr, (size_t)count, sizeof(const char *), pv_graph_str_cmp);
    for (int64_t i = 0; i < count; i++) {
        if (i == 0 || strcmp(arr[i], arr[i - 1]) != 0)
            pv_list_push_mut(out.as.list, pv_text(prpl_rt_strdup(arr[i])));
    }
    return out;
}

static prpl_vlist_t *pv_graph_field_list_mut(prpl_vrec_t *r, const char *field) {
    if (!r)
        return NULL;
    int64_t pos = pv_rec_position(r, field);
    if (pos < 0 || r->entries[pos].val.tag != PV_LIST)
        return NULL;
    return r->entries[pos].val.as.list;
}

static size_t pv_graph_node_slot(const prpl_vlist_t *list, const char *key) {
    size_t mask = (size_t)list->cap * 2u - 1u;
    size_t at = pv_graph_hash(key) & mask;
    while (list->set_slots[at]) {
        size_t pos = list->set_slots[at] - 1u;
        if (strcmp(pv_to_str(list->items[pos]), key) == 0)
            break;
        at = (at + 1u) & mask;
    }
    return at;
}

static bool pv_graph_node_grow(prpl_vlist_t *list) {
    if ((uint64_t)list->len >= UINT32_MAX ||
        (uint64_t)list->cap > SIZE_MAX / (4u * sizeof(uint32_t))) {
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_LIST_CAPACITY_OVERFLOW, g_prpl_allocation_line);
        return false;
    }
    if (!list->items)
        pv_list_materialize_items(list);
    if (list->len == list->cap)
        pv_list_reserve(list, list->len);
    if (list->len >= list->cap)
        return false;
    list->set_slots = (uint32_t *)prpl_rt_alloc((size_t)list->cap * 2u * sizeof(uint32_t));
    if (!list->set_slots)
        return false;
    list->indexed = true;
    for (int64_t i = 0; i < list->len; i++) {
        size_t at = pv_graph_node_slot(list, pv_to_str(list->items[i]));
        list->set_slots[at] = (uint32_t)i + 1u;
    }
    return true;
}

static void pv_graph_node_insert(prpl_vlist_t *list, const char *key) {
    size_t at = list->indexed ? pv_graph_node_slot(list, key) : 0;
    if (list->indexed && list->set_slots[at])
        return;
    if (!list->indexed || list->len == list->cap) {
        if (!pv_graph_node_grow(list))
            return;
        at = pv_graph_node_slot(list, key);
    }
    list->items[list->len++] = pv_text(prpl_rt_strdup(key));
    list->set_slots[at] = (uint32_t)list->len;
}

static prpl_val_t pv_graph_clone_nodes(const prpl_vlist_t *src) {
    prpl_val_t out = pv_list_new();
    for (int64_t i = 0; src && i < src->len; i++)
        pv_graph_node_insert(out.as.list, pv_to_str(pv_at(src, i)));
    return out;
}

static bool pv_graph_can_mutate(prpl_vrec_t *g, prpl_vlist_t **nodes_out,
                                prpl_vlist_t **edges_out) {
    if (!g || g->shared)
        return false;
    prpl_vlist_t *nodes = pv_graph_field_list_mut(g, "nodes");
    prpl_vlist_t *edges = pv_graph_field_list_mut(g, "edges");
    if (!nodes || nodes->shared || !edges || edges->shared)
        return false;
    if (!nodes->indexed && nodes->len > 0)
        return false;
    *nodes_out = nodes;
    *edges_out = edges;
    return true;
}

static prpl_val_t pv_graph_add_node_update(prpl_val_t base, prpl_val_t key_val, bool consume) {
    const char *key = pv_to_str(key_val);
    prpl_vrec_t *g = base.tag == PV_REC ? base.as.rec : NULL;
    prpl_vlist_t *nodes = NULL;
    prpl_vlist_t *edges = NULL;
    if (consume && pv_graph_can_mutate(g, &nodes, &edges)) {
        pv_graph_node_insert(nodes, key);
        return base;
    }
    prpl_val_t out_nodes = pv_graph_clone_nodes(pv_graph_field_list(g, "nodes"));
    pv_graph_node_insert(out_nodes.as.list, key);
    return pv_graph_make(out_nodes, pv_graph_clone_list(pv_graph_field_list(g, "edges")));
}

static prpl_val_t pv_graph_add_edge_update(prpl_val_t base, prpl_val_t enodes_val,
                                           prpl_val_t weight_val, bool consume) {
    const prpl_vlist_t *enodes = enodes_val.tag == PV_LIST ? enodes_val.as.list : NULL;
    int64_t weight = weight_val.tag == PV_INT ? weight_val.as.i : 0;
    prpl_val_t edge_list = pv_list_new();
    for (int64_t i = 0; enodes && i < enodes->len; i++) {
        const char *k = pv_to_str(pv_at(enodes, i));
        pv_list_push_mut(edge_list.as.list, pv_text(prpl_rt_strdup(k)));
    }
    prpl_val_t edge = pv_rec_new();
    pv_rec_set_mut(edge.as.rec, prpl_rt_strdup("nodes"), edge_list);
    pv_rec_set_mut(edge.as.rec, prpl_rt_strdup("weight"), pv_int(weight));
    prpl_vrec_t *g = base.tag == PV_REC ? base.as.rec : NULL;
    prpl_vlist_t *nodes = NULL;
    prpl_vlist_t *edges = NULL;
    if (consume && pv_graph_can_mutate(g, &nodes, &edges)) {
        for (int64_t i = 0; i < edge_list.as.list->len; i++)
            pv_graph_node_insert(nodes, pv_at(edge_list.as.list, i).as.s);
        pv_list_push_mut(edges, edge);
        return base;
    }
    prpl_val_t out_nodes = pv_graph_clone_nodes(pv_graph_field_list(g, "nodes"));
    prpl_val_t out_edges = pv_graph_clone_list(pv_graph_field_list(g, "edges"));
    for (int64_t i = 0; i < edge_list.as.list->len; i++)
        pv_graph_node_insert(out_nodes.as.list, pv_at(edge_list.as.list, i).as.s);
    pv_list_push_mut(out_edges.as.list, edge);
    return pv_graph_make(out_nodes, out_edges);
}

static prpl_val_t pv_graph_neighbors(const prpl_vrec_t *g, const char *target) {
    const prpl_vlist_t *edges = pv_graph_field_list(g, "edges");
    int64_t cap = 0;
    for (int64_t i = 0; edges && i < edges->len; i++) {
        const prpl_vlist_t *en = pv_graph_edge_nodes(pv_at(edges, i));
        if (en)
            cap += en->len;
    }
    if (cap <= 0)
        return pv_list_new();
    const char **found = (const char **)prpl_rt_alloc((size_t)cap * sizeof(const char *));
    int64_t count = 0;
    for (int64_t i = 0; edges && i < edges->len; i++) {
        const prpl_vlist_t *en = pv_graph_edge_nodes(pv_at(edges, i));
        int hit = 0;
        for (int64_t j = 0; en && j < en->len; j++) {
            if (strcmp(pv_to_str(pv_at(en, j)), target) == 0) {
                hit = 1;
                break;
            }
        }
        if (!hit)
            continue;
        for (int64_t j = 0; j < en->len; j++) {
            const char *k = pv_to_str(pv_at(en, j));
            if (strcmp(k, target) != 0)
                found[count++] = k;
        }
    }
    return pv_graph_sorted_unique(found, count);
}

static void pv_graph_count_degrees(const pv_graph_idx_t *idx, const prpl_vlist_t *edges,
                                   int64_t *node_deg, int64_t *edge_deg, int64_t *incidence) {
    int64_t inc = 0;
    for (int64_t e = 0; edges && e < edges->len; e++) {
        const prpl_vlist_t *en = pv_graph_edge_nodes(pv_at(edges, e));
        for (int64_t j = 0; en && j < en->len; j++) {
            int64_t u = pv_graph_idx_find(idx, pv_to_str(pv_at(en, j)));
            if (u >= 0) {
                node_deg[u]++;
                edge_deg[e]++;
                inc++;
            }
        }
    }
    *incidence = inc;
}

static prpl_val_t pv_graph_offsets_list(const int64_t *deg, int64_t n) {
    prpl_val_t out = pv_list_new();
    int64_t acc = 0;
    pv_list_push_mut(out.as.list, pv_int(0));
    for (int64_t i = 0; i < n; i++) {
        acc += deg[i];
        pv_list_push_mut(out.as.list, pv_int(acc));
    }
    return out;
}

static prpl_val_t pv_graph_pack(const prpl_vrec_t *g) {
    const prpl_vlist_t *nodes = pv_graph_field_list(g, "nodes");
    const prpl_vlist_t *edges = pv_graph_field_list(g, "edges");
    int64_t n = nodes ? nodes->len : 0;
    int64_t m = edges ? edges->len : 0;
    pv_graph_idx_t idx = pv_graph_idx_build(nodes);
    int64_t *node_deg = n > 0 ? (int64_t *)prpl_rt_alloc((size_t)n * sizeof(int64_t)) : NULL;
    int64_t *edge_deg = m > 0 ? (int64_t *)prpl_rt_alloc((size_t)m * sizeof(int64_t)) : NULL;
    for (int64_t i = 0; i < n; i++)
        node_deg[i] = 0;
    for (int64_t i = 0; i < m; i++)
        edge_deg[i] = 0;
    int64_t incidence = 0;
    pv_graph_count_degrees(&idx, edges, node_deg, edge_deg, &incidence);
    prpl_val_t rec = pv_rec_new();
    pv_rec_set_mut(rec.as.rec, prpl_rt_strdup("node_count"), pv_int(n));
    pv_rec_set_mut(rec.as.rec, prpl_rt_strdup("edge_count"), pv_int(m));
    pv_rec_set_mut(rec.as.rec, prpl_rt_strdup("incidence_count"), pv_int(incidence));
    pv_rec_set_mut(rec.as.rec, prpl_rt_strdup("node_offsets"), pv_graph_offsets_list(node_deg, n));
    pv_rec_set_mut(rec.as.rec, prpl_rt_strdup("edge_offsets"), pv_graph_offsets_list(edge_deg, m));
    return rec;
}

static void pv_graph_build_csr(const pv_graph_idx_t *idx, const prpl_vlist_t *edges, int64_t n,
                               int64_t m, int64_t *n_off, int64_t *n_edges, int64_t *e_off,
                               int64_t *e_nodes) {
    int64_t *n_cur = (int64_t *)prpl_rt_alloc((size_t)n * sizeof(int64_t));
    for (int64_t i = 0; i < n; i++)
        n_cur[i] = n_off[i];
    int64_t e_pos = 0;
    for (int64_t e = 0; e < m; e++) {
        e_off[e] = e_pos;
        const prpl_vlist_t *en = pv_graph_edge_nodes(pv_at(edges, e));
        for (int64_t j = 0; en && j < en->len; j++) {
            int64_t u = pv_graph_idx_find(idx, pv_to_str(pv_at(en, j)));
            if (u >= 0) {
                n_edges[n_cur[u]++] = e;
                e_nodes[e_pos++] = u;
            }
        }
    }
    e_off[m] = e_pos;
}

static void pv_graph_bfs(int64_t n, int64_t m, const int64_t *n_off, const int64_t *n_edges,
                         const int64_t *e_off, const int64_t *e_nodes, uint8_t *vis_n,
                         int64_t *queue, int64_t qt) {
    uint8_t *vis_e = m > 0 ? (uint8_t *)prpl_rt_alloc((size_t)m) : NULL;
    for (int64_t i = 0; i < m; i++)
        vis_e[i] = 0;
    int64_t qh = 0;
    while (qh < qt) {
        int64_t u = queue[qh++];
        for (int64_t p = n_off[u]; p < n_off[u + 1]; p++) {
            int64_t e = n_edges[p];
            if (vis_e[e])
                continue;
            vis_e[e] = 1;
            for (int64_t q = e_off[e]; q < e_off[e + 1]; q++) {
                int64_t v = e_nodes[q];
                if (!vis_n[v]) {
                    vis_n[v] = 1;
                    queue[qt++] = v;
                }
            }
        }
    }
    (void)n;
}

static int64_t pv_graph_seed_queue(const pv_graph_idx_t *idx, const prpl_vlist_t *seeds,
                                   uint8_t *vis_n, int64_t *queue) {
    int64_t qt = 0;
    for (int64_t i = 0; i < seeds->len; i++) {
        int64_t u = pv_graph_idx_find(idx, pv_to_str(pv_at(seeds, i)));
        if (u >= 0 && !vis_n[u]) {
            vis_n[u] = 1;
            queue[qt++] = u;
        }
    }
    return qt;
}

static prpl_val_t pv_graph_collect_reached(const pv_graph_idx_t *idx, const uint8_t *vis_n,
                                           int64_t n) {
    const char **reached = (const char **)prpl_rt_alloc((size_t)n * sizeof(const char *));
    int64_t count = 0;
    for (int64_t i = 0; i < n; i++) {
        if (vis_n[i])
            reached[count++] = idx->keys[i];
    }
    return pv_graph_sorted_unique(reached, count);
}

static prpl_val_t pv_graph_affected(const prpl_vrec_t *g, const prpl_vlist_t *seeds) {
    const prpl_vlist_t *nodes = pv_graph_field_list(g, "nodes");
    const prpl_vlist_t *edges = pv_graph_field_list(g, "edges");
    int64_t n = nodes ? nodes->len : 0;
    int64_t m = edges ? edges->len : 0;
    if (n <= 0 || !seeds || seeds->len <= 0)
        return pv_list_new();
    pv_graph_idx_t idx = pv_graph_idx_build(nodes);
    int64_t *node_deg = (int64_t *)prpl_rt_alloc((size_t)n * sizeof(int64_t));
    int64_t *edge_deg = m > 0 ? (int64_t *)prpl_rt_alloc((size_t)m * sizeof(int64_t)) : NULL;
    memset(node_deg, 0, (size_t)n * sizeof(int64_t));
    if (edge_deg)
        memset(edge_deg, 0, (size_t)m * sizeof(int64_t));
    int64_t inc = 0;
    pv_graph_count_degrees(&idx, edges, node_deg, edge_deg, &inc);
    int64_t *n_off = (int64_t *)prpl_rt_alloc((size_t)(n + 1) * sizeof(int64_t));
    int64_t *e_off = (int64_t *)prpl_rt_alloc((size_t)(m + 1) * sizeof(int64_t));
    n_off[0] = 0;
    for (int64_t i = 0; i < n; i++)
        n_off[i + 1] = n_off[i] + node_deg[i];
    int64_t *n_edges = inc > 0 ? (int64_t *)prpl_rt_alloc((size_t)inc * sizeof(int64_t)) : NULL;
    int64_t *e_nodes = inc > 0 ? (int64_t *)prpl_rt_alloc((size_t)inc * sizeof(int64_t)) : NULL;
    pv_graph_build_csr(&idx, edges, n, m, n_off, n_edges, e_off, e_nodes);
    uint8_t *vis_n = (uint8_t *)prpl_rt_alloc((size_t)n);
    int64_t *queue = (int64_t *)prpl_rt_alloc((size_t)n * sizeof(int64_t));
    memset(vis_n, 0, (size_t)n);
    int64_t qt = pv_graph_seed_queue(&idx, seeds, vis_n, queue);
    pv_graph_bfs(n, m, n_off, n_edges, e_off, e_nodes, vis_n, queue, qt);
    return pv_graph_collect_reached(&idx, vis_n, n);
}

static int pv_graph_list_first_cmp(const void *a, const void *b) {
    const prpl_val_t *la = (const prpl_val_t *)a;
    const prpl_val_t *lb = (const prpl_val_t *)b;
    const char *sa = (la->tag == PV_LIST && la->as.list && la->as.list->len > 0)
                         ? pv_to_str(pv_at(la->as.list, 0))
                         : "";
    const char *sb = (lb->tag == PV_LIST && lb->as.list && lb->as.list->len > 0)
                         ? pv_to_str(pv_at(lb->as.list, 0))
                         : "";
    return strcmp(sa, sb);
}

static int64_t pv_graph_count_dir_deg(const pv_graph_idx_t *idx, const prpl_vlist_t *edges,
                                      int64_t *deg, int64_t *rdeg) {
    int64_t m = edges ? edges->len : 0, total = 0;
    for (int64_t ei = 0; ei < m; ++ei) {
        const prpl_vlist_t *en = pv_graph_edge_nodes(pv_at(edges, ei));
        if (!en || en->len < 2)
            continue;
        int64_t u = pv_graph_idx_find(idx, pv_to_str(pv_at(en, 0)));
        if (u < 0)
            continue;
        for (int64_t j = 1; j < en->len; ++j) {
            int64_t v = pv_graph_idx_find(idx, pv_to_str(pv_at(en, j)));
            if (v >= 0) {
                deg[u]++;
                rdeg[v]++;
                total++;
            }
        }
    }
    return total;
}

static void pv_graph_build_dir_csr(const pv_graph_idx_t *idx, const prpl_vlist_t *edges, int64_t n,
                                   int64_t **out_off, int64_t **out_dst, int64_t **rev_off,
                                   int64_t **rev_dst) {
    int64_t m = edges ? edges->len : 0;
    int64_t *deg = (int64_t *)prpl_rt_alloc((size_t)n * sizeof(int64_t));
    int64_t *rdeg = (int64_t *)prpl_rt_alloc((size_t)n * sizeof(int64_t));
    memset(deg, 0, (size_t)n * sizeof(int64_t));
    memset(rdeg, 0, (size_t)n * sizeof(int64_t));
    int64_t total = pv_graph_count_dir_deg(idx, edges, deg, rdeg);
    int64_t *off = (int64_t *)prpl_rt_alloc((size_t)(n + 1) * sizeof(int64_t));
    int64_t *roff = (int64_t *)prpl_rt_alloc((size_t)(n + 1) * sizeof(int64_t));
    off[0] = 0;
    roff[0] = 0;
    for (int64_t i = 0; i < n; ++i) {
        off[i + 1] = off[i] + deg[i];
        roff[i + 1] = roff[i] + rdeg[i];
    }
    int64_t *dst = total > 0 ? (int64_t *)prpl_rt_alloc((size_t)total * sizeof(int64_t)) : NULL;
    int64_t *rdst = total > 0 ? (int64_t *)prpl_rt_alloc((size_t)total * sizeof(int64_t)) : NULL;
    memcpy(deg, off, (size_t)n * sizeof(int64_t));
    memcpy(rdeg, roff, (size_t)n * sizeof(int64_t));
    for (int64_t ei = 0; ei < m; ++ei) {
        const prpl_vlist_t *en = pv_graph_edge_nodes(pv_at(edges, ei));
        int64_t u = (en && en->len >= 2) ? pv_graph_idx_find(idx, pv_to_str(pv_at(en, 0))) : -1;
        if (u < 0 || !dst || !rdst)
            continue;
        for (int64_t j = 1; j < en->len; ++j) {
            int64_t v = pv_graph_idx_find(idx, pv_to_str(pv_at(en, j)));
            if (v >= 0) {
                dst[deg[u]++] = v;
                rdst[rdeg[v]++] = u;
            }
        }
    }
    *out_off = off;
    *out_dst = dst;
    *rev_off = roff;
    *rev_dst = rdst;
}

static int64_t pv_graph_kosaraju_order(int64_t n, const int64_t *off, const int64_t *dst,
                                       uint8_t *vis, int64_t *order, int64_t *st_u, int64_t *st_i) {
    memset(vis, 0, (size_t)n);
    int64_t ord_len = 0;
    for (int64_t s = 0; s < n; ++s) {
        if (vis[s])
            continue;
        int64_t top = 0;
        st_u[0] = s;
        st_i[0] = off[s];
        vis[s] = 1;
        while (top >= 0) {
            int64_t u = st_u[top];
            if (st_i[top] < off[u + 1]) {
                int64_t v = dst[st_i[top]++];
                if (!vis[v]) {
                    vis[v] = 1;
                    top++;
                    st_u[top] = v;
                    st_i[top] = off[v];
                }
            } else {
                order[ord_len++] = u;
                top--;
            }
        }
    }
    return ord_len;
}

static prpl_val_t pv_graph_scc(const prpl_vrec_t *g) {
    const prpl_vlist_t *nodes = pv_graph_field_list(g, "nodes");
    const prpl_vlist_t *edges = pv_graph_field_list(g, "edges");
    int64_t n = nodes ? nodes->len : 0;
    if (n <= 0)
        return pv_list_new();
    pv_graph_idx_t idx = pv_graph_idx_build(nodes);
    int64_t *off = NULL, *dst = NULL, *roff = NULL, *rdst = NULL;
    pv_graph_build_dir_csr(&idx, edges, n, &off, &dst, &roff, &rdst);
    uint8_t *vis = (uint8_t *)prpl_rt_alloc((size_t)n);
    int64_t *order = (int64_t *)prpl_rt_alloc((size_t)n * sizeof(int64_t));
    int64_t *st_u = (int64_t *)prpl_rt_alloc((size_t)n * sizeof(int64_t));
    int64_t *st_i = (int64_t *)prpl_rt_alloc((size_t)n * sizeof(int64_t));
    int64_t ord_len = pv_graph_kosaraju_order(n, off, dst, vis, order, st_u, st_i);
    memset(vis, 0, (size_t)n);
    prpl_val_t *comps = (prpl_val_t *)prpl_rt_alloc((size_t)n * sizeof(prpl_val_t));
    const char **names = (const char **)prpl_rt_alloc((size_t)n * sizeof(const char *));
    size_t comp_cnt = 0;
    for (int64_t oi = ord_len - 1; oi >= 0; --oi) {
        int64_t root = order[oi];
        if (vis[root])
            continue;
        int64_t top = 0;
        st_u[0] = root;
        vis[root] = 1;
        size_t clen = 0;
        while (top >= 0) {
            int64_t u = st_u[top--];
            names[clen++] = idx.keys[u];
            for (int64_t p = roff[u]; p < roff[u + 1]; ++p) {
                int64_t v = rdst[p];
                if (!vis[v]) {
                    vis[v] = 1;
                    st_u[++top] = v;
                }
            }
        }
        if (clen > 1u)
            qsort(names, clen, sizeof(const char *), pv_graph_str_cmp);
        prpl_val_t clist = pv_list_new();
        for (size_t i = 0; i < clen; ++i)
            pv_list_push_mut(clist.as.list, pv_text(names[i]));
        comps[comp_cnt++] = clist;
    }
    if (comp_cnt > 1u)
        qsort(comps, comp_cnt, sizeof(prpl_val_t), pv_graph_list_first_cmp);
    prpl_val_t out = pv_list_new();
    for (size_t i = 0; i < comp_cnt; ++i)
        pv_list_push_mut(out.as.list, comps[i]);
    return out;
}

static int64_t pv_graph_expand_level(const pv_graph_idx_t *idx, const int64_t *n_off,
                                     const int64_t *n_edges, const int64_t *e_off,
                                     const int64_t *e_nodes, int64_t *q, int64_t *qh, int64_t *qt,
                                     int64_t *dist_own, int64_t *par_own,
                                     const int64_t *dist_other) {
    int64_t end = *qt;
    int64_t best_meet = -1, best_dist = INT64_MAX;
    while (*qh < end) {
        int64_t u = q[(*qh)++];
        int64_t du = dist_own[u];
        for (int64_t p = n_off[u]; p < n_off[u + 1]; ++p) {
            int64_t ei = n_edges[p];
            for (int64_t q2 = e_off[ei]; q2 < e_off[ei + 1]; ++q2) {
                int64_t v = e_nodes[q2];
                if (v == u || dist_own[v] >= 0)
                    continue;
                dist_own[v] = du + 1;
                par_own[v] = u;
                q[(*qt)++] = v;
                if (dist_other[v] >= 0) {
                    int64_t td = du + 1 + dist_other[v];
                    if (td < best_dist ||
                        (td == best_dist &&
                         (best_meet < 0 || strcmp(idx->keys[v], idx->keys[best_meet]) < 0))) {
                        best_dist = td;
                        best_meet = v;
                    }
                }
            }
        }
    }
    return best_meet;
}

static prpl_val_t pv_graph_reconstruct_path(const pv_graph_idx_t *idx, int64_t n, const int64_t *pf,
                                            const int64_t *pb, int64_t meet) {
    prpl_val_t out = pv_list_new();
    if (meet < 0)
        return out;
    int64_t *tmp = (int64_t *)prpl_rt_alloc((size_t)n * sizeof(int64_t));
    int64_t tlen = 0;
    for (int64_t cur = meet; cur >= 0; cur = pf[cur])
        tmp[tlen++] = cur;
    for (int64_t i = tlen - 1; i >= 0; --i)
        pv_list_push_mut(out.as.list, pv_text(idx->keys[tmp[i]]));
    for (int64_t cur = pb[meet]; cur >= 0; cur = pb[cur])
        pv_list_push_mut(out.as.list, pv_text(idx->keys[cur]));
    return out;
}

static prpl_val_t pv_graph_bidir_run(const pv_graph_idx_t *idx, int64_t n, int64_t src, int64_t dst,
                                     const int64_t *n_off, const int64_t *n_edges,
                                     const int64_t *e_off, const int64_t *e_nodes) {
    int64_t *df = (int64_t *)prpl_rt_alloc((size_t)n * sizeof(int64_t));
    int64_t *db = (int64_t *)prpl_rt_alloc((size_t)n * sizeof(int64_t));
    int64_t *pf = (int64_t *)prpl_rt_alloc((size_t)n * sizeof(int64_t));
    int64_t *pb = (int64_t *)prpl_rt_alloc((size_t)n * sizeof(int64_t));
    int64_t *qf = (int64_t *)prpl_rt_alloc((size_t)n * sizeof(int64_t));
    int64_t *qb = (int64_t *)prpl_rt_alloc((size_t)n * sizeof(int64_t));
    for (int64_t i = 0; i < n; ++i)
        df[i] = db[i] = pf[i] = pb[i] = -1;
    df[src] = 0;
    db[dst] = 0;
    int64_t qfh = 0, qft = 0, qbh = 0, qbt = 0, meet = -1;
    qf[qft++] = src;
    qb[qbt++] = dst;
    while (qfh < qft && qbh < qbt && meet < 0) {
        if ((qft - qfh) <= (qbt - qbh))
            meet = pv_graph_expand_level(idx, n_off, n_edges, e_off, e_nodes, qf, &qfh, &qft, df,
                                         pf, db);
        else
            meet = pv_graph_expand_level(idx, n_off, n_edges, e_off, e_nodes, qb, &qbh, &qbt, db,
                                         pb, df);
    }
    return pv_graph_reconstruct_path(idx, n, pf, pb, meet);
}

static prpl_val_t pv_graph_bidir_shortest_path(const prpl_vrec_t *g, const char *src_k,
                                               const char *dst_k) {
    const prpl_vlist_t *nodes = pv_graph_field_list(g, "nodes");
    const prpl_vlist_t *edges = pv_graph_field_list(g, "edges");
    int64_t n = nodes ? nodes->len : 0, m = edges ? edges->len : 0;
    if (n <= 0)
        return pv_list_new();
    pv_graph_idx_t idx = pv_graph_idx_build(nodes);
    int64_t src = pv_graph_idx_find(&idx, src_k), dst = pv_graph_idx_find(&idx, dst_k);
    if (src < 0 || dst < 0)
        return pv_list_new();
    if (src == dst) {
        prpl_val_t out = pv_list_new();
        pv_list_push_mut(out.as.list, pv_text(idx.keys[src]));
        return out;
    }
    int64_t *node_deg = (int64_t *)prpl_rt_alloc((size_t)n * sizeof(int64_t));
    int64_t *edge_deg = m > 0 ? (int64_t *)prpl_rt_alloc((size_t)m * sizeof(int64_t)) : NULL;
    memset(node_deg, 0, (size_t)n * sizeof(int64_t));
    if (edge_deg)
        memset(edge_deg, 0, (size_t)m * sizeof(int64_t));
    int64_t inc = 0;
    pv_graph_count_degrees(&idx, edges, node_deg, edge_deg, &inc);
    int64_t *n_off = (int64_t *)prpl_rt_alloc((size_t)(n + 1) * sizeof(int64_t));
    int64_t *e_off = (int64_t *)prpl_rt_alloc((size_t)(m + 1) * sizeof(int64_t));
    n_off[0] = 0;
    for (int64_t i = 0; i < n; ++i)
        n_off[i + 1] = n_off[i] + node_deg[i];
    int64_t *n_edges = inc > 0 ? (int64_t *)prpl_rt_alloc((size_t)inc * sizeof(int64_t)) : NULL;
    int64_t *e_nodes = inc > 0 ? (int64_t *)prpl_rt_alloc((size_t)inc * sizeof(int64_t)) : NULL;
    pv_graph_build_csr(&idx, edges, n, m, n_off, n_edges, e_off, e_nodes);
    return pv_graph_bidir_run(&idx, n, src, dst, n_off, n_edges, e_off, e_nodes);
}

static prpl_val_t pv_std_graph_query(const char *method, const prpl_vrec_t *g, int argc,
                                     const prpl_val_t *argv) {
    if (strcmp(method, "pack") == 0)
        return pv_graph_pack(g);
    if (strcmp(method, "neighbors") == 0)
        return pv_graph_neighbors(g, argc > 1 ? pv_to_str(argv[1]) : "");
    if (strcmp(method, "affected") == 0) {
        const prpl_vlist_t *sd = (argc > 1 && argv[1].tag == PV_LIST) ? argv[1].as.list : NULL;
        return pv_graph_affected(g, sd);
    }
    if (strcmp(method, "scc") == 0)
        return pv_graph_scc(g);
    if (strcmp(method, "bidir_shortest_path") == 0 && argc >= 3)
        return pv_graph_bidir_shortest_path(g, pv_to_str(argv[1]), pv_to_str(argv[2]));
    return pv_null();
}

static prpl_val_t pv_std_graph(const char *method, int argc, const prpl_val_t *argv) {
    if (strcmp(method, "new") == 0)
        return pv_graph_make(pv_list_new(), pv_list_new());
    const prpl_vrec_t *g = (argc > 0 && argv[0].tag == PV_REC) ? argv[0].as.rec : NULL;
    if (strcmp(method, "len") == 0) {
        const prpl_vlist_t *nodes = pv_graph_field_list(g, "nodes");
        return pv_int(nodes ? nodes->len : 0);
    }
    if (strcmp(method, "add_node") == 0)
        return pv_graph_add_node_update(argc > 0 ? argv[0] : pv_null(),
                                        argc > 1 ? argv[1] : pv_text(""), false);
    if (strcmp(method, "add_edge") == 0)
        return pv_graph_add_edge_update(argc > 0 ? argv[0] : pv_null(),
                                        argc > 1 ? argv[1] : pv_null(),
                                        argc > 2 ? argv[2] : pv_int(0), false);
    return pv_std_graph_query(method, g, argc, argv);
}
