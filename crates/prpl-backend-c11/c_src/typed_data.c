/* Typed document codecs. The caller owns file access and schema validation. */
static prpl_val_t data_error(const char *message) { return pv_err("ValidationError", message); }

static prpl_val_t data_yaml_scalar(yaml_node_t *node) {
    const char *text = (const char *)node->data.scalar.value;
    if (strlen(text) != node->data.scalar.length)
        return data_error("embedded NUL in scalar");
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
        return data_error("document expansion limit reached");
    --*remaining;
    yaml_node_t *node = yaml_document_get_node(doc, id);
    if (!node)
        return data_error("invalid YAML node");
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
            return data_error("expected a scalar field name");
        const char *name = (const char *)key->data.scalar.value;
        if (strlen(name) != key->data.scalar.length)
            return data_error("embedded NUL in field name");
        if (pv_rec_has_all(record, 1, &name))
            return data_error("duplicate YAML field");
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
        return data_error("cannot initialize YAML parser");
    yaml_parser_set_input_string(&parser, (const unsigned char *)input, bytes);
    prpl_val_t value = data_error("invalid YAML document");
    if (yaml_parser_load(&parser, &document)) {
        bool empty = yaml_document_get_root_node(&document) == NULL;
        size_t remaining = bytes > (SIZE_MAX - 128) / 8 ? SIZE_MAX : 128 + bytes * 8;
        value = empty ? pv_null() : data_yaml_node(&document, 1, 0, &remaining);
        yaml_document_delete(&document);
        if (!empty && value.tag != PV_ERR) {
            if (!yaml_parser_load(&parser, &document))
                value = data_error("invalid trailing YAML");
            else {
                if (yaml_document_get_root_node(&document))
                    value = data_error("expected one YAML document");
                yaml_document_delete(&document);
            }
        }
    }
    yaml_parser_delete(&parser);
    return value;
}

static prpl_val_t data_cell(const char **cursor, char separator) {
    const char *p = *cursor;
    bool quoted = *p == '"';
    if (quoted)
        ++p;
    prpl_sbuf_t cell = {0};
    while (*p) {
        if (quoted && *p == '"') {
            if (p[1] == '"') {
                sb_append_n(&cell, p, 1);
                p += 2;
                continue;
            }
            quoted = false;
            ++p;
            break;
        }
        if (!quoted && *p == '"')
            return data_error("invalid quoted field");
        if (!quoted && (*p == separator || *p == '\r' || *p == '\n'))
            break;
        sb_append_n(&cell, p++, 1);
    }
    if (quoted || (*p && *p != separator && *p != '\r' && *p != '\n'))
        return data_error("invalid quoted field");
    *cursor = p;
    return pv_text(cell.data ? cell.data : "");
}

static prpl_val_t data_table_decode(const char *p, char separator) {
    prpl_val_t headers = pv_list_new(), rows = pv_list_new();
    if (!*p)
        return rows;
    while (*p) {
        if (*p == '\n' || *p == '\r') {
            ++p;
            continue;
        }
        bool header = headers.as.list->len == 0;
        prpl_val_t record = pv_rec_new();
        int64_t column = 0;
        for (;;) {
            prpl_val_t cell = data_cell(&p, separator);
            if (cell.tag == PV_ERR)
                return cell;
            if (header) {
                if (!*cell.as.s)
                    return data_error("empty column name");
                for (int64_t i = 0; i < column; ++i)
                    if (!strcmp(headers.as.list->items[i].as.s, cell.as.s))
                        return data_error("duplicate column name");
                pv_list_push_mut(headers.as.list, cell);
            } else {
                if (column >= headers.as.list->len)
                    return data_error("too many columns");
                pv_rec_set_mut(record.as.rec, headers.as.list->items[column].as.s, cell);
            }
            ++column;
            if (*p != separator)
                break;
            ++p;
        }
        if (!header) {
            if (column != headers.as.list->len)
                return data_error("missing columns");
            pv_list_push_mut(rows.as.list, record);
        }
    }
    return headers.as.list->len ? rows : data_error("expected a header");
}

