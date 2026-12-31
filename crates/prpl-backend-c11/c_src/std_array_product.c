/* Matrix products use zero-stride batch views and the existing sum tree. */
#if !defined(PRPL_EMBEDDED_NO_STD)
static const char *pv_product_batch(pv_num_t *input, const pv_num_t *out) {
    int64_t dims[PV_NUM_RANK] = {0};
    for (int i = 0; i < out->rank - 2; i++)
        dims[i] = out->shape[i];
    dims[out->rank - 2] = input->shape[input->rank - 2];
    dims[out->rank - 1] = input->shape[input->rank - 1];
    const char *err = pv_num_broadcast(input, pv_num_vector(dims, out->rank));
    if (err)
        return err;
    return pv_num_bounds(input) ? NULL : PRPL_MSG_ARRAY_BOUNDS;
}

static bool pv_product_vectors(const pv_num_t *a, const pv_num_t *b) {
    return a->rank == 1 && b->rank == 1 && a->shape[0] == b->shape[0];
}

static const char *pv_product_plan(pv_num_pair *p, bool dot, int line) {
    pv_num_t *a = &p->a, *b = &p->b, *out = &p->out;
    if (a->kind != b->kind || a->packing != b->packing)
        return PRPL_MSG_ARRAY_RANGE;
    out->kind = a->kind;
    if (dot) {
        if (!pv_product_vectors(a, b))
            return PRPL_MSG_SHAPE_MISMATCH;
        return pv_num_dense(out, line);
    }
    if (a->rank < 2 || b->rank < 2 || a->shape[a->rank - 1] != b->shape[b->rank - 2])
        return PRPL_MSG_SHAPE_MISMATCH;
    pv_num_t x = *a, y = *b;
    x.rank -= 2;
    y.rank -= 2;
    out->rank = x.rank > y.rank ? x.rank : y.rank;
    for (int i = 0; i < out->rank; i++)
        out->shape[i] = 1;
    if (!pv_num_aligned(out, &x) || !pv_num_aligned(out, &y))
        return PRPL_MSG_SHAPE_MISMATCH;
    out->shape[out->rank++] = a->shape[a->rank - 2];
    out->shape[out->rank++] = b->shape[b->rank - 1];
    const char *err = pv_product_batch(a, out);
    if (!err)
        err = pv_product_batch(b, out);
    if (!err)
        err = pv_num_dense(out, line);
    return err;
}

static prpl_val_t pv_product_dot(const pv_lane *lane) {
    if (lane->a->kind == PV_FLOAT)
        return pv_float(pv_lane_total(lane, false, 0.0));
    int64_t total = 0;
    for (int64_t j = 0; j < lane->n; j++) {
        int64_t x = pv_lane_at(lane, j).as.i;
        int64_t y = pv_num_item(lane->rhs, lane->column + j * lane->stride).as.i;
        total = prpl_add_i64(total, prpl_mul_i64(x, y, lane->line), lane->line);
    }
    return pv_int(total);
}

// Accept only a physically packed unit-stride row and column. The signed dot cannot overflow here.
static bool pv_product_bytes(const pv_num_t *a, int64_t n) {
    if (a->rank != 1 || a->shape[0] != n || a->step[0] != 1 || a->offset < 0)
        return false;
    if (a->packing != PRPL_PACK_I8 || !pv_num_list(a->data))
        return false;
    const prpl_vlist_t *list = a->data.as.list;
    return list->packing == PRPL_PACK_I8 && list->packed && list->len >= n &&
           a->offset <= list->len - n;
}

static bool pv_packed_vector_dot(const pv_num_pair *p) {
    const pv_num_t *a = &p->a, *b = &p->b;
    int64_t n = a->shape[0];
    if (n < 16 || n > INT64_MAX / 16384)
        return false;
    if (!pv_product_bytes(a, n) || !pv_product_bytes(b, n))
        return false;
    const int8_t *x = a->data.as.list->packed, *y = b->data.as.list->packed;
    int64_t value = pv_signed_product(x + a->offset, y + b->offset, n);
    pv_num_put(p->out.data.as.list, 0, pv_int(value));
    return true;
}

