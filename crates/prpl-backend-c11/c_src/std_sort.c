/* PRPL native std/sort runtime: auto-narrowing 32/64-bit LSD radix sort,
 * multi-core parallel radix sort, IEEE-754 float radix sort, ipnsort/driftsort,
 * argsort, O(N) introselect nth/topk, and is_sorted. */

#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__) && !defined(_WIN32) && !defined(__APPLE__)
#include <pthread.h>
#include <sched.h>
#include <stdatomic.h>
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
    int64_t max_v;
    uint64_t span64;
    bool all_sorted;
    bool is_u64;
    bool fast_u32;
    unsigned top_shift;
    int64_t t_min[8];
    int64_t t_max[8];
    bool t_sorted[8];
    bool t_u32[8];
    size_t hists[8][256];
    size_t bucket_lo[256];
    size_t bucket_hi[256];
    int next_bucket;
    atomic_int launch;
    pthread_barrier_t bar;
} prpl_par_radix_shared_t;

typedef struct {
    prpl_par_radix_shared_t *sh;
    int tid;
} prpl_par_radix_arg_t;

static void prpl_sort_bucket_lsd_u32(uint32_t *restrict b_slice, uint32_t *restrict a_slice,
                                     size_t cnt, unsigned top_shift) {
    if (cnt <= 32u) {
        for (size_t i = 1u; i < cnt; ++i) {
            uint32_t v = b_slice[i];
            size_t j = i;
            while (j > 0u && b_slice[j - 1u] > v) {
                b_slice[j] = b_slice[j - 1u];
                --j;
            }
            b_slice[j] = v;
        }
        return;
    }
    uint32_t c[3][256];
    unsigned npass = top_shift >> 3;
    memset(c, 0, npass * 256u * sizeof(uint32_t));
    for (size_t i = 0u; i < cnt; ++i) {
        uint32_t v = b_slice[i];
        c[0][v & 255u]++;
        if (npass > 1u)
            c[1][(v >> 8) & 255u]++;
        if (npass > 2u)
            c[2][(v >> 16) & 255u]++;
    }
    uint32_t *src = b_slice;
    uint32_t *dst = a_slice;
    for (unsigned p = 0u; p < npass; ++p) {
        uint32_t *cp = c[p];
        bool skip = false;
        for (size_t k = 0u; k < 256u; ++k) {
            if ((size_t)cp[k] == cnt) {
                skip = true;
                break;
            }
        }
        if (skip)
            continue;
        uint32_t sum = 0u;
        for (size_t k = 0u; k < 256u; ++k) {
            uint32_t t = cp[k];
            cp[k] = sum;
            sum += t;
        }
        unsigned shf = p << 3;
        for (size_t i = 0u; i < cnt; ++i) {
            uint32_t v = src[i];
            dst[cp[(v >> shf) & 255u]++] = v;
        }
        uint32_t *tmp = src;
        src = dst;
        dst = tmp;
    }
    if (src != b_slice)
        memcpy(b_slice, src, cnt * sizeof(uint32_t));
}

static void prpl_par_unpack_range(int64_t *restrict out, const uint32_t *restrict b, uint64_t min_u,
                                  size_t lo, size_t hi, int tid, int nt) {
    size_t len = hi - lo;
    size_t s = lo + (len * (size_t)tid) / (size_t)nt;
    size_t e = lo + (len * (size_t)(tid + 1)) / (size_t)nt;
    for (size_t i = s; i < e; ++i)
        out[i] = (int64_t)(min_u + (uint64_t)b[i]);
}

static void prpl_par_radix_prefix(prpl_par_radix_shared_t *sh, int nt) {
    size_t sum = 0u;
    for (size_t k = 0u; k < 256u; ++k) {
        sh->bucket_lo[k] = sum;
        for (int t = 0; t < nt; ++t) {
            size_t c = sh->hists[t][k];
            sh->hists[t][k] = sum;
            sum += c;
        }
        sh->bucket_hi[k] = sum;
    }
    sh->next_bucket = 0;
}

