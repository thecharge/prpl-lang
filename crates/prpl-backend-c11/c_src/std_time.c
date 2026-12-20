/* Pure-MIT ISO C11 std/time runtime: O(1) Hinnant civil calendar, RFC 3339 / ISO 8601,
 * duration arithmetic, and separated monotonic vs UTC wall-clock accessors. */

#define PV_MS_PER_SEC 1000LL
#define PV_MS_PER_MIN (60LL * PV_MS_PER_SEC)
#define PV_MS_PER_HOUR (60LL * PV_MS_PER_MIN)
#define PV_MS_PER_DAY (24LL * PV_MS_PER_HOUR)

typedef struct {
    int64_t year;
    int month, day, hour, minute, second, millis;
} pv_civil_t;

static int pv_is_leap_year(int64_t y) { return (y % 4 == 0 && y % 100 != 0) || (y % 400 == 0); }

static int pv_days_in_month(int64_t y, int m) {
    static const int dim[12] = {31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31};
    if (m < 1 || m > 12)
        return 0;
    if (m == 2 && pv_is_leap_year(y))
        return 29;
    return dim[m - 1];
}

static int64_t pv_div_floor(int64_t a, int64_t b) {
    int64_t q = a / b;
    int64_t r = a % b;
    return (r < 0) ? (q - 1) : q;
}

static int64_t pv_days_from_civil(int64_t y, int m, int d) {
    y -= (m <= 2);
    int64_t era = pv_div_floor(y, 400);
    int64_t yoe = y - era * 400;
    int64_t doy = (153 * (m + (m > 2 ? -3 : 9)) + 2) / 5 + d - 1;
    int64_t doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    return era * 146097 + doe - 719468;
}

static pv_civil_t pv_parts_from_unix_ms(int64_t ms) {
    int64_t days = pv_div_floor(ms, PV_MS_PER_DAY);
    int64_t rem = ms - days * PV_MS_PER_DAY;
    int64_t z = days + 719468;
    int64_t era = pv_div_floor(z, 146097);
    int64_t doe = z - era * 146097;
    int64_t yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    int64_t y = yoe + era * 400;
    int64_t doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    int64_t mp = (5 * doy + 2) / 153;
    int d = (int)(doy - (153 * mp + 2) / 5 + 1);
    int m = (int)(mp + (mp < 10 ? 3 : -9));
    y += (m <= 2);
    pv_civil_t p;
    p.year = y;
    p.month = m;
    p.day = d;
    p.hour = (int)(rem / PV_MS_PER_HOUR);
    rem %= PV_MS_PER_HOUR;
    p.minute = (int)(rem / PV_MS_PER_MIN);
    rem %= PV_MS_PER_MIN;
    p.second = (int)(rem / PV_MS_PER_SEC);
    p.millis = (int)(rem % PV_MS_PER_SEC);
    return p;
}

static int pv_parse_u_digits(const char *s, size_t len, size_t pos, size_t n, int64_t *out) {
    if (pos + n > len)
        return 0;
    int64_t acc = 0;
    for (size_t i = 0; i < n; i++) {
        char c = s[pos + i];
        if (c < '0' || c > '9')
            return 0;
        acc = acc * 10 + (c - '0');
    }
    *out = acc;
    return 1;
}

static int pv_parse_date_ms(const char *s, size_t len, int64_t *out_ms) {
    int64_t y = 0, m = 0, d = 0;
    if (len != 10 || s[4] != '-' || s[7] != '-')
        return 0;
    if (!pv_parse_u_digits(s, len, 0, 4, &y) || !pv_parse_u_digits(s, len, 5, 2, &m) ||
        !pv_parse_u_digits(s, len, 8, 2, &d))
        return 0;
    if (m < 1 || m > 12 || d < 1 || d > pv_days_in_month(y, (int)m))
        return 0;
    *out_ms = pv_days_from_civil(y, (int)m, (int)d) * PV_MS_PER_DAY;
    return 1;
}

