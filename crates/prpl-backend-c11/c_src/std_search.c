/* PRPL native std/search runtime: branchless CMOV binary/lower/upper bound,
 * guarded interpolation search, Khuong & Morin (arXiv:1509.05053) prefetched
 * Eytzinger BFS layout, and 64-byte cache-line AVX-512/AVX2/NEON Static B-Tree. */

#define PRPL_BTREE_FANOUT 8

static inline int64_t prpl_usearch_lower_bound_i64(prpl_uvec_i64_t xs, int64_t target) {
    if (!xs.packing) {
        const int64_t *restrict base = xs.data;
        int64_t len = xs.len;
        while (len > 1) {
            int64_t half = len >> 1;
            base += (base[half] < target) ? half : 0;
            len -= half;
        }
        if (len == 1 && base[0] < target)
            ++base;
        return (int64_t)(base - xs.data);
    }
    int64_t lo = 0, len = xs.len;
    while (len > 1) {
        int64_t half = len >> 1;
        lo += (prpl_uvec_i64_get(xs, lo + half) < target) ? half : 0;
        len -= half;
    }
    if (len == 1 && prpl_uvec_i64_get(xs, lo) < target)
        ++lo;
    return lo;
}

static inline int64_t prpl_usearch_upper_bound_i64(prpl_uvec_i64_t xs, int64_t target) {
    if (!xs.packing) {
        const int64_t *restrict base = xs.data;
        int64_t len = xs.len;
        while (len > 1) {
            int64_t half = len >> 1;
            base += (base[half] <= target) ? half : 0;
            len -= half;
        }
        if (len == 1 && base[0] <= target)
            ++base;
        return (int64_t)(base - xs.data);
    }
    int64_t lo = 0, len = xs.len;
    while (len > 1) {
        int64_t half = len >> 1;
        lo += (prpl_uvec_i64_get(xs, lo + half) <= target) ? half : 0;
        len -= half;
    }
    if (len == 1 && prpl_uvec_i64_get(xs, lo) <= target)
        ++lo;
    return lo;
}

static inline int64_t prpl_usearch_binary_i64(prpl_uvec_i64_t xs, int64_t target) {
    int64_t idx = prpl_usearch_lower_bound_i64(xs, target);
    return (idx < xs.len && prpl_uvec_i64_get(xs, idx) == target) ? idx : -1;
}

static int64_t prpl_interp_position(const int64_t *d, int64_t target, int64_t lo, int64_t hi) {
#if defined(__SIZEOF_INT128__)
    __int128 span = (__int128)d[hi] - (__int128)d[lo];
    __int128 off = (__int128)target - (__int128)d[lo];
    int64_t pos = lo + (int64_t)((off * (__int128)(hi - lo)) / span);
#else
    if ((double)d[hi] == (double)d[lo])
        return -1;
    double frac = ((double)target - (double)d[lo]) / ((double)d[hi] - (double)d[lo]);
    int64_t pos = lo + (int64_t)(frac * (double)(hi - lo));
    if (pos < lo)
        pos = lo;
    if (pos > hi)
        pos = hi;
#endif
    return pos;
}

static int64_t prpl_usearch_interp_i64(prpl_uvec_i64_t xs, int64_t target) {
    int64_t n = xs.len;
    if (n <= 0)
        return -1;
    if (xs.packing)
        return prpl_usearch_binary_i64(xs, target);
    const int64_t *restrict d = xs.data;
    int64_t lo = 0, hi = n - 1;
    for (int step = 0; step < 4; ++step) {
        if (lo > hi || target < d[lo] || target > d[hi] || d[lo] == d[hi])
            break;
        int64_t pos = prpl_interp_position(d, target, lo, hi);
        if (pos < 0)
            break;
        if (d[pos] == target)
            return pos > lo && d[pos - 1] == target ? prpl_usearch_lower_bound_i64(xs, target)
                                                    : pos;
        if (d[pos] < target)
            lo = pos + 1;
        else
            hi = pos - 1;
    }
    if (lo > hi)
        return -1;
    prpl_uvec_i64_t sub = {xs.data + lo, hi - lo + 1, NULL, 0};
    int64_t found = prpl_usearch_binary_i64(sub, target);
    return found < 0 ? -1 : lo + found;
}

