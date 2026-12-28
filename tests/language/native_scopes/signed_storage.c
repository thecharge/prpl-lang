// Confirm physical payload width in the same Board implementation as generated programs.
#define main prpl_program_main
#include "scopes.c"
#undef main
#include <assert.h>

static void check_decimal(int64_t value) {
    char expected[32];
    snprintf(expected, sizeof(expected), "%" PRId64, value);
    assert(strcmp(expected, pv_to_str(pv_int(value))) == 0);
    prpl_sbuf_t buffer = {0};
    pv_fmt_into(&buffer, pv_int(value), false);
    assert(strcmp(expected, buffer.data) == 0);
}

static bool list_has_backing(const prpl_vlist_t *list) {
    return list->items != NULL || list->packed != NULL;
}

static void check_fresh(prpl_val_t vector, prpl_val_t copy, int64_t expected) {
    prpl_val_t fresh = pv_list_new();
    pv_list_spread_mut(fresh.as.list, vector);
    void *backing =
        fresh.as.list->items ? (void *)fresh.as.list->items : (void *)fresh.as.list->packed;
    pv_finish_comprehension(fresh);
    assert(fresh.as.list->signed_bytes == backing && !fresh.as.list->items);
    prpl_val_t total = pv_int(-9);
    assert(pv_try_packed_sum(&total, copy, fresh, 1536) && total.as.i == expected);
}

static void check_byte_pair(void) {
    int8_t a[65], b[65];
    int64_t expected = 0;
    for (int i = 0; i < 65; ++i) {
        a[i] = -128;
        b[i] = i % 2 ? -128 : 127;
        expected += a[i] * b[i];
    }
    prpl_vlist_t left = {.signed_bytes = a, .len = 65}, right = {.signed_bytes = b, .len = 65};
    prpl_val_t q = {.tag = PV_LIST, .as.list = &left};
    prpl_val_t row = {.tag = PV_LIST, .as.list = &right};
    prpl_val_t x = pv_int(0), y = pv_int(0);
    assert(pv_equal_byte_pair(&x, &y, q, q, row));
    assert(x.as.i == 65 * 16384 && y.as.i == expected);
    left.len--;
    assert(!pv_equal_byte_pair(&x, &y, q, q, row));
    assert(!pv_equal_byte_pair(&x, &y, row, q, row));
    assert(x.as.i == 65 * 16384 && y.as.i == expected);
}

static void check_products(void) {
    check_byte_pair();
    static int8_t a[65571], b[65571];
    int64_t expected = 0;
    for (int i = 1; i < 65571; ++i) {
        a[i] = -128;
        b[i] = i % 2 ? -128 : 127;
        expected += a[i] * b[i];
        if (i <= 65 || i >= 65535)
            assert(pv_signed_product(a + 1, b + 1, i) == expected);
    }
    double values[19];
    for (int i = 0; i < 19; ++i)
        values[i] = (i - 9) * 0.125;
    prpl_vlist_t src = {.numbers = values, .len = 19};
    prpl_val_t v = {.tag = PV_LIST, .as.list = &src};
    prpl_board_slot slot = {0};
    pv_board_replace(&slot, v);
    assert(slot.val.as.list->singles && !slot.val.as.list->numbers);
    prpl_val_t packed = prpl_promote(slot.val);
    values[3] = 0.1;
    pv_board_replace(&slot, v);
    assert(slot.val.as.list->numbers && !slot.val.as.list->singles);
    double sum = 0.25;
    for (int i = 0; i < 19; ++i) {
        sum += values[i] * ((i - 9) * 0.125);
        prpl_val_t result = pv_float(0.25);
        assert(pv_try_packed_sum(&result, packed, slot.val, i + 1));
        assert(result.as.f == sum);
    }
}

static void check_generations(void) {
    prpl_arena_mark_t mark = prpl_arena_save();
    prpl_val_t a = pv_false_range(100000);
    prpl_marks *first = a.as.list->marks;
    a = pv_set_index(a, pv_int(99999), pv_bool(true), 0);
    assert(pv_truthy(pv_at(a.as.list, 99999)));
    prpl_arena_rewind(mark);
    prpl_val_t b = pv_false_range(100000);
    assert(b.as.list->marks == first && !pv_truthy(pv_at(b.as.list, 99999)));
    assert(first->generation == 2 && first->values[99999] == 1);
    first->generation = UINT32_MAX;
    prpl_arena_rewind(mark);
    prpl_val_t c = pv_false_range(100000);
    assert(c.as.list->marks == first && first->generation == 1);
    assert(!pv_truthy(pv_at(c.as.list, 99999)));
    prpl_val_t second = pv_false_range(100000);
    prpl_marks *nested = second.as.list->marks;
    assert(nested != first);
    second = pv_set_index(second, pv_int(5), pv_bool(true), 0);
    assert(pv_truthy(pv_at(second.as.list, 5)) && !pv_truthy(pv_at(c.as.list, 5)));
    prpl_arena_rewind(mark);
    prpl_val_t left = pv_false_range(100000);
    prpl_val_t right = pv_false_range(100000);
    assert(left.as.list->marks == nested && right.as.list->marks == first);
    assert(nested->generation == 2 && nested->values[5] == 1);
    assert(!pv_truthy(pv_at(left.as.list, 5)));
    prpl_arena_rewind(mark);
}

