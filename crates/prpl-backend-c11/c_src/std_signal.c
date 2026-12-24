#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(PRPL_WASM_FREESTANDING)
enum { PV_SIGNAL_LIMIT = 1048576, PV_SIGNAL_WORK = 67108864 };
typedef struct {
    int64_t n, m, start, count;
    const double *a, *b;
} pv_signal;

static prpl_val_t pv_signal_error(const char *msg, int line) {
    prpl_fault(PRPL_CODE_F009, msg, line);
    return pv_null();
}

static prpl_val_t pv_signal_range(int line) {
    prpl_fault(PRPL_CODE_F002, PRPL_MSG_SIGNAL_RANGE, line);
    return pv_null();
}

static int64_t pv_signal_size(prpl_val_t v) {
    return pv_num_list(v) && v.as.list->len <= PV_SIGNAL_LIMIT ? v.as.list->len : -1;
}

static bool pv_signal_copy(prpl_val_t v, double *dest, int64_t n) {
    if (pv_signal_size(v) != n)
        return false;
    for (int64_t i = 0; i < n; ++i) {
        prpl_val_t item = pv_at(v.as.list, i);
        if (item.tag != PV_FLOAT || !isfinite(item.as.f))
            return false;
        dest[i] = item.as.f;
    }
    return true;
}

static double *pv_signal_input(prpl_val_t v, int64_t n) {
    double *buf = prpl_rt_alloc_raw((size_t)(n ? n : 1) * sizeof(*buf));
    return pv_signal_copy(v, buf, n) ? buf : NULL;
}

static bool pv_signal_plan(pv_signal *p, const prpl_val_t *args, bool fft) {
    p->n = pv_signal_size(args[0]);
    p->m = pv_signal_size(args[1]);
    if (p->n < 1 || p->m < 1 || args[2].tag != PV_TEXT)
        return false;
    int64_t total = p->n + p->m - 1;
    if (total > PV_SIGNAL_LIMIT || (!fft && p->n > PV_SIGNAL_WORK / p->m))
        return false;
    const char *mode = args[2].as.s;
    if (!strcmp(mode, "full")) {
        p->start = 0;
        p->count = total;
    } else if (!strcmp(mode, "same")) {
        p->start = (p->m - 1) / 2;
        p->count = p->n;
    } else if (!strcmp(mode, "valid")) {
        p->start = (p->n < p->m ? p->n : p->m) - 1;
        p->count = total - 2 * p->start;
    } else
        return false;
    return true;
}

static bool pv_signal_direct(const pv_signal *p, double *out, bool correlate) {
    for (int64_t index = 0; index < p->count; ++index) {
        int64_t k = p->start + index;
        int64_t lo = k + 1 > p->m ? k + 1 - p->m : 0;
        int64_t hi = k + 1 < p->n ? k + 1 : p->n;
        double sum = 0;
        for (int64_t i = lo; i < hi; ++i) {
            int64_t j = correlate ? p->m - 1 - (k - i) : k - i;
            sum += p->a[i] * p->b[j];
        }
        if (!isfinite(sum))
            return false;
        out[index] = sum;
    }
    return true;
}

static pv_bin *pv_signal_pad(const double *input, int64_t n, size_t size) {
    pv_bin *data = prpl_rt_alloc_raw(size * sizeof(*data));
    memset(data, 0, size * sizeof(*data));
    for (int64_t i = 0; i < n; ++i)
        data[i].re = input[i];
    pv_fft_radix2(data, size, false);
    return data;
}

static bool pv_signal_fft(const pv_signal *p, double *out) {
    size_t size = 1;
    while (size < (size_t)(p->n + p->m - 1))
        size *= 2;
    pv_bin *a = pv_signal_pad(p->a, p->n, size);
    pv_bin *b = pv_signal_pad(p->b, p->m, size);
    for (size_t i = 0; i < size; ++i)
        a[i] = pv_cmul(a[i], b[i]);
    pv_fft_radix2(a, size, true);
    for (size_t i = 0; i < size; ++i)
        if (!isfinite(a[i].re) || !isfinite(a[i].im))
            return false;
    for (int64_t i = 0; i < p->count; ++i)
        out[i] = a[p->start + i].re;
    return true;
}

