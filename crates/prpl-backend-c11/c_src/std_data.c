typedef struct {
    const char *name;
    double factor;
    int8_t m, s, kg, a;
} pv_si_unit_t;

static const pv_si_unit_t PV_SI_UNITS[] = {
    {"kg", 1.0, 0, 0, 1, 0},  {"g", 1e-3, 0, 0, 1, 0},  {"mg", 1e-6, 0, 0, 1, 0},
    {"km", 1e3, 1, 0, 0, 0},  {"cm", 1e-2, 1, 0, 0, 0}, {"mm", 1e-3, 1, 0, 0, 0},
    {"m", 1.0, 1, 0, 0, 0},   {"ms", 1e-3, 0, 1, 0, 0}, {"us", 1e-6, 0, 1, 0, 0},
    {"ns", 1e-9, 0, 1, 0, 0}, {"s", 1.0, 0, 1, 0, 0},   {"A", 1.0, 0, 0, 0, 1},
    {"Hz", 1.0, 0, -1, 0, 0}, {"N", 1.0, 1, -2, 1, 0},  {"J", 1.0, 2, -2, 1, 0},
    {"W", 1.0, 2, -3, 1, 0},
};

static int pv_qty_apply_token(const char *tok, size_t n, int exp, double *scale, int8_t *m,
                              int8_t *s, int8_t *kg, int8_t *a) {
    size_t count = sizeof(PV_SI_UNITS) / sizeof(PV_SI_UNITS[0]);
    for (size_t i = 0; i < count; i++) {
        const pv_si_unit_t *u = &PV_SI_UNITS[i];
        if (strlen(u->name) == n && memcmp(tok, u->name, n) == 0) {
            if (u->factor != 1.0)
                *scale *= pow(u->factor, (double)exp);
            *m = (int8_t)(*m + u->m * exp);
            *s = (int8_t)(*s + u->s * exp);
            *kg = (int8_t)(*kg + u->kg * exp);
            *a = (int8_t)(*a + u->a * exp);
            return 1;
        }
    }
    return 0;
}

static prpl_val_t pv_qty_parse(double v, const char *u) {
    int8_t m = 0, s = 0, kg = 0, a = 0, rad = 0;
    double scale = 1.0;
    const char *p = u ? u : "";
    int sign = 1;
    while (*p) {
        if (*p == ' ' || *p == '*') {
            p++;
            continue;
        }
        if (*p == '/') {
            sign = -1;
            p++;
            continue;
        }
        const char *start = p;
        while ((*p >= 'a' && *p <= 'z') || (*p >= 'A' && *p <= 'Z') || *p == '_')
            p++;
        size_t n = (size_t)(p - start);
        if (n == 0) {
            p++;
            continue;
        }
        int exp = 1;
        if (*p == '^') {
            p++;
            exp = (int)strtol(p, (char **)&p, 10);
        }
        if (n == 3 && memcmp(start, "rad", 3) == 0)
            rad = (int8_t)(rad + sign * exp);
        else
            pv_qty_apply_token(start, n, sign * exp, &scale, &m, &s, &kg, &a);
    }
    return pv_qty(v * scale, m, s, kg, a, rad);
}

/* Compare without rounding the integer or converting an out-of-range double. */
static int pv_compare_int_float(int64_t value, double bound) {
    if (isnan(bound))
        return 0;
    if (bound >= 0x1p63)
        return -1;
    if (bound < -0x1p63)
        return 1;
    int64_t whole = (int64_t)bound;
    if (value != whole)
        return (value > whole) - (value < whole);
    return ((double)whole > bound) - ((double)whole < bound);
}

static bool pv_numeric_less(prpl_val_t left, prpl_val_t right) {
    if (left.tag == PV_INT && right.tag == PV_FLOAT)
        return pv_compare_int_float(left.as.i, right.as.f) < 0;
    if (left.tag == PV_FLOAT && right.tag == PV_INT)
        return pv_compare_int_float(right.as.i, left.as.f) > 0;
    return pv_cmp_raw(left, right) < 0;
}

static prpl_val_t pv_range_measure(prpl_val_t value) {
    if (value.tag == PV_TEXT)
        return pv_int((int64_t)pv_text_scalars(value));
    if (value.tag == PV_LIST && value.as.list)
        return pv_int(value.as.list->len);
    return value;
}

static bool pv_in_range(prpl_val_t value, prpl_val_t lo, prpl_val_t hi) {
    value = pv_range_measure(value);
    if (value.tag != PV_INT && value.tag != PV_FLOAT)
        return true;
    if (value.tag == PV_FLOAT && !isfinite(value.as.f))
        return false;
    if (value.tag == PV_INT && lo.tag != PV_FLOAT && hi.tag != PV_FLOAT)
        return prpl_i64_in_range(value.as.i, lo.tag == PV_INT, lo.tag == PV_INT ? lo.as.i : 0,
                                 hi.tag == PV_INT, hi.tag == PV_INT ? hi.as.i : 0);
    return !(lo.tag != PV_NULL && pv_numeric_less(value, lo)) &&
           !(hi.tag != PV_NULL && pv_numeric_less(hi, value));
}

