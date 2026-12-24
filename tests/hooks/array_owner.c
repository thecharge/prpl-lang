/* Check the allocation identity separately from the reported transfer field. */
#define main fixture_entry
#include "main.c"
#undef main
#include <assert.h>

static void check_conversion(void) {
    prpl_val_t items = pv_list_new();
    pv_list_push_mut(items.as.list, pv_int(2));
    pv_list_push_mut(items.as.list, pv_int(5));
    prpl_val_t a = pv_std_array("array", 1, &items, 1);
    prpl_vlist_t *data = pv_rec_get_field(a, "data").as.list;
    assert(data != items.as.list && data->integers && data->integers->values[0] == 2);
    pv_list_materialize_items(items.as.list);
    items.as.list->items[0] = pv_int(11);
    assert(data->integers->values[0] == 2);
    prpl_val_t shared = pv_bind(pv_std_array("asarray", 1, &a, 2));
    assert(data == pv_rec_get_field(shared, "data").as.list);
    prpl_val_t flip[] = {shared, pv_int(0)};
    prpl_val_t reverse = pv_std_array("reverse", 2, flip, 3);
    assert(data == pv_rec_get_field(reverse, "data").as.list);
    prpl_val_t linear = pv_std_array("ravel", 1, &shared, 3);
    assert(data == pv_rec_get_field(linear, "data").as.list);
    prpl_val_t reordered = pv_std_array("ravel", 1, &reverse, 3);
    prpl_vlist_t *detached = pv_rec_get_field(reordered, "data").as.list;
    assert(data != detached && detached->integers->values[0] == 5);
    prpl_val_t assign[] = {reverse, items};
    prpl_val_t updated = pv_std_array("assign", 2, assign, 4);
    prpl_vlist_t *next = pv_rec_get_field(updated, "data").as.list;
    assert(next != data && next->integers && next->integers->values[1] == 11);
    assert(data->integers->values[1] == 5);
}

static void check_addresses(pv_num_t a) {
    bool seen[7] = {false};
    bool unique = true, valid = true;
    int64_t expected[9];
    int count = 0;
    for (int i = 0; i < a.shape[0]; i++) {
        for (int j = 0; j < a.shape[1]; j++) {
            int64_t at = (a.offset + i * a.step[0] + j * a.step[1]) / 8;
            expected[count++] = at;
            if (at < 0 || at >= 7)
                valid = false;
            else if (seen[at])
                unique = false;
            else
                seen[at] = true;
        }
    }
    assert(pv_num_bounds(&a) == valid);
    if (!valid)
        return;
    assert(a.count == count);
    assert(!pv_num_unique(&a) || unique);
    for (int i = 0; i < count; ++i)
        assert(pv_num_slot(&a, i) == expected[i]);
}

static void check_packing(void) {
    prpl_val_t items = pv_list_new();
    pv_list_push_mut(items.as.list, pv_int(1));
    pv_list_push_mut(items.as.list, pv_int(2));
    prpl_val_t args[] = {pv_std_array("array", 1, &items, 1), pv_text("i32")};
    prpl_val_t a = pv_std_array("astype", 2, args, 2);
    prpl_vlist_t *owner = pv_rec_get_field(a, "data").as.list;
    assert(owner && owner->len == 2 && owner->packing == PRPL_PACK_I32);
    const int32_t *p = owner->packed;
    assert((uintptr_t)p % _Alignof(int32_t) == 0 && p[0] == 1 && p[1] == 2);
    prpl_val_t same = pv_std_array("asarray", 1, &a, 3);
    prpl_vlist_t *shared = pv_rec_get_field(same, "data").as.list;
    assert(shared == owner && shared->packed == p);
    prpl_vlist_t *copy = prpl_promote_list(owner);
    assert(copy->packed != p && copy->packing == PRPL_PACK_I32);
    assert(pv_at(copy, 1).as.i == 2);
    prpl_val_t dest = pv_rec_get_field(a, "data");
    prpl_uvec_i64_t widened = prpl_uvec_i64_from_pv(dest);
    assert(widened.len == 2 && widened.data[1] == 2);
    prpl_uvec_i64_t writable = prpl_mut_i64(&dest);
    writable.data[0] = 42;
    assert(p[0] == 1 && pv_at(dest.as.list, 0).as.i == 42);
    assert(signbit(pv_num_point(-0.0, 0.0, 0, 2)));
    assert(!signbit(pv_num_point(-0.0, 0.0, 2, 2)));
}

static void check_reductions(void) {
    prpl_val_t items = pv_list_new();
    pv_list_push_mut(items.as.list, pv_float(0.0));
    pv_list_push_mut(items.as.list, pv_float(-0.0));
    pv_num_t source = {0};
    assert(!pv_num_array(&source, items, 1));
    pv_lane lane = {.a = &source, .n = 2, .step = 1, .op = PV_RED_MIN};
    assert(signbit(pv_lane_result(&lane).as.f));
    lane.op = PV_RED_MAX;
    assert(!signbit(pv_lane_result(&lane).as.f));
    lane.op = PV_RED_ARGMIN;
    assert(pv_lane_result(&lane).as.i == 0);
    lane.op = PV_RED_ARGMAX;
    assert(pv_lane_result(&lane).as.i == 0);
    lane.op = PV_RED_SUM;
    assert(!signbit(pv_lane_result(&lane).as.f));
    double values[4098] = {0.0};
    values[0] = 1e16;
    values[4096] = -1e16;
    values[4097] = 1.0;
    assert(pv_tree_sum_f64(values, 4098) == 0.0);
    source.data = pv_num_alloc(PV_FLOAT, 4098, 2);
    source.shape[0] = source.count = lane.n = 4098;
    memcpy(source.data.as.list->numbers, values, sizeof(values));
    assert(pv_lane_result(&lane).as.f == 0.0);
}

int main(void) {
    check_conversion();
    check_packing();
    check_reductions();
    pv_num_t a = {.rank = 2, .data = pv_int_range(0, 7)};
    for (a.shape[0] = 0; a.shape[0] <= 3; a.shape[0]++)
        for (a.shape[1] = 0; a.shape[1] <= 3; a.shape[1]++)
            for (a.offset = 0; a.offset <= 56; a.offset += 8)
                for (a.step[0] = -32; a.step[0] <= 32; a.step[0] += 8)
                    for (a.step[1] = -32; a.step[1] <= 32; a.step[1] += 8)
                        check_addresses(a);
    return 0;
}
