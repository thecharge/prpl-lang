/* Run the beta pressure cases against libprpl_rt with independent counter checks. */
#define _POSIX_C_SOURCE 200809L
#include "prpl_rt.h"
#include "test_workspace.h"
#include <inttypes.h>
#include <limits.h>

enum { TOUCHES = 100000, SAMPLES = TOUCHES * 2 + 1 };

static uint16_t owner(prpl_backend_kind_t backend, prpl_spill_policy_t policy) {
    return prpl_owner_register(backend, policy, PRPL_ISOLATION_ARENA);
}

static void tree_batches(void) {
    uint16_t id = owner(PRPL_BACKEND_TREE, PRPL_SPILL_ALLOW);
    prpl_tree_region_t parent, child;
    prpl_tree_init(&parent, id);
    for (unsigned round = 0; round < 10000; ++round) {
        for (unsigned i = 0; i < 1024; ++i) {
            uint8_t *p = prpl_tree_alloc(&parent, 256);
            assert(p);
            memset(p, 0x5a, 256);
        }
        assert(parent.page_count == 4 && parent.total_bytes == 262144);
        assert(prpl_owner_get(id)->allocated_bytes == parent.total_bytes);
        prpl_tree_reset(&parent);
        assert(parent.page_count == 1 && parent.total_bytes == 0);
        assert(!prpl_owner_get(id)->allocated_bytes);
    }
    uint16_t other = owner(PRPL_BACKEND_TREE, PRPL_SPILL_FORBID);
    prpl_tree_init(&child, other);
    uint8_t *payload = prpl_tree_alloc(&child, 256);
    assert(payload);
    memset(payload, 0x5a, 256);
    prpl_tree_adopt(&parent, &child);
    assert(!child.head && !child.tail && !child.page_count && !child.total_bytes);
    assert(payload[0] == 0x5a && payload[255] == 0x5a);
    assert(prpl_owner_get(id)->allocated_bytes == 256);
    assert(!prpl_owner_get(other)->allocated_bytes);
    prpl_tree_reset(&parent);
    for (size_t i = 0; i < 256; ++i)
        assert(payload[i] == 0);
    prpl_tree_free(&parent);
    assert(!prpl_owner_get(id)->allocated_bytes);
}

static int order(const void *a, const void *b) {
    uint64_t x = *(const uint64_t *)a;
    uint64_t y = *(const uint64_t *)b;
    return (x > y) - (x < y);
}

static void check_window(const prpl_slab_t *s, const uint64_t *samples) {
    uint64_t copy[PRPL_SLAB_PAUSE_SAMPLES];
    size_t n = s->pause_sample_count;
    if (n > PRPL_SLAB_PAUSE_SAMPLES)
        n = PRPL_SLAB_PAUSE_SAMPLES;
    memcpy(copy, samples + s->pause_sample_count - n, n * sizeof(*copy));
    qsort(copy, n, sizeof(*copy), order);
    assert(prpl_slab_pause_percentile_ns(s, 990) == copy[(n - 1) * 99 / 100]);
    assert(prpl_slab_pause_percentile_ns(s, 999) == copy[(n - 1) * 999 / 1000]);
    assert(prpl_slab_pause_percentile_ns(s, 1000) == copy[n - 1]);
}

