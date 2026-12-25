/* PRPL native std/sort runtime: auto-narrowing 32/64-bit LSD radix sort,
 * multi-core parallel radix sort, IEEE-754 float radix sort, ipnsort/driftsort,
 * argsort, O(N) introselect nth/topk, and is_sorted. */

#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__) && !defined(_WIN32)
#include <pthread.h>
#define PRPL_SORT_HAS_PTHREAD 1
#else
#define PRPL_SORT_HAS_PTHREAD 0
#endif

#ifdef PRPL_EMBEDDED_NO_STD
static inline void *prpl_sort_tmp_alloc(size_t bytes) { return prpl_rt_alloc(bytes); }
static inline void prpl_sort_tmp_free(void *ptr) { (void)ptr; }
#else
static inline void *prpl_sort_tmp_alloc(size_t bytes) { return malloc(bytes); }
static inline void prpl_sort_tmp_free(void *ptr) { free(ptr); }
#endif

static inline uint64_t prpl_f64_to_order_u64(double x) {
    uint64_t u = 0;
    memcpy(&u, &x, sizeof(u));
    return (u & (UINT64_C(1) << 63)) ? ~u : (u | (UINT64_C(1) << 63));
}

static inline double prpl_order_u64_to_f64(uint64_t u) {
    uint64_t raw = (u & (UINT64_C(1) << 63)) ? (u & ~(UINT64_C(1) << 63)) : ~u;
    double x = 0.0;
    memcpy(&x, &raw, sizeof(x));
    return x;
}

static inline int prpl_cmp_f64_total(double a, double b) {
    uint64_t ua = prpl_f64_to_order_u64(a);
    uint64_t ub = prpl_f64_to_order_u64(b);
    return (ua > ub) - (ua < ub);
}

static inline void prpl_sort_prefix_sum(size_t *restrict c, size_t m) {
    size_t sum = 0;
    for (size_t k = 0; k < m; ++k) {
        size_t t = c[k];
        c[k] = sum;
        sum += t;
    }
}

static void prpl_sort_radix_u32_passes(uint32_t *restrict a, uint32_t *restrict b, size_t n,
                                       uint32_t span, size_t *restrict c0, size_t *restrict c1,
                                       size_t *restrict c2, uint32_t **out_ptr) {
    uint32_t *src = a;
    uint32_t *dst = b;
    if (span & 2047u) {
        prpl_sort_prefix_sum(c0, 2048);
        for (size_t i = 0; i < n; ++i) {
            uint32_t v = src[i];
            dst[c0[v & 2047u]++] = v;
        }
        uint32_t *tmp = src;
        src = dst;
        dst = tmp;
    }
    if ((span >> 11) & 2047u) {
        prpl_sort_prefix_sum(c1, 2048);
        for (size_t i = 0; i < n; ++i) {
            uint32_t v = src[i];
            dst[c1[(v >> 11) & 2047u]++] = v;
        }
        uint32_t *tmp = src;
        src = dst;
        dst = tmp;
    }
    if (span >> 22) {
        prpl_sort_prefix_sum(c2, 1024);
        for (size_t i = 0; i < n; ++i) {
            uint32_t v = src[i];
            dst[c2[v >> 22]++] = v;
        }
        uint32_t *tmp = src;
        src = dst;
        dst = tmp;
    }
    *out_ptr = src;
}

static void prpl_sort_radix_u64_core(uint64_t *restrict a, uint64_t *restrict b, size_t n,
                                     uint64_t **out_ptr) {
    uint64_t *src = a;
    uint64_t *dst = b;
    size_t counts[256];
    for (unsigned shift = 0; shift < 64; shift += 8) {
        memset(counts, 0, sizeof(counts));
        for (size_t i = 0; i < n; ++i)
            counts[(src[i] >> shift) & 0xFFu]++;
        bool skip = false;
        for (size_t k = 0; k < 256; ++k) {
            if (counts[k] == n) {
                skip = true;
                break;
            }
        }
        if (skip)
            continue;
        prpl_sort_prefix_sum(counts, 256);
        for (size_t i = 0; i < n; ++i) {
            uint64_t v = src[i];
            dst[counts[(v >> shift) & 0xFFu]++] = v;
        }
        uint64_t *tmp = src;
        src = dst;
        dst = tmp;
    }
    *out_ptr = src;
}