static void prpl_par_radix_scan_phase(prpl_par_radix_shared_t *sh, int tid, size_t start,
                                      size_t end) {
    const int64_t *restrict in = sh->in;
    uint32_t *restrict a = sh->a;
    size_t *restrict h = sh->hists[tid];
    memset(h, 0, 256u * sizeof(size_t));
    int64_t mn = in[start], mx = in[start];
    bool srt = (start == 0u || in[start] >= in[start - 1u]);
    bool u32_ok = ((uint64_t)mn <= UINT32_MAX);
    uint32_t u0 = (uint32_t)mn;
    a[start] = u0;
    h[u0 >> 24]++;
    for (size_t i = start + 1u; i < end; ++i) {
        int64_t v = in[i];
        if (v < in[i - 1u])
            srt = false;
        if (v < mn)
            mn = v;
        if (v > mx)
            mx = v;
        if ((uint64_t)v > UINT32_MAX)
            u32_ok = false;
        uint32_t u = (uint32_t)v;
        a[i] = u;
        h[u >> 24]++;
    }
    sh->t_min[tid] = mn;
    sh->t_max[tid] = mx;
    sh->t_sorted[tid] = srt;
    sh->t_u32[tid] = u32_ok;
}

static void prpl_par_radix_reduce(prpl_par_radix_shared_t *sh, int nt) {
    int64_t gmin = sh->t_min[0], gmax = sh->t_max[0];
    bool gsrt = sh->t_sorted[0], gu32 = sh->t_u32[0];
    for (int t = 1; t < nt; ++t) {
        if (sh->t_min[t] < gmin)
            gmin = sh->t_min[t];
        if (sh->t_max[t] > gmax)
            gmax = sh->t_max[t];
        gsrt = gsrt && sh->t_sorted[t];
        gu32 = gu32 && sh->t_u32[t];
    }
    sh->min_v = gmin;
    sh->max_v = gmax;
    sh->span64 = (uint64_t)gmax - (uint64_t)gmin;
    sh->all_sorted = gsrt || sh->span64 == 0u;
    sh->is_u64 = sh->span64 > UINT32_MAX;
    uint32_t sp = (uint32_t)sh->span64;
    sh->top_shift = (sp > 0xFFFFFFu) ? 24u : (sp > 0xFFFFu) ? 16u : (sp > 0xFFu) ? 8u : 0u;
    sh->fast_u32 = gu32 && !sh->all_sorted && !sh->is_u64 && sh->top_shift == 24u;
    if (sh->fast_u32) {
        sh->min_v = 0;
        prpl_par_radix_prefix(sh, nt);
    }
}

static void prpl_par_radix_unpack_all(prpl_par_radix_shared_t *sh, int tid, int nt,
                                      uint64_t min_u) {
    size_t n = sh->n, m1 = n >> 1, m2 = (n + m1) >> 1, m3 = (n + m2) >> 1;
    prpl_par_unpack_range(sh->out, sh->b, min_u, 0u, m1, tid, nt);
    pthread_barrier_wait(&sh->bar);
    prpl_par_unpack_range(sh->out, sh->b, min_u, m1, m2, tid, nt);
    pthread_barrier_wait(&sh->bar);
    prpl_par_unpack_range(sh->out, sh->b, min_u, m2, m3, tid, nt);
    pthread_barrier_wait(&sh->bar);
    if (tid == 0)
        for (size_t i = m3; i < n; ++i)
            sh->out[i] = (int64_t)(min_u + (uint64_t)sh->b[i]);
}

