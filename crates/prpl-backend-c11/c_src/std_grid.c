#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(PRPL_WASM_FREESTANDING)
static bool pv_grid_shape(pv_dense *a, prpl_val_t input) {
    a->rows = pv_signal_size(input);
    if (a->rows < 1 || a->rows > 65536)
        return false;
    a->cols = pv_signal_size(pv_at(input.as.list, 0));
    return a->cols > 0 && a->cols <= 65536 && a->rows * a->cols <= PV_SIGNAL_LIMIT;
}

static void pv_grid_read(pv_dense *a, prpl_val_t input) {
    a->values = prpl_rt_alloc_raw((size_t)(a->rows * a->cols) * sizeof(double));
    for (int64_t i = 0; i < a->rows; ++i)
        if (!pv_signal_copy(pv_at(input.as.list, i), a->values + i * a->cols, a->cols))
            prpl_fault(PRPL_CODE_F009, PRPL_MSG_GRID_INPUT, a->line);
}
#endif