static prpl_val_t pv_check_range(prpl_val_t value, prpl_tag_t expected, prpl_val_t lo,
                                 prpl_val_t hi, const char *message, int line) {
    if (value.tag != expected)
        prpl_fault(PRPL_CODE_F005, PRPL_MSG_TYPED_VALUE, line);
    else if (!pv_in_range(value, lo, hi))
        prpl_fault(PRPL_CODE_F005, message, line);
    return value;
}

static prpl_val_t pv_check_val_limits(prpl_val_t value, prpl_val_t lo, prpl_val_t hi,
                                      const char *message, const char *path) {
    if (pv_in_range(value, lo, hi))
        return value;
    return pv_err_path("ValidationError", message, path);
}

static bool pv_rec_has_all(prpl_val_t v, int nkeys, const char *const *keys) {
    if (v.tag != PV_REC || !v.as.rec)
        return false;
    for (int i = 0; i < nkeys; ++i) {
        if (!pv_record_lookup(v.as.rec, keys[i]))
            return false;
    }
    return true;
}

static prpl_val_t pv_prefix_error(prpl_val_t error, const char *prefix) {
    prpl_sbuf_t path = {0};
    sb_append(&path, prefix);
    if (*error.as.err->path) {
        if (*error.as.err->path != '[')
            sb_append(&path, ".");
        sb_append(&path, error.as.err->path);
    }
    return pv_err_path(error.as.err->kind, error.as.err->msg, path.data);
}

static prpl_val_t pv_index_error(prpl_val_t error, int64_t index) {
    char row[32];
    snprintf(row, sizeof(row), "[%" PRId64 "]", index);
    return pv_prefix_error(error, row);
}

static void pv_json_skip_ws(const char **p) {
    while (**p == ' ' || **p == '\t' || **p == '\n' || **p == '\r')
        (*p)++;
}

static bool pv_json_hex4(const char **cursor, unsigned *n) {
    unsigned code = 0;
    for (unsigned i = 0; i < 4; ++i) {
        char c = **cursor;
        unsigned digit;
        if (c >= '0' && c <= '9')
            digit = (unsigned)(c - '0');
        else if (c >= 'A' && c <= 'F')
            digit = 10u + (unsigned)(c - 'A');
        else if (c >= 'a' && c <= 'f')
            digit = 10u + (unsigned)(c - 'a');
        else
            return false;
        ++*cursor;
        code = code * 16 + digit;
    }
    *n = code;
    return true;
}

static bool pv_json_codepoint(const char **cursor, unsigned *code) {
    if (!pv_json_hex4(cursor, code))
        return false;
    if (*code >= 0xd800 && *code < 0xdc00) {
        if (strncmp(*cursor, "\\u", 2))
            return false;
        *cursor += 2;
        unsigned low;
        if (!pv_json_hex4(cursor, &low) || low < 0xdc00 || low > 0xdfff)
            return false;
        *code = 0x10000 + (*code - 0xd800) * 1024 + (low - 0xdc00);
    }
    return *code < 0xdc00 || *code > 0xdfff;
}

static void pv_json_utf8(prpl_sbuf_t *out, unsigned code) {
    unsigned char bytes[4];
    size_t n = 0;
    if (code < 0x80)
        bytes[n++] = (unsigned char)code;
    else {
        if (code >= 0x10000) {
            bytes[n++] = (unsigned char)(0xf0 | (code >> 18));
            bytes[n++] = (unsigned char)(0x80 | ((code >> 12) & 63));
        } else if (code >= 0x800)
            bytes[n++] = (unsigned char)(0xe0 | (code >> 12));
        else
            bytes[n++] = (unsigned char)(0xc0 | (code >> 6));
        if (code >= 0x800)
            bytes[n++] = (unsigned char)(0x80 | ((code >> 6) & 63));
        bytes[n++] = (unsigned char)(0x80 | (code & 63));
    }
    sb_append_n(out, (const char *)bytes, n);
}

/* Passing a null buffer validates skipped strings without allocating. */
static bool pv_json_string(const char **p, prpl_sbuf_t *out) {
    if (**p != '"')
        return false;
    ++*p;
    const char *start = *p;
    while (**p != '"') {
        if ((unsigned char)**p < 0x20)
            return false;
        if (**p != '\\') {
            ++*p;
            continue;
        }
        if (out)
            sb_append_n(out, start, (size_t)(*p - start));
        ++*p;
        if (!**p)
            return false;
        char escape = *(*p)++;
        if (escape == 'u') {
            unsigned code;
            if (!pv_json_codepoint(p, &code))
                return false;
            if (out)
                pv_json_utf8(out, code);
        } else {
            const char *symbols = "\"\\/bfnrt";
            const char *found = strchr(symbols, escape);
            if (!found)
                return false;
            if (out)
                sb_append_n(out, &"\"\\/\b\f\n\r\t"[found - symbols], 1);
        }
        start = *p;
    }
    if (out)
        sb_append_n(out, start, (size_t)(*p - start));
    ++*p;
    return true;
}

