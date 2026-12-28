/* This file follows the existing runtime_failures.c adapter and the emitted runtime. */
#define REQUIRE(expr)                                                                              \
    do {                                                                                           \
        if (!(expr)) {                                                                             \
            fprintf(stderr, "CONTROL:%s\n", #expr);                                                \
            return 91;                                                                             \
        }                                                                                          \
    } while (0)

static int scope_control(void) {
    static prpl_scope outer, inner;
    static prpl_unwind_frame_t guard;
    prpl_scope_begin(&outer);
    REQUIRE(prpl_active_scope_ptr == &outer);
    prpl_enter_frame(&guard);
    REQUIRE(guard.scope == &outer);
    if (setjmp(guard.jb) == 0) {
        prpl_scope_begin(&inner);
        prpl_jump_to_handler(&guard, 1);
    }
    REQUIRE(prpl_current_scope == &outer);
    REQUIRE(prpl_active_scope_ptr == &outer);
    g_prpl_unwind = guard.prev;
    (void)prpl_scope_end(&outer, pv_null(), false);
    REQUIRE(!prpl_active_scope_ptr && !prpl_current_scope);
    return 0;
}

static int ownership_control(void) {
    prpl_val_t list = pv_list_new();
    pv_list_push_mut(list.as.list, pv_text("owned"));
    prpl_vlist_t *copy = prpl_promote_list(list.as.list);
    REQUIRE(copy && copy != list.as.list && copy->shared);
    REQUIRE(copy->len == 1 && !strcmp(pv_at(copy, 0).as.s, "owned"));
    int16_t values[] = {-128, 0, 127};
    prpl_vlist_t packed = {.packing = PRPL_PACK_I16, .packed = values, .len = 3};
    pv_finish_comprehension((prpl_val_t){.tag = PV_LIST, .as.list = &packed});
    REQUIRE(packed.signed_bytes && packed.shared && packed.len == 3);
    for (int i = 0; i < 3; ++i)
        REQUIRE(pv_at(&packed, i).as.i == values[i]);
    return 0;
}

static int fill_control(void) {
    prpl_uvec_i64_t ints = prpl_uvec_i64_fill(4, -11);
    REQUIRE(ints.len == 4 && ints.data && ints.data[0] == -11 && ints.data[3] == -11);
    ints = prpl_uvec_i64_fill(-1, 0);
    REQUIRE(ints.len == 0 && !ints.data);
    return 0;
}

static int text_control(void) {
    REQUIRE(pv_text_bytes(pv_text_n("next", 0)) == 0);
    prpl_val_t lines = pv_text_attribute(pv_text("one\r\n\nlast"), "lines");
    REQUIRE(lines.tag == PV_LIST && lines.as.list->len == 3);
    REQUIRE(!strcmp(pv_at(lines.as.list, 0).as.s, "one"));
    REQUIRE(!strcmp(pv_at(lines.as.list, 1).as.s, ""));
    REQUIRE(!strcmp(pv_at(lines.as.list, 2).as.s, "last"));
    return 0;
}

static int read_control(void) {
    prpl_val_t first = pv_invoke_read_line(&(pv_builtin_args){0});
    REQUIRE(first.tag == PV_TEXT && !strcmp(first.as.s, "input"));
    prpl_val_t last = pv_invoke_read_line(&(pv_builtin_args){0});
    REQUIRE(last.tag == PV_TEXT && !strcmp(last.as.s, "last"));
    return 0;
}

static int regex_control(void) {
    static prpl_rx_prog_t prog;
    static prpl_rx_span_vm_t vm;
    const uint8_t input[] = "xxabc";
    size_t start = 0, end = 0;
    REQUIRE(prpl_rx_compile(&prog, ".abc", false, false));
    REQUIRE(prpl_rx_find_span(&prog, &vm, input, 5, 0, false, false, &start, &end));
    REQUIRE(start == 1 && end == 5);
    REQUIRE(!prpl_rx_find_span(&prog, &vm, input, 5, 2, false, false, &start, &end));
    REQUIRE(prpl_rx_compile(&prog, "abc.", false, false));
    REQUIRE(prpl_rx_match_line(&prog, &vm.active, (const uint8_t *)"xxabc!", 6));
    return 0;
}

static int sort_control(void) {
    prpl_uvec_i64_t a = {(int64_t[]){3, 1, 1}, 3, NULL, 0};
    prpl_uvec_i64_t p = prpl_usort_argsort_i64(a);
    REQUIRE(p.len == 3 && p.data[0] == 1 && p.data[1] == 2 && p.data[2] == 0);
    prpl_uvec_i64_t sorted = prpl_usort_radix_i64(a);
    REQUIRE(prpl_usort_is_sorted_i64(sorted) && !prpl_usort_is_sorted_i64(a));
    prpl_uvec_i64_t top = prpl_usort_topk_i64(a, 2, 1);
    REQUIRE(top.len == 2 && top.data[0] == 3 && top.data[1] == 1);
    prpl_val_t order = pv_std_sort_f64_argsort((prpl_uvec_f64_t){(double[]){3, 1, 1}, 3});
    REQUIRE(pv_at(order.as.list, 0).as.i == 1 && pv_at(order.as.list, 1).as.i == 2);
    return 0;
}

static int search_control(void) {
    prpl_uvec_i64_t a = {(int64_t[]){0, 2, 2, 2, 9}, 5, NULL, 0};
    REQUIRE(prpl_usearch_lower_bound_i64(a, 2) == 1);
    REQUIRE(prpl_usearch_upper_bound_i64(a, 2) == 4);
    REQUIRE(prpl_usearch_binary_i64(a, 2) == 1);
    REQUIRE(prpl_usearch_binary_i64(a, 3) == -1);
    prpl_uvec_f64_t b = {(double[]){-1.0, 1.5, 1.5, 4.0}, 4};
    REQUIRE(prpl_usearch_lower_bound_f64(b, 1.5) == 1);
    REQUIRE(prpl_usearch_upper_bound_f64(b, 1.5) == 3);
    return 0;
}

static int lane_control(void) {
    uint8_t bytes[33] = {0};
    bytes[15] = bytes[31] = 1;
    REQUIRE(prpl_memchr_simd(bytes, sizeof(bytes), 1) == bytes + 15);
    REQUIRE(!prpl_memchr_simd(bytes, sizeof(bytes), 2));
    return 0;
}

int main(int argc, char **argv) {
    if (argc != 3)
        return 64;
    selected_mutation = (unsigned)strtoul(argv[1], NULL, 10);
    const char *name = argv[2];
    if (!strcmp(name, "scope"))
        return scope_control();
    if (!strcmp(name, "ownership"))
        return ownership_control();
    if (!strcmp(name, "fill"))
        return fill_control();
    if (!strcmp(name, "text"))
        return text_control();
    if (!strcmp(name, "stdin"))
        return read_control();
    if (!strcmp(name, "regex"))
        return regex_control();
    if (!strcmp(name, "sort"))
        return sort_control();
    if (!strcmp(name, "search"))
        return search_control();
    if (!strcmp(name, "lanes"))
        return lane_control();
    if (!strcmp(name, "shards")) {
        REQUIRE(prpl_uline_bad_shard(true, 2, 2));
        REQUIRE(!prpl_uline_bad_shard(true, 1, 2));
        return 0;
    }
    if (strlen(name) == 1 && strchr("rmfaesi", name[0]))
        return resource_case(2, argv + 1);
    return 64;
}
