/* Pure C11 extended ISO & RFC standards (std/iso, Task 18.10). */
#if !defined(PRPL_EMBEDDED_NO_STD)
#if !defined(__wasm__) || defined(__wasi__)
#include <ctype.h>
#else
static inline int prpl_iso_isspace(int c) {
    return c == ' ' || c == '\t' || c == '\n' || c == '\r' || c == '\f' || c == '\v';
}
static inline int prpl_iso_isdigit(int c) { return c >= '0' && c <= '9'; }
static inline int prpl_iso_isalpha(int c) {
    return (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z');
}
static inline int prpl_iso_isalnum(int c) { return prpl_iso_isalpha(c) || prpl_iso_isdigit(c); }
static inline int prpl_iso_toupper(int c) { return (c >= 'a' && c <= 'z') ? (c - 32) : c; }
static inline int prpl_iso_tolower(int c) { return (c >= 'A' && c <= 'Z') ? (c + 32) : c; }
#define isspace prpl_iso_isspace
#define isdigit prpl_iso_isdigit
#define isalpha prpl_iso_isalpha
#define isalnum prpl_iso_isalnum
#define toupper prpl_iso_toupper
#define tolower prpl_iso_tolower
#endif
#if defined(__wasi__) && !defined(PRPL_EMBEDDED_NO_STD)
#include <wasi/api.h>
#endif
#if ((defined(__linux__) || defined(__APPLE__) || defined(__FreeBSD__)) && !defined(__wasm__)) ||  \
    defined(__wasi__)
#include <arpa/inet.h>
#endif

typedef struct {
    bool negative;
    uint64_t years, months, weeks, days, hours, minutes, seconds;
} prpl_iso_duration;

static bool prpl_apply_dur_unit(prpl_iso_duration *out, bool in_time, char unit, uint64_t val) {
    if (!in_time) {
        switch (unit) {
        case 'Y':
            out->years = val;
            return true;
        case 'M':
            out->months = val;
            return true;
        case 'W':
            out->weeks = val;
            return true;
        case 'D':
            out->days = val;
            return true;
        default:
            return false;
        }
    }
    switch (unit) {
    case 'H':
        out->hours = val;
        return true;
    case 'M':
        out->minutes = val;
        return true;
    case 'S':
        out->seconds = val;
        return true;
    default:
        return false;
    }
}

static bool prpl_iso8601_duration_parse(const char *raw, prpl_iso_duration *out) {
    if (!raw || !out) {
        return false;
    }
    memset(out, 0, sizeof(*out));
    const char *p = raw;
    while (isspace((unsigned char)*p)) {
        p++;
    }
    if (*p == '-') {
        out->negative = true;
        p++;
    } else if (*p == '+') {
        p++;
    }
    if (*p++ != 'P') {
        return false;
    }
    bool in_time = false, any = false;
    while (*p && !isspace((unsigned char)*p)) {
        if (*p == 'T') {
            if (in_time) {
                return false;
            }
            in_time = true;
            p++;
            continue;
        }
        if (!isdigit((unsigned char)*p)) {
            return false;
        }
        uint64_t val = 0;
        while (isdigit((unsigned char)*p)) {
            val = val * 10 + (uint64_t)(*p++ - '0');
        }
        if (!prpl_apply_dur_unit(out, in_time, *p++, val)) {
            return false;
        }
        any = true;
    }
    return any;
}

static size_t prpl_fmt_part(char *buf, size_t cap, size_t n, uint64_t val, char unit) {
    if (!val || n >= cap) {
        return n;
    }
    return n + (size_t)snprintf(buf + n, cap - n, "%llu%c", (unsigned long long)val, unit);
}

static size_t prpl_iso8601_duration_format(const prpl_iso_duration *d, char *buf, size_t cap) {
    if (!d || !buf || cap < 8) {
        return 0;
    }
    size_t n = 0;
    if (d->negative) {
        buf[n++] = '-';
    }
    buf[n++] = 'P';
    n = prpl_fmt_part(buf, cap, n, d->years, 'Y');
    n = prpl_fmt_part(buf, cap, n, d->months, 'M');
    n = prpl_fmt_part(buf, cap, n, d->weeks, 'W');
    n = prpl_fmt_part(buf, cap, n, d->days, 'D');
    if (d->hours || d->minutes || d->seconds) {
        buf[n++] = 'T';
        n = prpl_fmt_part(buf, cap, n, d->hours, 'H');
        n = prpl_fmt_part(buf, cap, n, d->minutes, 'M');
        n = prpl_fmt_part(buf, cap, n, d->seconds, 'S');
    }
    if (n == 1 || (n == 2 && d->negative)) {
        return (size_t)snprintf(buf, cap, "PT0S");
    }
    buf[n] = '\0';
    return n;
}

static bool prpl_is_leap(int y) { return (y % 4 == 0 && y % 100 != 0) || (y % 400 == 0); }

static int prpl_days_in_month(int y, int m) {
    static const int dim[12] = {31, 28, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31};
    if (m < 1 || m > 12) {
        return 0;
    }
    return (m == 2 && prpl_is_leap(y)) ? 29 : dim[m - 1];
}

static int prpl_iso_weekday(int y, int m, int d) {
    static const int t[12] = {0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4};
    int yy = m < 3 ? y - 1 : y;
    int w = (yy + yy / 4 - yy / 100 + yy / 400 + t[m - 1] + d) % 7;
    if (w < 0) {
        w += 7;
    }
    return w == 0 ? 7 : w;
}

static int prpl_iso_weeks_in_year(int y) {
    int jan1 = prpl_iso_weekday(y, 1, 1);
    return (jan1 == 4 || (jan1 == 3 && prpl_is_leap(y))) ? 53 : 52;
}

static bool prpl_iso8601_ordinal_date(int y, int m, int d, char *buf, size_t cap) {
    if (m < 1 || m > 12 || d < 1 || d > prpl_days_in_month(y, m)) {
        return false;
    }
    int doy = d;
    for (int i = 1; i < m; i++) {
        doy += prpl_days_in_month(y, i);
    }
    snprintf(buf, cap, "%04d-%03d", y, doy);
    return true;
}

static bool prpl_iso8601_week_date(int y, int m, int d, char *buf, size_t cap) {
    if (m < 1 || m > 12 || d < 1 || d > prpl_days_in_month(y, m)) {
        return false;
    }
    int doy = d;
    for (int i = 1; i < m; i++) {
        doy += prpl_days_in_month(y, i);
    }
    int dow = prpl_iso_weekday(y, m, d);
    int w = (doy - dow + 10) / 7;
    int iy = y, iw = w;
    if (w < 1) {
        iy = y - 1;
        iw = prpl_iso_weeks_in_year(iy);
    } else if (w > prpl_iso_weeks_in_year(y)) {
        iy = y + 1;
        iw = 1;
    }
    snprintf(buf, cap, "%04d-W%02d-%d", iy, iw, dow);
    return true;
}

/* ISO 7064 Mod 97-10 remainder helper. */
static bool prpl_mod97_rem(const char *s, uint32_t *rem_out) {
    uint32_t rem = 0;
    size_t cnt = 0;
    for (; s && *s; s++) {
        if (isspace((unsigned char)*s)) {
            continue;
        }
        int c = toupper((unsigned char)*s);
        if (c >= '0' && c <= '9') {
            rem = (rem * 10U + (uint32_t)(c - '0')) % 97U;
            cnt++;
        } else if (c >= 'A' && c <= 'Z') {
            rem = (rem * 100U + (uint32_t)(c - 'A' + 10)) % 97U;
            cnt++;
        } else {
            return false;
        }
    }
    if (cnt == 0) {
        return false;
    }
    *rem_out = rem;
    return true;
}

static int prpl_iso_mod97_compute(const char *s) {
    uint32_t rem = 0;
    if (!prpl_mod97_rem(s, &rem)) {
        return -1;
    }
    rem = (rem * 100U) % 97U;
    return (int)(98U - rem);
}

static bool prpl_iso_mod97_check(const char *s) {
    uint32_t rem = 0;
    return prpl_mod97_rem(s, &rem) && rem == 1U;
}

/* ISO 3166-2 subdivision validation (`CC-XXX`). */
static bool prpl_iso_subdivision(const char *raw, char *out, size_t cap) {
    if (!raw || !out || cap < 8) {
        return false;
    }
    const char *dash = strchr(raw, '-');
    if (!dash || (size_t)(dash - raw) != 2) {
        return false;
    }
    size_t slen = strlen(dash + 1);
    if (slen < 1 || slen > 3) {
        return false;
    }
    if (!isalpha((unsigned char)raw[0]) || !isalpha((unsigned char)raw[1])) {
        return false;
    }
    for (size_t i = 0; i < slen; i++) {
        if (!isalnum((unsigned char)dash[1 + i])) {
            return false;
        }
    }
    size_t total = 3 + slen;
    if (total + 1 > cap) {
        return false;
    }
    for (size_t i = 0; i < total; i++) {
        out[i] = (char)toupper((unsigned char)raw[i]);
    }
    out[total] = '\0';
    return true;
}

/* RFC 5952 IP canonicalization & CIDR membership. */
#if !(                                                                                             \
    ((defined(__linux__) || defined(__APPLE__) || defined(__FreeBSD__)) && !defined(__wasm__)) ||  \
    defined(__wasi__))