static void alternate(void) {
    prpl_slab_t s;
    assert(prpl_slab_init(&s, 272, "pressure.bin"));
    uint16_t id = owner(PRPL_BACKEND_SLAB, PRPL_SPILL_ALLOW);
    uint16_t fixed = owner(PRPL_BACKEND_SLAB, PRPL_SPILL_FORBID);
    int pin = prpl_slab_alloc(&s, fixed, 3, "held", 5, true);
    assert(pin == 0);
    prpl_slab_pause_region(&s, 3);
    uint8_t values[2][256], got[256];
    int h[2];
    for (unsigned i = 0; i < 2; ++i) {
        memset(values[i], (int)i + 42, 256);
        h[i] = prpl_slab_alloc(&s, id, i + 1, values[i], 256, false);
        assert(h[i] >= 0);
        prpl_slab_pause_region(&s, i + 1);
    }
    uint64_t *history = calloc(SAMPLES, sizeof(*history));
    assert(history && s.pause_sample_count == 1);
    history[0] = s.pause_samples_ns[0];
    for (unsigned i = 0; i < TOUCHES; ++i) {
        unsigned index = i & 1u;
        assert(prpl_slab_read(&s, h[index], got, sizeof(got)));
        assert(!memcmp(got, values[index], 256));
        assert(s.live_ram_bytes == 272 && s.reload_events == i + 1 && s.spill_events == i + 2);
        assert(prpl_owner_get(fixed)->allocated_bytes == 16);
        assert(prpl_owner_get(id)->allocated_bytes == 512);
        assert((s.ctrl[0] & 0xc0u) == PRPL_SLOT_PINNED && s.handle_to_slot[pin] == 0);
        assert(prpl_slab_read(&s, pin, got, 5) && !memcmp(got, "held", 5));
        assert(s.pause_sample_count == 2 * i + 3);
        for (size_t j = 2 * i + 1; j < s.pause_sample_count; ++j)
            history[j] = s.pause_samples_ns[j % PRPL_SLAB_PAUSE_SAMPLES];
        if (i % 64 == 0 || i + 1 == TOUCHES)
            check_window(&s, history);
        prpl_slab_pause_region(&s, index + 1);
    }
    qsort(history, SAMPLES, sizeof(*history), order);
    uint64_t p99 = history[(SAMPLES - 1) * 99 / 100];
    uint64_t p999 = history[(SAMPLES - 1) * 999 / 1000];
    printf("pressure events=%u samples=%u p99_ns=%" PRIu64 " p999_ns=%" PRIu64 " max_ns=%" PRIu64
           "\n",
           TOUCHES, SAMPLES, p99, p999, s.max_pause_ns);
    assert(p99 <= p999 && p999 < UINT64_C(10000000) && s.max_pause_ns == history[SAMPLES - 1]);
    free(history);
    prpl_slab_destroy(&s);
    assert(!s.live_ram_bytes && !prpl_owner_get(id)->allocated_bytes);
    assert(!prpl_owner_get(fixed)->allocated_bytes);
}

static void truncated_reload(void) {
    prpl_slab_t s;
    assert(prpl_slab_init(&s, 32, "truncated.bin"));
    uint16_t id = owner(PRPL_BACKEND_SLAB, PRPL_SPILL_ALLOW);
    int a = prpl_slab_alloc(&s, id, 1, "first", 6, false);
    int b = prpl_slab_alloc(&s, id, 1, "second", 7, false);
    assert(a == 0 && b == 1);
    prpl_slab_pause_region(&s, 1);
    int other = prpl_slab_alloc(&s, id, 2, "third", 6, false);
    assert(other == 2 && s.spill_events == 1);
    prpl_slab_free_region(&s, 2);
    assert(!ftruncate(s.spill_fd, 257));
    char buf[16] = "untouched";
    assert(!prpl_slab_read(&s, a, buf, 6));
    assert(!strcmp(buf, "untouched") && !s.live_ram_bytes && !s.reload_events);
    assert((s.ctrl[a] & 0xc0u) == PRPL_SLOT_SPILLED && (s.ctrl[b] & 0xc0u) == PRPL_SLOT_SPILLED);
    uint8_t second[256] = "second";
    assert(pwrite(s.spill_fd, second, sizeof(second), 256) == 256);
    assert(prpl_slab_read(&s, b, buf, 7) && !strcmp(buf, "second"));
    assert(prpl_slab_read(&s, a, buf, 6) && !strcmp(buf, "first"));
    assert(s.live_ram_bytes == 32 && s.reload_events == 1);
    prpl_slab_free_region(&s, 1);
    int fresh = prpl_slab_alloc(&s, id, 4, "replacement", 12, false);
    assert(fresh >= 0 && !prpl_slab_read(&s, a, buf, 6));
    assert(prpl_slab_read(&s, fresh, buf, 12) && !strcmp(buf, "replacement"));
    prpl_slab_destroy(&s);
}

