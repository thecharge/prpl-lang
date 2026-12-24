// One growable buffer backs all rows. Bind row views only after the last relocation.
typedef struct {
    void *initial;
    void *data;
    bool wide;
    prpl_owner *buffer;
    size_t count;
    size_t cap;
} prpl_numbers;

// Dynamic arrays each keep their initial storage until the request ends.
// Start with one cache line. Typed matrices share a single growing buffer.
enum { PRPL_INITIAL_NUMBERS = 8 };

static inline void *http_number_data(const prpl_numbers *numbers) { return numbers->data; }

static double http_number_at(const prpl_numbers *numbers, size_t index) {
    void *data = numbers->data;
    return numbers->wide ? ((double *)data)[index] : ((float *)data)[index];
}

static void http_number_view(prpl_vlist_t *list, const prpl_numbers *numbers, size_t offset) {
    if (numbers->wide)
        list->numbers = (double *)numbers->data + offset;
    else
        list->singles = (float *)numbers->data + offset;
}

static bool http_number_grow(prpl_numbers *numbers, size_t bytes, size_t stride) {
    const size_t initial_size = sizeof(double) * PRPL_INITIAL_NUMBERS;
    if (!numbers->initial) {
        numbers->initial = prpl_rt_alloc_raw(initial_size);
        numbers->data = numbers->initial;
        numbers->cap = initial_size / stride;
    }
    if (bytes <= initial_size) {
        numbers->data = numbers->initial;
        numbers->cap = initial_size / stride;
        return true;
    }
    if (!numbers->buffer) {
        if (initial_size * 2 > prpl_http_remaining())
            return false;
        void *larger = prpl_owner_reserve(&numbers->buffer, initial_size * 2);
        memcpy(larger, numbers->initial, initial_size);
    }
    prpl_owner *block = numbers->buffer;
    if (bytes <= block->capacity) {
        numbers->data = block->bytes;
        numbers->cap = block->capacity / stride;
        return true;
    }
    size_t growth = block->capacity;
    if (growth > SIZE_MAX / 2 || growth > prpl_http_remaining())
        return false;
    size_t extra = growth;
    if (bytes > growth * 2) {
        if (growth > SIZE_MAX / 4 || growth * 3 > prpl_http_remaining())
            return false;
        extra = growth * 3;
    }
    prpl_charge_raw(extra);
    void *larger = prpl_owner_resize(block, growth + extra);
    if (!larger) {
        pv_mem_release((int64_t)extra);
        return false;
    }
    block->bytes = larger;
    block->capacity += extra;
    prpl_owned_bytes += (int64_t)extra;
    numbers->data = larger;
    numbers->cap = block->capacity / stride;
    return true;
}

// Keep exact binary32 inputs packed. A single wider coordinate widens the prefix
// backwards in the same allocation. Never round arbitrary JSON to binary32.
static bool http_number_append_slow(prpl_json_stream *s, prpl_numbers *numbers, double value) {
    bool wide = numbers->wide || value < -0x1.fffffep127 || value > 0x1.fffffep127 ||
                (double)(float)value != value;
    size_t stride = wide ? sizeof(double) : sizeof(float);
    if (numbers->count >= SIZE_MAX / stride ||
        ((wide != numbers->wide || numbers->count >= numbers->cap) &&
         !http_number_grow(numbers, (numbers->count + 1) * stride, stride))) {
        s->error = 413;
        return false;
    }
    void *data = numbers->data;
    if (wide && !numbers->wide) {
        for (size_t i = numbers->count; i > 0; --i) {
            float prior;
            memcpy(&prior, (unsigned char *)data + (i - 1) * sizeof(float), sizeof(float));
            ((double *)data)[i - 1] = prior;
        }
        numbers->wide = true;
    }
    if (wide)
        ((double *)data)[numbers->count++] = value;
    else
        ((float *)data)[numbers->count++] = (float)value;
    return true;
}

static inline bool http_number_append(prpl_json_stream *s, prpl_numbers *numbers, double value) {
    if (!numbers->wide && numbers->count < numbers->cap) {
        float f = (float)value;
        if ((double)f == value) {
            ((float *)numbers->data)[numbers->count++] = f;
            return true;
        }
    } else if (numbers->wide && numbers->count < numbers->cap) {
        ((double *)numbers->data)[numbers->count++] = value;
        return true;
    }
    return http_number_append_slow(s, numbers, value);
}

static bool http_number(prpl_json_stream *s, double *value) {
    if (http_next(s) == '"') {
        prpl_val_t item;
        if (!http_scalar(s, &item))
            return false;
        item = pv_as_float(item);
        if (item.tag != PV_FLOAT)
            return false;
        *value = item.as.f;
        return true;
    }
    size_t n = http_token(s);
    const char *cursor = s->token;
    bool fractional = false;
    if (!n || !pv_json_number(&cursor, &fractional) || cursor != s->token + n)
        return false;
    *value = pv_json_decimal(s->token, cursor);
    return (*value - *value) == 0.0;
}

static inline void http_skip_ws_window(prpl_json_stream *s) {
    const unsigned char *d = s->data;
    size_t at = s->at, end = s->end;
    while (at < end && (d[at] == ' ' || d[at] == '\t' || d[at] == '\r' || d[at] == '\n'))
        ++at;
    s->at = at;
}

static bool http_float_row(prpl_json_stream *s, prpl_numbers *numbers, prpl_val_t *row) {
    if (http_next(s) != '[' || !http_reserve(s, PRPL_HTTP_CONTAINER))
        return false;
    ++s->at;
    size_t start = numbers->count;
    if (http_next(s) != ']') {
        for (;;) {
            double value;
            // Charge each coordinate once, regardless of window boundaries.
            if (!http_reserve(s, PRPL_HTTP_VALUE))
                return false;
            http_skip_ws_window(s);
            if (!http_window_decimal(s, &value)) {
                if (!http_number(s, &value))
                    return false;
            }
            if (!http_number_append(s, numbers, value))
                return false;
            http_skip_ws_window(s);
            int c = s->at < s->end ? s->data[s->at] : http_next(s);
            if (c == ']')
                break;
            if (c != ',')
                return false;
            ++s->at;
        }
    }
    ++s->at;
    *row = (prpl_val_t){.tag = PV_LIST, .as.list = pv_list_alloc(0)};
    row->as.list->len = (int64_t)(numbers->count - start);
    row->as.list->shared = true;
    return true;
}

static bool http_float_array(prpl_json_stream *s, bool matrix, prpl_val_t *out) {
    prpl_numbers numbers = {0};
    if (!matrix) {
        if (!http_float_row(s, &numbers, out))
            return false;
        if (numbers.count)
            http_number_view(out->as.list, &numbers, 0);
        return true;
    }
    ++s->at;
    *out = pv_list_new();
    if (http_next(s) != ']') {
        for (;;) {
            prpl_val_t row;
            if (!http_float_row(s, &numbers, &row))
                return false;
            pv_list_push_mut(out->as.list, row);
            int c = http_next(s);
            if (c == ']')
                break;
            if (c != ',')
                return false;
            ++s->at;
        }
    }
    ++s->at;
    out->as.list->matrix = true;
    size_t offset = 0;
    for (int64_t i = 0; i < out->as.list->len; ++i) {
        prpl_vlist_t *row = pv_at(out->as.list, i).as.list;
        if (row->len)
            http_number_view(row, &numbers, offset);
        offset += (size_t)row->len;
    }
    return true;
}