static char *pv_json_parse_str(const char **p, size_t *bytes) {
    prpl_sbuf_t out = {0};
    if (!pv_json_string(p, &out))
        return NULL;
    *bytes = out.len;
    return out.data ? out.data : prpl_rt_strdup("");
}

#define PRPL_JSON_MAX_DEPTH 128

static bool pv_json_skip_str(const char **p) { return pv_json_string(p, NULL); }

static bool pv_json_digit(char c) { return c >= '0' && c <= '9'; }

static bool pv_json_number(const char **p, bool *fractional) {
    if (**p == '-')
        ++*p;
    if (!pv_json_digit(**p))
        return false;
    if (**p == '0')
        ++*p;
    else
        while (pv_json_digit(**p))
            ++*p;
    if (**p == '.') {
        *fractional = true;
        ++*p;
        if (!pv_json_digit(**p))
            return false;
        while (pv_json_digit(**p))
            ++*p;
    }
    if (**p == 'e' || **p == 'E') {
        *fractional = true;
        ++*p;
        if (**p == '+' || **p == '-')
            ++*p;
        if (!pv_json_digit(**p))
            return false;
        while (pv_json_digit(**p))
            ++*p;
    }
    return true;
}

static bool pv_json_skip_val(const char **p, int depth);

static bool pv_json_consume(const char **p, char expected) {
    pv_json_skip_ws(p);
    if (**p != expected)
        return false;
    ++*p;
    return true;
}

static bool pv_json_skip_container(const char **p, int depth, char close) {
    ++*p;
    if (pv_json_consume(p, close))
        return true;
    do {
        pv_json_skip_ws(p);
        if (close == '}' && (!pv_json_skip_str(p) || !pv_json_consume(p, ':')))
            return false;
        if (!pv_json_skip_val(p, depth + 1))
            return false;
    } while (pv_json_consume(p, ','));
    return pv_json_consume(p, close);
}

static bool pv_json_keyword(const char **p, const char *word, size_t size) {
    if (strncmp(*p, word, size))
        return false;
    *p += size;
    return true;
}

static bool pv_json_skip_val(const char **p, int depth) {
    if (depth > PRPL_JSON_MAX_DEPTH)
        return false;
    pv_json_skip_ws(p);
    switch (**p) {
    case '"':
        return pv_json_skip_str(p);
    case '{':
        return pv_json_skip_container(p, depth, '}');
    case '[':
        return pv_json_skip_container(p, depth, ']');
    case 't':
        return pv_json_keyword(p, "true", 4);
    case 'f':
        return pv_json_keyword(p, "false", 5);
    case 'n':
        return pv_json_keyword(p, "null", 4);
    default: {
        const char *start = *p;
        bool fractional = false;
        if (!pv_json_number(p, &fractional))
            return false;
        return pv_json_decimal_fits(start, *p, fractional);
    }
    }
}

static prpl_val_t pv_json_parse_val_depth(const char **p, int depth);

static int pv_projected_position(const char *key, size_t len, const char *const *names, int count,
                                 const int *order) {
    int lo = 0;
    while (lo < count) {
        int mid = lo + (count - lo) / 2;
        const char *name = names[order[mid]];
        size_t size = strlen(name);
        int cmp = memcmp(key, name, len < size ? len : size);
        if (!cmp && len == size)
            return order[mid];
        if (cmp < 0 || (!cmp && len < size))
            count = mid;
        else
            lo = mid + 1;
    }
    return -1;
}

static const char *pv_json_projected_key(const char **cursor, const char *const *names, int nfields,
                                         const int *order, int *index) {
    const char *p = *cursor;
    if (*p != '"')
        return PRPL_MSG_INVALID_JSON_KEY;
    const char *kstart = p + 1;
    const char *kscan = kstart;
    bool k_esc = false;
    while (*kscan && *kscan != '"') {
        if ((unsigned char)*kscan < 0x20)
            return PRPL_MSG_INVALID_JSON_OBJECT_KEY;
        if (*kscan == '\\' && kscan[1]) {
            k_esc = true;
            kscan += 2;
        } else
            kscan++;
    }
    if (*kscan != '"')
        return PRPL_MSG_UNTERMINATED_JSON_KEY;
    size_t klen = (size_t)(kscan - kstart);
    if (k_esc) {
        kstart = pv_json_parse_str(cursor, &klen);
        if (!kstart)
            return PRPL_MSG_INVALID_JSON_KEY;
    } else {
        *cursor = kscan + 1;
    }
    *index = pv_projected_position(kstart, klen, names, nfields, order);
    return NULL;
}