#if defined(PRPL_ENABLE_BLIS) && defined(__linux__) && defined(__x86_64__) && !defined(__wasm__)
#include <blis.h>
#include <fenv.h>
static bool pv_product_flat(const pv_num_t *a) {
    return a->rank == 2 && a->kind == PV_FLOAT && !a->packing && a->count > 0 &&
           !a->data.as.list->packing && a->data.as.list->numbers && pv_num_contiguous(a);
}
/* BLIS may regroup products. With these bounds even the sum of absolute
 * products fits in 52 bits, independent of the order or use of FMA. */
static bool pv_blis_exact(const pv_num_t *a) {
    if (!pv_product_flat(a) || a->shape[0] > 4096 || a->shape[1] > 4096)
        return false;
    const double *data = a->data.as.list->numbers + a->offset / 8;
    for (int64_t i = 0; i < a->count; ++i) {
        double x = data[i];
        if (!(fabs(x) <= 1048576.0) || trunc(x) != x)
            return false;
    }
    return true;
}

/* The pool controls the team size. Never change the library's global configuration. */
static void pv_blis_rows(void *context, size_t index) {
    const pv_num_pair *p = context;
    int64_t first = (int64_t)index * 32;
    int64_t rows = p->a.shape[0] - first;
    int64_t inner = p->a.shape[1], cols = p->b.shape[1];
    if (rows > 32)
        rows = 32;
    double *a = p->a.data.as.list->numbers + p->a.offset / 8 + first * inner;
    double *b = p->b.data.as.list->numbers + p->b.offset / 8;
    double *out = p->out.data.as.list->numbers + first * cols;
    rntm_t team = BLIS_RNTM_INITIALIZER;
    bli_rntm_set_num_threads(1, &team);
    double alpha = 1.0, beta = 0.0;
    bli_dgemm_ex(BLIS_NO_TRANSPOSE, BLIS_NO_TRANSPOSE, rows, cols, inner, &alpha, a, inner, 1, b,
                 cols, 1, &beta, out, cols, 1, NULL, &team);
    for (int64_t i = 0; i < rows * cols; ++i)
        if (out[i] == 0.0)
            out[i] = 0.0;
}

static bool pv_product_blis(pv_num_pair *p) {
    if (prpl_credit || g_prpl_mem || g_prpl_global_budget >= 0 || fegetround() != FE_TONEAREST)
        return false;
    if (!pv_blis_exact(&p->a) || !pv_blis_exact(&p->b))
        return false;
    size_t count = ((size_t)p->a.shape[0] + 31) / 32;
    if (count > 1 && prpl_run_lanes)
        prpl_run_lanes(count, pv_blis_rows, p);
    else
        for (size_t i = 0; i < count; ++i)
            pv_blis_rows(p, i);
    return true;
}
#endif

typedef struct {
    _Alignas(64) double values[32][16];
} pv_matrix_panel;

typedef struct {
    _Alignas(64) int64_t values[32][16];
} pv_i64_panel;

static bool pv_matmul_2d_strides(const pv_num_t *m, int64_t width, int64_t *oa, int64_t *s0,
                                 int64_t *s1) {
    if (m->rank != 2 || m->count <= 0 || m->offset < 0 || !pv_num_list(m->data))
        return false;
    if (m->offset % width != 0 || m->step[0] % width != 0 || m->step[1] % width != 0)
        return false;
    *oa = m->offset / width;
    *s0 = m->step[0] / width;
    *s1 = m->step[1] / width;
    return true;
}

static int8_t *pv_i8_pack_rows(const int8_t *ab, int64_t rows, int64_t inner, int64_t sa0,
                               int64_t sa1) {
    int8_t *pack = (int8_t *)malloc((size_t)rows * (size_t)inner);
    if (!pack)
        return NULL;
    for (int64_t i = 0; i < rows; ++i)
        for (int64_t k = 0; k < inner; ++k)
            pack[i * inner + k] = ab[i * sa0 + k * sa1];
    return pack;
}

static int8_t *pv_i8_pack_cols(const int8_t *bb, int64_t inner, int64_t cols, int64_t sb0,
                               int64_t sb1) {
    int8_t *pack = (int8_t *)malloc((size_t)cols * (size_t)inner);
    if (!pack)
        return NULL;
    for (int64_t j = 0; j < cols; ++j)
        for (int64_t k = 0; k < inner; ++k)
            pack[j * inner + k] = bb[k * sb0 + j * sb1];
    return pack;
}