static void prpl_eytzinger_fill(const int64_t *sorted, int64_t *tree, size_t n, size_t k,
                                size_t *i) {
    if (k <= n) {
        prpl_eytzinger_fill(sorted, tree, n, k << 1, i);
        tree[k] = sorted[(*i)++];
        prpl_eytzinger_fill(sorted, tree, n, (k << 1) + 1, i);
    }
}

static prpl_uvec_i64_t prpl_usearch_eytzinger_build_i64(prpl_uvec_i64_t xs) {
    xs = prpl_uvec_i64_ensure_wide(xs);
    int64_t n = xs.len;
    prpl_uvec_i64_t out = {NULL, n + 1, NULL, 0};
    out.data = (int64_t *)prpl_rt_alloc((size_t)(n + 1) * sizeof(int64_t));
    out.data[0] = n;
    size_t i = 0;
    prpl_eytzinger_fill(xs.data, out.data, (size_t)n, 1, &i);
    return out;
}

static int64_t prpl_usearch_eytzinger_packed_i64(prpl_uvec_i64_t tree, int64_t target) {
    size_t n = (size_t)(tree.len - 1);
    size_t k = 1;
    while (k <= n)
        k = (k << 1) + (size_t)(prpl_uvec_i64_get(tree, (int64_t)k) < target);
    uint64_t inv = ~(uint64_t)k;
#if defined(__GNUC__) || defined(__clang__)
    k >>= (size_t)__builtin_ctzll(inv) + 1u;
#else
    size_t tz = 0;
    while ((inv & 1u) == 0u) {
        inv >>= 1;
        ++tz;
    }
    k >>= tz + 1u;
#endif
    return (k >= 1 && k <= n && prpl_uvec_i64_get(tree, (int64_t)k) == target) ? (int64_t)k : -1;
}

static inline int64_t prpl_usearch_eytzinger_i64(prpl_uvec_i64_t tree, int64_t target) {
    if (tree.len <= 1)
        return -1;
    if (tree.packing)
        return prpl_usearch_eytzinger_packed_i64(tree, target);
    size_t n = (size_t)(tree.len - 1);
    const int64_t *restrict d = tree.data;
    size_t k = 1;
    while (k <= n) {
#if defined(__GNUC__) || defined(__clang__)
        if ((k << 4) <= n)
            __builtin_prefetch(d + (k << 4), 0, 0);
#endif
        k = (k << 1) + (size_t)(d[k] < target);
    }
    uint64_t inv = ~(uint64_t)k;
#if defined(__GNUC__) || defined(__clang__)
    k >>= (size_t)__builtin_ctzll(inv) + 1u;
#else
    size_t tz = 0;
    while ((inv & 1u) == 0u) {
        inv >>= 1;
        ++tz;
    }
    k >>= tz + 1u;
#endif
    return (k >= 1 && k <= n && d[k] == target) ? (int64_t)k : -1;
}

static void prpl_btree_fill(const int64_t *sorted, size_t n, int64_t *tree, size_t node,
                            size_t n_blocks, size_t *i) {
    if (node >= n_blocks)
        return;
    size_t base = 1 + node * PRPL_BTREE_FANOUT;
    for (size_t slot = 0; slot < PRPL_BTREE_FANOUT; ++slot) {
        size_t child = node * (PRPL_BTREE_FANOUT + 1) + 1 + slot;
        prpl_btree_fill(sorted, n, tree, child, n_blocks, i);
        if (*i < n)
            tree[base + slot] = sorted[(*i)++];
        else
            tree[base + slot] = INT64_MAX;
    }
    size_t last_child = node * (PRPL_BTREE_FANOUT + 1) + 1 + PRPL_BTREE_FANOUT;
    prpl_btree_fill(sorted, n, tree, last_child, n_blocks, i);
}

