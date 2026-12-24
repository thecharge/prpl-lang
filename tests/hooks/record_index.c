// Count comparisons on the generated lookup path. Never infer complexity from wall time.
#define main prpl_program_main
#include "main.c"
#undef main
#include <assert.h>

enum { WIDTH = 4096 };
// Wrapped libc calls can look pure to the compiler before linking.
static volatile size_t probes;
static size_t maximum;
int __real_strcmp(const char *, const char *);
int __real_memcmp(const void *, const void *, size_t);

int __wrap_strcmp(const char *a, const char *b) {
    ++probes;
    return __real_strcmp(a, b);
}

int __wrap_memcmp(const void *a, const void *b, size_t n) {
    ++probes;
    return __real_memcmp(a, b, n);
}

static void bounded(void) {
    if (!probes || probes > 14)
        fprintf(stderr, "unexpected comparison count %zu\n", probes);
    assert(probes > 0 && probes <= 14);
    if (probes > maximum)
        maximum = probes;
}

static void verify(prpl_val_t row) {
    char key[32];
    for (int i = 0; i < WIDTH; ++i) {
        snprintf(key, sizeof(key), "field%04d", i);
        probes = 0;
        prpl_val_t item = pv_index(row, pv_text(key), 0);
        bounded();
        assert(item.tag == PV_INT && item.as.i == i);
        size_t end = strlen(key);
        key[end] = 'x';
        key[end + 1] = 0;
        probes = 0;
        assert(!pv_record_lookup(row.as.rec, key));
        bounded();
    }
}

int main(void) {
    pv_init_global_budget();
    prpl_val_t row = pv_rec_new();
    static const char *names[WIDTH];
    static int order[WIDTH];
    for (int i = 0; i < WIDTH; ++i) {
        int position = i * 2713 % WIDTH;
        char key[32];
        snprintf(key, sizeof(key), "field%04d", position);
        pv_rec_set_mut(row.as.rec, key, pv_int(position));
        names[i] = row.as.rec->entries[i].key;
        order[position] = i;
    }
    for (int i = 0; i < WIDTH; ++i) {
        const char *key = names[i];
        probes = 0;
        assert(pv_projected_position(key, strlen(key), names, WIDTH, order) == i);
        bounded();
        probes = 0;
        assert(pv_projected_position(key, strlen(key) - 1, names, WIDTH, order) == -1);
        bounded();
    }
    verify(row);
    prpl_val_t copy = pv_bind(row);
    verify(copy);
    pv_rec_set_mut(copy.as.rec, "field0000", pv_int(-1));
    assert(pv_rec_get_field(copy, "field0000").as.i == -1);
    assert(copy.as.rec->len == WIDTH && pv_rec_get_field(row, "field0000").as.i == 0);
    pv_rec_set_mut(copy.as.rec, "field0000", pv_int(0));
    verify(copy);
    prpl_layout size = {0};
    pv_layout_value(&size, row);
    prpl_layout block = {.base = prpl_rt_alloc(size.size)};
    prpl_val_t frozen = pv_layout_value(&block, row);
    assert(!size.external && size.size == block.size);
    verify(frozen);
    for (int i = 0; i < WIDTH; ++i)
        assert(!strcmp(names[i], frozen.as.rec->entries[i].key));
    printf("width=%d maximum=%zu\n", WIDTH, maximum);
    return 0;
}
