/* Link the generated runtime and the reference provider statically so the
 * pthread counter sees threads started inside the provider as well. */
#define main prpl_application_main
#include "runtime.c"
#undef main

static _Atomic unsigned created, active, peak, calls;
static unsigned limit;
static pthread_barrier_t entry;

static void check(int ok) {
    if (!ok)
        abort();
}

extern __typeof__(pthread_create) __real_pthread_create;
int __wrap_pthread_create(pthread_t *thread, const pthread_attr_t *attr, void *(*run)(void *),
                          void *arg) {
    ++created;
    return __real_pthread_create(thread, attr, run, arg);
}

extern __typeof__(bli_dgemm_ex) __real_bli_dgemm_ex;
void __wrap_bli_dgemm_ex(trans_t ta, trans_t tb, dim_t m, dim_t n, dim_t k, double *alpha,
                         double *a, inc_t ra, inc_t ca, double *b, inc_t rb, inc_t cb, double *beta,
                         double *c, inc_t rc, inc_t cc, cntx_t *ctx, rntm_t *team) {
    if (!team || bli_rntm_num_threads(team) != 1)
        _Exit(77);
    check(m > 0 && m <= 32 && n == 33 && k == 17);
    unsigned now = ++active;
    unsigned seen = peak;
    while (seen < now && !atomic_compare_exchange_weak(&peak, &seen, now)) {
    }
    if (atomic_fetch_add(&calls, 1) < limit) {
        int ok = pthread_barrier_wait(&entry);
        check(!ok || ok == PTHREAD_BARRIER_SERIAL_THREAD);
    }
    __real_bli_dgemm_ex(ta, tb, m, n, k, alpha, a, ra, ca, b, rb, cb, beta, c, rc, cc, ctx, team);
    --active;
}

static prpl_val_t matrix(int64_t rows, int64_t cols) {
    pv_num_t a = {.rank = 2, .shape = {rows, cols}, .kind = PV_FLOAT};
    check(!pv_num_dense(&a, 1));
    for (int64_t i = 0; i < a.count; ++i)
        a.data.as.list->numbers[i] = (double)(i % 7 - 3) * 349525;
    a.data.as.list->numbers[0] = -0.0;
    a.data.as.list->numbers[1] = 1048576.0;
    return pv_num_record(&a, true);
}

static void nested(void *data, size_t index) {
    pv_num_pair *p = data;
    check(pv_product_blis(&p[index]));
}

static void compare(prpl_val_t *args, unsigned width, unsigned jobs) {
    prpl_arena_mark_t mark = prpl_arena_save();
    pv_num_pair pairs[2] = {0};
    for (unsigned i = 0; i < jobs; ++i) {
        check(!pv_num_read(&pairs[i].a, args[0]) && !pv_num_read(&pairs[i].b, args[1]));
        check(!pv_product_plan(&pairs[i], false, 1));
    }
    prpl_val_t answer = pv_product_run(false, args, 1, PV_MATMUL_SCALAR);
    double *ref = pv_rec_get_field(answer, "data").as.list->numbers;
    peak = calls = created = 0;
    limit = width;
    check(!pthread_barrier_init(&entry, NULL, limit));
    prpl_cap_start(width);
    check(prpl_caps.size + 1 == width);
    prpl_cap_dispatch(jobs, nested, pairs);
    check(calls == 4 * jobs && !active && peak == width && created + 1 == width);
    for (unsigned i = 0; i < jobs; ++i)
        check(!memcmp(pairs[i].out.data.as.list->numbers, ref, 97 * 33 * sizeof(double)));
    prpl_cap_shutdown();
    check(!pthread_barrier_destroy(&entry));
    printf("width %u jobs %u calls %u peak %u additional threads %u\n", width, jobs, calls, peak,
           created);
    prpl_arena_rewind(mark);
}

static void recovery(prpl_val_t *args) {
    calls = peak = limit = 0;
    double *left = pv_rec_get_field(args[0], "data").as.list->numbers;
    const double invalid[] = {0.5, 1048577.0, NAN, -INFINITY};
    for (size_t i = 0; i < sizeof(invalid) / sizeof(*invalid); ++i) {
        left[1] = invalid[i];
        pv_num_t a = {0};
        check(!pv_num_read(&a, args[0]) && !pv_blis_exact(&a));
    }
    left[1] = 1048576.0;
    pv_num_pair p = {0};
    check(!pv_num_read(&p.a, args[0]) && !pv_num_read(&p.b, args[1]));
    check(!pv_product_plan(&p, false, 1));
    g_prpl_global_budget = 1;
    check(!pv_product_blis(&p));
    g_prpl_global_budget = -1;
    prpl_mem_budget_t scope = {0};
    g_prpl_mem = &scope;
    check(!pv_product_blis(&p));
    g_prpl_mem = NULL;
    _Atomic int64_t budget = 8192;
    prpl_credit = &budget;
    check(!pv_product_blis(&p));
    prpl_credit = NULL;
    p.a.step[1] = -8;
    check(!pv_product_blis(&p));
    p.a.step[1] = 8;
    check(!fesetround(FE_DOWNWARD) && !pv_product_blis(&p));
    check(!fesetround(FE_TONEAREST) && !calls);
    prpl_val_t value = pv_num_product(false, args, 1);
    check(calls == 4 && peak == 1);
    prpl_val_t ref = pv_product_run(false, args, 1, PV_MATMUL_SCALAR);
    check(!memcmp(pv_rec_get_field(value, "data").as.list->numbers,
                  pv_rec_get_field(ref, "data").as.list->numbers, 97 * 33 * sizeof(double)));
}

int main(void) {
    prpl_val_t args[] = {matrix(97, 17), matrix(17, 33)};
    for (unsigned width = 1; width <= 4; width *= 2)
        for (unsigned jobs = 1; jobs <= 2; ++jobs)
            compare(args, width, jobs);
    recovery(args);
    puts("portable fallback and recovery matched");
    return 0;
}