static prpl_uvec_i64_t prpl_usearch_btree_build_i64(prpl_uvec_i64_t xs) {
    xs = prpl_uvec_i64_ensure_wide(xs);
    int64_t n = xs.len;
    if (n <= 0) {
        prpl_uvec_i64_t out = {(int64_t *)prpl_rt_alloc(sizeof(int64_t)), 1, NULL, 0};
        out.data[0] = 0;
        return out;
    }
    size_t n_blocks = ((size_t)n + PRPL_BTREE_FANOUT - 1u) / PRPL_BTREE_FANOUT;
    size_t total = 2u + n_blocks * PRPL_BTREE_FANOUT;
    prpl_uvec_i64_t out = {(int64_t *)prpl_rt_alloc(total * sizeof(int64_t)), (int64_t)total, NULL,
                           0};
    out.data[0] = n;
    for (size_t j = 1; j < total - 1u; ++j)
        out.data[j] = INT64_MAX;
    size_t i = 0;
    prpl_btree_fill(xs.data, (size_t)n, out.data, 0, n_blocks, &i);
    out.data[total - 1u] = xs.data[n - 1];
    return out;
}

static int64_t prpl_usearch_btree_packed_i64(prpl_uvec_i64_t tree, int64_t target) {
    if (target > prpl_uvec_i64_get(tree, tree.len - 1))
        return -1;
    size_t n_blocks = (size_t)(tree.len - 2) / PRPL_BTREE_FANOUT;
    size_t node = 0;
    while (node < n_blocks) {
        size_t base = 1u + node * PRPL_BTREE_FANOUT;
        size_t child_idx = PRPL_BTREE_FANOUT;
        for (size_t slot = 0; slot < PRPL_BTREE_FANOUT; ++slot) {
            int64_t key = prpl_uvec_i64_get(tree, (int64_t)(base + slot));
            if (key >= target) {
                if (key == target)
                    return (int64_t)(base + slot);
                child_idx = slot;
                break;
            }
        }
        node = node * (PRPL_BTREE_FANOUT + 1u) + 1u + child_idx;
    }
    return -1;
}

static inline bool prpl_btree_valid(prpl_uvec_i64_t tree) {
    return tree.len >= 2 + PRPL_BTREE_FANOUT && prpl_uvec_i64_get(tree, 0) > 0;
}

static inline int64_t prpl_usearch_btree_i64(prpl_uvec_i64_t tree, int64_t target) {
    if (!prpl_btree_valid(tree))
        return -1;
    if (tree.packing)
        return prpl_usearch_btree_packed_i64(tree, target);
    const int64_t *restrict d = tree.data;
    if (target > d[tree.len - 1])
        return -1;
    size_t n_blocks = (size_t)(tree.len - 2) / PRPL_BTREE_FANOUT;
    size_t node = 0;
#if defined(__AVX512F__) && !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__)
    __m512i vt = _mm512_set1_epi64(target);
    while (node < n_blocks) {
        size_t base = 1u + node * PRPL_BTREE_FANOUT;
        __m512i vk = _mm512_loadu_si512((const void *)(d + base));
        __mmask8 eq = _mm512_cmpeq_epi64_mask(vk, vt);
        if (eq)
            return (int64_t)(base + (size_t)__builtin_ctz((unsigned)eq));
        __mmask8 lt = _mm512_cmplt_epi64_mask(vk, vt);
        size_t child_idx = (size_t)__builtin_popcount((unsigned)lt);
        node = node * (PRPL_BTREE_FANOUT + 1u) + 1u + child_idx;
    }
#elif defined(__AVX2__) && !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__)
    __m256i vt = _mm256_set1_epi64x(target);
    while (node < n_blocks) {
        size_t base = 1u + node * PRPL_BTREE_FANOUT;
        __m256i v0 = _mm256_loadu_si256((const __m256i *)(d + base));
        __m256i v1 = _mm256_loadu_si256((const __m256i *)(d + base + 4));
        int eq0 = _mm256_movemask_pd(_mm256_castsi256_pd(_mm256_cmpeq_epi64(v0, vt)));
        if (eq0)
            return (int64_t)(base + (size_t)__builtin_ctz((unsigned)eq0));
        int eq1 = _mm256_movemask_pd(_mm256_castsi256_pd(_mm256_cmpeq_epi64(v1, vt)));
        if (eq1)
            return (int64_t)(base + 4u + (size_t)__builtin_ctz((unsigned)eq1));
        int lt0 = _mm256_movemask_pd(_mm256_castsi256_pd(_mm256_cmpgt_epi64(vt, v0)));
        int lt1 = _mm256_movemask_pd(_mm256_castsi256_pd(_mm256_cmpgt_epi64(vt, v1)));
        size_t child_idx = (size_t)__builtin_popcount((unsigned)(lt0 | (lt1 << 4)));
        node = node * (PRPL_BTREE_FANOUT + 1u) + 1u + child_idx;
    }
#else
    while (node < n_blocks) {
        size_t base = 1u + node * PRPL_BTREE_FANOUT;
        size_t child_idx = PRPL_BTREE_FANOUT;
        for (size_t slot = 0; slot < PRPL_BTREE_FANOUT; ++slot) {
            int64_t key = d[base + slot];
            if (key >= target) {
                if (key == target)
                    return (int64_t)(base + slot);
                child_idx = slot;
                break;
            }
        }
        node = node * (PRPL_BTREE_FANOUT + 1u) + 1u + child_idx;
    }
#endif
    return -1;
}