static prpl_val_t pv_project_record(prpl_val_t value, int nfields, const char *const *names) {
    prpl_val_t rec = pv_rec_new();
    for (int i = 0; i < nfields; ++i) {
        const prpl_val_t *field = pv_record_lookup(value.as.rec, names[i]);
        if (field)
            pv_rec_set_mut(rec.as.rec, names[i], *field);
    }
    return rec;
}

static prpl_val_t pv_json_project_field(const char **p, prpl_val_t rec, int index,
                                        const char *const *names) {
    if (index < 0)
        return pv_json_skip_val(p, 1) ? rec
                                      : pv_err("ValidationError", PRPL_MSG_INVALID_JSON_VALUE);
    prpl_val_t field = pv_json_parse_val_depth(p, 1);
    if (field.tag == PV_ERR)
        return field;
    pv_rec_set_mut(rec.as.rec, names[index], field);
    return rec;
}

static bool pv_json_source_text(prpl_val_t v) {
    return v.tag == PV_TEXT && v.as.s && v.origin != PRPL_JSON_STRING && !pv_contains_zero(v);
}

/* Single-pass zero-DOM JSON schema projection parser (`Task 16.2`):
 * scans a JSON object once, compares raw key slices against `names[0..nfields]`,
 * parses ONLY requested schema fields, and skips unreferenced fields with zero allocations. */
static prpl_val_t pv_json_extract_fields(prpl_val_t v, int nfields, const char *const *names,
                                         const int *order) {
    if (v.tag == PV_ERR)
        return v;
    if (v.tag == PV_REC)
        return pv_project_record(v, nfields, names);
    if (!pv_json_source_text(v))
        return pv_err("ValidationError", PRPL_MSG_EXPECTED_JSON_TEXT);
    const char *p = v.as.s;
    pv_json_skip_ws(&p);
    if (*p != '{')
        return pv_err("ValidationError", PRPL_MSG_EXPECTED_JSON_OBJECT);
    p++;
    prpl_val_t rec = pv_rec_new();
    pv_json_skip_ws(&p);
    if (*p == '}') {
        ++p;
        pv_json_skip_ws(&p);
        return *p ? pv_err("ValidationError", PRPL_MSG_TRAILING_JSON) : rec;
    }
    while (*p) {
        pv_json_skip_ws(&p);
        int match_idx;
        const char *error = pv_json_projected_key(&p, names, nfields, order, &match_idx);
        if (error)
            return pv_err("ValidationError", error);
        pv_json_skip_ws(&p);
        if (*p != ':')
            return pv_err("ValidationError", PRPL_MSG_EXPECTED_COLON);
        p++;
        prpl_val_t result = pv_json_project_field(&p, rec, match_idx, names);
        if (result.tag == PV_ERR)
            return result;
        pv_json_skip_ws(&p);
        if (*p == ',') {
            p++;
            continue;
        }
        if (*p == '}') {
            ++p;
            pv_json_skip_ws(&p);
            return *p ? pv_err("ValidationError", PRPL_MSG_TRAILING_JSON) : rec;
        }
        return pv_err("ValidationError", PRPL_MSG_EXPECTED_OBJECT_END);
    }
    return pv_err("ValidationError", PRPL_MSG_UNTERMINATED_JSON_OBJECT);
}

static prpl_val_t pv_json_parse_object(const char **p, int depth) {
    (*p)++;
    prpl_val_t rec = pv_rec_new();
    pv_json_skip_ws(p);
    if (**p == '}') {
        (*p)++;
        return rec;
    }
    while (**p) {
        pv_json_skip_ws(p);
        size_t key_bytes;
        char *k = pv_json_parse_str(p, &key_bytes);
        if (!k)
            return pv_err("ValidationError", PRPL_MSG_INVALID_JSON_KEY);
        pv_json_skip_ws(p);
        if (**p != ':')
            return pv_err("ValidationError", PRPL_MSG_EXPECTED_COLON);
        (*p)++;
        prpl_val_t v = pv_json_parse_val_depth(p, depth + 1);
        if (v.tag == PV_ERR)
            return v;
        pv_rec_set_mut_n(rec.as.rec, k, key_bytes, v);
        pv_json_skip_ws(p);
        if (**p == ',') {
            (*p)++;
            continue;
        }
        if (**p == '}') {
            (*p)++;
            return rec;
        }
        return pv_err("ValidationError", PRPL_MSG_EXPECTED_OBJECT_END);
    }
    return pv_err("ValidationError", PRPL_MSG_UNTERMINATED_JSON_OBJECT);
}