#if PRPL_SORT_HAS_PTHREAD
typedef struct {
    const int64_t *in;
    int64_t *out;
    uint32_t *a;
    uint32_t *b;
    size_t n;
    int64_t min_v;
    uint32_t span;
    uint32_t *final_buf;
    size_t hists[8][2048];
    pthread_barrier_t bar;
} prpl_par_radix_shared_t;

typedef struct {
    prpl_par_radix_shared_t *sh;
    int tid;
} prpl_par_radix_arg_t;

static void *prpl_par_radix_worker(void *raw) {
    enum { NT = 8 };
    prpl_par_radix_arg_t *arg = (prpl_par_radix_arg_t *)raw;
    prpl_par_radix_shared_t *sh = arg->sh;
    int tid = arg->tid;
    size_t n = sh->n;
    size_t start = (n * (size_t)tid) / NT;
    size_t end = (n * (size_t)(tid + 1)) / NT;
    const int64_t *restrict in = sh->in;
    uint32_t *restrict a = sh->a;
    uint32_t *restrict b = sh->b;
    uint64_t min_u = (uint64_t)sh->min_v;
    uint32_t span = sh->span;

    /* Parallel pack (touching a in parallel) + Pass-0 histogram */
    size_t *restrict h = sh->hists[tid];
    memset(h, 0, 2048u * sizeof(size_t));
    for (size_t i = start; i < end; ++i) {
        uint32_t u = (uint32_t)((uint64_t)in[i] - min_u);
        a[i] = u;
        h[u & 2047u]++;
    }

    uint32_t *src = a;
    uint32_t *dst = b;
    const unsigned shifts[3] = {0u, 11u, 22u};
    const uint32_t masks[3] = {2047u, 2047u, 1023u};
    const size_t buckets[3] = {2048u, 2048u, 1024u};

    for (int pass = 0; pass < 3; ++pass) {
        if (((span >> shifts[pass]) & masks[pass]) == 0u)
            continue;
        size_t nb = buckets[pass];
        unsigned shf = shifts[pass];
        uint32_t msk = masks[pass];
        if (pass > 0) {
            memset(h, 0, nb * sizeof(size_t));
            for (size_t i = start; i < end; ++i)
                h[(src[i] >> shf) & msk]++;
        }
        pthread_barrier_wait(&sh->bar);
        if (tid == 0) {
            size_t sum = 0;
            for (size_t k = 0; k < nb; ++k) {
                for (int t = 0; t < NT; ++t) {
                    size_t c = sh->hists[t][k];
                    sh->hists[t][k] = sum;
                    sum += c;
                }
            }
        }
        pthread_barrier_wait(&sh->bar);
        for (size_t i = start; i < end; ++i) {
            uint32_t v = src[i];
            dst[h[(v >> shf) & msk]++] = v;
        }
        pthread_barrier_wait(&sh->bar);
        uint32_t *tmp = src;
        src = dst;
        dst = tmp;
    }

    if (tid == 0)
        sh->final_buf = src;
    return NULL;
}

static void prpl_unpack_u32_inplace(int64_t *restrict out, const uint32_t *src, uint32_t *half0,
                                    size_t n, int64_t min_v) {
    uint64_t min_u = (uint64_t)min_v;
    if (src == half0) {
        for (size_t i = n; i-- > 0;)
            out[i] = (int64_t)(min_u + (uint64_t)src[i]);
    } else {
        for (size_t i = 0; i < n; ++i)
            out[i] = (int64_t)(min_u + (uint64_t)src[i]);
    }
}

static void prpl_sort_radix_u32_parallel_full(const int64_t *in, int64_t *out, uint32_t *a,
                                              uint32_t *b, size_t n, int64_t min_v, uint32_t span) {
    enum { NT = 8 };
    prpl_par_radix_shared_t *sh =
        (prpl_par_radix_shared_t *)prpl_sort_tmp_alloc(sizeof(prpl_par_radix_shared_t));
    if (!sh)
        return;
    sh->in = in;
    sh->out = out;
    sh->a = a;
    sh->b = b;
    sh->n = n;
    sh->min_v = min_v;
    sh->span = span;
    sh->final_buf = a;
    pthread_barrier_init(&sh->bar, NULL, NT);
    pthread_t threads[NT];
    prpl_par_radix_arg_t args[NT];
    for (int t = 0; t < NT; ++t) {
        args[t].sh = sh;
        args[t].tid = t;
        if (t > 0)
            pthread_create(&threads[t], NULL, prpl_par_radix_worker, &args[t]);
    }
    prpl_par_radix_worker(&args[0]);
    for (int t = 1; t < NT; ++t)
        pthread_join(threads[t], NULL);
    pthread_barrier_destroy(&sh->bar);
    uint32_t *final_buf = sh->final_buf;
    prpl_sort_tmp_free(sh);
    prpl_unpack_u32_inplace(out, final_buf, a, n, min_v);
}
#endif

