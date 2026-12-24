static bool data_cell_boundary(char ch, char separator) {
    return !ch || ch == separator || ch == '\r' || ch == '\n';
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
            return data_error(PRPL_MSG_INVALID_QUOTED_FIELD);
        if (!quoted && data_cell_boundary(*p, separator))
            break;
        sb_append_n(&cell, p++, 1);
    }
    if (quoted || !data_cell_boundary(*p, separator))
        return data_error(PRPL_MSG_INVALID_QUOTED_FIELD);
    *cursor = p;
    return pv_text(cell.data ? cell.data : "");
}

static const char *data_append_column(prpl_vlist_t *headers, prpl_val_t cell) {
    if (!*cell.as.s)
        return PRPL_MSG_EMPTY_COLUMN_NAME;
    for (int64_t i = 0; i < headers->len; ++i)
        if (!strcmp(pv_at(headers, i).as.s, cell.as.s))
            return PRPL_MSG_DUPLICATE_COLUMN_NAME;
    pv_list_push_mut(headers, cell);
    return NULL;
}

static prpl_val_t data_table_decode(const char *p, char separator) {
    prpl_val_t headers = pv_list_new(), rows = pv_list_new();
    if (!strncmp(p, "\xef\xbb\xbf", 3))
        p += 3;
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
                const char *error = data_append_column(headers.as.list, cell);
                if (error)
                    return data_error(error);
            } else {
                if (column >= headers.as.list->len)
                    return data_error(PRPL_MSG_TOO_MANY_COLUMNS);
                pv_rec_set_mut(record.as.rec, pv_at(headers.as.list, column).as.s, cell);
            }
            ++column;
            if (*p != separator)
                break;
            ++p;
        }
        if (!header) {
            if (column != headers.as.list->len)
                return data_error(PRPL_MSG_MISSING_COLUMNS);
            pv_list_push_mut(rows.as.list, record);
        }
    }
    return headers.as.list->len ? rows : data_error(PRPL_MSG_EXPECTED_A_HEADER);
}

static prpl_val_t pv_std_csv(const char *method, int argc, const prpl_val_t *argv) {
    if (strcmp(method, "parse") == 0 && argc >= 1) {
        prpl_val_t data = pv_text(prpl_rt_strdup(pv_to_str(argv[0])));
        data.tag = PV_CSV;
        return data;
    }
    return pv_null();
}

static prpl_val_t pv_read_table(const char *path) {
    prpl_val_t file = pv_text(path);
    prpl_val_t data = pv_builtin_read(1, &file);
    if (data.tag == PV_ERR)
        return data;
    if (!*data.as.s)
        return data_error(PRPL_MSG_EXPECTED_A_HEADER);
    return data_table_decode(data.as.s, ',');
}
