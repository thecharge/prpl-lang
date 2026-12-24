/* Reuse the exact generated packing and accumulation loops. */
#define PRPL_PANEL_PROFILE
#include "../../tests/hooks/matmul_time.c"
#include <sys/resource.h>

static pv_matrix_panel panels[32];

enum phase { PACK, MULTIPLY, BLOCKED, FULL, LIBRARY, PHASES };
static const char *names[] = {"pack", "multiply", "blocked", "full", "blis"};

static size_t split(const pv_num_pair *p, bool multiply) {
    size_t index = 0;
    if (multiply)
        memset(p->out.data.as.list->numbers, 0, (size_t)p->out.count * sizeof(double));
    for (int64_t j = 0; j < p->b.shape[1]; j += 16)
        for (int64_t k = 0; k < p->a.shape[1]; k += 32) {
            require_result(index < sizeof(panels) / sizeof(*panels));
            if (multiply)
                pv_product_rows(p, j, k, &panels[index]);
            else
                pv_product_pack(p, j, k, &panels[index]);
            ++index;
        }
    return index;
}

static double *execute(enum phase phase, prpl_val_t *args, pv_num_pair *p) {
    switch (phase) {
    case PACK:
        split(p, false);
        return NULL;
    case MULTIPLY:
        split(p, true);
        break;
    case BLOCKED:
        require_result(pv_product_blocked(p));
        break;
    case FULL:
        return data_of(pv_product_run(false, args, 1, PV_MATMUL_PANEL)).as.list->numbers;
    case LIBRARY:
        require_result(pv_product_blis(p));
        break;
    default:
        abort();
    }
    return p->out.data.as.list->numbers;
}

static double sample(enum phase phase, prpl_val_t *args, pv_num_pair *p, int reps) {
    prpl_arena_mark_t mark = prpl_arena_save();
    const double start = elapsed_ns();
    for (int r = 0; r < reps; ++r) {
        double *answer = execute(phase, args, p);
        __asm__ volatile("" : : : "memory");
        consume = answer ? answer[0] : panels[0].values[0][0];
        if (phase == FULL)
            prpl_arena_rewind(mark);
    }
    double ns = elapsed_ns() - start;
    require_result(g_prpl_live_bytes == mark.live && ns > 0);
    return ns / (double)reps;
}

static prpl_val_t integral(int n, int m) {
    prpl_val_t input = input_matrix(n, m, 1);
    double *values = data_of(input).as.list->numbers;
    for (int i = 1; i <= n * m; ++i)
        values[i] = round(values[i] * 13);
    return input;
}

static void profile(int n, int k, int m, int reps) {
    prpl_arena_mark_t mark = prpl_arena_save();
    prpl_val_t args[] = {integral(n, k), integral(k, m)};
    pv_num_pair p = {0};
    require_result(!pv_num_read(&p.a, args[0]) && !pv_num_read(&p.b, args[1]));
    require_result(!pv_product_plan(&p, false, 1));
    size_t bytes = split(&p, false) * sizeof(pv_matrix_panel);
    double *ref = data_of(pv_product_run(false, args, 1, PV_MATMUL_SCALAR)).as.list->numbers;
    for (int i = 1; i < PHASES; ++i) {
        double *value = execute((enum phase)i, args, &p);
        require_result(!memcmp(ref, value, (size_t)p.out.count * sizeof(double)));
    }
    enum phase order[] = {PACK, MULTIPLY, BLOCKED, FULL, LIBRARY};
    for (int r = 0; r < 10; ++r) {
        for (unsigned i = PHASES; i > 1; --i) {
            unsigned j = next_word() % i;
            enum phase old = order[i - 1];
            order[i - 1] = order[j];
            order[j] = old;
        }
        for (int i = 0; i < PHASES; ++i) {
            enum phase part = order[i];
            double ns = sample(part, args, &p, reps);
            printf("%d %d %d %d %d %s %d %zu %.3f %a\n", n, k, m, r, i, names[part], reps, bytes,
                   ns, ref[0]);
        }
    }
    prpl_arena_rewind(mark);
}

int main(void) {
    tails();
    profile(1, 128, 128, 300);
    profile(4, 4, 4, 5000);
    profile(16, 16, 16, 500);
    profile(31, 83, 47, 20);
    profile(64, 64, 64, 10);
    profile(128, 128, 128, 3);
    profile(128, 128, 1, 200);
    struct rusage usage;
    require_result(!getrusage(RUSAGE_SELF, &usage));
    printf("peak %ld\n", usage.ru_maxrss);
    prpl_rt_thread_cleanup();
    return 0;
}