static bool prpl_sort_scan_i64(const int64_t *restrict in, int64_t n, int64_t *out_min,
                               int64_t *out_max) {
    int64_t mn = in[0], mx = in[0];
    bool sorted = true;
    for (int64_t i = 1; i < n; ++i) {
        int64_t v = in[i];
        if (v < in[i - 1])
            sorted = false;
        if (v < mn)
            mn = v;
        if (v > mx)
            mx = v;
    }
    *out_min = mn;
    *out_max = mx;
    return sorted || mn == mx;
}

static void prpl_sort_radix_narrow(const int64_t *restrict in, int64_t *out_data, int64_t n,
                                   int64_t min_v, uint32_t span, bool parallel) {
    uint32_t *a = (uint32_t *)(void *)out_data;
    uint32_t *b = a + (size_t)n;
    uint32_t *res = a;
#if PRPL_SORT_HAS_PTHREAD
    if (parallel && n >= 65536) {
        prpl_sort_radix_u32_parallel_full(in, out_data, a, b, (size_t)n, min_v, span);
        return;
    }
#endif
    (void)parallel;
    size_t c0[2048], c1[2048], c2[1024];
    memset(c0, 0, sizeof(c0));
    memset(c1, 0, sizeof(c1));
    memset(c2, 0, sizeof(c2));
    for (int64_t i = 0; i < n; ++i) {
        uint32_t u = (uint32_t)((uint64_t)in[i] - (uint64_t)min_v);
        a[i] = u;
        c0[u & 2047u]++;
        c1[(u >> 11) & 2047u]++;
        c2[u >> 22]++;
    }
    prpl_sort_radix_u32_passes(a, b, (size_t)n, span, c0, c1, c2, &res);
    uint64_t min_u = (uint64_t)min_v;
    if (res == a) {
        for (size_t i = (size_t)n; i-- > 0;)
            out_data[i] = (int64_t)(min_u + (uint64_t)res[i]);
    } else {
        for (size_t i = 0; i < (size_t)n; ++i)
            out_data[i] = (int64_t)(min_u + (uint64_t)res[i]);
    }
}

static prpl_uvec_i64_t prpl_usort_radix_i64_impl(prpl_uvec_i64_t xs, bool parallel) {
    int64_t n = xs.len;
    prpl_uvec_i64_t out = {NULL, n};
    if (n <= 0)
        return out;
    out.data = (int64_t *)prpl_rt_alloc((size_t)n * sizeof(int64_t));
    if (n == 1) {
        out.data[0] = xs.data[0];
        return out;
    }
    int64_t min_v = 0, max_v = 0;
    if (prpl_sort_scan_i64(xs.data, n, &min_v, &max_v)) {
        memcpy(out.data, xs.data, (size_t)n * sizeof(int64_t));
        return out;
    }
    uint64_t span = (uint64_t)max_v - (uint64_t)min_v;
    if (span <= UINT32_MAX) {
        prpl_sort_radix_narrow(xs.data, out.data, n, min_v, (uint32_t)span, parallel);
        return out;
    }
    uint64_t *a = (uint64_t *)prpl_sort_tmp_alloc((size_t)n * sizeof(uint64_t));
    uint64_t *b = (uint64_t *)prpl_sort_tmp_alloc((size_t)n * sizeof(uint64_t));
    if (!a || !b) {
        prpl_sort_tmp_free(a);
        prpl_sort_tmp_free(b);
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_OUT_OF_MEMORY, 0);
        return out;
    }
    for (int64_t i = 0; i < n; ++i)
        a[i] = (uint64_t)xs.data[i] ^ (UINT64_C(1) << 63);
    uint64_t *res = a;
    prpl_sort_radix_u64_core(a, b, (size_t)n, &res);
    for (int64_t i = 0; i < n; ++i)
        out.data[i] = (int64_t)(res[i] ^ (UINT64_C(1) << 63));
    prpl_sort_tmp_free(a);
    prpl_sort_tmp_free(b);
    return out;
}