static int64_t prpl_usearch_lower_bound_f64(prpl_uvec_f64_t xs, double target) {
    int64_t lo = 0, hi = xs.len;
    while (lo < hi) {
        int64_t mid = lo + ((hi - lo) >> 1);
        if (prpl_cmp_f64_total(xs.data[mid], target) < 0)
            lo = mid + 1;
        else
            hi = mid;
    }
    return lo;
}

static int64_t prpl_usearch_upper_bound_f64(prpl_uvec_f64_t xs, double target) {
    int64_t lo = 0, hi = xs.len;
    while (lo < hi) {
        int64_t mid = lo + ((hi - lo) >> 1);
        if (prpl_cmp_f64_total(xs.data[mid], target) <= 0)
            lo = mid + 1;
        else
            hi = mid;
    }
    return lo;
}

static int64_t prpl_usearch_binary_f64(prpl_uvec_f64_t xs, double target) {
    int64_t idx = prpl_usearch_lower_bound_f64(xs, target);
    return (idx < xs.len && prpl_cmp_f64_total(xs.data[idx], target) == 0) ? idx : -1;
}

static bool prpl_interp_f64_step(const double *d, double target, int64_t *lo, int64_t *hi,
                                 int64_t *hit) {
    if (*lo > *hi || d[*lo] >= d[*hi] || target < d[*lo] || target > d[*hi])
        return false;
    double frac = (target - d[*lo]) / (d[*hi] - d[*lo]);
    if (!isfinite(frac))
        return false;
    int64_t pos = *lo + (int64_t)(frac * (double)(*hi - *lo));
    if (pos > *hi)
        pos = *hi;
    int c = prpl_cmp_f64_total(d[pos], target);
    if (c == 0) {
        *hit = pos;
        return false;
    }
    if (c < 0) {
        *lo = pos + 1;
        return true;
    }
    if (pos == 0) {
        *lo = 1;
        *hi = 0;
        return false;
    }
    *hi = pos - 1;
    return true;
}

static int64_t prpl_usearch_interp_f64(prpl_uvec_f64_t xs, double target) {
    if (xs.len <= 0 || !isfinite(target) || !isfinite(xs.data[0]) || !isfinite(xs.data[xs.len - 1]))
        return prpl_usearch_binary_f64(xs, target);
    int64_t lo = 0, hi = xs.len - 1, hit = -1;
    for (int step = 0; step < 4; ++step) {
        if (!prpl_interp_f64_step(xs.data, target, &lo, &hi, &hit))
            break;
    }
    if (hit >= 0)
        return hit > lo && prpl_cmp_f64_total(xs.data[hit - 1], target) == 0
                   ? prpl_usearch_lower_bound_f64(xs, target)
                   : hit;
    if (lo > hi)
        return -1;
    prpl_uvec_f64_t sub = {xs.data + lo, hi - lo + 1};
    int64_t found = prpl_usearch_binary_f64(sub, target);
    return found < 0 ? -1 : lo + found;
}

