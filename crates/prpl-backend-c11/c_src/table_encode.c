/* Typed document codecs. The caller owns file access and schema validation. */
static prpl_val_t data_error(const char *message) { return pv_err("ValidationError", message); }

static void data_quote_cell(prpl_sbuf_t *out, const char *cell, char separator) {
    bool quote = strchr(cell, separator) || strchr(cell, '"') || strchr(cell, '\r') ||
                 strchr(cell, '\n') || !*cell;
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

static bool data_scalar(prpl_val_t cell) {
    return cell.tag == PV_NULL || cell.tag == PV_INT || cell.tag == PV_FLOAT ||
           cell.tag == PV_DECIMAL || cell.tag == PV_BOOL || cell.tag == PV_TEXT;
}

static const char *data_write_row(prpl_sbuf_t *out, prpl_val_t header, prpl_val_t record,
                                  bool write_keys, char separator) {
    for (int64_t i = 0; i < header.as.rec->len; ++i) {
        const char *key = header.as.rec->entries[i].key;
        if (!*key || !pv_rec_has_all(record, 1, &key))
            return PRPL_MSG_MISSING_COLUMN;
        prpl_val_t cell = write_keys ? pv_text(key) : pv_rec_get_field(record, key);
        if (!data_scalar(cell))
            return PRPL_MSG_EXPECTED_A_SCALAR_CELL;
        if (i)
            sb_append_n(out, &separator, 1);
        data_quote_cell(out, cell.tag == PV_NULL ? "" : pv_to_str(cell), separator);
    }
    sb_append_n(out, "\n", 1);
    return NULL;
}

static prpl_val_t data_table_encode(prpl_val_t value, char separator) {
    if (value.tag != PV_LIST)
        return data_error(PRPL_MSG_EXPECTED_A_LIST_OF_RECORDS);
    if (!value.as.list->len)
        return pv_text("");
    prpl_val_t header = pv_at(value.as.list, 0);
    if (header.tag != PV_REC || !header.as.rec->len)
        return data_error(PRPL_MSG_EXPECTED_NONEMPTY_RECORDS);
    prpl_sbuf_t out = {0};
    for (int64_t row = -1; row < value.as.list->len; ++row) {
        prpl_val_t record = row < 0 ? header : pv_at(value.as.list, row);
        if (record.tag != PV_REC || record.as.rec->len != header.as.rec->len)
            return data_error(PRPL_MSG_INCONSISTENT_COLUMNS);
        const char *error = data_write_row(&out, header, record, row < 0, separator);
        if (error)
            return data_error(error);
    }
    return pv_text(out.data);
}
