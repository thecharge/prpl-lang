#include "series.h"
#include <assert.h>
#include <stddef.h>
#include <stdlib.h>
#include <string.h>

_Static_assert(offsetof(prpl_layout_v1, version) == 0, "version");
_Static_assert(offsetof(prpl_layout_v1, kind) == 4, "kind");
_Static_assert(offsetof(prpl_layout_v1, flags) == 8, "flags");
_Static_assert(offsetof(prpl_layout_v1, reserved) == 12, "reserved");
_Static_assert(offsetof(prpl_layout_v1, bytes) == 16, "bytes");
_Static_assert(offsetof(prpl_layout_v1, offset) == 24, "offset");
_Static_assert(offsetof(prpl_layout_v1, count) == 32, "count");
_Static_assert(offsetof(prpl_layout_v1, stride) == 40, "stride");
_Static_assert(offsetof(prpl_layout_v1, base) == 48, "base");
_Static_assert(sizeof(prpl_layout_v1) == 56, "64-bit host layout");
_Static_assert(offsetof(prpl_buffer_v1, owner) == 56, "owner");
_Static_assert(sizeof(prpl_buffer_v1) == 64, "64-bit host handle");

static int drops;
static void done(void *ctx) {
    drops++;
    free(ctx);
}

static prpl_buffer_v1 producer(void) {
    int64_t *a = malloc(4 * sizeof(*a));
    assert(a);
    a[0] = 100;
    a[1] = 200;
    a[2] = INT64_MAX;
    a[3] = 400;
    prpl_layout_v1 layout = {1, PRPL_V1_I64, 0, 0, 32, 16, 2, -16, a};
    prpl_buffer_v1 handle = {0}, clone = {0};
    assert(prpl_buffer_import_v1(&layout, a, done, PRPL_V1_NO_COPY, &handle) == PRPL_V1_OK);
    assert(prpl_buffer_clone_v1(&handle, &clone) == PRPL_V1_OK);
    assert(prpl_buffer_release_v1(&handle) == PRPL_V1_OK);
    return clone;
}

static void lifetime(void) {
    prpl_buffer_v1 handle = producer(), moved = {0}, other = {0};
    assert(!drops);
    assert(prpl_buffer_move_v1(&handle, &moved) == PRPL_V1_OK);
    assert(prpl_buffer_move_v1(&handle, &other) == PRPL_V1_STATE);
    assert(prpl_buffer_release_v1(&handle) == PRPL_V1_STATE);
    assert(prpl_v1_next_values(&moved, &other) == PRPL_V1_FAULT);
    assert(!other.owner);
    ((int64_t *)moved.layout.base)[2] = 5000000000LL;
    assert(prpl_v1_next_values(&moved, &other) == PRPL_V1_COPIED);
    assert(prpl_buffer_clone_v1(&moved, &other) == PRPL_V1_STATE);
    assert(prpl_buffer_release_v1(&moved) == PRPL_V1_OK);
    assert(prpl_buffer_release_v1(&moved) == PRPL_V1_STATE);
    assert(drops == 1);
    assert(other.layout.count == 2 && other.layout.stride == 8);
    assert(((int64_t *)other.layout.base)[0] == 5000000001LL);
    assert(((int64_t *)other.layout.base)[1] == 101);
    assert(prpl_buffer_release_v1(&other) == PRPL_V1_OK);
}

static void bounds(void) {
    int64_t a[] = {7, 11, 13};
    prpl_layout_v1 l = {1, PRPL_V1_I64, 0, 0, sizeof(a), 0, 2, 8, a};
    prpl_buffer_v1 out = {0};
    l.version = 2;
    assert(prpl_buffer_import_v1(&l, NULL, done, 0, &out) == PRPL_V1_INVALID);
    l.version = 1;
    l.count = UINT64_MAX;
    assert(prpl_buffer_import_v1(&l, NULL, done, 0, &out) == PRPL_V1_BOUNDS);
    l.count = 2;
    const int64_t steps[] = {INT64_MIN, INT64_MAX, -8, 0, 17};
    for (size_t i = 0; i < sizeof(steps) / sizeof(*steps); ++i) {
        l.stride = steps[i];
        assert(prpl_buffer_import_v1(&l, NULL, done, 1, &out) == PRPL_V1_BOUNDS);
    }
    l.stride = 8;
    l.offset = 1;
    assert(prpl_buffer_import_v1(&l, NULL, done, 0, &out) == PRPL_V1_ALIGNMENT);
    assert(!out.owner);
    assert(prpl_buffer_import_v1(&l, NULL, done, 1, &out) == PRPL_V1_COPIED);
    assert(out.layout.base != a && out.layout.offset == 0);
    assert(memcmp(out.layout.base, (unsigned char *)a + 1, 16) == 0);
    assert(prpl_buffer_release_v1(&out) == PRPL_V1_OK);
    l.offset = 0;
    l.count = 0;
    l.base = NULL;
    l.bytes = 0;
    assert(prpl_buffer_import_v1(&l, NULL, NULL, 0, &out) == PRPL_V1_OK);
    assert(prpl_buffer_release_v1(&out) == PRPL_V1_OK);
}

static void utf8(void) {
    uint8_t bytes[] = {'A', 0, 0xc3, 0xa9};
    prpl_layout_v1 l = {1, PRPL_V1_UTF8, PRPL_V1_READ_ONLY, 0, 4, 0, 3, 1, bytes};
    prpl_buffer_v1 out = {0};
    assert(prpl_buffer_import_v1(&l, NULL, NULL, 2, &out) == PRPL_V1_ENCODING);
    l.count = 4;
    assert(prpl_buffer_import_v1(&l, NULL, NULL, 2, &out) == PRPL_V1_COPIED);
    assert(out.layout.count == 4 && memcmp(out.layout.base, bytes, 4) == 0);
    assert(prpl_buffer_release_v1(&out) == PRPL_V1_OK);
}

int main(void) {
    lifetime();
    bounds();
    utf8();
    assert(drops == 1);
    return 0;
}