static inline prpl_uvec_i64_t prpl_usort_radix_i64(prpl_uvec_i64_t xs) {
    return prpl_usort_radix_i64_impl(xs, false);
}

static inline prpl_uvec_i64_t prpl_usort_radix_parallel_i64(prpl_uvec_i64_t xs) {
    return prpl_usort_radix_i64_impl(xs, true);
}

static prpl_uvec_f64_t prpl_usort_radix_f64(prpl_uvec_f64_t xs) {
    int64_t n = xs.len;
    prpl_uvec_f64_t out = {NULL, n};
    if (n <= 0)
        return out;
    out.data = (double *)prpl_rt_alloc((size_t)n * sizeof(double));
    if (n == 1) {
        out.data[0] = xs.data[0];
        return out;
    }
    uint64_t *a = (uint64_t *)prpl_sort_tmp_alloc((size_t)n * sizeof(uint64_t));
    uint64_t *b = (uint64_t *)prpl_sort_tmp_alloc((size_t)n * sizeof(uint64_t));
    if (!a || !b) {
        prpl_sort_tmp_free(a);
        prpl_sort_tmp_free(b);
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_OUT_OF_MEMORY, 0);
        return out;
    }
    for (int64_t i = 0; i < n; ++i)
        a[i] = prpl_f64_to_order_u64(xs.data[i]);
    uint64_t *res = a;
    prpl_sort_radix_u64_core(a, b, (size_t)n, &res);
    for (int64_t i = 0; i < n; ++i)
        out.data[i] = prpl_order_u64_to_f64(res[i]);
    prpl_sort_tmp_free(a);
    prpl_sort_tmp_free(b);
    return out;
}

static inline void prpl_sort_insertion_i64(int64_t *restrict a, size_t n) {
    for (size_t i = 1; i < n; ++i) {
        int64_t v = a[i];
        size_t j = i;
        while (j > 0 && a[j - 1] > v) {
            a[j] = a[j - 1];
            --j;
        }
        a[j] = v;
    }
}

static void prpl_sort_sift_i64(int64_t *restrict a, size_t start, size_t end) {
    size_t root = start;
    while (2 * root + 1 < end) {
        size_t child = 2 * root + 1;
        size_t sw = root;
        if (a[sw] < a[child])
            sw = child;
        if (child + 1 < end && a[sw] < a[child + 1])
            sw = child + 1;
        if (sw == root)
            return;
        int64_t t = a[root];
        a[root] = a[sw];
        a[sw] = t;
        root = sw;
    }
}

static void prpl_sort_heapsort_i64(int64_t *restrict a, size_t n) {
    for (size_t s = n / 2; s > 0; --s)
        prpl_sort_sift_i64(a, s - 1, n);
    for (size_t e = n; e > 1; --e) {
        int64_t t = a[e - 1];
        a[e - 1] = a[0];
        a[0] = t;
        prpl_sort_sift_i64(a, 0, e - 1);
    }
}

static void prpl_sort_intro_i64(int64_t *restrict a, size_t n, int depth) {
    while (n > 24) {
        if (depth == 0) {
            prpl_sort_heapsort_i64(a, n);
            return;
        }
        --depth;
        size_t mid = n / 2;
        if (a[mid] < a[0]) {
            int64_t t = a[mid];
            a[mid] = a[0];
            a[0] = t;
        }
        if (a[n - 1] < a[0]) {
            int64_t t = a[n - 1];
            a[n - 1] = a[0];
            a[0] = t;
        }
        if (a[n - 1] < a[mid]) {
            int64_t t = a[n - 1];
            a[n - 1] = a[mid];
            a[mid] = t;
        }
        int64_t pivot = a[mid];
        size_t i = 0, j = n;
        for (;;) {
            while (a[i] < pivot)
                ++i;
            do {
                --j;
            } while (a[j] > pivot);
            if (i >= j)
                break;
            int64_t t = a[i];
            a[i] = a[j];
            a[j] = t;
            ++i;
        }
        size_t left = j + 1;
        if (left < n - left) {
            prpl_sort_intro_i64(a, left, depth);
            a += left;
            n -= left;
        } else {
            prpl_sort_intro_i64(a + left, n - left, depth);
            n = left;
        }
    }
    prpl_sort_insertion_i64(a, n);
}