static void pv_i8_tiled_dots(const int8_t *ab, int64_t sa0, const int8_t *bb, int64_t sb1,
                             int64_t rows, int64_t inner, int64_t cols, int64_t *out) {
    for (int64_t ii = 0; ii < rows; ii += 16) {
        int64_t i_end = ii + 16 < rows ? ii + 16 : rows;
        for (int64_t jj = 0; jj < cols; jj += 16) {
            int64_t j_end = jj + 16 < cols ? jj + 16 : cols;
            for (int64_t i = ii; i < i_end; ++i) {
                const int8_t *ra = ab + i * sa0;
                int64_t *dst = out + i * cols;
                for (int64_t j = jj; j < j_end; ++j)
                    dst[j] = pv_signed_product(ra, bb + j * sb1, inner);
            }
        }
    }
}

static bool pv_i8_ptrs(const pv_num_pair *p, const int8_t **ab, const int8_t **bb, int64_t *sa0,
                       int64_t *sa1, int64_t *sb0, int64_t *sb1) {
    int64_t oa = 0, ob = 0;
    if (!pv_matmul_2d_strides(&p->a, 1, &oa, sa0, sa1) ||
        !pv_matmul_2d_strides(&p->b, 1, &ob, sb0, sb1))
        return false;
    const prpl_vlist_t *la = p->a.data.as.list, *lb = p->b.data.as.list;
    if (la->packing != PRPL_PACK_I8 || !la->packed || lb->packing != PRPL_PACK_I8 || !lb->packed ||
        !p->out.data.as.list->integers)
        return false;
    *ab = (const int8_t *)la->packed + oa;
    *bb = (const int8_t *)lb->packed + ob;
    return true;
}

static bool pv_product_i8(const pv_num_pair *p) {
    const int8_t *ab = NULL, *bb = NULL;
    int64_t sa0 = 0, sa1 = 0, sb0 = 0, sb1 = 0;
    if (!pv_i8_ptrs(p, &ab, &bb, &sa0, &sa1, &sb0, &sb1))
        return false;
    const int64_t rows = p->a.shape[0], inner = p->a.shape[1], cols = p->b.shape[1];
    if (inner <= 0 || inner > INT64_MAX / 16384)
        return false;
    int8_t *a_pack = NULL, *b_pack = NULL;
    if (sa1 != 1) {
        a_pack = pv_i8_pack_rows(ab, rows, inner, sa0, sa1);
        if (!a_pack)
            return false;
        ab = a_pack;
        sa0 = inner;
    }
    if (sb0 != 1) {
        b_pack = pv_i8_pack_cols(bb, inner, cols, sb0, sb1);
        if (!b_pack) {
            free(a_pack);
            return false;
        }
        bb = b_pack;
        sb1 = inner;
    }
    pv_i8_tiled_dots(ab, sa0, bb, sb1, rows, inner, cols, p->out.data.as.list->integers->values);
    free(a_pack);
    free(b_pack);
    return true;
}

static uint64_t pv_i32_max_abs(const int32_t *base, int64_t rows, int64_t cols, int64_t s0,
                               int64_t s1) {
    uint64_t best = 0;
    for (int64_t i = 0; i < rows; ++i) {
        const int32_t *row = base + i * s0;
        for (int64_t j = 0; j < cols; ++j) {
            int64_t v = (int64_t)row[j * s1];
            uint64_t mag = v < 0 ? (uint64_t)(-(v + 1)) + 1u : (uint64_t)v;
            if (mag > best)
                best = mag;
        }
    }
    return best;
}

static void pv_i32_pack(const int32_t *bb, int64_t sb0, int64_t sb1, int64_t first, int64_t start,
                        int64_t width, int64_t depth, pv_i64_panel *panel) {
    for (int64_t k = 0; k < depth; ++k) {
        const int32_t *src = bb + (start + k) * sb0 + first * sb1;
        for (int64_t j = 0; j < width; ++j)
            panel->values[k][j] = (int64_t)src[j * sb1];
    }
}

static void pv_i32_rows(const int32_t *ab, int64_t sa0, int64_t sa1, int64_t rows, int64_t cols,
                        int64_t first, int64_t start, int64_t width, int64_t depth,
                        const pv_i64_panel *panel, int64_t *out) {
    for (int64_t i = 0; i < rows; ++i) {
        int64_t *dst = out + i * cols + first;
        const int32_t *ra = ab + i * sa0 + start * sa1;
        for (int64_t k = 0; k < depth; ++k) {
            int64_t x = (int64_t)ra[k * sa1];
            const int64_t *row = panel->values[k];
            for (int64_t j = 0; j < width; ++j)
                dst[j] += x * row[j];
        }
    }
}