PRPL_INLINE int64_t pv_search_i64_at(const prpl_vlist_t *l, int64_t i) {
#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(PRPL_WASM_FREESTANDING)
    switch (l->packing) {
    case PRPL_PACK_I8:
        return (int64_t)((const int8_t *)l->packed)[i];
    case PRPL_PACK_U8:
        return (int64_t)((const uint8_t *)l->packed)[i];
    case PRPL_PACK_I16:
        return (int64_t)((const int16_t *)l->packed)[i];
    case PRPL_PACK_U16:
        return (int64_t)((const uint16_t *)l->packed)[i];
    case PRPL_PACK_I32:
        return (int64_t)((const int32_t *)l->packed)[i];
    case PRPL_PACK_U32:
        return (int64_t)((const uint32_t *)l->packed)[i];
    default:
        break;
    }
#endif
    if (l->signed_bytes)
        return (int64_t)l->signed_bytes[i];
    prpl_val_t elem = pv_at(l, i);
    return elem.tag == PV_INT ? elem.as.i : 0;
}

static int64_t pv_search_packed_bound(const prpl_vlist_t *l, int64_t target, bool is_upper) {
    int64_t lo = 0, hi = l ? l->len : 0;
    while (lo < hi) {
        int64_t mid = lo + ((hi - lo) >> 1);
        int64_t v = pv_search_i64_at(l, mid);
        if (is_upper ? (v <= target) : (v < target))
            lo = mid + 1;
        else
            hi = mid;
    }
    return lo;
}

static int64_t pv_search_packed_interp(const prpl_vlist_t *l, int64_t target) {
    int64_t lo = 0, hi = (l ? l->len : 0) - 1;
    while (lo <= hi) {
        int64_t vlo = pv_search_i64_at(l, lo), vhi = pv_search_i64_at(l, hi);
        if (target < vlo || target > vhi)
            return -1;
        if (vlo == vhi)
            return vlo == target ? lo : -1;
#if defined(__SIZEOF_INT128__)
        __int128 span = (__int128)vhi - (__int128)vlo;
        __int128 off = (__int128)target - (__int128)vlo;
        int64_t pos = lo + (int64_t)((off * (__int128)(hi - lo)) / span);
#else
        double span = (double)vhi - (double)vlo;
        int64_t pos = lo;
        if (span != 0.0) {
            double frac = ((double)target - (double)vlo) / span;
            pos = lo + (int64_t)(frac * (double)(hi - lo));
        }
        if (pos < lo)
            pos = lo;
        if (pos > hi)
            pos = hi;
#endif
        int64_t v = pv_search_i64_at(l, pos);
        if (v == target)
            return pos;
        lo = v < target ? pos + 1 : lo;
        hi = v < target ? hi : pos - 1;
    }
    return -1;
}

static int64_t pv_search_packed_i64(const prpl_vlist_t *l, const char *method, int64_t target,
                                    bool *ok) {
    *ok = true;
    if (strcmp(method, "binary") == 0) {
        int64_t n = l ? l->len : 0;
        int64_t lo = pv_search_packed_bound(l, target, false);
        return (lo < n && pv_search_i64_at(l, lo) == target) ? lo : -1;
    }
    if (strcmp(method, "lower_bound") == 0 || strcmp(method, "upper_bound") == 0)
        return pv_search_packed_bound(l, target, method[0] == 'u');
    if (strcmp(method, "interp") == 0)
        return pv_search_packed_interp(l, target);
    *ok = false;
    return -1;
}