static bool prpl_iso_parse_ipv4_raw(const char *s, uint8_t out[4]) {
    const char *p = s;
    for (int part = 0; part < 4; ++part) {
        if (!isdigit((unsigned char)*p)) {
            return false;
        }
        unsigned val = 0;
        int digits = 0;
        while (isdigit((unsigned char)*p)) {
            if (digits > 0 && val == 0) {
                return false;
            }
            val = val * 10u + (unsigned)(*p++ - '0');
            if (val > 255u) {
                return false;
            }
            ++digits;
        }
        out[part] = (uint8_t)val;
        if (part < 3 && *p++ != '.') {
            return false;
        }
    }
    return *p == '\0';
}
#endif

static bool prpl_iso_ip_canonical(const char *raw, char *out, size_t cap) {
    uint8_t buf[16];
#if ((defined(__linux__) || defined(__APPLE__) || defined(__FreeBSD__)) && !defined(__wasm__)) ||  \
    defined(__wasi__)
    if (inet_pton(AF_INET, raw, buf) == 1) {
        return inet_ntop(AF_INET, buf, out, (socklen_t)cap) != NULL;
    }
    if (inet_pton(AF_INET6, raw, buf) == 1) {
        return inet_ntop(AF_INET6, buf, out, (socklen_t)cap) != NULL;
    }
#else
    if (prpl_iso_parse_ipv4_raw(raw, buf)) {
        int n = snprintf(out, cap, "%u.%u.%u.%u", buf[0], buf[1], buf[2], buf[3]);
        return n > 0 && (size_t)n < cap;
    }
#endif
    return false;
}