static void *prpl_par_radix_worker(void *raw) {
    enum { NT = 8 };
    prpl_par_radix_arg_t *arg = (prpl_par_radix_arg_t *)raw;
    prpl_par_radix_shared_t *sh = arg->sh;
    /* No thread may enter the eight-party barrier until every launch succeeds. */
    int launch;
    while ((launch = atomic_load(&sh->launch)) == 0)
        sched_yield();
    if (launch < 0)
        return NULL;
    int tid = arg->tid;
    size_t n = sh->n, start = (n * (size_t)tid) / NT, end = (n * (size_t)(tid + 1)) / NT;
    prpl_par_radix_scan_phase(sh, tid, start, end);
    pthread_barrier_wait(&sh->bar);
    if (tid == 0)
        prpl_par_radix_reduce(sh, NT);
    pthread_barrier_wait(&sh->bar);
    if (sh->all_sorted) {
        memcpy(sh->out + start, sh->in + start, (end - start) * sizeof(int64_t));
        return NULL;
    }
    if (sh->is_u64)
        return NULL;
    uint64_t min_u = (uint64_t)sh->min_v;
    unsigned top_shift = sh->top_shift;
    size_t *restrict h = sh->hists[tid];
    if (!sh->fast_u32) {
        memset(h, 0, 256u * sizeof(size_t));
        for (size_t i = start; i < end; ++i) {
            uint32_t u = (uint32_t)((uint64_t)sh->in[i] - min_u);
            sh->a[i] = u;
            h[(u >> top_shift) & 255u]++;
        }
        pthread_barrier_wait(&sh->bar);
        if (tid == 0)
            prpl_par_radix_prefix(sh, NT);
        pthread_barrier_wait(&sh->bar);
    }
    for (size_t i = start; i < end; ++i) {
        uint32_t v = sh->a[i];
        sh->b[h[(v >> top_shift) & 255u]++] = v;
    }
    pthread_barrier_wait(&sh->bar);
    if (top_shift > 0u) {
        for (;;) {
            int k = __atomic_fetch_add(&sh->next_bucket, 1, __ATOMIC_RELAXED);
            if (k >= 256)
                break;
            size_t lo = sh->bucket_lo[k], cnt = sh->bucket_hi[k] - lo;
            if (cnt > 1u)
                prpl_sort_bucket_lsd_u32(sh->b + lo, sh->a + lo, cnt, top_shift);
        }
    }
    pthread_barrier_wait(&sh->bar);
    prpl_par_radix_unpack_all(sh, tid, NT, min_u);
    return NULL;
}