static prpl_val_t pv_std_search_i64(const char *method, prpl_val_t list, prpl_val_t target,
                                    int line) {
    if (target.tag != PV_INT) {
        prpl_fault(PRPL_CODE_F003, PRPL_MSG_ALGO_INVALID_ARGUMENT, line);
        return pv_null();
    }
    if (list.tag == PV_LIST && list.as.list &&
        !(pv_list_wide(list.as.list) && list.as.list->integers)) {
        bool ok = false;
        int64_t idx = pv_search_packed_i64(list.as.list, method, target.as.i, &ok);
        if (ok)
            return pv_int(idx);
        prpl_fault(PRPL_CODE_F003, PRPL_MSG_ALGO_INVALID_ARGUMENT, line);
        return pv_null();
    }
    prpl_uvec_i64_t uv = prpl_uvec_i64_from_pv(list);
    if (strcmp(method, "binary") == 0)
        return pv_int(prpl_usearch_binary_i64(uv, target.as.i));
    if (strcmp(method, "lower_bound") == 0)
        return pv_int(prpl_usearch_lower_bound_i64(uv, target.as.i));
    if (strcmp(method, "upper_bound") == 0)
        return pv_int(prpl_usearch_upper_bound_i64(uv, target.as.i));
    if (strcmp(method, "interp") == 0)
        return pv_int(prpl_usearch_interp_i64(uv, target.as.i));
    prpl_fault(PRPL_CODE_F003, PRPL_MSG_ALGO_INVALID_ARGUMENT, line);
    return pv_null();
}

static prpl_val_t pv_std_search_f64(const char *method, prpl_val_t list, prpl_val_t target,
                                    int line) {
    if (target.tag != PV_FLOAT && target.tag != PV_INT) {
        prpl_fault(PRPL_CODE_F003, PRPL_MSG_ALGO_INVALID_ARGUMENT, line);
        return pv_null();
    }
    double t = target.tag == PV_FLOAT ? target.as.f : (double)target.as.i;
    prpl_uvec_f64_t uv = prpl_uvec_f64_from_pv(list);
    if (strcmp(method, "binary") == 0)
        return pv_int(prpl_usearch_binary_f64(uv, t));
    if (strcmp(method, "lower_bound") == 0)
        return pv_int(prpl_usearch_lower_bound_f64(uv, t));
    if (strcmp(method, "upper_bound") == 0)
        return pv_int(prpl_usearch_upper_bound_f64(uv, t));
    if (strcmp(method, "interp") == 0)
        return pv_int(prpl_usearch_interp_f64(uv, t));
    prpl_fault(PRPL_CODE_F003, PRPL_MSG_ALGO_INVALID_ARGUMENT, line);
    return pv_null();
}

static prpl_val_t pv_std_search_str(const char *method, prpl_val_t list, prpl_val_t target_val,
                                    int line) {
    if (target_val.tag != PV_TEXT) {
        prpl_fault(PRPL_CODE_F003, PRPL_MSG_ALGO_INVALID_ARGUMENT, line);
        return pv_null();
    }
    pv_list_materialize_items(list.as.list);
    const char *target = target_val.as.s ? target_val.as.s : "";
    size_t n = (size_t)list.as.list->len;
    const prpl_val_t *items = list.as.list->items;
    size_t lo = 0, hi = n;
    bool is_upper = strcmp(method, "upper_bound") == 0;
    while (lo < hi) {
        size_t mid = lo + ((hi - lo) >> 1);
        const char *s = items[mid].as.s ? items[mid].as.s : "";
        int c = strcmp(s, target);
        if (is_upper ? (c <= 0) : (c < 0))
            lo = mid + 1;
        else
            hi = mid;
    }
    if (strcmp(method, "binary") == 0) {
        if (lo < n && strcmp(items[lo].as.s ? items[lo].as.s : "", target) == 0)
            return pv_int((int64_t)lo);
        return pv_int(-1);
    }
    return pv_int((int64_t)lo);
}

static int64_t pv_search_eytzinger_packed(const prpl_vlist_t *l, int64_t target) {
    if (!l || l->len <= 1)
        return -1;
    size_t n = (size_t)(l->len - 1), k = 1;
    while (k <= n)
        k = (k << 1) + (size_t)(pv_search_i64_at(l, (int64_t)k) < target);
    k >>= (size_t)__builtin_ctzll(~(uint64_t)k) + 1u;
    return (k >= 1 && k <= n && pv_search_i64_at(l, (int64_t)k) == target) ? (int64_t)k : -1;
}