static bool pv_i32_ptrs(const pv_num_pair *p, const int32_t **ab, const int32_t **bb, int64_t *sa0,
                        int64_t *sa1, int64_t *sb0, int64_t *sb1) {
    int64_t oa = 0, ob = 0;
    if (!pv_matmul_2d_strides(&p->a, 4, &oa, sa0, sa1) ||
        !pv_matmul_2d_strides(&p->b, 4, &ob, sb0, sb1))
        return false;
    const prpl_vlist_t *la = p->a.data.as.list, *lb = p->b.data.as.list;
    if (la->packing != PRPL_PACK_I32 || !la->packed || lb->packing != PRPL_PACK_I32 ||
        !lb->packed || !p->out.data.as.list->integers)
        return false;
    *ab = (const int32_t *)la->packed + oa;
    *bb = (const int32_t *)lb->packed + ob;
    return true;
}

static bool pv_product_i32(const pv_num_pair *p) {
    const int32_t *ab = NULL, *bb = NULL;
    int64_t sa0 = 0, sa1 = 0, sb0 = 0, sb1 = 0;
    if (!pv_i32_ptrs(p, &ab, &bb, &sa0, &sa1, &sb0, &sb1))
        return false;
    const int64_t rows = p->a.shape[0], inner = p->a.shape[1], cols = p->b.shape[1];
    uint64_t ma = pv_i32_max_abs(ab, rows, inner, sa0, sa1);
    uint64_t mb = pv_i32_max_abs(bb, inner, cols, sb0, sb1);
    if (ma > 0u && mb > 0u &&
        (ma > (uint64_t)INT64_MAX / mb || ma * mb > (uint64_t)INT64_MAX / (uint64_t)inner))
        return false;
    int64_t *out = p->out.data.as.list->integers->values;
    memset(out, 0, (size_t)p->out.count * sizeof(int64_t));
    pv_i64_panel panel;
    for (int64_t first = 0; first < cols; first += 16) {
        int64_t width = cols - first < 16 ? cols - first : 16;
        for (int64_t start = 0; start < inner; start += 32) {
            int64_t depth = inner - start < 32 ? inner - start : 32;
            pv_i32_pack(bb, sb0, sb1, first, start, width, depth, &panel);
            pv_i32_rows(ab, sa0, sa1, rows, cols, first, start, width, depth, &panel, out);
        }
    }
    return true;
}

#if defined(__x86_64__) && (defined(__GNUC__) || defined(__clang__)) && !defined(__wasm__) &&      \
    !defined(PRPL_EMBEDDED_NO_STD) && !defined(PRPL_FORCE_SCALAR)
#include <cpuid.h>
#include <immintrin.h>

static bool pv_matmul_has_avx(void) {
    static _Atomic int cached = -1;
    int v = atomic_load_explicit(&cached, memory_order_relaxed);
    if (v >= 0)
        return v != 0;
    unsigned int eax = 0, ebx = 0, ecx = 0, edx = 0;
    bool ok = false;
    if (__get_cpuid(1, &eax, &ebx, &ecx, &edx) && (ecx & (1u << 27)) && (ecx & (1u << 28))) {
        unsigned int xcr0_lo = 0, xcr0_hi = 0;
        __asm__ volatile("xgetbv" : "=a"(xcr0_lo), "=d"(xcr0_hi) : "c"(0));
        ok = (xcr0_lo & 0x6u) == 0x6u;
    }
    atomic_store_explicit(&cached, ok ? 1 : 0, memory_order_relaxed);
    return ok;
}