static bool prpl_prefix_match(const uint8_t *a, const uint8_t *b, int nbytes, int prefix) {
    int full = prefix / 8;
    int rem = prefix % 8;
    if (full > 0 && memcmp(a, b, (size_t)full) != 0) {
        return false;
    }
    if (rem > 0 && full < nbytes) {
        uint8_t mask = (uint8_t)(0xffU << (8 - rem));
        return (a[full] & mask) == (b[full] & mask);
    }
    return true;
}

static bool prpl_iso_cidr_match(const char *net_s, const char *ip, int prefix) {
    uint8_t na[16], ta[16];
#if ((defined(__linux__) || defined(__APPLE__) || defined(__FreeBSD__)) && !defined(__wasm__)) ||  \
    defined(__wasi__)
    if (inet_pton(AF_INET, net_s, na) == 1 && inet_pton(AF_INET, ip, ta) == 1) {
        return prefix >= 0 && prefix <= 32 && prpl_prefix_match(na, ta, 4, prefix);
    }
    if (inet_pton(AF_INET6, net_s, na) == 1 && inet_pton(AF_INET6, ip, ta) == 1) {
        return prefix >= 0 && prefix <= 128 && prpl_prefix_match(na, ta, 16, prefix);
    }
#else
    if (prpl_iso_parse_ipv4_raw(net_s, na) && prpl_iso_parse_ipv4_raw(ip, ta)) {
        return prefix >= 0 && prefix <= 32 && prpl_prefix_match(na, ta, 4, prefix);
    }
#endif
    return false;
}