static int pv_parse_tz_ms(const char *s, size_t len, size_t pos, int64_t *out_off) {
    if (pos + 1 == len && (s[pos] == 'Z' || s[pos] == 'z')) {
        *out_off = 0;
        return 1;
    }
    if (pos + 6 != len || s[pos + 3] != ':')
        return 0;
    int64_t sign = (s[pos] == '+') ? 1 : (s[pos] == '-' ? -1 : 0);
    int64_t oh = 0, om = 0;
    if (!sign || !pv_parse_u_digits(s, len, pos + 1, 2, &oh) ||
        !pv_parse_u_digits(s, len, pos + 4, 2, &om) || oh > 23 || om > 59)
        return 0;
    *out_off = sign * (oh * PV_MS_PER_HOUR + om * PV_MS_PER_MIN);
    return 1;
}

static int pv_parse_hms_ms(const char *s, size_t len, int64_t *out_ms) {
    int64_t hh = 0, mm = 0, ss = 0;
    if (s[13] != ':' || s[16] != ':')
        return 0;
    if (!pv_parse_u_digits(s, len, 11, 2, &hh) || !pv_parse_u_digits(s, len, 14, 2, &mm) ||
        !pv_parse_u_digits(s, len, 17, 2, &ss))
        return 0;
    if (hh > 23 || mm > 59 || ss > 59)
        return 0;
    *out_ms = hh * PV_MS_PER_HOUR + mm * PV_MS_PER_MIN + ss * PV_MS_PER_SEC;
    return 1;
}

static int pv_parse_frac_ms(const char *s, size_t len, size_t *pos, int64_t *out_ms) {
    *out_ms = 0;
    if (*pos >= len || s[*pos] != '.')
        return 1;
    (*pos)++;
    size_t start = *pos;
    int64_t scale = 100;
    while (*pos < len && s[*pos] >= '0' && s[*pos] <= '9') {
        if (scale > 0) {
            *out_ms += (s[*pos] - '0') * scale;
            scale /= 10;
        }
        (*pos)++;
    }
    return *pos > start;
}

static int pv_parse_rfc3339_ms(const char *s, size_t len, int64_t *out_ms) {
    int64_t date_ms = 0, hms_ms = 0, frac = 0, off = 0;
    if (len < 20 || (s[10] != 'T' && s[10] != 't' && s[10] != ' '))
        return 0;
    if (!pv_parse_date_ms(s, 10, &date_ms) || !pv_parse_hms_ms(s, len, &hms_ms))
        return 0;
    size_t pos = 19;
    if (!pv_parse_frac_ms(s, len, &pos, &frac) || !pv_parse_tz_ms(s, len, pos, &off))
        return 0;
    *out_ms = date_ms + hms_ms + frac - off;
    return 1;
}

static int64_t pv_utc_now_ns(void) {
#if defined(_WIN32)
    FILETIME ft;
    GetSystemTimeAsFileTime(&ft);
    uint64_t t100ns = (((uint64_t)ft.dwHighDateTime) << 32u) | (uint64_t)ft.dwLowDateTime;
    const uint64_t EPOCH_DIFF = UINT64_C(116444736000000000);
    return t100ns >= EPOCH_DIFF ? (int64_t)((t100ns - EPOCH_DIFF) * 100u) : 0;
#elif defined(PRPL_EMBEDDED_NO_STD) || defined(__wasm__)
    return 0;
#else
    struct timespec ts;
    clock_gettime(CLOCK_REALTIME, &ts);
    return (int64_t)ts.tv_sec * 1000000000LL + (int64_t)ts.tv_nsec;
#endif
}

static prpl_val_t pv_time_format_rfc3339(int64_t ms) {
    pv_civil_t p = pv_parts_from_unix_ms(ms);
    char buf[48];
    if (p.millis)
        snprintf(buf, sizeof(buf), "%04lld-%02d-%02dT%02d:%02d:%02d.%03dZ", (long long)p.year,
                 p.month, p.day, p.hour, p.minute, p.second, p.millis);
    else
        snprintf(buf, sizeof(buf), "%04lld-%02d-%02dT%02d:%02d:%02dZ", (long long)p.year, p.month,
                 p.day, p.hour, p.minute, p.second);
    return pv_text(prpl_rt_strdup(buf));
}

