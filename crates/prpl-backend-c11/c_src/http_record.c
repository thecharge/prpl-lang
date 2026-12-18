static bool http_document(prpl_json_stream *s, unsigned depth, prpl_val_t *out, const char *type);

typedef struct {
    const prpl_wire_field *fields;
    size_t count;
} prpl_record_shape;

static prpl_record_shape http_shape(prpl_wire_schema schema, const char *type) {
    prpl_record_shape shape = {0};
    for (size_t i = 0; type && i < schema.count; ++i) {
        if (strcmp(schema.fields[i].record, type))
            continue;
        if (!shape.fields)
            shape.fields = &schema.fields[i];
        ++shape.count;
    }
    return shape;
}

static bool http_record_field(prpl_json_stream *s, unsigned depth, prpl_record_shape shape,
                              prpl_vrec_t *record, prpl_board_map *extra) {
    prpl_val_t key;
    if (http_next(s) != '"' || !http_scalar(s, &key) || http_next(s) != ':')
        return false;
    ++s->at;
    for (size_t i = 0; i < shape.count; ++i) {
        const prpl_wire_field *field = &shape.fields[i];
        if (strcmp(field->field, key.as.s))
            continue;
        if (record->entries[i].key)
            return false;
        record->entries[i].key = field->field;
        return http_document(s, depth + 1u, &record->entries[i].val, field->type);
    }
    if (prpl_board_find(extra, key.as.s))
        return false;
    if (extra->count >= extra->capacity / 2)
        *extra = *pv_board_copy(extra, extra->capacity * 2, false);
    prpl_board_entry(extra, key.as.s);
    return http_document(s, depth + 1u, NULL, NULL);
}

static bool http_typed_record(prpl_json_stream *s, unsigned depth, prpl_val_t *out,
                              prpl_record_shape shape) {
    prpl_vrec_t *record = pv_rec_alloc((int64_t)shape.count);
    prpl_board_slot local[4] = {0};
    prpl_board_map extra = {.slots = local, .capacity = 4};
    ++s->at;
    if (http_next(s) != '}') {
        for (;;) {
            if (!http_record_field(s, depth, shape, record, &extra))
                return false;
            int c = http_next(s);
            if (c == '}')
                break;
            if (c != ',')
                return false;
            ++s->at;
        }
    }
    ++s->at;
    for (size_t i = 0; i < shape.count; ++i)
        if (record->entries[i].key)
            record->entries[record->len++] = record->entries[i];
    record->wire_type = shape.fields[0].record;
    *out = (prpl_val_t){.tag = PV_REC, .as.rec = record};
    return true;
}

static bool http_skip_container(prpl_json_stream *s, unsigned depth, bool object) {
    int close = object ? '}' : ']';
    prpl_board_slot local[4] = {0};
    prpl_board_map keys = {.slots = local, .capacity = 4};
    ++s->at;
    if (http_next(s) == close) {
        ++s->at;
        return true;
    }
    for (;;) {
        bool ok = object ? http_record_field(s, depth, (prpl_record_shape){0}, NULL, &keys)
                         : http_document(s, depth + 1u, NULL, NULL);
        if (!ok)
            return false;
        int c = http_next(s);
        if (c != close && c != ',')
            return false;
        ++s->at;
        if (c == close)
            return true;
    }
}
