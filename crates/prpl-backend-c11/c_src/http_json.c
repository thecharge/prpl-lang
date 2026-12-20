static bool http_document(prpl_json_stream *s, unsigned depth, prpl_val_t *out, const char *type);

static bool http_field(prpl_json_stream *s, unsigned depth, prpl_val_t *out, const char *type) {
    prpl_val_t key, value;
    if (http_next(s) != '"' || !http_scalar(s, &key))
        return false;
    if (pv_record_lookup(out->as.rec, key.as.s) || http_next(s) != ':')
        return false;
    ++s->at;
    const char *field_type = NULL;
    for (size_t i = 0; type && i < s->schema.count; ++i) {
        const prpl_wire_field *field = &s->schema.fields[i];
        if (!strcmp(type, field->record) && !strcmp(key.as.s, field->field)) {
            field_type = field->type;
            break;
        }
    }
    if (!http_document(s, depth + 1u, &value, field_type))
        return false;
    pv_rec_set_mut(out->as.rec, key.as.s, value);
    return true;
}

// A dynamic route can inspect a vector before choosing its schema. Keep numeric
// arrays packed from the first float. Mixed arrays preserve each original JSON tag.
static bool http_element(prpl_json_stream *s, unsigned depth, prpl_val_t *out, const char *type,
                         prpl_numbers *numbers) {
    prpl_val_t item;
    if (!http_document(s, depth + 1u, &item, type))
        return false;
    if (!type && item.tag == PV_FLOAT && !out->as.list->len)
        return http_number_append(s, numbers, item.as.f);
    if (numbers->count) {
        for (size_t i = 0; i < numbers->count; ++i)
            pv_list_push_mut(out->as.list, pv_float(http_number_at(numbers, i)));
        prpl_owner_reset(numbers->buffer);
        *numbers = (prpl_numbers){0};
    }
    pv_list_push_mut(out->as.list, item);
    return true;
}

static const char *http_item_type(const char *type) {
    if (!type)
        return NULL;
    size_t n = strlen(type);
    if (n < 2 || strcmp(type + n - 2, "[]"))
        return NULL;
    char *element = prpl_rt_alloc(n - 1);
    memcpy(element, type, n - 2);
    return element;
}

static bool http_container(prpl_json_stream *s, unsigned depth, prpl_val_t *out, const char *type,
                           int first) {
    ++s->at;
    bool object = first == '{';
    int close = object ? '}' : ']';
    *out = object ? pv_rec_new() : pv_list_new();
    prpl_numbers numbers = {0};
    if (!object) {
        type = http_item_type(type);
        out->as.list->wire_items = type != NULL;
    }
    if (http_next(s) == close) {
        ++s->at;
        return true;
    }
    for (;;) {
        bool ok =
            object ? http_field(s, depth, out, type) : http_element(s, depth, out, type, &numbers);
        if (!ok)
            return false;
        int sep = http_next(s);
        if (sep != close && sep != ',')
            return false;
        ++s->at;
        if (sep == close)
            break;
    }
    if (numbers.count) {
        http_number_view(out->as.list, &numbers, 0);
        out->as.list->len = (int64_t)numbers.count;
        out->as.list->shared = true;
    }
    return true;
}

static bool http_document(prpl_json_stream *s, unsigned depth, prpl_val_t *out, const char *type) {
    if (depth >= PRPL_JSON_MAX_DEPTH || !http_reserve(s, PRPL_HTTP_VALUE))
        return false;
    int first = http_next(s);
    prpl_val_t discarded;
    if (first != '[' && first != '{')
        return http_scalar(s, out ? out : &discarded);
    if (!http_reserve(s, PRPL_HTTP_CONTAINER))
        return false;
    if (!out)
        return http_skip_container(s, depth, first == '{');
    if (first == '[' && type && (!strcmp(type, "float[]") || !strcmp(type, "float[][]")))
        return http_float_array(s, !strcmp(type, "float[][]"), out);
    prpl_record_shape shape = http_shape(s->schema, type);
    if (first == '{' && shape.count)
        return http_typed_record(s, depth, out, shape);
    return http_container(s, depth, out, type, first);
}

