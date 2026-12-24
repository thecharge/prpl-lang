#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(PRPL_WASM_FREESTANDING)
static prpl_val_t pv_frame_cast_integer(prpl_val_t v) {
    if (v.tag == PV_BOOL)
        return pv_int(v.as.b);
    if (v.tag == PV_FLOAT && v.as.f >= -0x1p63 && v.as.f < 0x1p63)
        return pv_int((int64_t)v.as.f);
    return pv_null();
}

static prpl_val_t pv_frame_cast(prpl_val_t v, prpl_val_t dtype) {
    if (v.tag == PV_FLOAT && !isfinite(v.as.f))
        return pv_null();
    if (pv_frame_fits(v, dtype))
        return v;
    if (v.tag == PV_TEXT) {
        prpl_val_t out = pv_null();
        return pv_frame_parse_cell(v.as.s, dtype, &out) ? out : pv_null();
    }
    switch (pv_frame_type(dtype)) {
    case PV_TEXT:
        return pv_text(pv_to_str(v));
    case PV_BOOL:
        return pv_bool(v.tag == PV_FLOAT ? v.as.f != 0 : v.as.i != 0);
    case PV_FLOAT:
        return pv_float(v.tag == PV_INT ? (double)v.as.i : (double)v.as.b);
    case PV_INT:
        return pv_frame_cast_integer(v);
    default:
        return pv_null();
    }
}

static prpl_val_t pv_frame_bad_cell(prpl_val_t name, int64_t row, int line) {
    prpl_sbuf_t msg = {0};
    sb_append(&msg, PRPL_MSG_FRAME_CAST " '");
    sb_append(&msg, name.as.s);
    sb_append(&msg, "' " PRPL_MSG_FRAME_ROW " ");
    sb_append(&msg, pv_to_str(pv_int(row + 1)));
    return pv_frame_fail(msg.data, line);
}

static prpl_val_t pv_frame_convert(const prpl_val_t *args, bool apply, int line) {
    pv_frame_t t = {0};
    const char *err = pv_frame_open(&t, "copy", args);
    if (err)
        return pv_frame_fail(err, line);
    int64_t slot = pv_frame_slot(&t, args[1]);
    if (slot < 0)
        return pv_frame_fail(PRPL_MSG_FRAME_LABEL, line);
    pv_column_t src = t.cols[slot];
    prpl_val_t dtype = args[apply ? 3 : 2];
    if (pv_frame_type(dtype) == PV_NULL ||
        (apply && (!pv_eq_raw(src.dtype, args[2]) || args[4].tag != PV_FN)))
        return pv_frame_fail(PRPL_MSG_FRAME_SCHEMA, line);
    prpl_val_t data = pv_frame_list(t.rows);
    for (int64_t i = 0; i < t.rows; ++i) {
        prpl_val_t converted = pv_frame_placeholder(dtype);
        if (pv_frame_present(src, i)) {
            prpl_val_t item = pv_at(src.data.as.list, i);
            converted = apply ? pv_call_val(args[4], 1, &item) : pv_frame_cast(item, dtype);
            if (!pv_frame_fits(converted, dtype))
                return pv_frame_bad_cell(src.name, i, line);
        }
        pv_list_push_mut(data.as.list, converted);
    }
    t.cols[slot].data = data;
    t.cols[slot].dtype = dtype;
    return pv_frame_result(&t, (pv_frame_rows_t){.count = t.rows}, "copy", args, line);
}
#endif
