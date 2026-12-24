#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(PRPL_WASM_FREESTANDING)
static double pv_frame_quartile(const double *x, int64_t n, int q) {
    int64_t pos = (n - 1) * q, lo = pos / 4;
    double a = x[lo], t = (double)(pos % 4) * 0.25;
    if (t == 0.0)
        return a;
    double b = x[lo + 1];
    return signbit(a) != signbit(b) ? a * (1.0 - t) + b * t : a + (b - a) * t;
}

static bool pv_frame_moments(double *x, int64_t n, double *stats) {
    stats[0] = (double)n;
    if (!n)
        return true;
    qsort(x, (size_t)n, sizeof(double), pv_cmp_f64_total);
    stats[1] = stats[3] = x[0];
    stats[7] = x[n - 1];
    for (int q = 1; q <= 3; ++q)
        stats[q + 3] = pv_frame_quartile(x, n, q);
    if (n == 1)
        return true;
    pv_sample sample = pv_sample_center(x, n);
    stats[1] = ldexp(sample.mean, sample.exponent);
    stats[2] = ldexp(sqrt(sample.squares / (sample.n - 1.0)), sample.exponent);
    return isfinite(stats[1]) && isfinite(stats[2]);
}

static const char *pv_frame_summary(pv_column_t *col, int64_t rows, double *x, int line) {
    prpl_tag_t kind = pv_frame_type(col->dtype);
    if (kind != PV_INT && kind != PV_FLOAT)
        return PRPL_MSG_FRAME_SCHEMA;
    int64_t n = 0;
    for (int64_t i = 0; i < rows; ++i) {
        if (!pv_frame_present(*col, i))
            continue;
        if (!pv_num_exact(pv_at(col->data.as.list, i), &x[n]) || !isfinite(x[n]))
            return PRPL_MSG_ARRAY_RANGE;
        ++n;
    }
    double stats[8] = {0};
    if (!pv_frame_moments(x, n, stats))
        return PRPL_MSG_ARRAY_RANGE;
    *col = pv_reshape_column(col->name, pv_text("f64"), 8, line);
    for (int i = 0; i < 8; ++i)
        pv_reshape_add(*col, pv_float(stats[i]), i == 0 || n > (i == 2));
    return NULL;
}

static prpl_val_t pv_frame_describe(pv_frame_t t, prpl_val_t keys, int line) {
    const char *err = pv_frame_project(&t, keys);
    if (err)
        return pv_frame_fail(err, line);
    if (!t.width || (uint64_t)t.rows > SIZE_MAX / sizeof(double))
        return pv_frame_fail(PRPL_MSG_FRAME_SCHEMA, line);
    double *x = t.rows ? prpl_rt_alloc_raw((size_t)t.rows * sizeof(double)) : NULL;
    for (int64_t i = 0; i < t.width; ++i) {
        err = pv_frame_summary(&t.cols[i], t.rows, x, line);
        if (err)
            return pv_frame_fail(err, line);
    }
    const char *names[] = {"count", "mean", "std", "min", "25%", "50%", "75%", "max"};
    t.index = pv_frame_list(8);
    t.rows = 8;
    for (int i = 0; i < 8; ++i)
        pv_list_push_mut(t.index.as.list, pv_text(names[i]));
    return pv_frame_assemble(t);
}

#ifdef PRPL_ZONE_DATA
typedef struct {
    int64_t bin, ms, row;
} pv_frame_stamp;
typedef struct {
    pv_column_t ts, values;
    prpl_val_t dtype;
    pv_zone_t zone;
    pv_group_op mode;
    bool month, hour;
    int64_t origin;
} pv_frame_calendar;

static const char *pv_frame_calendar_init(pv_frame_calendar *c, pv_frame_t t,
                                          const prpl_val_t *args) {
    int64_t ts = pv_frame_slot(&t, args[1]), values = pv_frame_slot(&t, args[2]);
    if (ts < 0 || values < 0)
        return PRPL_MSG_FRAME_LABEL;
    if (args[3].tag != PV_TEXT || args[4].tag != PV_TEXT || args[5].tag != PV_TEXT)
        return PRPL_MSG_FRAME_SCHEMA;
    c->ts = t.cols[ts];
    c->values = t.cols[values];
    c->month = !strcmp(args[3].as.s, "month");
    c->hour = !strcmp(args[3].as.s, "hour");
    if (!c->month && !c->hour && strcmp(args[3].as.s, "day"))
        return PRPL_MSG_FRAME_SCHEMA;
    c->zone = pv_zone_find(args[4].as.s);
    if (!c->zone)
        return PRPL_MSG_UNKNOWN_TIME_ZONE;
    const char *dtype = pv_group_dtype(args[5].as.s, c->values, &c->mode);
    if (!dtype || strcmp(c->ts.dtype.as.s, "i64"))
        return PRPL_MSG_FRAME_SCHEMA;
    c->dtype = pv_text(dtype);
    return NULL;
}

