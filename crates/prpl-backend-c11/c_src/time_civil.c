/* Exact durations and civil values do not require a transition table. */
static prpl_val_t pv_time_failure(const char *path, const char *error) {
    return pv_err_path("ValidationError", error, path);
}

static prpl_val_t pv_time_exact(int64_t value, const char *unit, const char *field) {
    static const struct {
        const char *unit;
        int64_t factor;
    } units[] = {{"ns", -1000000},     {"us", -1000},          {"ms", 1},
                 {"s", PV_MS_PER_SEC}, {"min", PV_MS_PER_MIN}, {"h", PV_MS_PER_HOUR},
                 {"d", PV_MS_PER_DAY}};
    int64_t factor = 0;
    for (size_t i = 0; i < sizeof(units) / sizeof(*units); ++i)
        if (strcmp(unit, units[i].unit) == 0)
            factor = units[i].factor;
    if (!factor)
        return pv_time_failure("unit", PRPL_MSG_TIME_UNIT);
    if (factor < 0 && value % factor)
        return pv_time_failure("value", PRPL_MSG_LOSSY_TIME_CONVERSION);
    if (factor > 0 && (value > INT64_MAX / factor || value < INT64_MIN / factor))
        return pv_time_failure("value", PRPL_MSG_TIME_OVERFLOW);
    int64_t ms = factor < 0 ? value / (-factor) : value * factor;
    prpl_val_t out = pv_rec_new();
    pv_rec_set_mut(out.as.rec, field, pv_int(ms));
    return out;
}

static int pv_plain_shape(const char *s, size_t len) {
    return (len == 8 || (len >= 10 && len <= 12)) && s[2] == ':' && s[5] == ':';
}

static int pv_plain_clock(const char *s, size_t len, int64_t *ms) {
    int64_t h, m, sec, frac = 0;
    if (!pv_plain_shape(s, len))
        return 0;
    if (!pv_parse_u_digits(s, len, 0, 2, &h) || !pv_parse_u_digits(s, len, 3, 2, &m) ||
        !pv_parse_u_digits(s, len, 6, 2, &sec) || h > 23 || m > 59 || sec > 59)
        return 0;
    if (len > 8 && (s[8] != '.' || !pv_parse_u_digits(s, len, 9, len - 9, &frac)))
        return 0;
    *ms = h * PV_MS_PER_HOUR + m * PV_MS_PER_MIN + sec * PV_MS_PER_SEC +
          frac * (len == 10   ? 100
                  : len == 11 ? 10
                              : 1);
    return 1;
}

static prpl_val_t pv_civil_fields(int64_t ms, int date, int clock) {
    pv_civil_t p = pv_parts_from_unix_ms(ms);
    prpl_val_t out = pv_rec_new();
    if (date) {
        pv_rec_set_mut(out.as.rec, "year", pv_int(p.year));
        pv_rec_set_mut(out.as.rec, "month", pv_int(p.month));
        pv_rec_set_mut(out.as.rec, "day", pv_int(p.day));
    }
    if (clock) {
        pv_rec_set_mut(out.as.rec, "hour", pv_int(p.hour));
        pv_rec_set_mut(out.as.rec, "minute", pv_int(p.minute));
        pv_rec_set_mut(out.as.rec, "second", pv_int(p.second));
        pv_rec_set_mut(out.as.rec, "millis", pv_int(p.millis));
    }
    if (date && clock)
        pv_rec_set_mut(out.as.rec, "local_ms", pv_int(ms));
    return out;
}

static prpl_val_t pv_plain_fields(const char *method, const char *s, int date, int clock) {
    const char *sep = date && clock ? strchr(s, 'T') : NULL;
    if (date && clock && !sep)
        return pv_time_failure(method, PRPL_MSG_TIME_INPUT);
    int64_t day = 0, ms = 0;
    if (date && !pv_parse_date_ms(s, sep ? (size_t)(sep - s) : strlen(s), &day))
        return pv_time_failure(method, PRPL_MSG_INVALID_ISO8601_DATE);
    const char *t = sep ? sep + 1 : s;
    if (clock && !pv_plain_clock(t, strlen(t), &ms))
        return pv_time_failure(method, PRPL_MSG_TIME_CLOCK);
    return pv_civil_fields(day + ms, date, clock);
}

#ifdef PRPL_ZONE_DATA
static prpl_val_t pv_zones_call(const char *method, int argc, const prpl_val_t *argv);
#endif

#ifdef PRPL_ZONE_DATA
static inline bool pv_is_zone_method(const char *method) {
    return !strcmp(method, "zoned") || !strcmp(method, "resolve") ||
           !strcmp(method, "add_calendar_days") || !strcmp(method, "format") ||
           !strcmp(method, "parse");
}
#endif

PRPL_STD_INLINE static prpl_val_t pv_time_civil(const char *method, int argc,
                                                const prpl_val_t *argv) {
    if (argc == 2 && !strcmp(method, "instant"))
        return pv_time_exact(argv[0].as.i, pv_to_str(argv[1]), "epoch_ms");
    if (argc == 2 && !strcmp(method, "duration"))
        return pv_time_exact(argv[0].as.i, pv_to_str(argv[1]), "elapsed_ms");
    if (argc == 1 && !strcmp(method, "plain_date"))
        return pv_plain_fields(method, pv_to_str(argv[0]), 1, 0);
    if (argc == 1 && !strcmp(method, "plain_time"))
        return pv_plain_fields(method, pv_to_str(argv[0]), 0, 1);
    if (argc == 1 && !strcmp(method, "plain_datetime"))
        return pv_plain_fields(method, pv_to_str(argv[0]), 1, 1);
#ifdef PRPL_ZONE_DATA
    if (pv_is_zone_method(method))
        return pv_zones_call(method, argc, argv);
#endif
    return pv_null();
}