static prpl_uvec_i64_t prpl_usort_unstable_i64(prpl_uvec_i64_t xs) {
    int64_t n = xs.len;
    prpl_uvec_i64_t out = {NULL, n};
    if (n <= 0)
        return out;
    out.data = (int64_t *)prpl_rt_alloc((size_t)n * sizeof(int64_t));
    memcpy(out.data, xs.data, (size_t)n * sizeof(int64_t));
    if (n > 1)
        prpl_sort_intro_i64(out.data, (size_t)n, 64);
    return out;
}

static prpl_uvec_i64_t prpl_usort_stable_i64(prpl_uvec_i64_t xs) {
    return prpl_usort_radix_i64_impl(xs, false);
}

static int64_t prpl_select_i64_core(int64_t *restrict a, size_t n, size_t k) {
    size_t lo = 0, hi = n - 1;
    while (lo < hi) {
        size_t mid = lo + (hi - lo) / 2;
        if (a[mid] < a[lo]) {
            int64_t t = a[mid];
            a[mid] = a[lo];
            a[lo] = t;
        }
        if (a[hi] < a[lo]) {
            int64_t t = a[hi];
            a[hi] = a[lo];
            a[lo] = t;
        }
        if (a[hi] < a[mid]) {
            int64_t t = a[hi];
            a[hi] = a[mid];
            a[mid] = t;
        }
        int64_t pivot = a[mid];
        size_t i = lo, j = hi;
        while (i <= j) {
            while (a[i] < pivot)
                ++i;
            while (a[j] > pivot) {
                if (j == 0)
                    break;
                --j;
            }
            if (i <= j) {
                int64_t t = a[i];
                a[i] = a[j];
                a[j] = t;
                ++i;
                if (j == 0)
                    break;
                --j;
            }
        }
        if (k <= j)
            hi = j;
        else if (k >= i)
            lo = i;
        else
            return a[k];
    }
    return a[k];
}

static int64_t prpl_usort_nth_i64(prpl_uvec_i64_t xs, int64_t k, int line) {
    if (k < 0 || k >= xs.len) {
        prpl_fault(PRPL_CODE_F003, PRPL_MSG_ALGO_INDEX_OUT_OF_RANGE, line);
        return 0;
    }
    int64_t *buf = (int64_t *)prpl_sort_tmp_alloc((size_t)xs.len * sizeof(int64_t));
    if (!buf) {
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_OUT_OF_MEMORY, line);
        return 0;
    }
    memcpy(buf, xs.data, (size_t)xs.len * sizeof(int64_t));
    int64_t ans = prpl_select_i64_core(buf, (size_t)xs.len, (size_t)k);
    prpl_sort_tmp_free(buf);
    return ans;
}

static prpl_uvec_i64_t prpl_usort_topk_i64(prpl_uvec_i64_t xs, int64_t k, int line) {
    prpl_uvec_i64_t out = {NULL, 0};
    if (k < 0) {
        prpl_fault(PRPL_CODE_F003, PRPL_MSG_ALGO_INDEX_OUT_OF_RANGE, line);
        return out;
    }
    int64_t take = k < xs.len ? k : xs.len;
    if (take <= 0)
        return out;
    int64_t *buf = (int64_t *)prpl_sort_tmp_alloc((size_t)xs.len * sizeof(int64_t));
    if (!buf) {
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_OUT_OF_MEMORY, line);
        return out;
    }
    memcpy(buf, xs.data, (size_t)xs.len * sizeof(int64_t));
    size_t pivot = (size_t)(xs.len - take);
    if (pivot > 0 && pivot < (size_t)xs.len)
        (void)prpl_select_i64_core(buf, (size_t)xs.len, pivot);
    prpl_sort_intro_i64(buf + pivot, (size_t)take, 64);
    out.len = take;
    out.data = (int64_t *)prpl_rt_alloc((size_t)take * sizeof(int64_t));
    for (int64_t i = 0; i < take; ++i)
        out.data[i] = buf[xs.len - 1 - i];
    prpl_sort_tmp_free(buf);
    return out;
}

static inline bool prpl_usort_is_sorted_i64(prpl_uvec_i64_t xs) {
    for (int64_t i = 1; i < xs.len; ++i) {
        if (xs.data[i] < xs.data[i - 1])
            return false;
    }
    return true;
}