static void check_paired_products(void) {
    static int8_t a[65536], b[65536];
    prpl_vlist_t lhs = {.signed_bytes = a, .len = 65536};
    prpl_vlist_t rhs = {.signed_bytes = b, .len = 65536};
    prpl_val_t q = {.tag = PV_LIST, .as.list = &lhs};
    prpl_val_t v = {.tag = PV_LIST, .as.list = &rhs};
    int64_t first = -13, second = 17;
    for (int i = 0; i < 65536; i++) {
        a[i] = -128;
        b[i] = i % 256 - 128;
        first += a[i] * a[i];
        second += a[i] * b[i];
        if (i > 65 && i != 1535 && i != 65535)
            continue;
        prpl_val_t x = pv_int(-13), y = pv_int(17);
        assert(pv_try_packed_pair(&x, &y, q, q, v, i + 1));
        assert(x.as.i == first && y.as.i == second);
    }
    prpl_val_t x = pv_int(1), y = pv_int(INT64_MAX);
    assert(!pv_try_packed_pair(&x, &y, q, q, v, 32));
    assert(!pv_try_packed_pair(&x, &x, q, q, v, 32));
    assert(x.as.i == 1 && y.as.i == INT64_MAX);
}

int main(void) {
    check_paired_products();
    check_generations();
    check_products();
    check_decimal(INT64_MIN);
    check_decimal(INT64_MAX);
    check_decimal(0);
    for (int64_t n = 1;; n *= 10) {
        check_decimal(n);
        check_decimal(-n);
        if (n > INT64_MAX / 10)
            break;
    }
    prpl_board_slot slot = {0};
    prpl_val_t vector = pv_list_new();
    for (int i = 0; i < 1536; ++i)
        pv_list_push_mut(vector.as.list, pv_int(i % 256 - 128));
    pv_board_replace(&slot, vector);
    prpl_vlist_t *stored = slot.val.as.list;
    assert(stored->signed_bytes && !stored->items && !stored->numbers);
    assert(slot.owner->capacity == ((sizeof(*stored) + 15u) & ~(size_t)15u) + 1536);
    prpl_val_t copy = prpl_promote(slot.val);
    assert(copy.as.list->signed_bytes != stored->signed_bytes);
    prpl_val_t total = pv_int(-9);
    assert(pv_try_packed_sum(&total, copy, slot.val, 1536));
    int64_t expected = -9;
    for (int i = 0; i < 1536; ++i)
        expected += (i % 256 - 128) * (i % 256 - 128);
    assert(total.as.i == expected);
    assert(!pv_try_packed_sum(&total, copy, slot.val, 1537));
    assert(!pv_try_packed_sum(&total, vector, copy, 1));
    assert(total.as.i == expected);
    check_fresh(vector, copy, expected);
    total = pv_int(INT64_MAX);
    assert(!pv_try_packed_sum(&total, copy, copy, 1) && total.as.i == INT64_MAX);
    total = pv_int(INT64_MIN);
    assert(!pv_try_packed_sum(&total, copy, copy, 1) && total.as.i == INT64_MIN);
    total = pv_int(0);
    assert(pv_try_packed_sum(&total, copy, copy, 1) && total.as.i == 16384);
    pv_list_push_mut(vector.as.list, pv_int(128));
    pv_finish_comprehension(vector);
    assert(list_has_backing(vector.as.list) && !vector.as.list->signed_bytes);
    vector.as.list->shared = true;
    vector.as.list->len--;
    pv_finish_comprehension(vector);
    assert(list_has_backing(vector.as.list) && pv_at(vector.as.list, 0).as.i == -128);
    vector.as.list->len++;
    pv_board_replace(&slot, vector);
    assert(!slot.val.as.list->signed_bytes && pv_at(slot.val.as.list, 1536).as.i == 128);
    for (int i = 0; i < 1536; ++i)
        assert(pv_at(copy.as.list, i).as.i == i % 256 - 128);
    puts("1536 signed integers stored in 1536 payload bytes. Promotion and overflow passed.");
    return 0;
}
