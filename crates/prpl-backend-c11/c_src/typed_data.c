static prpl_val_t data_yaml_scalar(yaml_node_t *node) {
    const char *text = (const char *)node->data.scalar.value;
    if (strlen(text) != node->data.scalar.length)
        return data_error(PRPL_MSG_EMBEDDED_NUL_IN_SCALAR);
    if (node->data.scalar.style == YAML_PLAIN_SCALAR_STYLE) {
        if (!*text || !strcmp(text, "~") || !strcmp(text, "null"))
            return pv_null();
        if (!strcmp(text, "true") || !strcmp(text, "false"))
            return pv_bool(*text == 't');
        if ((*text >= '0' && *text <= '9') || *text == '-') {
            prpl_val_t arg = pv_text(text);
            prpl_val_t number = pv_std_json("decode", 1, &arg);
            if (number.tag == PV_INT || number.tag == PV_FLOAT)
                return number;
        }
    }
    return pv_text(prpl_rt_strdup(text));
}

static prpl_val_t data_yaml_node(yaml_document_t *doc, int id, unsigned depth, size_t *remaining) {
    if (depth > 128 || *remaining == 0)
        return data_error(PRPL_MSG_DOCUMENT_EXPANSION_LIMIT_REACHED);
    --*remaining;
    yaml_node_t *node = yaml_document_get_node(doc, id);
    if (!node)
        return data_error(PRPL_MSG_INVALID_YAML_NODE);
    if (node->type == YAML_SCALAR_NODE)
        return data_yaml_scalar(node);
    if (node->type == YAML_SEQUENCE_NODE) {
        prpl_val_t list = pv_list_new();
        for (yaml_node_item_t *item = node->data.sequence.items.start;
             item < node->data.sequence.items.top; ++item) {
            prpl_val_t child = data_yaml_node(doc, *item, depth + 1, remaining);
            if (child.tag == PV_ERR)
                return child;
            pv_list_push_mut(list.as.list, child);
        }
        return list;
    }
    prpl_val_t record = pv_rec_new();
    for (yaml_node_pair_t *p = node->data.mapping.pairs.start; p < node->data.mapping.pairs.top;
         ++p) {
        yaml_node_t *key = yaml_document_get_node(doc, p->key);
        if (!key || key->type != YAML_SCALAR_NODE)
            return data_error(PRPL_MSG_EXPECTED_A_SCALAR_FIELD_NAME);
        const char *name = (const char *)key->data.scalar.value;
        if (strlen(name) != key->data.scalar.length)
            return data_error(PRPL_MSG_EMBEDDED_NUL_IN_FIELD_NAME);
        if (pv_rec_has_all(record, 1, &name))
            return data_error(PRPL_MSG_DUPLICATE_YAML_FIELD);
        prpl_val_t child = data_yaml_node(doc, p->value, depth + 1, remaining);
        if (child.tag == PV_ERR)
            return child;
        pv_rec_set_mut(record.as.rec, prpl_rt_strdup(name), child);
    }
    return record;
}

static prpl_val_t data_yaml_decode(const char *input) {
    yaml_parser_t parser;
    yaml_document_t document;
    size_t bytes = strlen(input);
    if (!yaml_parser_initialize(&parser))
        return data_error(PRPL_MSG_CANNOT_INITIALIZE_YAML_PARSER);
    yaml_parser_set_input_string(&parser, (const unsigned char *)input, bytes);
    prpl_val_t value = data_error(PRPL_MSG_INVALID_YAML_DOCUMENT);
    if (yaml_parser_load(&parser, &document)) {
        bool empty = yaml_document_get_root_node(&document) == NULL;
        size_t remaining = bytes > (SIZE_MAX - 128) / 8 ? SIZE_MAX : 128 + bytes * 8;
        value = empty ? pv_null() : data_yaml_node(&document, 1, 0, &remaining);
        yaml_document_delete(&document);
        if (!empty && value.tag != PV_ERR) {
            if (!yaml_parser_load(&parser, &document))
                value = data_error(PRPL_MSG_INVALID_TRAILING_YAML);
            else {
                if (yaml_document_get_root_node(&document))
                    value = data_error(PRPL_MSG_EXPECTED_ONE_YAML_DOCUMENT);
                yaml_document_delete(&document);
            }
        }
    }
    yaml_parser_delete(&parser);
    return value;
}