static void data_quote_cell(prpl_sbuf_t *out, const char *cell, char separator) {
    bool quote = strchr(cell, separator) || strpbrk(cell, "\"\r\n") || !*cell;
    if (quote)
        sb_append_n(out, "\"", 1);
    for (; *cell; ++cell) {
        if (*cell == '"')
            sb_append_n(out, "\"", 1);
        sb_append_n(out, cell, 1);
    }
    if (quote)
        sb_append_n(out, "\"", 1);
}

static prpl_val_t data_table_encode(prpl_val_t value, char separator) {
    if (value.tag != PV_LIST)
        return data_error("expected a list of records");
    if (!value.as.list->len)
        return pv_text("");
    prpl_val_t header = value.as.list->items[0];
    if (header.tag != PV_REC || !header.as.rec->len)
        return data_error("expected nonempty records");
    prpl_sbuf_t out = {0};
    for (int64_t row = -1; row < value.as.list->len; ++row) {
        prpl_val_t record = row < 0 ? header : value.as.list->items[row];
        if (record.tag != PV_REC || record.as.rec->len != header.as.rec->len)
            return data_error("inconsistent columns");
        for (int64_t i = 0; i < header.as.rec->len; ++i) {
            const char *key = header.as.rec->entries[i].key;
            if (!*key || !pv_rec_has_all(record, 1, &key))
                return data_error("missing column");
            prpl_val_t cell = row < 0 ? pv_text(key) : pv_rec_get_field(record, key);
            if (cell.tag != PV_NULL && cell.tag != PV_INT && cell.tag != PV_FLOAT &&
                cell.tag != PV_BOOL && cell.tag != PV_TEXT)
                return data_error("expected a scalar cell");
            if (i)
                sb_append_n(&out, &separator, 1);
            data_quote_cell(&out, cell.tag == PV_NULL ? "" : pv_to_str(cell), separator);
        }
        sb_append_n(&out, "\n", 1);
    }
    return pv_text(out.data);
}

static prpl_val_t data_jsonl(prpl_val_t value, bool encode) {
    if (encode) {
        if (value.tag != PV_LIST)
            return data_error("JSONL requires a list");
        prpl_sbuf_t out = {0};
        for (int64_t i = 0; i < value.as.list->len; ++i) {
            pv_json_fmt_into(&out, value.as.list->items[i]);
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
            if (!data_encodable(value.as.list->items[i], depth + 1))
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
        return value.tag == PV_NULL || value.tag == PV_TEXT || value.tag == PV_BOOL ||
               value.tag == PV_INT;
    }
}

static prpl_val_t pv_std_data(const char *method, int argc, const prpl_val_t *args) {
    if (argc != 2 || args[1].tag != PV_TEXT)
        return data_error("expected a value and a format name");
    if (args[0].tag == PV_ERR)
        return args[0];
    bool encode = !strcmp(method, "format");
    if (encode && !data_encodable(args[0], 0))
        return data_error("expected a finite scalar, record or list");
    if (!encode && args[0].tag != PV_TEXT)
        return data_error("expected input text");
    const char *fmt = args[1].as.s;
    if (!strcmp(fmt, "jsonl"))
        return data_jsonl(args[0], encode);
    if (!strcmp(fmt, "json"))
        return pv_std_json(encode ? "format" : "decode", 1, args);
    if (!strcmp(fmt, "yaml") || !strcmp(fmt, "yml")) {
        /* JSON flow notation is a YAML 1.2 serialization of the same data model. */
        return encode ? pv_std_json("format", 1, args) : data_yaml_decode(args[0].as.s);
    }
    char sep = !strcmp(fmt, "csv")   ? ','
               : !strcmp(fmt, "psv") ? '|'
               : !strcmp(fmt, "tsv") ? '\t'
                                     : 0;
    if (sep)
        return encode ? data_table_encode(args[0], sep) : data_table_decode(args[0].as.s, sep);
    return data_error("unknown data format");
}