__attribute__((target("avx"))) static void
pv_fp_rows_avx(const void *ab, bool is_f32, int64_t sa0, int64_t sa1, int64_t rows, int64_t cols,
               int64_t first, int64_t start, int64_t width, int64_t depth,
               const pv_matrix_panel *panel, double *out) {
    for (int64_t i = 0; i < rows; ++i) {
        double *dst = out + i * cols + first;
        if (width == 16) {
            __m256d c0 = _mm256_loadu_pd(dst);
            __m256d c1 = _mm256_loadu_pd(dst + 4);
            __m256d c2 = _mm256_loadu_pd(dst + 8);
            __m256d c3 = _mm256_loadu_pd(dst + 12);
            for (int64_t k = 0; k < depth; ++k) {
                double x = is_f32 ? (double)((const float *)ab)[i * sa0 + (start + k) * sa1]
                                  : ((const double *)ab)[i * sa0 + (start + k) * sa1];
                __m256d vx = _mm256_set1_pd(x);
                const double *row = panel->values[k];
                c0 = _mm256_add_pd(c0, _mm256_mul_pd(vx, _mm256_load_pd(row)));
                c1 = _mm256_add_pd(c1, _mm256_mul_pd(vx, _mm256_load_pd(row + 4)));
                c2 = _mm256_add_pd(c2, _mm256_mul_pd(vx, _mm256_load_pd(row + 8)));
                c3 = _mm256_add_pd(c3, _mm256_mul_pd(vx, _mm256_load_pd(row + 12)));
            }
            _mm256_storeu_pd(dst, c0);
            _mm256_storeu_pd(dst + 4, c1);
            _mm256_storeu_pd(dst + 8, c2);
            _mm256_storeu_pd(dst + 12, c3);
        } else {
            for (int64_t k = 0; k < depth; ++k) {
                double x = is_f32 ? (double)((const float *)ab)[i * sa0 + (start + k) * sa1]
                                  : ((const double *)ab)[i * sa0 + (start + k) * sa1];
                for (int64_t j = 0; j < width; ++j) {
                    volatile double term = x * panel->values[k][j];
                    dst[j] += term;
                }
            }
        }
    }
}
#endif

static void pv_fp_pack(const void *bb, bool is_f32, int64_t sb0, int64_t sb1, int64_t first,
                       int64_t start, int64_t width, int64_t depth, pv_matrix_panel *panel) {
    if (!is_f32 && sb1 == 1) {
        const double *right = (const double *)bb;
        for (int64_t k = 0; k < depth; ++k)
            memcpy(panel->values[k], right + (start + k) * sb0 + first,
                   (size_t)width * sizeof(double));
        return;
    }
    for (int64_t k = 0; k < depth; ++k) {
        int64_t base = (start + k) * sb0 + first * sb1;
        for (int64_t j = 0; j < width; ++j)
            panel->values[k][j] = is_f32 ? (double)((const float *)bb)[base + j * sb1]
                                         : ((const double *)bb)[base + j * sb1];
    }
}

static void pv_fp_rows_scalar(const void *ab, bool is_f32, int64_t sa0, int64_t sa1, int64_t rows,
                              int64_t cols, int64_t first, int64_t start, int64_t width,
                              int64_t depth, const pv_matrix_panel *panel, double *out) {
    for (int64_t i = 0; i < rows; ++i) {
        double *dst = out + i * cols + first;
        for (int64_t k = 0; k < depth; ++k) {
            double x = is_f32 ? (double)((const float *)ab)[i * sa0 + (start + k) * sa1]
                              : ((const double *)ab)[i * sa0 + (start + k) * sa1];
            for (int64_t j = 0; j < width; ++j) {
                volatile double term = x * panel->values[k][j];
                dst[j] += term;
            }
        }
    }
}

static const void *pv_fp_backing(const pv_num_t *m, bool is_f32, int64_t offset) {
    const prpl_vlist_t *list = m->data.as.list;
    if (is_f32)
        return (list->packing == PRPL_PACK_F32 && list->packed)
                   ? (const void *)((const float *)list->packed + offset)
                   : NULL;
    return (!list->packing && list->numbers) ? (const void *)(list->numbers + offset) : NULL;
}

static bool pv_fp_ptrs(const pv_num_pair *p, bool *is_f32, const void **ab, const void **bb,
                       int64_t *sa0, int64_t *sa1, int64_t *sb0, int64_t *sb1) {
    const pv_num_t *a = &p->a, *b = &p->b;
    if (a->kind != PV_FLOAT || b->kind != PV_FLOAT || a->packing != b->packing)
        return false;
    *is_f32 = a->packing == PRPL_PACK_F32;
    if (!*is_f32 && a->packing != 0)
        return false;
    int64_t oa = 0, ob = 0, w = *is_f32 ? 4 : 8;
    if (!pv_matmul_2d_strides(a, w, &oa, sa0, sa1) || !pv_matmul_2d_strides(b, w, &ob, sb0, sb1) ||
        a->shape[1] > 4096 || !p->out.data.as.list->numbers)
        return false;
    *ab = pv_fp_backing(a, *is_f32, oa);
    *bb = pv_fp_backing(b, *is_f32, ob);
    return *ab != NULL && *bb != NULL;
}