static prpl_val_t data_jsonl(prpl_val_t value, bool encode) {
    if (encode) {
        if (value.tag != PV_LIST)
            return data_error(PRPL_MSG_JSONL_REQUIRES_A_LIST);
        prpl_sbuf_t out = {0};
        for (int64_t i = 0; i < value.as.list->len; ++i) {
            pv_json_fmt_into(&out, pv_at(value.as.list, i));
            sb_append_n(&out, "\n", 1);
        }
        return pv_text(out.data ? out.data : "");
    }
    prpl_val_t rows = pv_list_new();
    for (const char *p = value.as.s; *p;) {
        const char *end = strchr(p, '\n');
        size_t n = end ? (size_t)(end - p) : strlen(p);
        char *line = prpl_rt_alloc(n + 1);
        memcpy(line, p, n);
        line[n] = '\0';
        prpl_val_t arg = pv_text(line);
        prpl_val_t row = pv_std_json("decode", 1, &arg);
        if (row.tag == PV_ERR)
            return row;
        pv_list_push_mut(rows.as.list, row);
        p += n + (end != NULL);
    }
    return rows;
}

static bool data_encodable(prpl_val_t value, unsigned depth) {
    if (depth > 128)
        return false;
    switch (value.tag) {
    case PV_LIST:
        for (int64_t i = 0; i < value.as.list->len; ++i)
            if (!data_encodable(pv_at(value.as.list, i), depth + 1))
                return false;
        return true;
    case PV_REC:
        for (int64_t i = 0; i < value.as.rec->len; ++i)
            if (!data_encodable(value.as.rec->entries[i].val, depth + 1))
                return false;
        return true;
    case PV_FLOAT:
        return (value.as.f - value.as.f) == 0.0;
    default:
        return value.tag == PV_NULL || value.tag == PV_TEXT || value.tag == PV_DECIMAL ||
               value.tag == PV_BOOL || value.tag == PV_INT;
    }
}

static prpl_val_t data_convert(prpl_val_t value, const char *fmt, bool encode) {
    if (!strcmp(fmt, "jsonl"))
        return data_jsonl(value, encode);
    if (!strcmp(fmt, "json"))
        return pv_std_json(encode ? "format" : "decode", 1, &value);
    if (!strcmp(fmt, "yaml") || !strcmp(fmt, "yml")) {
        /* JSON flow notation is a YAML 1.2 serialization of the same data model. */
        return encode ? pv_std_json("format", 1, &value) : data_yaml_decode(value.as.s);
    }
    char sep = !strcmp(fmt, "csv")   ? ','
               : !strcmp(fmt, "psv") ? '|'
               : !strcmp(fmt, "tsv") ? '\t'
                                     : 0;
    if (sep)
        return encode ? data_table_encode(value, sep) : data_table_decode(value.as.s, sep);
    return data_error(PRPL_MSG_UNKNOWN_DATA_FORMAT);
}

static prpl_val_t pv_std_data(const char *method, int argc, const prpl_val_t *args) {
    if (argc != 2 || args[1].tag != PV_TEXT)
        return data_error(PRPL_MSG_EXPECTED_A_VALUE_AND_A_FORMAT_NAME);
    if (args[0].tag == PV_ERR)
        return args[0];
    bool encode = !strcmp(method, "format");
    if (encode && !data_encodable(args[0], 0))
        return data_error(PRPL_MSG_EXPECTED_A_FINITE_SCALAR_RECORD_OR_LIST);
    prpl_val_t input = args[0];
    if (!encode && input.tag == PV_CSV)
        input.tag = PV_TEXT;
    if (!encode && input.tag != PV_TEXT)
        return data_error(PRPL_MSG_EXPECTED_INPUT_TEXT);
    return data_convert(input, args[1].as.s, encode);
}