static int pv_frame_stamp_cmp(const void *a, const void *b) {
    const pv_frame_stamp *x = a, *y = b;
    if (x->bin != y->bin)
        return x->bin < y->bin ? -1 : 1;
    if (x->ms != y->ms)
        return x->ms < y->ms ? -1 : 1;
    return (x->row > y->row) - (x->row < y->row);
}
static const char *pv_frame_bins(pv_frame_calendar *calendar, pv_frame_stamp *stamps, int64_t n) {
    pv_frame_calendar c = *calendar;
    for (int64_t i = 0; i < n; ++i) {
        if (!pv_frame_present(c.ts, i))
            return PRPL_MSG_FRAME_SCHEMA;
        int64_t ms = pv_at(c.ts.data.as.list, i).as.i;
        if (ms < 0 || ms >= PV_ZONE_END)
            return PRPL_MSG_ZONE_TIME_RANGE;
        int64_t wall = ms + pv_zone_east(pv_zone_index(c.zone, ms));
        int64_t bin = pv_div_floor(wall, PV_MS_PER_DAY);
        if (c.month) {
            pv_civil_t date = pv_parts_from_unix_ms(wall);
            bin = date.year * 12 + date.month - 1;
        }
        stamps[i] = (pv_frame_stamp){bin, ms, i};
    }
    if (n && c.hour) {
        int64_t first = stamps[0].ms;
        for (int64_t i = 1; i < n; ++i)
            if (stamps[i].ms < first)
                first = stamps[i].ms;
        calendar->origin = pv_zone_east(pv_zone_index(c.zone, first));
        for (int64_t i = 0; i < n; ++i)
            stamps[i].bin = pv_div_floor(stamps[i].ms + calendar->origin, 3600000);
    }
    if (n)
        qsort(stamps, (size_t)n, sizeof(*stamps), pv_frame_stamp_cmp);
    return NULL;
}
static prpl_val_t pv_frame_hour_name(int64_t bin, pv_frame_calendar c, int line) {
    int64_t start = bin * 3600000 - c.origin;
    int64_t east = pv_zone_east(pv_zone_index(c.zone, start < 0 ? 0 : start));
    if (east % 60000 != 0)
        return pv_frame_fail(PRPL_MSG_LOSSY_TIME_CONVERSION, line);
    pv_civil_t d = pv_parts_from_unix_ms(start + east);
    int minutes = (int)((east < 0 ? -east : east) / 60000);
    char label[64];
    snprintf(label, sizeof(label), "%04lld-%02d-%02dT%02d:%02d%c%02d:%02d", (long long)d.year,
             d.month, d.day, d.hour, d.minute, east < 0 ? '-' : '+', minutes / 60, minutes % 60);
    return pv_text(prpl_rt_strdup(label));
}
static prpl_val_t pv_frame_bin_name(int64_t bin, pv_frame_calendar c, int line) {
    if (c.hour)
        return pv_frame_hour_name(bin, c, line);
    char label[48];
    if (c.month)
        snprintf(label, sizeof(label), "%04lld-%02d", (long long)(bin / 12), (int)(bin % 12 + 1));
    else {
        pv_civil_t d = pv_parts_from_unix_ms(bin * PV_MS_PER_DAY);
        snprintf(label, sizeof(label), "%04lld-%02d-%02d", (long long)d.year, d.month, d.day);
    }
    return pv_text(prpl_rt_strdup(label));
}

static prpl_val_t pv_frame_resample(pv_frame_t t, const prpl_val_t *args, int line) {
    pv_frame_calendar c = {0};
    const char *err = pv_frame_calendar_init(&c, t, args);
    if (err)
        return pv_frame_fail(err, line);
    int64_t n = t.rows;
    if ((uint64_t)n > SIZE_MAX / sizeof(pv_frame_stamp))
        return pv_frame_fail(PRPL_MSG_FRAME_SCHEMA, line);
    pv_frame_stamp *stamps = n ? prpl_rt_alloc_raw((size_t)n * sizeof(*stamps)) : NULL;
    err = pv_frame_bins(&c, stamps, n);
    if (err)
        return pv_frame_fail(err, line);
    pv_frame_rows_t rows = {.count = n};
    if (n)
        rows.positions = prpl_rt_alloc_raw((size_t)n * sizeof(int64_t));
    for (int64_t i = 0; i < n; ++i)
        rows.positions[i] = stamps[i].row;
    pv_grouped_t g = {0};
    prpl_val_t ordered = pv_frame_gather(c.values, rows, NULL, false, line);
    if (!pv_frame_read_column(ordered, n, &g.col))
        return pv_frame_fail(PRPL_MSG_FRAME_SCHEMA, line);
    if (n)
        g.scratch = prpl_rt_alloc_raw((size_t)n * sizeof(double));
    int64_t count = n ? stamps[n - 1].bin - stamps[0].bin + 1 : 0;
    pv_column_t col = pv_reshape_column(c.values.name, c.dtype, count, line);
    prpl_val_t labels = pv_frame_list(count);
    int64_t start = 0;
    for (int64_t i = 0; i < count; ++i) {
        int64_t bin = stamps[0].bin + i, end = start;
        while (end < n && stamps[end].bin == bin)
            ++end;
        bool valid;
        prpl_val_t value = pv_group_reduce(&g, start, end, c.mode, &valid, line);
        pv_reshape_add(col, value, valid);
        pv_list_push_mut(labels.as.list, pv_frame_bin_name(bin, c, line));
        start = end;
    }
    return pv_frame_assemble((pv_frame_t){labels, count, 1, &col});
}
#endif
static prpl_val_t pv_frame_profile(const char *op, const prpl_val_t *args, int line) {
    pv_frame_t t = {0};
    const char *err = pv_frame_open(&t, "copy", args);
    if (err)
        return pv_frame_fail(err, line);
    if (!strcmp(op, "describe"))
        return pv_frame_describe(t, args[1], line);
#ifdef PRPL_ZONE_DATA
    return pv_frame_resample(t, args, line);
#else
    return pv_frame_fail(PRPL_MSG_FRAME_SCHEMA, line);
#endif
}
#endif