static prpl_val_t pv_json_parse_array(const char **p, int depth) {
    (*p)++;
    prpl_val_t lst = pv_list_new();
    pv_json_skip_ws(p);
    if (**p == ']') {
        (*p)++;
        return lst;
    }
    while (**p) {
        prpl_val_t item = pv_json_parse_val_depth(p, depth + 1);
        if (item.tag == PV_ERR)
            return item;
        pv_list_push_mut(lst.as.list, item);
        pv_json_skip_ws(p);
        if (**p == ',') {
            (*p)++;
            continue;
        }
        if (**p == ']') {
            (*p)++;
            return lst;
        }
        return pv_err("ValidationError", PRPL_MSG_EXPECTED_ARRAY_END);
    }
    return pv_err("ValidationError", PRPL_MSG_UNTERMINATED_JSON_ARRAY);
}

static prpl_val_t pv_json_numeric_value(const char **p) {
    const char *start = *p;
    bool fractional = false;
    if (!pv_json_number(p, &fractional))
        return pv_err("ValidationError", PRPL_MSG_INVALID_NUMBER);
    if (!fractional) {
        /* A signed 64-bit decimal needs at most 20 bytes, including its sign. */
        size_t length = (size_t)(*p - start);
        if (length <= 20) {
            prpl_val_t integer = pv_json_integer(start, length);
            if (integer.tag == PV_INT || integer.tag == PV_UINT || integer.tag == PV_FLOAT)
                return integer;
        }
    }
    double n = pv_json_decimal(start, *p);
    return (n - n) == 0.0 ? pv_float(n) : pv_err("ValidationError", PRPL_MSG_NUMBER_OUT_OF_RANGE);
}

static prpl_val_t pv_json_parse_val_depth(const char **p, int depth) {
    if (depth > PRPL_JSON_MAX_DEPTH) {
        return pv_err("ValidationError", PRPL_MSG_JSON_NESTING_DEPTH_EXCEEDED);
    }
    pv_json_skip_ws(p);
    if (**p == '{')
        return pv_json_parse_object(p, depth);
    if (**p == '[')
        return pv_json_parse_array(p, depth);
    if (**p == '"') {
        size_t bytes;
        char *s = pv_json_parse_str(p, &bytes);
        if (!s)
            return pv_err("ValidationError", PRPL_MSG_INVALID_JSON_STRING);
        prpl_val_t token = pv_text_n(s, bytes);
        token.origin = PRPL_JSON_STRING;
        return token;
    }
    if (strncmp(*p, "true", 4) == 0) {
        *p += 4;
        return pv_bool(true);
    }
    if (strncmp(*p, "false", 5) == 0) {
        *p += 5;
        return pv_bool(false);
    }
    if (strncmp(*p, "null", 4) == 0) {
        *p += 4;
        return pv_null();
    }
    if (**p == '-' || pv_json_digit(**p))
        return pv_json_numeric_value(p);
    return pv_err("ValidationError", PRPL_MSG_INVALID_JSON);
}

static prpl_val_t data_table_decode(const char *p, char separator);

static prpl_val_t pv_schema_fields(prpl_val_t v, const char *type, int n, const char *const *names,
                                   const int *order) {
    if (v.tag == PV_REC && v.as.rec->wire_type && !strcmp(v.as.rec->wire_type, type)) {
        v.as.rec->wire_type = NULL;
        return v;
    }
    return pv_json_extract_fields(v, n, names, order);
}

static prpl_val_t pv_parse_json(prpl_val_t v) {
    if (v.tag == PV_CSV)
        return data_table_decode(v.as.s, ',');
    if (v.tag == PV_ERR)
        return v;
    if (v.tag == PV_REC || v.tag == PV_LIST)
        return v;
    if (!pv_json_source_text(v))
        return pv_err("ValidationError", PRPL_MSG_EXPECTED_JSON_TEXT);
    const char *p = v.as.s;
    prpl_val_t result = pv_json_parse_val_depth(&p, 0);
    if (result.tag == PV_ERR)
        return result;
    pv_json_skip_ws(&p);
    return *p ? pv_err("ValidationError", PRPL_MSG_TRAILING_JSON) : result;
}

// Decode document scalars before testing a null or primitive type. Structured
// documents retain the schema projection path, which skips unrequested fields.
static prpl_val_t pv_validation_input(prpl_val_t v) {
    if (v.tag == PV_TEXT && v.origin == PRPL_JSON_SOURCE) {
        const char *p = v.as.s;
        pv_json_skip_ws(&p);
        if (*p != '{' && *p != '[')
            return pv_parse_json(v);
    }
    return v;
}

/* Structured inputs are decoded once, before choosing a union member. */
static prpl_val_t pv_union_input(prpl_val_t v) {
    if (v.tag == PV_CSV)
        return pv_parse_json(v);
    if (v.tag == PV_TEXT && v.origin != PRPL_JSON_STRING) {
        const char *p = v.as.s;
        pv_json_skip_ws(&p);
        if (*p == '{' || *p == '[')
            return pv_parse_json(v);
    }
    return v;
}