static inline bool prpl_usort_is_sorted_f64(prpl_uvec_f64_t xs) {
    for (int64_t i = 1; i < xs.len; ++i) {
        if (prpl_cmp_f64_total(xs.data[i - 1], xs.data[i]) > 0)
            return false;
    }
    return true;
}

static void prpl_argsort_merge_i64(const int64_t *vals, int64_t *idx, int64_t *tmp, size_t lo,
                                   size_t hi) {
    if (hi - lo <= 1)
        return;
    size_t mid = lo + (hi - lo) / 2;
    prpl_argsort_merge_i64(vals, idx, tmp, lo, mid);
    prpl_argsort_merge_i64(vals, idx, tmp, mid, hi);
    size_t i = lo, j = mid, k = lo;
    while (i < mid && j < hi) {
        int64_t va = vals[idx[i]], vb = vals[idx[j]];
        if (va < vb || (va == vb && idx[i] <= idx[j]))
            tmp[k++] = idx[i++];
        else
            tmp[k++] = idx[j++];
    }
    while (i < mid)
        tmp[k++] = idx[i++];
    while (j < hi)
        tmp[k++] = idx[j++];
    memcpy(idx + lo, tmp + lo, (hi - lo) * sizeof(int64_t));
}

static prpl_uvec_i64_t prpl_usort_argsort_i64(prpl_uvec_i64_t xs) {
    int64_t n = xs.len;
    prpl_uvec_i64_t out = {NULL, n};
    if (n <= 0)
        return out;
    out.data = (int64_t *)prpl_rt_alloc((size_t)n * sizeof(int64_t));
    for (int64_t i = 0; i < n; ++i)
        out.data[i] = i;
    if (n > 1) {
        int64_t *tmp = (int64_t *)prpl_sort_tmp_alloc((size_t)n * sizeof(int64_t));
        if (!tmp) {
            prpl_fault(PRPL_CODE_F008, PRPL_MSG_OUT_OF_MEMORY, 0);
            return out;
        }
        prpl_argsort_merge_i64(xs.data, out.data, tmp, 0, (size_t)n);
        prpl_sort_tmp_free(tmp);
    }
    return out;
}

static void prpl_argsort_merge_f64(const double *vals, int64_t *idx, int64_t *tmp, size_t lo,
                                   size_t hi) {
    if (hi - lo <= 1)
        return;
    size_t mid = lo + (hi - lo) / 2;
    prpl_argsort_merge_f64(vals, idx, tmp, lo, mid);
    prpl_argsort_merge_f64(vals, idx, tmp, mid, hi);
    size_t i = lo, j = mid, k = lo;
    while (i < mid && j < hi) {
        int c = prpl_cmp_f64_total(vals[idx[i]], vals[idx[j]]);
        if (c < 0 || (c == 0 && idx[i] <= idx[j]))
            tmp[k++] = idx[i++];
        else
            tmp[k++] = idx[j++];
    }
    while (i < mid)
        tmp[k++] = idx[i++];
    while (j < hi)
        tmp[k++] = idx[j++];
    memcpy(idx + lo, tmp + lo, (hi - lo) * sizeof(int64_t));
}

static void prpl_argsort_merge_str(const prpl_val_t *vals, int64_t *idx, int64_t *tmp, size_t lo,
                                   size_t hi) {
    if (hi - lo <= 1)
        return;
    size_t mid = lo + (hi - lo) / 2;
    prpl_argsort_merge_str(vals, idx, tmp, lo, mid);
    prpl_argsort_merge_str(vals, idx, tmp, mid, hi);
    size_t i = lo, j = mid, k = lo;
    while (i < mid && j < hi) {
        const char *sa = vals[idx[i]].as.s ? vals[idx[i]].as.s : "";
        const char *sb = vals[idx[j]].as.s ? vals[idx[j]].as.s : "";
        int c = strcmp(sa, sb);
        if (c < 0 || (c == 0 && idx[i] <= idx[j]))
            tmp[k++] = idx[i++];
        else
            tmp[k++] = idx[j++];
    }
    while (i < mid)
        tmp[k++] = idx[i++];
    while (j < hi)
        tmp[k++] = idx[j++];
    memcpy(idx + lo, tmp + lo, (hi - lo) * sizeof(int64_t));
}