static prpl_val_t pv_signal_convolution(const char *op, const prpl_val_t *args, int line) {
    pv_signal p = {0};
    bool fft = !strcmp(op, "fftconvolve");
    if (!pv_signal_plan(&p, args, fft))
        return pv_signal_error(PRPL_MSG_SIGNAL_INPUT, line);
    prpl_val_t out = pv_num_alloc(PV_FLOAT, p.count, line);
    prpl_arena_mark_t mark = prpl_arena_save();
    p.a = pv_signal_input(args[0], p.n);
    p.b = pv_signal_input(args[1], p.m);
    if (!p.a || !p.b) {
        prpl_arena_rewind(mark);
        return pv_signal_error(PRPL_MSG_SIGNAL_INPUT, line);
    }
    bool ok = fft ? pv_signal_fft(&p, out.as.list->numbers)
                  : pv_signal_direct(&p, out.as.list->numbers, !strcmp(op, "correlate"));
    prpl_arena_rewind(mark);
    return ok ? out : pv_signal_range(line);
}

static prpl_val_t pv_signal_peaks(prpl_val_t input, int line) {
    int64_t n = pv_signal_size(input);
    if (n < 0)
        return pv_signal_error(PRPL_MSG_SIGNAL_INPUT, line);
    prpl_val_t out = pv_num_alloc(PV_INT, n / 2, line);
    prpl_arena_mark_t mark = prpl_arena_save();
    const double *a = pv_signal_input(input, n);
    if (!a) {
        prpl_arena_rewind(mark);
        return pv_signal_error(PRPL_MSG_SIGNAL_INPUT, line);
    }
    int64_t count = 0;
    for (int64_t i = 1; i + 1 < n; ++i) {
        int64_t first = i;
        while (i + 1 < n && a[i + 1] == a[first])
            ++i;
        if (i + 1 < n && a[first - 1] < a[first] && a[i + 1] < a[first])
            out.as.list->integers->values[count++] = first + (i - first) / 2;
    }
    prpl_arena_rewind(mark);
    out.as.list->len = count;
    if (out.as.list->integers)
        out.as.list->integers->len = count;
    return out;
}

static bool pv_signal_section(double *samples, int64_t n, const double *b, double *z) {
    for (int64_t i = 0; i < n; ++i) {
        double x = samples[i], y = b[0] * x + z[0];
        z[0] = b[1] * x - b[4] * y + z[1];
        z[1] = b[2] * x - b[5] * y;
        if (!isfinite(y) || !isfinite(z[0]) || !isfinite(z[1]))
            return false;
        samples[i] = y;
    }
    return true;
}

static prpl_val_t pv_signal_filter(const prpl_val_t *args, int line) {
    int64_t rows = pv_signal_size(args[0]), n = pv_signal_size(args[1]);
    if (n < 0 || rows < 0)
        return pv_signal_error(PRPL_MSG_SIGNAL_INPUT, line);
    if (rows < 1 || rows > 1024 || pv_signal_size(args[2]) != rows || n > PV_SIGNAL_WORK / rows)
        return pv_signal_error(PRPL_MSG_SIGNAL_SECTIONS, line);
    prpl_val_t samples = pv_num_alloc(PV_FLOAT, n, line);
    if (!pv_signal_copy(args[1], samples.as.list->numbers, n))
        return pv_signal_error(PRPL_MSG_SIGNAL_INPUT, line);
    prpl_val_t state = {.tag = PV_LIST, .as.list = pv_list_alloc(rows)};
    double(*sections)[6] = prpl_rt_alloc_raw((size_t)rows * sizeof(*sections));
    for (int64_t i = 0; i < rows; ++i) {
        double *b = sections[i];
        prpl_val_t delay = pv_num_alloc(PV_FLOAT, 2, line);
        if (!pv_signal_copy(pv_at(args[0].as.list, i), b, 6) || b[3] != 1.0 ||
            !pv_signal_copy(pv_at(args[2].as.list, i), delay.as.list->numbers, 2))
            return pv_signal_error(PRPL_MSG_SIGNAL_SECTIONS, line);
        state.as.list->items[state.as.list->len++] = delay;
    }
    for (int64_t i = 0; i < rows; ++i) {
        double *delay = state.as.list->items[i].as.list->numbers;
        if (!pv_signal_section(samples.as.list->numbers, n, sections[i], delay))
            return pv_signal_range(line);
    }
    prpl_val_t record = pv_rec_new();
    pv_rec_set_mut(record.as.rec, "values", samples);
    pv_rec_set_mut(record.as.rec, "state", state);
    return record;
}

static prpl_val_t pv_std_signal(const char *op, int argc, const prpl_val_t *args, int line) {
    bool peaks = !strcmp(op, "find_peaks");
    if (argc != (peaks ? 1 : 3))
        return pv_signal_error(PRPL_MSG_SIGNAL_INPUT, line);
    if (peaks)
        return pv_signal_peaks(args[0], line);
    if (!strcmp(op, "sosfilt"))
        return pv_signal_filter(args, line);
    return pv_signal_convolution(op, args, line);
}
#endif