static prpl_val_t pv_ring_create(prpl_val_t capacity, int line) {
    int64_t cap = capacity.tag == PV_INT ? capacity.as.i : 0;
    if (cap <= 0)
        prpl_fault(PRPL_CODE_F005, PRPL_MSG_RING_CAPACITY_MUST_BE_POSITIVE, line);
    if ((uint64_t)cap > (uint64_t)(SIZE_MAX / sizeof(prpl_val_t))) {
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_RING_CAPACITY_OVERFLOW, line);
        return pv_null();
    }
    prpl_vring_t *r = (prpl_vring_t *)prpl_rt_alloc(sizeof(prpl_vring_t));
    r->depth = prpl_depth;
    prpl_ring_storage(r, cap);
    r->head = 0;
    r->len = 0;
    prpl_val_t out;
    memset(&out, 0, sizeof(out));
    out.tag = PV_RING;
    out.as.ring = r;
    return out;
}

static prpl_val_t pv_queue_push(prpl_val_t target, prpl_val_t value, bool keep_evicted) {
    if (target.tag != PV_RING || !target.as.ring)
        return pv_null();
    prpl_vring_t *r = target.as.ring;
    prpl_ring_write(r);
    int64_t index = (r->head + r->len) % r->cap;
    prpl_val_t old = pv_null();
    if (keep_evicted && r->len == r->cap)
        old = prpl_promote(r->slots[index]);
    r->slots[index] = pv_store_owned(&r->storage[index], value);
    if (r->len == r->cap)
        r->head = (r->head + 1) % r->cap;
    else
        ++r->len;
    PRPL_OBSERVE_STORAGE(push, index, r->len);
    return old;
}

static prpl_val_t pv_std_queue(const char *method, int argc, const prpl_val_t *argv, int line) {
    if (strcmp(method, "ring") == 0 && argc >= 1) {
        return pv_ring_create(argv[0], line);
    }
    if (argc < 1 || argv[0].tag != PV_RING || !argv[0].as.ring)
        return pv_null();
    prpl_vring_t *r = argv[0].as.ring;
    if (strcmp(method, "push") == 0 && argc >= 2)
        return pv_queue_push(argv[0], argv[1], true);
    if (strcmp(method, "pop") == 0) {
        if (r->len == 0)
            return pv_null();
        prpl_ring_write(r);
        prpl_val_t item = prpl_promote(r->slots[r->head]);
        prpl_owner_reset(&r->storage[r->head]);
        r->slots[r->head] = pv_null();
        PRPL_OBSERVE_STORAGE(pop, r->head, r->len - 1);
        r->head = (r->head + 1) % r->cap;
        r->len--;
        return item;
    }
    if (strcmp(method, "items") == 0) {
        prpl_val_t out = pv_list_new();
        for (int64_t i = 0; i < r->len; ++i) {
            pv_list_push_mut(out.as.list, prpl_promote(r->slots[(r->head + i) % r->cap]));
        }
        return out;
    }
    if (strcmp(method, "len") == 0)
        return pv_int(r->len);
    return pv_null();
}

static prpl_val_t pv_std_html(const char *method, int argc, const prpl_val_t *argv) {
    if (strcmp(method, "escape") == 0 && argc >= 1) {
        const char *s = pv_to_str(argv[0]);
        prpl_sbuf_t sb = {NULL, 0, 0};
        for (const char *p = s; *p; ++p) {
            if (*p == '&')
                sb_append(&sb, "&amp;");
            else if (*p == '<')
                sb_append(&sb, "&lt;");
            else if (*p == '>')
                sb_append(&sb, "&gt;");
            else if (*p == '"')
                sb_append(&sb, "&quot;");
            else if (*p == '\'')
                sb_append(&sb, "&#x27;");
            else
                sb_append_n(&sb, p, 1);
        }
        return pv_text(sb.data ? sb.data : "");
    }
    return pv_null();
}

static prpl_val_t pv_text_digest(const char *text, size_t size);

/* Call sites name one method. Fold both switches so byte operations need no case tables. */
PRPL_INLINE prpl_val_t pv_std_text_transform(const char *method, int argc, const prpl_val_t *argv,
                                             prpl_val_t s) {
    if (strcmp(method, "url_encode") == 0)
        return pv_text_url_encode(s.as.s, pv_text_bytes(s));
    if (strcmp(method, "shell_escape") == 0)
        return pv_text_shell_escape(s.as.s, pv_text_bytes(s));
    if (strcmp(method, "regex_escape") == 0)
        return pv_text_regex_escape(s.as.s, pv_text_bytes(s));
    pv_method_args call = {s, argc - 1, argv + 1, 0};
    if (!strcmp(method, "trim"))
        return pv_member_text_trim(&call);
    if (!strcmp(method, "upper"))
        return pv_member_text_upper(&call);
    if (!strcmp(method, "lower"))
        return pv_member_text_lower(&call);
    if (!strcmp(method, "split"))
        return pv_member_text_split(&call);
    if (!strcmp(method, "replace"))
        return pv_member_text_replace(&call);
    if (!strcmp(method, "contains"))
        return pv_member_text_contains(&call);
    if (!strcmp(method, "starts_with"))
        return pv_member_text_starts_with(&call);
    if (!strcmp(method, "ends_with"))
        return pv_member_text_ends_with(&call);
    if (!strcmp(method, "slice"))
        return pv_member_text_slice(&call);
    return pv_null();
}