static uint64_t prpl_iso_dec_u64(const char *s, const char **end_out) {
    uint64_t v = 0;
    while (isdigit((unsigned char)*s)) {
        v = v * 10u + (uint64_t)(*s++ - '0');
    }
    if (end_out) {
        *end_out = s;
    }
    return v;
}

static bool prpl_iso_cidr_contains(const char *cidr, const char *ip) {
    const char *slash = strchr(cidr, '/');
    if (!slash) {
        return false;
    }
    char net_s[64];
    size_t nlen = (size_t)(slash - cidr);
    if (nlen == 0 || nlen >= sizeof(net_s)) {
        return false;
    }
    memcpy(net_s, cidr, nlen);
    net_s[nlen] = '\0';
    if (!isdigit((unsigned char)slash[1])) {
        return false;
    }
    return prpl_iso_cidr_match(net_s, ip, (int)prpl_iso_dec_u64(slash + 1, NULL));
}

/* Crockford Base32 ULID encoder from 48-bit ms timestamp and 10-byte entropy. */
static void prpl_iso_ulid_encode(uint64_t ms, const uint8_t entropy[10], char out[27]) {
    static const char alpha[33] = "0123456789ABCDEFGHJKMNPQRSTVWXYZ";
    uint8_t raw[16];
    for (int i = 0; i < 6; i++) {
        raw[i] = (uint8_t)((ms >> ((5 - i) * 8)) & 0xffU);
    }
    memcpy(raw + 6, entropy, 10);
    for (int i = 0; i < 26; i++) {
        int bit_pos = 128 - (26 - i) * 5;
        uint32_t v = 0;
        for (int b = 0; b < 5; b++) {
            int bp = bit_pos + b;
            if (bp >= 0 && bp < 128) {
                uint8_t bit = (uint8_t)((raw[bp / 8] >> (7 - (bp % 8))) & 1U);
                v = (v << 1) | bit;
            }
        }
        out[i] = alpha[v & 31U];
    }
    out[26] = '\0';
}

static void prpl_sha1_raw(const uint8_t *data, size_t len, uint8_t out[20]) {
    uint32_t h[5] = {0x67452301U, 0xefcdab89U, 0x98badcfeU, 0x10325476U, 0xc3d2e1f0U};
    size_t padded_len = ((len + 9u + 63u) / 64u) * 64u;
    uint8_t *buf = (uint8_t *)calloc(padded_len, 1u);
    if (!buf) {
        memset(out, 0, 20u);
        return;
    }
    if (len > 0u) {
        memcpy(buf, data, len);
    }
    buf[len] = 0x80u;
    uint64_t bits = (uint64_t)len * 8u;
    for (int i = 0; i < 8; i++) {
        buf[padded_len - 1u - (size_t)i] = (uint8_t)((bits >> (i * 8)) & 0xffu);
    }
    for (size_t off = 0; off < padded_len; off += 64u) {
        uint32_t w[80];
        for (int i = 0; i < 16; i++) {
            const uint8_t *p = buf + off + (size_t)(i * 4);
            w[i] = ((uint32_t)p[0] << 24) | ((uint32_t)p[1] << 16) | ((uint32_t)p[2] << 8) | p[3];
        }
        for (int i = 16; i < 80; i++) {
            uint32_t x = w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16];
            w[i] = (x << 1) | (x >> 31);
        }
        uint32_t a = h[0], b = h[1], c = h[2], d = h[3], e = h[4];
        for (int i = 0; i < 80; i++) {
            uint32_t f = (i < 20)   ? ((b & c) | ((~b) & d))
                         : (i < 40) ? (b ^ c ^ d)
                         : (i < 60) ? ((b & c) | (b & d) | (c & d))
                                    : (b ^ c ^ d);
            uint32_t k = (i < 20)   ? 0x5a827999U
                         : (i < 40) ? 0x6ed9eba1U
                         : (i < 60) ? 0x8f1bbcdcU
                                    : 0xca62c1d6U;
            uint32_t t = ((a << 5) | (a >> 27)) + f + e + k + w[i];
            e = d;
            d = c;
            c = (b << 30) | (b >> 2);
            b = a;
            a = t;
        }
        h[0] += a;
        h[1] += b;
        h[2] += c;
        h[3] += d;
        h[4] += e;
    }
    free(buf);
    for (int i = 0; i < 5; i++) {
        out[i * 4] = (uint8_t)(h[i] >> 24);
        out[i * 4 + 1] = (uint8_t)(h[i] >> 16);
        out[i * 4 + 2] = (uint8_t)(h[i] >> 8);
        out[i * 4 + 3] = (uint8_t)(h[i] & 0xffu);
    }
}