static prpl_val_t pv_std_search_tree(const char *method, int argc, const prpl_val_t *args,
                                     int line) {
    if (prpl_sort_classify_pv(args[0], false) != 0) {
        prpl_fault(PRPL_CODE_F003, PRPL_MSG_ALGO_INVALID_ARGUMENT, line);
        return pv_null();
    }
    if (strcmp(method, "eytzinger_build") == 0)
        return prpl_uvec_i64_to_pv_list(
            prpl_usearch_eytzinger_build_i64(prpl_uvec_i64_from_pv(args[0])));
    if (strcmp(method, "btree_build") == 0)
        return prpl_uvec_i64_to_pv_list(
            prpl_usearch_btree_build_i64(prpl_uvec_i64_from_pv(args[0])));
    if (argc < 2 || args[1].tag != PV_INT) {
        prpl_fault(PRPL_CODE_F003, PRPL_MSG_ALGO_INVALID_ARGUMENT, line);
        return pv_null();
    }
    if (strcmp(method, "eytzinger") == 0) {
        const prpl_vlist_t *l = args[0].tag == PV_LIST ? args[0].as.list : NULL;
        if (l && !(pv_list_wide(l) && l->integers))
            return pv_int(pv_search_eytzinger_packed(l, args[1].as.i));
        return pv_int(prpl_usearch_eytzinger_i64(prpl_uvec_i64_from_pv(args[0]), args[1].as.i));
    }
    return pv_int(prpl_usearch_btree_i64(prpl_uvec_i64_from_pv(args[0]), args[1].as.i));
}

static void pv_min_heap_sift_down(int64_t *a, size_t n, size_t i) {
    for (;;) {
        size_t l = 2u * i + 1u, r = l + 1u, sm = i;
        if (l < n && a[l] < a[sm])
            sm = l;
        if (r < n && a[r] < a[sm])
            sm = r;
        if (sm == i)
            break;
        int64_t tmp = a[i];
        a[i] = a[sm];
        a[sm] = tmp;
        i = sm;
    }
}

static prpl_val_t pv_search_heap_push(prpl_val_t list_val, int64_t val) {
    const prpl_vlist_t *l = list_val.as.list;
    size_t n = (size_t)l->len;
    int64_t *a = (int64_t *)prpl_rt_alloc((n + 1u) * sizeof(int64_t));
    for (size_t i = 0; i < n; ++i)
        a[i] = pv_search_i64_at(l, (int64_t)i);
    a[n] = val;
    size_t idx = n;
    while (idx > 0u) {
        size_t p = (idx - 1u) / 2u;
        if (a[p] <= a[idx])
            break;
        int64_t tmp = a[p];
        a[p] = a[idx];
        a[idx] = tmp;
        idx = p;
    }
    prpl_val_t out = pv_list_new();
    for (size_t i = 0; i <= n; ++i)
        pv_list_push_mut(out.as.list, pv_int(a[i]));
    return out;
}

static prpl_val_t pv_search_heap_pop(prpl_val_t list_val) {
    const prpl_vlist_t *l = list_val.as.list;
    prpl_val_t rec = pv_rec_new();
    if (!l || l->len == 0) {
        pv_rec_set_mut(rec.as.rec, "value", pv_int(0));
        pv_rec_set_mut(rec.as.rec, "heap", pv_list_new());
        return rec;
    }
    size_t n = (size_t)l->len;
    int64_t min_v = pv_search_i64_at(l, 0);
    int64_t *a = (int64_t *)prpl_rt_alloc(n * sizeof(int64_t));
    for (size_t i = 0; i < n; ++i)
        a[i] = pv_search_i64_at(l, (int64_t)i);
    size_t rem = n - 1u;
    if (rem > 0u) {
        a[0] = a[rem];
        pv_min_heap_sift_down(a, rem, 0u);
    }
    prpl_val_t heap_out = pv_list_new();
    for (size_t i = 0; i < rem; ++i)
        pv_list_push_mut(heap_out.as.list, pv_int(a[i]));
    pv_rec_set_mut(rec.as.rec, "value", pv_int(min_v));
    pv_rec_set_mut(rec.as.rec, "heap", heap_out);
    return rec;
}