static bool prpl_sort_radix_parallel_entry(const int64_t *in, int64_t *out, size_t n) {
    enum { NT = 8 };
    prpl_par_radix_shared_t *sh =
        (prpl_par_radix_shared_t *)prpl_sort_tmp_alloc(sizeof(prpl_par_radix_shared_t));
    if (!sh)
        return false;
    sh->in = in;
    sh->out = out;
    sh->a = (uint32_t *)(void *)out;
    sh->b = sh->a + n;
    sh->n = n;
    sh->all_sorted = false;
    sh->is_u64 = false;
    if (pthread_barrier_init(&sh->bar, NULL, NT) != 0) {
        prpl_sort_tmp_free(sh);
        return false;
    }
    atomic_init(&sh->launch, 0);
    pthread_t threads[NT];
    prpl_par_radix_arg_t args[NT];
    int started = 1;
    args[0] = (prpl_par_radix_arg_t){sh, 0};
    for (; started < NT; ++started) {
        args[started] = (prpl_par_radix_arg_t){sh, started};
        if (pthread_create(&threads[started], NULL, prpl_par_radix_worker, &args[started]) != 0)
            break;
    }
    atomic_store(&sh->launch, started == NT ? 1 : -1);
    if (started == NT)
        prpl_par_radix_worker(&args[0]);
    for (int t = 1; t < started; ++t)
        pthread_join(threads[t], NULL);
    pthread_barrier_destroy(&sh->bar);
    bool handled = started == NT && !sh->is_u64;
    prpl_sort_tmp_free(sh);
    return handled;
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
                                   int64_t min_v, uint32_t span) {
    uint32_t *a = (uint32_t *)(void *)out_data;
    uint32_t *b = a + (size_t)n;
    uint32_t *res = a;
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
    xs = prpl_uvec_i64_ensure_wide(xs);
    int64_t n = xs.len;
    prpl_uvec_i64_t out = {NULL, n, NULL, 0};
    if (n <= 0)
        return out;
    out.data = (int64_t *)prpl_rt_alloc_raw((size_t)n * sizeof(int64_t));
    if (!out.data)
        return out;
    if (n == 1) {
        out.data[0] = xs.data[0];
        return out;
    }
#if PRPL_SORT_HAS_PTHREAD
    if (parallel && n >= 65536) {
        if (prpl_sort_radix_parallel_entry(xs.data, out.data, (size_t)n))
            return out;
    }
#endif
    (void)parallel;
    int64_t min_v = 0, max_v = 0;
    if (prpl_sort_scan_i64(xs.data, n, &min_v, &max_v)) {
        memcpy(out.data, xs.data, (size_t)n * sizeof(int64_t));
        return out;
    }
    uint64_t span = (uint64_t)max_v - (uint64_t)min_v;
    if (span <= UINT32_MAX) {
        prpl_sort_radix_narrow(xs.data, out.data, n, min_v, (uint32_t)span);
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
    xs = prpl_uvec_i64_ensure_wide(xs);
    int64_t n = xs.len;
    prpl_uvec_i64_t out = {NULL, n, NULL, 0};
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
    xs = prpl_uvec_i64_ensure_wide(xs);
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

#define PRPL_DEFINE_MINHEAP(SIFT, TOPK_HEAP, T, LT)                                                \
    static inline void SIFT(T *h, size_t n, size_t i) {                                            \
        T v = h[i];                                                                                \
        for (size_t l = (i << 1) + 1; l < n; l = (i << 1) + 1) {                                   \
            size_t r = l + 1, sm = (r < n && LT(h[r], h[l])) ? r : l;                              \
            if (!LT(h[sm], v))                                                                     \
                break;                                                                             \
            h[i] = h[sm];                                                                          \
            i = sm;                                                                                \
        }                                                                                          \
        h[i] = v;                                                                                  \
    }                                                                                              \
    static void TOPK_HEAP(const T *src, int64_t len, T *h, size_t tk) {                            \
        memcpy(h, src, tk * sizeof(T));                                                            \
        for (size_t i = tk >> 1; i > 0; --i)                                                       \
            SIFT(h, tk, i - 1);                                                                    \
        for (int64_t i = (int64_t)tk; i < len; ++i)                                                \
            if (LT(h[0], src[i])) {                                                                \
                h[0] = src[i];                                                                     \
                SIFT(h, tk, 0);                                                                    \
            }                                                                                      \
        for (size_t e = tk; e > 1; --e) {                                                          \
            T t = h[0];                                                                            \
            h[0] = h[e - 1];                                                                       \
            h[e - 1] = t;                                                                          \
            SIFT(h, e - 1, 0);                                                                     \
        }                                                                                          \
    }
#define PRPL_LT_I64(a, b) ((a) < (b))
#define PRPL_LT_F64(a, b) (prpl_cmp_f64_total((a), (b)) < 0)
PRPL_DEFINE_MINHEAP(prpl_minheap_sift_i64, prpl_topk_heap_i64, int64_t, PRPL_LT_I64)
PRPL_DEFINE_MINHEAP(prpl_minheap_sift_f64, prpl_topk_heap_f64, double, PRPL_LT_F64)

static prpl_uvec_i64_t prpl_usort_topk_i64(prpl_uvec_i64_t xs, int64_t k, int line) {
    xs = prpl_uvec_i64_ensure_wide(xs);
    prpl_uvec_i64_t out = {NULL, 0, NULL, 0};
    if (k < 0) {
        prpl_fault(PRPL_CODE_F003, PRPL_MSG_ALGO_INDEX_OUT_OF_RANGE, line);
        return out;
    }
    int64_t take = k < xs.len ? k : xs.len;
    if (take <= 0)
        return out;
    out.len = take;
    out.data = (int64_t *)prpl_rt_alloc_raw((size_t)take * sizeof(int64_t));
    if (take * 4 < xs.len) {
        prpl_topk_heap_i64(xs.data, xs.len, out.data, (size_t)take);
        return out;
    }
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
    for (int64_t i = 0; i < take; ++i)
        out.data[i] = buf[xs.len - 1 - i];
    prpl_sort_tmp_free(buf);
    return out;
}
static prpl_uvec_f64_t prpl_usort_topk_f64(prpl_uvec_f64_t xs, int64_t k, int line) {
    prpl_uvec_f64_t out = {NULL, 0};
    if (k < 0) {
        prpl_fault(PRPL_CODE_F003, PRPL_MSG_ALGO_INDEX_OUT_OF_RANGE, line);
        return out;
    }
    int64_t take = k < xs.len ? k : xs.len;
    if (take <= 0)
        return out;
    out.len = take;
    out.data = (double *)prpl_rt_alloc_raw((size_t)take * sizeof(double));
    if (take * 4 < xs.len) {
        prpl_topk_heap_f64(xs.data, xs.len, out.data, (size_t)take);
        return out;
    }
    prpl_uvec_f64_t s = prpl_usort_radix_f64(xs);
    for (int64_t i = 0; i < take; ++i)
        out.data[i] = s.data[s.len - 1 - i];
    return out;
}
static inline bool prpl_usort_is_sorted_i64(prpl_uvec_i64_t xs) {
    for (int64_t i = 1; i < xs.len; ++i)
        if (prpl_uvec_i64_get(xs, i) < prpl_uvec_i64_get(xs, i - 1))
            return false;
    return true;
}
static inline bool prpl_usort_is_sorted_f64(prpl_uvec_f64_t xs) {
    for (int64_t i = 1; i < xs.len; ++i)
        if (prpl_cmp_f64_total(xs.data[i - 1], xs.data[i]) > 0)
            return false;
    return true;
}
static void prpl_argsort_merge_i64(const int64_t *vals, int64_t *idx, int64_t *tmp, size_t lo,
                                   size_t hi) {
    if (hi - lo <= 1)
        return;
    size_t mid = lo + (hi - lo) / 2, i = lo, j = mid, k = lo;
    prpl_argsort_merge_i64(vals, idx, tmp, lo, mid);
    prpl_argsort_merge_i64(vals, idx, tmp, mid, hi);
    while (i < mid && j < hi) {
        int64_t va = vals[idx[i]], vb = vals[idx[j]];
        tmp[k++] = (va < vb || (va == vb && idx[i] <= idx[j])) ? idx[i++] : idx[j++];
    }
    while (i < mid)
        tmp[k++] = idx[i++];
    while (j < hi)
        tmp[k++] = idx[j++];
    memcpy(idx + lo, tmp + lo, (hi - lo) * sizeof(int64_t));
}

static prpl_uvec_i64_t prpl_usort_argsort_i64(prpl_uvec_i64_t xs) {
    xs = prpl_uvec_i64_ensure_wide(xs);
    int64_t n = xs.len;
    prpl_uvec_i64_t out = {NULL, n, NULL, 0};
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

static int prpl_sort_classify_pv(prpl_val_t v, bool allow_text) {
    if (v.tag != PV_LIST || !v.as.list)
        return -1;
    prpl_vlist_t *l = v.as.list;
    if (l->len == 0)
        return 0;
    if (l->packing)
        return l->packing == PRPL_PACK_F32 ? 1 : 0;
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
    prpl_uvec_i64_t idx = {NULL, uv.len, NULL, 0};
    if (uv.len <= 0)
        return prpl_uvec_i64_to_pv_list(idx);
    idx.data = (int64_t *)prpl_rt_alloc((size_t)uv.len * sizeof(int64_t));
    for (int64_t i = 0; i < uv.len; ++i)
        idx.data[i] = i;
    int64_t *tmp = (int64_t *)prpl_sort_tmp_alloc((size_t)uv.len * sizeof(int64_t));
    if (!tmp) {
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_OUT_OF_MEMORY, 0);
        return pv_null();
    }
    prpl_argsort_merge_f64(uv.data, idx.data, tmp, 0, (size_t)uv.len);
    prpl_sort_tmp_free(tmp);
    return prpl_uvec_i64_to_pv_list(idx);
}