static prpl_val_t pv_time_component(const char *method, int64_t ms) {
    pv_civil_t p = pv_parts_from_unix_ms(ms);
    if (strcmp(method, "year") == 0)
        return pv_int(p.year);
    if (strcmp(method, "month") == 0)
        return pv_int(p.month);
    if (strcmp(method, "day") == 0)
        return pv_int(p.day);
    if (strcmp(method, "hour") == 0)
        return pv_int(p.hour);
    if (strcmp(method, "minute") == 0)
        return pv_int(p.minute);
    if (strcmp(method, "second") == 0)
        return pv_int(p.second);
    return pv_null();
}

static prpl_val_t pv_time_duration(const char *method, int64_t a, int64_t b) {
    if (strcmp(method, "from_ms") == 0)
        return pv_int(a);
    if (strcmp(method, "from_secs") == 0)
        return pv_int(a * PV_MS_PER_SEC);
    if (strcmp(method, "from_mins") == 0)
        return pv_int(a * PV_MS_PER_MIN);
    if (strcmp(method, "from_hours") == 0)
        return pv_int(a * PV_MS_PER_HOUR);
    if (strcmp(method, "from_days") == 0)
        return pv_int(a * PV_MS_PER_DAY);
    if (strcmp(method, "add_ms") == 0)
        return pv_int(a + b);
    if (strcmp(method, "diff_ms") == 0)
        return pv_int(a - b);
    if (strcmp(method, "from_unix_secs") == 0)
        return pv_int(a * PV_MS_PER_SEC);
    if (strcmp(method, "to_unix_secs") == 0)
        return pv_int(pv_div_floor(a, PV_MS_PER_SEC));
    return pv_null();
}

static prpl_val_t pv_time_parse_or_format(const char *method, int argc, const prpl_val_t *argv) {
    int64_t a = argc > 0 ? argv[0].as.i : 0;
    if (strcmp(method, "parse_rfc3339") == 0) {
        const char *s = argc > 0 ? pv_to_str(argv[0]) : "";
        int64_t ms = 0;
        return pv_parse_rfc3339_ms(s, strlen(s), &ms)
                   ? pv_int(ms)
                   : pv_err("ValidationError", PRPL_MSG_INVALID_RFC3339_TIMESTAMP);
    }
    if (strcmp(method, "parse_date") == 0) {
        const char *s = argc > 0 ? pv_to_str(argv[0]) : "";
        int64_t ms = 0;
        return pv_parse_date_ms(s, strlen(s), &ms)
                   ? pv_int(ms)
                   : pv_err("ValidationError", PRPL_MSG_INVALID_ISO8601_DATE);
    }
    if (strcmp(method, "format_rfc3339") == 0)
        return pv_time_format_rfc3339(a);
    if (strcmp(method, "format_date") == 0) {
        pv_civil_t p = pv_parts_from_unix_ms(a);
        char buf[32];
        snprintf(buf, sizeof(buf), "%04lld-%02d-%02d", (long long)p.year, p.month, p.day);
        return pv_text(prpl_rt_strdup(buf));
    }
    return pv_null();
}

static prpl_val_t pv_std_time(const char *method, int argc, const prpl_val_t *argv) {
    int64_t a = argc > 0 ? argv[0].as.i : 0;
    int64_t b = argc > 1 ? argv[1].as.i : 0;
    prpl_val_t pf = pv_time_parse_or_format(method, argc, argv);
    if (pf.tag != PV_NULL)
        return pf;
    if (strcmp(method, "utc_now_ms") == 0)
        return pv_int(pv_utc_now_ns() / 1000000LL);
    if (strcmp(method, "utc_now_ns") == 0)
        return pv_int(pv_utc_now_ns());
    if (strcmp(method, "monotonic_ns") == 0)
        return pv_int(pv_monotonic_now_ns());
    prpl_val_t dur = pv_time_duration(method, a, b);
    if (dur.tag != PV_NULL)
        return dur;
    prpl_val_t comp = pv_time_component(method, a);
    if (comp.tag != PV_NULL)
        return comp;
    return pv_null();
}