static prpl_val_t pv_search_topk(prpl_val_t list_val, int64_t k) {
    const prpl_vlist_t *l = list_val.as.list;
    prpl_val_t out = pv_list_new();
    if (!l || l->len == 0 || k <= 0)
        return out;
    size_t n = (size_t)l->len;
    size_t cap = (uint64_t)k < (uint64_t)n ? (size_t)k : n;
    int64_t *h = (int64_t *)prpl_rt_alloc(cap * sizeof(int64_t));
    size_t hlen = 0u;
    for (size_t i = 0; i < n; ++i) {
        int64_t x = pv_search_i64_at(l, (int64_t)i);
        if (hlen < cap) {
            h[hlen] = x;
            size_t j = hlen++;
            while (j > 0u && h[(j - 1u) / 2u] > h[j]) {
                int64_t t = h[(j - 1u) / 2u];
                h[(j - 1u) / 2u] = h[j];
                h[j] = t;
                j = (j - 1u) / 2u;
            }
        } else if (x > h[0]) {
            h[0] = x;
            pv_min_heap_sift_down(h, hlen, 0u);
        }
    }
    int64_t *res = (int64_t *)prpl_rt_alloc(hlen * sizeof(int64_t));
    size_t total = hlen;
    while (hlen > 0u) {
        res[hlen - 1u] = h[0];
        hlen -= 1u;
        if (hlen > 0u) {
            h[0] = h[hlen];
            pv_min_heap_sift_down(h, hlen, 0u);
        }
    }
    for (size_t i = 0; i < total; ++i)
        pv_list_push_mut(out.as.list, pv_int(res[i]));
    return out;
}

static prpl_val_t pv_std_search_heap(const char *method, int argc, const prpl_val_t *args,
                                     bool *handled) {
    *handled = true;
    if (strcmp(method, "min_heap_pop") == 0)
        return pv_search_heap_pop(args[0]);
    if (strcmp(method, "min_heap_push") == 0 && argc >= 2 && args[1].tag == PV_INT)
        return pv_search_heap_push(args[0], args[1].as.i);
    if (strcmp(method, "topk") == 0 && argc >= 2 && args[1].tag == PV_INT)
        return pv_search_topk(args[0], args[1].as.i);
    *handled = false;
    return pv_null();
}

static prpl_val_t pv_std_search(const char *method, int argc, const prpl_val_t *args, int line) {
    if (argc < 1 || args[0].tag != PV_LIST) {
        prpl_fault(PRPL_CODE_F003, PRPL_MSG_ALGO_INVALID_ARGUMENT, line);
        return pv_null();
    }
    bool handled = false;
    prpl_val_t hr = pv_std_search_heap(method, argc, args, &handled);
    if (handled)
        return hr;
    if (strcmp(method, "eytzinger_build") == 0 || strcmp(method, "btree_build") == 0 ||
        strcmp(method, "eytzinger") == 0 || strcmp(method, "btree") == 0)
        return pv_std_search_tree(method, argc, args, line);
    if (argc < 2) {
        prpl_fault(PRPL_CODE_F003, PRPL_MSG_ALGO_INVALID_ARGUMENT, line);
        return pv_null();
    }
    int kind = prpl_sort_classify_pv(args[0], strcmp(method, "interp") != 0);
    if (kind == 0)
        return pv_std_search_i64(method, args[0], args[1], line);
    if (kind == 1)
        return pv_std_search_f64(method, args[0], args[1], line);
    if (kind == 2)
        return pv_std_search_str(method, args[0], args[1], line);
    prpl_fault(PRPL_CODE_F003, PRPL_MSG_ALGO_INVALID_ARGUMENT, line);
    return pv_null();
}