PRPL_INLINE prpl_val_t pv_std_text(const char *method, int argc, const prpl_val_t *argv) {
    if (argc < 1)
        return pv_null();
    if (strcmp(method, "fmt") == 0)
        return pv_format_with_spec(argv[0], argc >= 2 ? pv_to_str(argv[1]) : "");
    if (strcmp(method, "join") == 0) {
        prpl_val_t sep = argc >= 2 ? argv[1] : pv_text("");
        return pv_method(&(pv_method_args){argv[0], 1, &sep, 0}, "join", pv_member_list_join, NULL);
    }
    prpl_val_t s = argv[0].tag == PV_TEXT ? argv[0] : pv_text(pv_to_str(argv[0]));
    if (!strcmp(method, "sha256"))
        return pv_text_digest(s.as.s, pv_text_bytes(s));
    if (strcmp(method, "byte_len") == 0) {
        return pv_int((int64_t)pv_text_bytes(s));
    }
    if (strcmp(method, "byte_at") == 0 && argc >= 2) {
        int64_t index = argv[1].tag == PV_INT ? argv[1].as.i : -1;
        return pv_int(prpl_utext_byte_at(pv_text_view(s), index));
    }
    return pv_std_text_transform(method, argc, argv, s);
}

static int pv_cmp_f64_total(const void *a, const void *b) {
    double da = *(const double *)a;
    double db = *(const double *)b;
    bool na = (da != da);
    bool nb = (db != db);
    if (na && nb)
        return 0;
    if (na)
        return 1;
    if (nb)
        return -1;
    if (da == 0.0 && db == 0.0) {
        uint64_t left, right;
        memcpy(&left, &da, sizeof(left));
        memcpy(&right, &db, sizeof(right));
        return (int)(right >> 63) - (int)(left >> 63);
    }
    return (da < db) ? -1 : ((da > db) ? 1 : 0);
}

// Preserve the low bit for tiny inputs and avoid overflow near the largest exponent.
static double pv_stats_midpoint(double a, double b) {
    double x = a < 0.0 ? -a : a, y = b < 0.0 ? -b : b;
    if (x <= 0x1.fffffffffffffp1022 && y <= 0x1.fffffffffffffp1022)
        return (a + b) * 0.5;
    if (x < 0x1p-1021)
        return a + b * 0.5;
    if (y < 0x1p-1021)
        return a * 0.5 + b;
    return a * 0.5 + b * 0.5;
}

static prpl_val_t pv_std_stats(const char *method, int argc, const prpl_val_t *argv) {
    if (argc < 1 || argv[0].tag != PV_LIST || !argv[0].as.list || argv[0].as.list->len == 0) {
        return pv_null();
    }
    int64_t n = argv[0].as.list->len;
    double *fs = (double *)prpl_rt_alloc((size_t)n * sizeof(double));
    for (int64_t i = 0; i < n; ++i) {
        prpl_val_t it = pv_at(argv[0].as.list, i);
        fs[i] = (it.tag == PV_FLOAT) ? it.as.f : ((it.tag == PV_INT) ? (double)it.as.i : 0.0);
    }
    if (strcmp(method, "mean") == 0) {
        return pv_float(pv_tree_sum_f64(fs, n) / (double)n);
    }
    if (strcmp(method, "median") == 0) {
        qsort(fs, (size_t)n, sizeof(double), pv_cmp_f64_total);
        int64_t mid = n / 2;
        if ((n % 2) == 1)
            return pv_float(fs[mid]);
        return pv_float(pv_stats_midpoint(fs[mid - 1], fs[mid]));
    }
    if (strcmp(method, "variance") == 0 || strcmp(method, "stddev") == 0) {
        double m = pv_tree_sum_f64(fs, n) / (double)n;
        double *sq = (double *)prpl_rt_alloc((size_t)n * sizeof(double));
        for (int64_t i = 0; i < n; ++i) {
            double d = fs[i] - m;
            sq[i] = d * d;
        }
        double var = pv_tree_sum_f64(sq, n) / (double)n;
        return pv_float(strcmp(method, "stddev") == 0 ? sqrt(var) : var);
    }
    return pv_null();
}

/* A log filters keys as it serializes. Ordinary JSON and the caller's
 * records share no mutable state with this operation. */
typedef bool (*prpl_json_filter)(const char *key, size_t bytes);
static void pv_json_fmt_value(prpl_sbuf_t *sb, prpl_val_t v, prpl_json_filter redact);

