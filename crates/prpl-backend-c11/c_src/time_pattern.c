/* One scanner serves both directions. Positions count bytes from zero. */
#ifdef PRPL_ZONE_DATA
static const size_t pv_pattern_width[] = {4, 2, 2, 2, 2, 2, 3, 6};
typedef struct {
    int64_t values[8];
    const char *input;
    size_t pos, len;
    prpl_sbuf_t out;
    unsigned mask;
} pv_pattern_t;

static prpl_val_t pv_invalid_position(const char *key, size_t pos, const char *error) {
    char path[48];
    snprintf(path, sizeof(path), "%s[%zu]", key, pos);
    return pv_time_failure(path, error);
}

static prpl_val_t pv_pattern_print(pv_pattern_t *p, size_t index) {
    char buf[32];
    long long value = (long long)p->values[index];
    if (index == 7) {
        if (value % PV_MS_PER_MIN)
            return pv_time_failure("offset", PRPL_MSG_LOSSY_TIME_CONVERSION);
        long long minutes = (value < 0 ? -value : value) / PV_MS_PER_MIN;
        snprintf(buf, sizeof(buf), "%c%02lld:%02lld", value < 0 ? '-' : '+', minutes / 60,
                 minutes % 60);
    } else {
        snprintf(buf, sizeof(buf), "%0*lld", (int)pv_pattern_width[index], value);
    }
    sb_append(&p->out, buf);
    return pv_null();
}

static prpl_val_t pv_pattern_read(pv_pattern_t *p, size_t index) {
    size_t n = pv_pattern_width[index];
    if (p->len - p->pos < n)
        return pv_invalid_position("input", p->pos, PRPL_MSG_TIME_INPUT);
    if (index == 7) {
        if (!pv_parse_tz_ms(p->input + p->pos, n, 0, &p->values[index]))
            return pv_time_failure("offset", PRPL_MSG_TIME_OFFSET);
    } else if (!pv_parse_u_digits(p->input, p->len, p->pos, n, &p->values[index])) {
        return pv_invalid_position("input", p->pos, PRPL_MSG_TIME_INPUT);
    }
    p->pos += n;
    return pv_null();
}

static prpl_val_t pv_pattern_scan(pv_pattern_t *p, const char *fmt) {
    const char *keys = "YmdHMSLz";
    for (size_t i = 0; fmt[i]; ++i) {
        if (fmt[i] == '%' && fmt[i + 1] != '%') {
            const char *key = fmt[i + 1] ? strchr(keys, fmt[i + 1]) : NULL;
            if (!key || (p->mask & (1u << (key - keys))))
                return pv_invalid_position("pattern", i, PRPL_MSG_TIME_PATTERN);
            size_t index = (size_t)(key - keys);
            p->mask |= 1u << index;
            prpl_val_t err = p->input ? pv_pattern_read(p, index) : pv_pattern_print(p, index);
            if (err.tag == PV_ERR)
                return err;
            ++i;
        } else {
            if (fmt[i] == '%')
                ++i;
            if (!p->input)
                sb_append_n(&p->out, fmt + i, 1);
            else if (p->input[p->pos] != fmt[i])
                return pv_invalid_position("input", p->pos, PRPL_MSG_TIME_INPUT);
            else
                ++p->pos;
        }
    }
    if (!p->mask)
        return pv_invalid_position("pattern", 0, PRPL_MSG_TIME_PATTERN);
    if (p->pos != p->len)
        return pv_invalid_position("input", p->pos, PRPL_MSG_TIME_INPUT);
    return pv_null();
}

static prpl_val_t pv_zone_format(int64_t wall, int64_t east, const char *fmt) {
    pv_civil_t d = pv_parts_from_unix_ms(wall);
    pv_pattern_t p = {
        .values = {d.year, d.month, d.day, d.hour, d.minute, d.second, d.millis, east}};
    prpl_val_t err = pv_pattern_scan(&p, fmt);
    return err.tag == PV_ERR ? err : pv_text(p.out.data);
}

static prpl_val_t pv_zone_parse(const char *s, pv_zone_t zone, const char *fmt,
                                const char *policy) {
    if (!pv_valid_policy(policy))
        return pv_time_failure("policy", PRPL_MSG_ZONE_POLICY);
    pv_pattern_t p = {.input = s, .len = strlen(s)};
    prpl_val_t err = pv_pattern_scan(&p, fmt);
    if (err.tag == PV_ERR)
        return err;
    if ((p.mask & 7) != 7)
        return pv_time_failure("pattern", PRPL_MSG_TIME_FIELDS);
    const int64_t *v = p.values;
    if (!v[2] || v[2] > pv_days_in_month(v[0], (int)v[1]))
        return pv_time_failure("date", PRPL_MSG_INVALID_ISO8601_DATE);
    if (v[3] > 23 || v[4] > 59 || v[5] > 59)
        return pv_time_failure("time", PRPL_MSG_TIME_CLOCK);
    int64_t wall = pv_days_from_civil(v[0], (int)v[1], (int)v[2]) * PV_MS_PER_DAY +
                   v[3] * PV_MS_PER_HOUR + v[4] * PV_MS_PER_MIN + v[5] * PV_MS_PER_SEC + v[6];
    if (!(p.mask & 128))
        return pv_zone_resolve(wall, zone, policy);
    int64_t ms = wall - v[7];
    if (ms < 0 || ms >= PV_ZONE_END)
        return pv_time_failure("epoch_ms", PRPL_MSG_ZONE_TIME_RANGE);
    if (pv_zone_east(pv_zone_index(zone, ms)) != v[7])
        return pv_time_failure("offset", PRPL_MSG_TIME_OFFSET);
    return pv_int(ms);
}
#endif