static prpl_val_t prpl_uvec_i64_to_pv_list(prpl_uvec_i64_t v) {
    prpl_val_t lst = pv_list_new();
    for (int64_t i = 0; i < v.len; ++i)
        pv_list_push_mut(lst.as.list, pv_int(v.data[i]));
    return lst;
}

static prpl_val_t prpl_uvec_f64_to_pv_list(prpl_uvec_f64_t v) {
    prpl_val_t lst = pv_list_new();
    for (int64_t i = 0; i < v.len; ++i)
        pv_list_push_mut(lst.as.list, pv_float(v.data[i]));
    return lst;
}

static int prpl_sort_classify_items(const prpl_vlist_t *l, bool allow_text) {
    bool all_int = true, all_num = true, all_str = true;
    for (size_t i = 0; i < (size_t)l->len; ++i) {
        int t = l->items[i].tag;
        if (t != PV_INT)
            all_int = false;
        if (t != PV_INT && t != PV_FLOAT)
            all_num = false;
        if (t != PV_TEXT)
            all_str = false;
    }
    if (all_int)
        return 0;
    if (all_num)
        return 1;
    return (allow_text && all_str) ? 2 : -1;
}

/* Kind: 0=empty/int, 1=float, 2=text, -1=invalid */
static int prpl_sort_classify_pv(prpl_val_t v, bool allow_text) {
    if (v.tag != PV_LIST || !v.as.list)
        return -1;
    prpl_vlist_t *l = v.as.list;
    if (l->len == 0)
        return 0;
    if (l->integers != NULL || l->signed_bytes != NULL)
        return 0;
    if (l->numbers != NULL || l->singles != NULL)
        return 1;
    if (l->str_pool != NULL)
        return allow_text ? 2 : -1;
    pv_list_materialize_items(l);
    return prpl_sort_classify_items(l, allow_text);
}

static prpl_val_t pv_std_sort_i64(const char *method, int argc, const prpl_val_t *args, int line) {
    prpl_uvec_i64_t uv = prpl_uvec_i64_from_pv(args[0]);
    if (strcmp(method, "radix") == 0)
        return prpl_uvec_i64_to_pv_list(prpl_usort_radix_i64(uv));
    if (strcmp(method, "radix_parallel") == 0)
        return prpl_uvec_i64_to_pv_list(prpl_usort_radix_parallel_i64(uv));
    if (strcmp(method, "unstable") == 0)
        return prpl_uvec_i64_to_pv_list(prpl_usort_unstable_i64(uv));
    if (strcmp(method, "stable") == 0)
        return prpl_uvec_i64_to_pv_list(prpl_usort_stable_i64(uv));
    if (strcmp(method, "argsort") == 0)
        return prpl_uvec_i64_to_pv_list(prpl_usort_argsort_i64(uv));
    if (strcmp(method, "is_sorted") == 0)
        return pv_bool(prpl_usort_is_sorted_i64(uv));
    if (argc < 2 || args[1].tag != PV_INT) {
        prpl_fault(PRPL_CODE_F003, PRPL_MSG_ALGO_INVALID_ARGUMENT, line);
        return pv_null();
    }
    if (strcmp(method, "nth") == 0)
        return pv_int(prpl_usort_nth_i64(uv, args[1].as.i, line));
    if (strcmp(method, "topk") == 0)
        return prpl_uvec_i64_to_pv_list(prpl_usort_topk_i64(uv, args[1].as.i, line));
    prpl_fault(PRPL_CODE_F003, PRPL_MSG_ALGO_INVALID_ARGUMENT, line);
    return pv_null();
}

static prpl_val_t pv_std_sort_f64_argsort(prpl_uvec_f64_t uv) {
    prpl_uvec_i64_t idx = {NULL, uv.len};
    if (uv.len <= 0)
        return prpl_uvec_i64_to_pv_list(idx);
    idx.data = (int64_t *)prpl_rt_alloc((size_t)uv.len * sizeof(int64_t));
    for (int64_t i = 0; i < uv.len; ++i)
        idx.data[i] = i;
    int64_t *tmp = (int64_t *)prpl_sort_tmp_alloc((size_t)uv.len * sizeof(int64_t));
    if (tmp) {
        prpl_argsort_merge_f64(uv.data, idx.data, tmp, 0, (size_t)uv.len);
        prpl_sort_tmp_free(tmp);
    }
    return prpl_uvec_i64_to_pv_list(idx);
}