static void refused_spills(void) {
    uint16_t id = owner(PRPL_BACKEND_SLAB, PRPL_SPILL_ALLOW);
    uint16_t fixed = owner(PRPL_BACKEND_SLAB, PRPL_SPILL_FORBID);
    for (unsigned mode = 0; mode < 4; ++mode) {
        prpl_slab_t s;
        assert(prpl_slab_init(&s, 32, mode == 0 ? NULL : "refused.bin"));
        int a = prpl_slab_alloc(&s, id, 1, "first", 6, false);
        int b = prpl_slab_alloc(&s, mode == 2 ? fixed : id, 1, "held", 5, mode == 1);
        assert(a == 0 && b == 1);
        prpl_slab_pause_region(&s, 1);
        assert(prpl_slab_alloc(&s, id, mode == 3 ? 1 : 2, NULL, 1, false) < 0);
        assert(!s.spill_events && !s.pause_sample_count && s.live_ram_bytes == 32);
        char out[6];
        assert(prpl_slab_read(&s, a, out, 6) && !strcmp(out, "first"));
        assert(prpl_slab_read(&s, b, out, 5) && !strcmp(out, "held"));
        prpl_slab_destroy(&s);
        assert(!prpl_slab_read(&s, b, out, 5));
        assert(!prpl_owner_get(id)->allocated_bytes && !prpl_owner_get(fixed)->allocated_bytes);
    }
}

static void cancel_scopes(void) {
    prpl_slab_t s;
    assert(prpl_slab_init(&s, 32, "cancel.bin"));
    uint16_t child = owner(PRPL_BACKEND_SLAB, PRPL_SPILL_ALLOW);
    uint16_t parent = owner(PRPL_BACKEND_SLAB, PRPL_SPILL_FORBID);
    int saved = prpl_slab_alloc(&s, parent, 1, "root", 5, true);
    assert(saved == 0);
    int previous = -1;
    for (uint32_t i = 0; i < 10000; ++i) {
        int h = prpl_slab_alloc(&s, child, 2, &i, sizeof(i), false);
        assert(h > previous && prpl_owner_get(child)->allocated_bytes == 16);
        char buf[5] = "root";
        assert(!prpl_slab_read(&s, previous, buf, 4) && !strcmp(buf, "root"));
        prpl_slab_pause_region(&s, 2);
        int next = prpl_slab_alloc(&s, parent, 3, "next", 5, false);
        assert(next >= 0 && s.spill_events == i + 1);
        prpl_slab_free_region(&s, 2);
        assert(!prpl_owner_get(child)->allocated_bytes && s.live_ram_bytes == 32);
        assert(prpl_owner_get(parent)->allocated_bytes == 32);
        assert(!prpl_slab_read(&s, h, buf, 4) && !s.reload_events);
        assert(prpl_slab_compact_step(&s, 1) == 1);
        assert(prpl_slab_read(&s, next, buf, 5) && !strcmp(buf, "next"));
        assert(prpl_slab_read(&s, saved, buf, 5) && !strcmp(buf, "root"));
        prpl_slab_free_region(&s, 3);
        assert(prpl_owner_get(parent)->allocated_bytes == 16 && s.live_ram_bytes == 16);
        previous = h;
    }
    for (size_t i = 1; i < PRPL_SLAB_MAX_SLOTS; ++i)
        s.generation[i] = INT_MAX / PRPL_SLAB_MAX_SLOTS + 1u;
    assert(prpl_slab_alloc(&s, child, 2, NULL, 1, false) < 0);
    assert(s.live_ram_bytes == 16 && !prpl_owner_get(child)->allocated_bytes);
    prpl_slab_destroy(&s);
    assert(!prpl_owner_get(parent)->allocated_bytes);
}

int main(void) {
    prpl_test_workspace workspace = prpl_test_enter();
    prpl_owner_table_reset();
    truncated_reload();
    refused_spills();
    cancel_scopes();
    tree_batches();
    alternate();
    prpl_test_leave(workspace);
    return 0;
}