static void pv_json_fmt_into(prpl_sbuf_t *sb, prpl_val_t v) { pv_json_fmt_value(sb, v, NULL); }

static void pv_json_fmt_string(prpl_sbuf_t *sb, prpl_val_t v) {
    sb_append_n(sb, "\"", 1);
    const char *text = v.as.s ? v.as.s : "";
    size_t size = v.tag == PV_TEXT ? pv_text_bytes(v) : strlen(text);
    for (const char *p = text; p < text + size; ++p) {
        if (*p == '"')
            sb_append(sb, "\\\"");
        else if (*p == '\\')
            sb_append(sb, "\\\\");
        else if (*p == '\n')
            sb_append(sb, "\\n");
        else if (*p == '\r')
            sb_append(sb, "\\r");
        else if (*p == '\t')
            sb_append(sb, "\\t");
        else if ((unsigned char)*p < 0x20) {
            char escaped[7];
            snprintf(escaped, sizeof(escaped), "\\u%04x", (unsigned)(unsigned char)*p);
            sb_append(sb, escaped);
        } else
            sb_append_n(sb, p, 1);
    }
    sb_append_n(sb, "\"", 1);
}

static void pv_json_fmt_array(prpl_sbuf_t *sb, prpl_val_t v, prpl_json_filter redact) {
    sb_append_n(sb, "[", 1);
    if (v.as.list) {
        for (int64_t i = 0; i < v.as.list->len; ++i) {
            if (i > 0)
                sb_append_n(sb, ",", 1);
            pv_json_fmt_value(sb, pv_at(v.as.list, i), redact);
        }
    }
    sb_append_n(sb, "]", 1);
}

static void pv_json_fmt_object(prpl_sbuf_t *sb, prpl_val_t v, prpl_json_filter redact) {
    sb_append_n(sb, "{", 1);
    if (v.as.rec) {
        for (int64_t i = 0; i < v.as.rec->len; ++i) {
            if (i > 0)
                sb_append_n(sb, ",", 1);
            const char *key = v.as.rec->entries[i].key;
            size_t bytes = pv_map_key_size(v.as.rec, (size_t)i);
            pv_json_fmt_string(sb, pv_text_n(key, bytes));
            sb_append_n(sb, ":", 1);
            if (redact && redact(key, bytes))
                pv_json_fmt_string(sb, pv_text(PRPL_REDACTED_LOG_VALUE));
            else
                pv_json_fmt_value(sb, v.as.rec->entries[i].val, redact);
        }
    }
    sb_append_n(sb, "}", 1);
}

static void pv_json_fmt_value(prpl_sbuf_t *sb, prpl_val_t v, prpl_json_filter redact) {
    switch (v.tag) {
    case PV_NULL:
        sb_append(sb, "null");
        break;
    case PV_BOOL:
        sb_append(sb, pv_bool_text(v.as.b));
        break;
    case PV_WORD:
    case PV_UINT:
    case PV_INT:
        pv_fmt_into(sb, v, false);
        break;
    case PV_DECIMAL:
        pv_json_fmt_string(sb, v);
        break;
    case PV_FLOAT: {
        char buf[330];
        if (isnan(v.as.f) || isinf(v.as.f))
            sb_append(sb, "null");
        else {
            pv_render_digits(v.as.f, true, buf);
            sb_append(sb, buf);
        }
        break;
    }
    case PV_TEXT:
        pv_json_fmt_string(sb, v);
        break;
    case PV_LIST:
        pv_json_fmt_array(sb, v, redact);
        break;
    case PV_REC:
        pv_json_fmt_object(sb, v, redact);
        break;
    default:
        sb_append(sb, "null");
        break;
    }
}

static prpl_val_t pv_std_json(const char *method, int argc, const prpl_val_t *argv) {
    if (argc >= 1 && (!strcmp(method, "parse") || !strcmp(method, "decode"))) {
        prpl_val_t raw = argv[0].tag == PV_TEXT ? argv[0] : pv_text(pv_to_str(argv[0]));
        if (pv_contains_zero(raw))
            return pv_err("ValidationError", PRPL_MSG_INVALID_JSON_DOCUMENT);
        raw.origin = PRPL_JSON_SOURCE;
        if (!strcmp(method, "decode"))
            return pv_parse_json(raw);
        const char *p = raw.as.s;
        if (!pv_json_skip_val(&p, 0))
            return pv_err("ValidationError", PRPL_MSG_INVALID_JSON_DOCUMENT);
        pv_json_skip_ws(&p);
        if (*p)
            return pv_err("ValidationError", PRPL_MSG_INVALID_JSON_DOCUMENT);
        return raw;
    }
    if (strcmp(method, "format") == 0 && argc >= 1) {
        prpl_sbuf_t sb = {NULL, 0, 0};
        pv_json_fmt_into(&sb, argv[0]);
        return pv_text(sb.data ? sb.data : "null");
    }
    return pv_null();
}