static prpl_val_t pv_iso_uuid_v5(const char *ns_str, const char *name) {
    char hex[33];
    size_t hlen = 0;
    for (const char *p = ns_str; *p && hlen < 32u; p++) {
        if (*p == '-') {
            continue;
        }
        hex[hlen++] = *p;
    }
    hex[hlen] = '\0';
    if (hlen != 32u) {
        return pv_err("ValidationError", PRPL_MSG_INVALID_UUID);
    }
    uint8_t ns[16];
    size_t nlen = 0;
    if (!pv_crypto_from_hex(hex, ns, 16u, &nlen) || nlen != 16u) {
        return pv_err("ValidationError", PRPL_MSG_INVALID_UUID);
    }
    size_t namelen = strlen(name);
    uint8_t *msg = (uint8_t *)malloc(16u + namelen);
    if (!msg) {
        return pv_err("ValidationError", PRPL_MSG_INVALID_UUID);
    }
    memcpy(msg, ns, 16u);
    if (namelen > 0u) {
        memcpy(msg + 16u, name, namelen);
    }
    uint8_t dig[20];
    prpl_sha1_raw(msg, 16u + namelen, dig);
    free(msg);
    dig[6] = (uint8_t)((dig[6] & 0x0fu) | 0x50u);
    dig[8] = (uint8_t)((dig[8] & 0x3fu) | 0x80u);
    char out[37];
    snprintf(out, sizeof(out),
             "%02x%02x%02x%02x-%02x%02x-%02x%02x-%02x%02x-%02x%02x%02x%02x%02x%02x", dig[0], dig[1],
             dig[2], dig[3], dig[4], dig[5], dig[6], dig[7], dig[8], dig[9], dig[10], dig[11],
             dig[12], dig[13], dig[14], dig[15]);
    return pv_text(prpl_rt_strdup(out));
}

static prpl_val_t pv_iso_ext_language(const char *raw) {
    static const struct {
        const char *a2;
        const char *a3;
        const char *name;
    } tbl[] = {
        {"ar", "ara", "Arabic"},     {"bg", "bul", "Bulgarian"}, {"de", "deu", "German"},
        {"en", "eng", "English"},    {"es", "spa", "Spanish"},   {"fr", "fra", "French"},
        {"hi", "hin", "Hindi"},      {"it", "ita", "Italian"},   {"ja", "jpn", "Japanese"},
        {"ko", "kor", "Korean"},     {"nl", "nld", "Dutch"},     {"pl", "pol", "Polish"},
        {"pt", "por", "Portuguese"}, {"ru", "rus", "Russian"},   {"tr", "tur", "Turkish"},
        {"uk", "ukr", "Ukrainian"},  {"zh", "zho", "Chinese"},
    };
    char q[8];
    size_t n = 0;
    while (*raw && isspace((unsigned char)*raw)) {
        raw++;
    }
    while (*raw && !isspace((unsigned char)*raw) && n + 1u < sizeof(q)) {
        q[n++] = (char)tolower((unsigned char)*raw++);
    }
    q[n] = '\0';
    for (size_t i = 0; i < sizeof(tbl) / sizeof(tbl[0]); i++) {
        if (strcmp(tbl[i].a2, q) == 0 || strcmp(tbl[i].a3, q) == 0) {
            prpl_val_t rec = pv_rec_new();
            pv_rec_set_mut(rec.as.rec, "alpha2", pv_text(tbl[i].a2));
            pv_rec_set_mut(rec.as.rec, "alpha3", pv_text(tbl[i].a3));
            pv_rec_set_mut(rec.as.rec, "name", pv_text(tbl[i].name));
            return rec;
        }
    }
    return pv_err("ValidationError", PRPL_MSG_INVALID_LANGUAGE_TAG);
}