static bool pv_product_fp_blocked(const pv_num_pair *p) {
    bool is_f32 = false;
    const void *ab = NULL, *bb = NULL;
    int64_t sa0 = 0, sa1 = 0, sb0 = 0, sb1 = 0;
    if (!pv_fp_ptrs(p, &is_f32, &ab, &bb, &sa0, &sa1, &sb0, &sb1))
        return false;
    double *out = p->out.data.as.list->numbers;
    memset(out, 0, (size_t)p->out.count * sizeof(double));
    pv_matrix_panel panel;
    const int64_t rows = p->a.shape[0], inner = p->a.shape[1], cols = p->b.shape[1];
#if defined(__x86_64__) && (defined(__GNUC__) || defined(__clang__)) && !defined(__wasm__) &&      \
    !defined(PRPL_EMBEDDED_NO_STD) && !defined(PRPL_FORCE_SCALAR)
    bool use_avx = pv_matmul_has_avx();
#endif
    for (int64_t first = 0; first < cols; first += 16) {
        int64_t width = cols - first < 16 ? cols - first : 16;
        for (int64_t start = 0; start < inner; start += 32) {
            int64_t depth = inner - start < 32 ? inner - start : 32;
            pv_fp_pack(bb, is_f32, sb0, sb1, first, start, width, depth, &panel);
#if defined(__x86_64__) && (defined(__GNUC__) || defined(__clang__)) && !defined(__wasm__) &&      \
    !defined(PRPL_EMBEDDED_NO_STD) && !defined(PRPL_FORCE_SCALAR)
            if (use_avx)
                pv_fp_rows_avx(ab, is_f32, sa0, sa1, rows, cols, first, start, width, depth, &panel,
                               out);
            else
#endif
                pv_fp_rows_scalar(ab, is_f32, sa0, sa1, rows, cols, first, start, width, depth,
                                  &panel, out);
        }
    }
    return true;
}

typedef enum { PV_MATMUL_SCALAR, PV_MATMUL_PANEL, PV_MATMUL_AUTO } pv_product_mode;

static bool pv_product_matrix(pv_num_pair *p, pv_product_mode mode) {
    if (mode == PV_MATMUL_SCALAR)
        return false;
#if defined(PRPL_ENABLE_BLIS) && defined(__linux__) && defined(__x86_64__) && !defined(__wasm__)
    if (mode == PV_MATMUL_AUTO && pv_product_blis(p))
        return true;
#endif
    if (p->a.kind == PV_INT) {
        if (p->a.packing == PRPL_PACK_I8)
            return pv_product_i8(p);
        if (p->a.packing == PRPL_PACK_I32)
            return pv_product_i32(p);
        return false;
    }
    return pv_product_fp_blocked(p);
}

static prpl_val_t pv_product_run(bool dot, const prpl_val_t *args, int line, pv_product_mode mode) {
    pv_num_pair p = {0};
    const char *err = pv_num_read(&p.a, args[0]);
    if (!err)
        err = pv_num_read(&p.b, args[1]);
    if (!err)
        err = pv_product_plan(&p, dot, line);
    if (err) {
        prpl_fault(PRPL_CODE_F009, err, line);
        return pv_null();
    }
    if (dot && pv_packed_vector_dot(&p))
        return pv_num_record(&p.out, true);
    if (!dot && pv_product_matrix(&p, mode))
        return pv_num_record(&p.out, true);
    int64_t rows = dot ? 1 : p.out.shape[p.out.rank - 2];
    int64_t cols = dot ? 1 : p.out.shape[p.out.rank - 1];
    pv_lane lane = {.a = &p.a,
                    .rhs = &p.b,
                    .n = p.a.shape[p.a.rank - 1],
                    .step = 1,
                    .stride = cols,
                    .line = line};
    for (int64_t k = 0; k < p.out.count; k++) {
        int64_t row = k / cols;
        lane.base = row * lane.n;
        lane.column = (row / rows) * lane.n * cols + k % cols;
        pv_num_put(p.out.data.as.list, k, pv_product_dot(&lane));
    }
    return pv_num_record(&p.out, true);
}
static prpl_val_t pv_num_product(bool dot, const prpl_val_t *args, int line) {
    return pv_product_run(dot, args, line, PV_MATMUL_AUTO);
}
#endif