static int http_stream_body(int fd, const prpl_http_input *in, prpl_http_limits limits,
                            prpl_val_t *body) {
    size_t chunk = limits.chunk;
    size_t buffered = in->size - in->header;
    prpl_json_stream s = {.fd = fd,
                          .schema = limits.schema,
                          .data = (const unsigned char *)in->bytes + in->header,
                          .end = buffered,
                          .unread = in->body - buffered,
                          .budget = prpl_http_remaining(),
                          .chunk = chunk < in->body ? chunk : in->body,
                          .token_cap = in->body < PRPL_STREAM_CHUNK ? in->body : PRPL_STREAM_CHUNK};
    if (!http_reserve(&s, s.chunk + s.token_cap + 1u))
        return 413;
    prpl_owner *window = NULL;
    size_t bytes = s.chunk + s.token_cap + 1u;
    s.window = bytes <= PRPL_TREE_PAGE_BYTES ? prpl_rt_alloc_raw(bytes)
                                             : prpl_owner_reserve(&window, bytes);
    if (!s.window)
        return 413;
    s.token = (char *)(s.window + s.chunk);
    bool valid =
        http_document(&s, 0, body, limits.schema.root) && http_next(&s) == -1 && s.unread == 0;
    if (s.error)
        return s.error;
    if (!valid)
        return 400;
    return 0;
}

static bool http_is_binary_content_type(const prpl_http_input *in) {
    const char *p = in->bytes;
    const char *end = in->bytes + in->header;
    while (p + 13 < end) {
        if (!strncasecmp(p, "content-type:", 13)) {
            const char *eol = strstr(p, "\r\n");
            if (!eol || eol > end)
                eol = end;
            for (const char *q = p + 13; q < eol; ++q) {
                if ((size_t)(eol - q) >= 8u && !strncasecmp(q, "protobuf", 8))
                    return true;
                if ((size_t)(eol - q) >= 12u && !strncasecmp(q, "octet-stream", 12))
                    return true;
            }
        }
        const char *nl = strstr(p, "\r\n");
        if (!nl || nl + 2 >= end)
            break;
        p = nl + 2;
    }
    return false;
}

static int http_read_body(int fd, const prpl_http_input *in, prpl_http_limits limits,
                          prpl_val_t *body) {
    if (limits.json && in->body)
        return http_stream_body(fd, in, limits, body);
    size_t size = in->size - in->header;
    if (in->body >= prpl_http_remaining())
        return 413;
    char *data = prpl_rt_alloc_raw(in->body + 1u);
    memcpy(data, in->bytes + in->header, size);
    while (size < in->body) {
        ssize_t got = prpl_http_recv(fd, data + size, in->body - size, 0);
        if (got <= 0)
            return 400;
        size += (size_t)got;
    }
    if (memchr(data, 0, size) || !http_utf8((const unsigned char *)data, size)) {
        if (!http_is_binary_content_type(in))
            return 400;
        static const char b64[] =
            "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        size_t b64_len = ((size + 2u) / 3u) * 4u;
        char *enc = prpl_rt_alloc_raw(b64_len + 1u);
        size_t j = 0u;
        const unsigned char *u = (const unsigned char *)data;
        for (size_t i = 0u; i < size; i += 3u) {
            uint32_t v = ((uint32_t)u[i] << 16) |
                         (i + 1u < size ? ((uint32_t)u[i + 1u] << 8) : 0u) |
                         (i + 2u < size ? (uint32_t)u[i + 2u] : 0u);
            enc[j++] = b64[(v >> 18) & 63u];
            enc[j++] = b64[(v >> 12) & 63u];
            enc[j++] = (i + 1u < size) ? b64[(v >> 6) & 63u] : '=';
            enc[j++] = (i + 2u < size) ? b64[v & 63u] : '=';
        }
        enc[j] = 0;
        *body = pv_text(enc);
        return 0;
    }
    data[size] = 0;
    *body = pv_text(data);
    return 0;
}
#endif