static bool pv_semver_parse_triple(const char *s, uint64_t out[3]) {
    while (*s == ' ' || *s == '\t' || *s == 'v' || *s == 'V') {
        s++;
    }
    out[0] = out[1] = out[2] = 0;
    const char *end = NULL;
    if (!isdigit((unsigned char)*s)) {
        return false;
    }
    out[0] = prpl_iso_dec_u64(s, &end);
    if (*end == '.') {
        s = end + 1;
        if (!isdigit((unsigned char)*s)) {
            return false;
        }
        out[1] = prpl_iso_dec_u64(s, &end);
        if (*end == '.') {
            s = end + 1;
            if (!isdigit((unsigned char)*s)) {
                return false;
            }
            out[2] = prpl_iso_dec_u64(s, &end);
        }
    }
    return *end == '\0' || *end == '-' || *end == '+';
}

static int pv_semver_cmp3(const uint64_t a[3], const uint64_t b[3]) {
    for (int i = 0; i < 3; i++) {
        if (a[i] < b[i]) {
            return -1;
        }
        if (a[i] > b[i]) {
            return 1;
        }
    }
    return 0;
}

static bool pv_semver_match_caret_tilde(const uint64_t v[3], char prefix, const char *rhs) {
    uint64_t t[3];
    if (!pv_semver_parse_triple(rhs, t) || pv_semver_cmp3(v, t) < 0) {
        return false;
    }
    if (prefix == '~') {
        uint64_t hi[3] = {t[0], t[1] + 1, 0};
        return pv_semver_cmp3(v, hi) < 0;
    }
    uint64_t hi[3] = {t[0] > 0 ? t[0] + 1 : 0, t[0] > 0 ? 0 : (t[1] > 0 ? t[1] + 1 : 0),
                      (t[0] == 0 && t[1] == 0) ? t[2] + 1 : 0};
    return pv_semver_cmp3(v, hi) < 0;
}

static bool pv_semver_match_atom(const uint64_t v[3], const char *atom) {
    if (strcmp(atom, "*") == 0) {
        return true;
    }
    if (atom[0] == '^' || atom[0] == '~') {
        return pv_semver_match_caret_tilde(v, atom[0], atom + 1);
    }
    uint64_t t[3];
    if (strncmp(atom, ">=", 2) == 0) {
        return pv_semver_parse_triple(atom + 2, t) && pv_semver_cmp3(v, t) >= 0;
    }
    if (strncmp(atom, "<=", 2) == 0) {
        return pv_semver_parse_triple(atom + 2, t) && pv_semver_cmp3(v, t) <= 0;
    }
    if (atom[0] == '>' || atom[0] == '<') {
        int c = pv_semver_parse_triple(atom + 1, t) ? pv_semver_cmp3(v, t) : 0;
        return pv_semver_parse_triple(atom + 1, t) && (atom[0] == '>' ? c > 0 : c < 0);
    }
    const char *p = atom[0] == '=' ? atom + 1 : atom;
    return pv_semver_parse_triple(p, t) && pv_semver_cmp3(v, t) == 0;
}

static bool pv_semver_match_branch(const uint64_t v[3], const char *p, size_t len) {
    size_t i = 0;
    while (i < len) {
        while (i < len && (p[i] == ' ' || p[i] == '\t' || p[i] == ',')) {
            i++;
        }
        size_t start = i;
        while (i < len && p[i] != ' ' && p[i] != '\t' && p[i] != ',') {
            i++;
        }
        if (i > start) {
            char atom[64];
            size_t alen = i - start < sizeof(atom) - 1u ? i - start : sizeof(atom) - 1u;
            memcpy(atom, p + start, alen);
            atom[alen] = '\0';
            if (!pv_semver_match_atom(v, atom)) {
                return false;
            }
        }
    }
    return true;
}