static prpl_val_t pv_std_sort_f64(const char *method, int argc, const prpl_val_t *args, int line) {
    prpl_uvec_f64_t uv = prpl_uvec_f64_from_pv(args[0]);
    if (strcmp(method, "is_sorted") == 0)
        return pv_bool(prpl_usort_is_sorted_f64(uv));
    if (strcmp(method, "argsort") == 0)
        return pv_std_sort_f64_argsort(uv);
    if (strcmp(method, "nth") == 0) {
        if (argc < 2 || args[1].tag != PV_INT || args[1].as.i < 0 || args[1].as.i >= uv.len) {
            prpl_fault(PRPL_CODE_F003, PRPL_MSG_ALGO_INDEX_OUT_OF_RANGE, line);
            return pv_null();
        }
        return pv_float(prpl_usort_radix_f64(uv).data[args[1].as.i]);
    }
    if (strcmp(method, "topk") == 0) {
        if (argc < 2 || args[1].tag != PV_INT || args[1].as.i < 0) {
            prpl_fault(PRPL_CODE_F003, PRPL_MSG_ALGO_INDEX_OUT_OF_RANGE, line);
            return pv_null();
        }
        int64_t take = args[1].as.i < uv.len ? args[1].as.i : uv.len;
        prpl_uvec_f64_t s = prpl_usort_radix_f64(uv);
        prpl_val_t lst = pv_list_new();
        for (int64_t i = 0; i < take; ++i)
            pv_list_push_mut(lst.as.list, pv_float(s.data[s.len - 1 - i]));
        return lst;
    }
    return prpl_uvec_f64_to_pv_list(prpl_usort_radix_f64(uv));
}

static prpl_val_t pv_std_sort_str(const char *method, prpl_val_t list, int line) {
    pv_list_materialize_items(list.as.list);
    size_t n = (size_t)list.as.list->len;
    const prpl_val_t *items = list.as.list->items;
    if (strcmp(method, "is_sorted") == 0) {
        for (size_t i = 1; i < n; ++i) {
            const char *a = items[i - 1].as.s ? items[i - 1].as.s : "";
            const char *b = items[i].as.s ? items[i].as.s : "";
            if (strcmp(a, b) > 0)
                return pv_bool(false);
        }
        return pv_bool(true);
    }
    int64_t *idx = (int64_t *)prpl_sort_tmp_alloc(n * sizeof(int64_t));
    int64_t *tmp = (int64_t *)prpl_sort_tmp_alloc(n * sizeof(int64_t));
    if (!idx || !tmp) {
        prpl_sort_tmp_free(idx);
        prpl_sort_tmp_free(tmp);
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_OUT_OF_MEMORY, line);
        return pv_null();
    }
    for (size_t i = 0; i < n; ++i)
        idx[i] = (int64_t)i;
    prpl_argsort_merge_str(items, idx, tmp, 0, n);
    prpl_val_t lst = pv_list_new();
    bool want_idx = strcmp(method, "argsort") == 0;
    for (size_t i = 0; i < n; ++i)
        pv_list_push_mut(lst.as.list, want_idx ? pv_int(idx[i]) : items[idx[i]]);
    prpl_sort_tmp_free(idx);
    prpl_sort_tmp_free(tmp);
    return lst;
}

static prpl_val_t pv_std_sort(const char *method, int argc, const prpl_val_t *args, int line) {
    if (argc < 1 || args[0].tag != PV_LIST) {
        prpl_fault(PRPL_CODE_F003, PRPL_MSG_ALGO_INVALID_ARGUMENT, line);
        return pv_null();
    }
    bool allow_text = strcmp(method, "unstable") == 0 || strcmp(method, "stable") == 0 ||
                      strcmp(method, "argsort") == 0 || strcmp(method, "is_sorted") == 0;
    int kind = prpl_sort_classify_pv(args[0], allow_text);
    if (kind == 0)
        return pv_std_sort_i64(method, argc, args, line);
    if (kind == 1)
        return pv_std_sort_f64(method, argc, args, line);
    if (kind == 2)
        return pv_std_sort_str(method, args[0], line);
    prpl_fault(PRPL_CODE_F003, PRPL_MSG_ALGO_INVALID_ARGUMENT, line);
    return pv_null();
}