static prpl_val_t pv_iso_semver_satisfies(const char *ver, const char *range) {
    uint64_t v[3];
    if (!pv_semver_parse_triple(ver, v)) {
        return pv_err("ValidationError", PRPL_MSG_INVALID_SEMVER);
    }
    const char *p = range;
    while (*p) {
        const char *sep = strstr(p, "||");
        size_t len = sep ? (size_t)(sep - p) : strlen(p);
        if (pv_semver_match_branch(v, p, len)) {
            return pv_bool(true);
        }
        if (!sep) {
            break;
        }
        p = sep + 2;
    }
    return pv_bool(false);
}

static uint64_t pv_iso_rec_u64(const prpl_vrec_t *rec, const char *k) {
    int64_t idx = rec ? pv_rec_position(rec, k) : -1;
    if (idx < 0) {
        return 0;
    }
    prpl_val_t v = rec->entries[idx].val;
    return (v.tag == PV_INT && v.as.i > 0) ? (uint64_t)v.as.i : 0;
}

static prpl_val_t pv_iso_dur_to_rec(const prpl_iso_duration *d) {
    prpl_val_t rec = pv_rec_new();
    pv_rec_set_mut(rec.as.rec, "negative", pv_bool(d->negative));
    pv_rec_set_mut(rec.as.rec, "years", pv_int((int64_t)d->years));
    pv_rec_set_mut(rec.as.rec, "months", pv_int((int64_t)d->months));
    pv_rec_set_mut(rec.as.rec, "weeks", pv_int((int64_t)d->weeks));
    pv_rec_set_mut(rec.as.rec, "days", pv_int((int64_t)d->days));
    pv_rec_set_mut(rec.as.rec, "hours", pv_int((int64_t)d->hours));
    pv_rec_set_mut(rec.as.rec, "minutes", pv_int((int64_t)d->minutes));
    pv_rec_set_mut(rec.as.rec, "seconds", pv_int((int64_t)d->seconds));
    return rec;
}

static prpl_val_t pv_iso_ulid_new(void) {
    uint8_t ent[10] = {0};
#if defined(__wasi__) && !defined(PRPL_EMBEDDED_NO_STD)
    __wasi_timestamp_t ts = 0u;
    uint64_t ms =
        (__wasi_clock_time_get(__WASI_CLOCKID_REALTIME, 1000000u, &ts) == __WASI_ERRNO_SUCCESS)
            ? (uint64_t)(ts / UINT64_C(1000000))
            : 0u;
#elif defined(__wasm__)
    uint64_t ms = 0;
#elif defined(_WIN32)
    struct timespec ts = {0, 0};
    timespec_get(&ts, TIME_UTC);
    uint64_t ms = (uint64_t)ts.tv_sec * 1000ULL + (uint64_t)(ts.tv_nsec / 1000000L);
#else
    struct timespec ts = {0, 0};
    clock_gettime(CLOCK_REALTIME, &ts);
    uint64_t ms = (uint64_t)ts.tv_sec * 1000ULL + (uint64_t)(ts.tv_nsec / 1000000L);
#endif
    prpl_val_t rnd = pv_crypto_random_hex(10);
    size_t elen = 0;
    if (rnd.tag == PV_TEXT && rnd.as.s) {
        pv_crypto_from_hex(rnd.as.s, ent, 10u, &elen);
    }
    char out[27];
    prpl_iso_ulid_encode(ms, ent, out);
    return pv_text(prpl_rt_strdup(out));
}

static prpl_val_t pv_iso_dur_format_val(prpl_val_t arg) {
    const prpl_vrec_t *r = (arg.tag == PV_REC) ? arg.as.rec : NULL;
    int64_t ni = r ? pv_rec_position(r, "negative") : -1;
    prpl_iso_duration d = {
        .negative = (ni >= 0 && r->entries[ni].val.tag == PV_BOOL && r->entries[ni].val.as.b),
        .years = pv_iso_rec_u64(r, "years"),
        .months = pv_iso_rec_u64(r, "months"),
        .weeks = pv_iso_rec_u64(r, "weeks"),
        .days = pv_iso_rec_u64(r, "days"),
        .hours = pv_iso_rec_u64(r, "hours"),
        .minutes = pv_iso_rec_u64(r, "minutes"),
        .seconds = pv_iso_rec_u64(r, "seconds"),
    };
    char buf[128];
    prpl_iso8601_duration_format(&d, buf, sizeof(buf));
    return pv_text(prpl_rt_strdup(buf));
}

static prpl_val_t pv_iso_cal_date(bool is_week, int argc, const prpl_val_t *argv) {
    int y = (argc > 0 && argv[0].tag == PV_INT) ? (int)argv[0].as.i : 0;
    int m = (argc > 1 && argv[1].tag == PV_INT) ? (int)argv[1].as.i : 0;
    int d = (argc > 2 && argv[2].tag == PV_INT) ? (int)argv[2].as.i : 0;
    char buf[32];
    bool ok = is_week ? prpl_iso8601_week_date(y, m, d, buf, sizeof(buf))
                      : prpl_iso8601_ordinal_date(y, m, d, buf, sizeof(buf));
    return ok ? pv_text(prpl_rt_strdup(buf))
              : pv_err("ValidationError", PRPL_MSG_INVALID_ISO8601_DATE);
}

static prpl_val_t pv_std_iso_ext_net(const char *method, const char *a0, const char *a1) {
    if (strcmp(method, "mod97_compute") == 0) {
        int r = prpl_iso_mod97_compute(a0);
        return r >= 0 ? pv_int(r) : pv_err("ValidationError", PRPL_MSG_INVALID_IBAN);
    }
    if (strcmp(method, "mod97_check") == 0) {
        return pv_bool(prpl_iso_mod97_check(a0));
    }
    if (strcmp(method, "uuid_v5") == 0) {
        return pv_iso_uuid_v5(a0, a1);
    }
    if (strcmp(method, "ulid_new") == 0) {
        return pv_iso_ulid_new();
    }
    if (strcmp(method, "ip_canonical") == 0) {
        char buf[64];
        return prpl_iso_ip_canonical(a0, buf, sizeof(buf))
                   ? pv_text(prpl_rt_strdup(buf))
                   : pv_err("ValidationError", PRPL_MSG_INVALID_IP_ADDR);
    }
    if (strcmp(method, "cidr_contains") == 0) {
        return pv_bool(prpl_iso_cidr_contains(a0, a1));
    }
    if (strcmp(method, "semver_satisfies") == 0) {
        return pv_iso_semver_satisfies(a0, a1);
    }
    return pv_null();
}

static prpl_val_t pv_std_iso_ext(const char *method, int argc, const prpl_val_t *argv) {
    const char *a0 = argc > 0 ? pv_to_str(argv[0]) : "";
    const char *a1 = argc > 1 ? pv_to_str(argv[1]) : "";
    if (strcmp(method, "iso8601_duration_parse") == 0) {
        prpl_iso_duration d;
        return prpl_iso8601_duration_parse(a0, &d)
                   ? pv_iso_dur_to_rec(&d)
                   : pv_err("ValidationError", PRPL_MSG_INVALID_ISO8601_DATE);
    }
    if (strcmp(method, "iso8601_duration_format") == 0) {
        return pv_iso_dur_format_val(argc > 0 ? argv[0] : pv_null());
    }
    if (strcmp(method, "iso8601_week_date") == 0 || strcmp(method, "iso8601_ordinal_date") == 0) {
        return pv_iso_cal_date(strcmp(method, "iso8601_week_date") == 0, argc, argv);
    }
    if (strcmp(method, "subdivision") == 0) {
        char buf[16];
        return prpl_iso_subdivision(a0, buf, sizeof(buf))
                   ? pv_text(prpl_rt_strdup(buf))
                   : pv_err("ValidationError", PRPL_MSG_INVALID_COUNTRY_CODE);
    }
    if (strcmp(method, "language") == 0) {
        return pv_iso_ext_language(a0);
    }
    return pv_std_iso_ext_net(method, a0, a1);
}
#endif
