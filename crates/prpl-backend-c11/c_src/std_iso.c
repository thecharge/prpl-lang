/* Pure-MIT ISO C11 std/iso runtime: freestanding-safe validators for Email, E.164,
 * ISO 3166-1 country codes, ISO 4217 currencies, ISO 13616 IBAN (Mod-97), UUID, URL, IP, SemVer. */

#if (defined(__unix__) || defined(__APPLE__)) && !defined(PRPL_EMBEDDED_NO_STD) &&                 \
    !defined(__wasm__)
#include <arpa/inet.h>
#endif
#if defined(__linux__) && !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__)
#include <sys/syscall.h>
#endif
#if defined(__wasi__) && !defined(PRPL_EMBEDDED_NO_STD)
#include <wasi/api.h>
#endif
#if defined(_WIN32) && !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__)
#include <bcrypt.h>
#include <windows.h>
#ifdef _MSC_VER
#pragma comment(lib, "bcrypt.lib")
#endif
#endif

static void pv_iso_trim(const char *raw, const char **start, size_t *len) {
    const char *s = raw ? raw : "";
    while (*s == ' ' || *s == '\t' || *s == '\n' || *s == '\r')
        s++;
    size_t n = strlen(s);
    while (n > 0 && (s[n - 1] == ' ' || s[n - 1] == '\t' || s[n - 1] == '\n' || s[n - 1] == '\r'))
        n--;
    *start = s;
    *len = n;
}

static int pv_iso_is_alnum(char c) {
    return (c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z') || (c >= '0' && c <= '9');
}

static const char *pv_iso_find_char(const char *s, size_t n, char c) {
    for (size_t i = 0; i < n; i++)
        if (s[i] == c)
            return s + i;
    return NULL;
}

static int pv_iso_is_hex(char c) {
    return (c >= '0' && c <= '9') || (c >= 'a' && c <= 'f') || (c >= 'A' && c <= 'F');
}

static int pv_iso_email_part_ok(const char *s, size_t n, const char *extra) {
    if (n == 0 || s[0] == '.' || s[n - 1] == '.')
        return 0;
    for (size_t i = 0; i < n; i++) {
        if (s[i] == '.' && i + 1 < n && s[i + 1] == '.')
            return 0;
        if (!pv_iso_is_alnum(s[i]) && !strchr(extra, s[i]))
            return 0;
    }
    return 1;
}

static prpl_val_t pv_iso_email(const char *raw) {
    const char *s;
    size_t n;
    pv_iso_trim(raw, &s, &n);
    const char *at = pv_iso_find_char(s, n, '@');
    if (!at || n > 254)
        return pv_err("ValidationError", PRPL_MSG_INVALID_EMAIL);
    size_t l_len = (size_t)(at - s), d_len = n - l_len - 1;
    const char *dom = at + 1;
    if (l_len > 64 || d_len < 3 || !pv_iso_find_char(dom, d_len, '.') ||
        pv_iso_find_char(dom, d_len, '@'))
        return pv_err("ValidationError", PRPL_MSG_INVALID_EMAIL);
    if (!pv_iso_email_part_ok(s, l_len, "._%+-") || !pv_iso_email_part_ok(dom, d_len, ".-"))
        return pv_err("ValidationError", PRPL_MSG_INVALID_EMAIL);
    char buf[260];
    memcpy(buf, s, n);
    for (size_t i = l_len + 1; i < n; i++)
        if (buf[i] >= 'A' && buf[i] <= 'Z')
            buf[i] = (char)(buf[i] + 32);
    buf[n] = '\0';
    return pv_text(prpl_rt_strdup(buf));
}

static prpl_val_t pv_iso_e164(const char *raw) {
    const char *s;
    size_t n;
    pv_iso_trim(raw, &s, &n);
    if (n < 8 || n > 16 || s[0] != '+' || s[1] == '0')
        return pv_err("ValidationError", PRPL_MSG_INVALID_E164);
    char buf[20];
    buf[0] = '+';
    for (size_t i = 1; i < n; i++) {
        if (s[i] < '0' || s[i] > '9')
            return pv_err("ValidationError", PRPL_MSG_INVALID_E164);
        buf[i] = s[i];
    }
    buf[n] = '\0';
    return pv_text(prpl_rt_strdup(buf));
}

static prpl_val_t pv_iso_alpha_code(const char *raw, size_t expected, const char *err_msg) {
    const char *s;
    size_t n;
    pv_iso_trim(raw, &s, &n);
    if (n != expected)
        return pv_err("ValidationError", err_msg);
    char buf[8];
    for (size_t i = 0; i < n; i++) {
        char c = s[i];
        if (!((c >= 'a' && c <= 'z') || (c >= 'A' && c <= 'Z')))
            return pv_err("ValidationError", err_msg);
        buf[i] = (c >= 'a' && c <= 'z') ? (char)(c - 32) : c;
    }
    buf[n] = '\0';
    return pv_text(prpl_rt_strdup(buf));
}

static int pv_iso_iban_header_ok(const char *c, size_t n) {
    return n >= 15 && c[0] >= 'A' && c[0] <= 'Z' && c[1] >= 'A' && c[1] <= 'Z' && c[2] >= '0' &&
           c[2] <= '9' && c[3] >= '0' && c[3] <= '9';
}

static uint32_t pv_iso_iban_mod97(const char *clean, size_t n) {
    uint32_t rem = 0;
    for (size_t i = 0; i < n; i++) {
        char c = clean[(i + 4) % n];
        rem = (c >= '0' && c <= '9') ? ((rem * 10u + (uint32_t)(c - '0')) % 97u)
                                     : ((rem * 100u + (uint32_t)(c - 'A' + 10)) % 97u);
    }
    return rem;
}

static prpl_val_t pv_iso_iban(const char *raw) {
    char clean[40];
    size_t n = 0;
    for (const char *p = raw ? raw : ""; *p; p++) {
        if (*p == ' ' || *p == '\t' || *p == '\n' || *p == '\r')
            continue;
        if (n >= 34 || !pv_iso_is_alnum(*p))
            return pv_err("ValidationError", PRPL_MSG_INVALID_IBAN);
        clean[n++] = (*p >= 'a' && *p <= 'z') ? (char)(*p - 32) : *p;
    }
    clean[n] = '\0';
    if (!pv_iso_iban_header_ok(clean, n) || pv_iso_iban_mod97(clean, n) != 1u)
        return pv_err("ValidationError", PRPL_MSG_INVALID_IBAN);
    return pv_text(prpl_rt_strdup(clean));
}

#if defined(__linux__) && !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__) &&                  \
    defined(SYS_getrandom)
static bool pv_iso_getrandom_linux(uint8_t *buf, size_t n) {
    size_t off = 0u;
    while (off < n) {
        long rc = syscall(SYS_getrandom, buf + off, n - off, 0u);
        if (rc > 0) {
            off += (size_t)rc;
            continue;
        }
        if (rc < 0 && errno == EINTR)
            continue;
        return false;
    }
    return true;
}
#endif

static bool pv_iso_fill_rand(uint8_t *buf, size_t n) {
#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__) && !defined(_WIN32)
    static _Thread_local uint8_t s_pool[4096];
    static _Thread_local size_t s_pos = sizeof(s_pool);
    size_t out_off = 0u;
    while (out_off < n) {
        if (s_pos >= sizeof(s_pool)) {
            bool refilled = false;
#if defined(__linux__) && defined(SYS_getrandom)
            refilled = pv_iso_getrandom_linux(s_pool, sizeof(s_pool));
#endif
            if (!refilled) {
                FILE *f = fopen("/dev/urandom", "rb");
                if (!f)
                    return false;
                size_t got = fread(s_pool, 1u, sizeof(s_pool), f);
                fclose(f);
                if (got < sizeof(s_pool))
                    return false;
            }
            s_pos = 0u;
        }
        size_t avail = sizeof(s_pool) - s_pos;
        size_t take = (n - out_off) < avail ? (n - out_off) : avail;
        memcpy(buf + out_off, s_pool + s_pos, take);
        s_pos += take;
        out_off += take;
    }
    return true;
#elif defined(__wasi__) && !defined(PRPL_EMBEDDED_NO_STD)
    return __wasi_random_get(buf, n) == __WASI_ERRNO_SUCCESS;
#elif defined(_WIN32) && !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__)
    size_t out_off = 0u;
    while (out_off < n) {
        size_t rem = n - out_off;
        ULONG chunk = rem > 0x7fffffffu ? 0x7fffffffu : (ULONG)rem;
        NTSTATUS st = BCryptGenRandom(NULL, buf + out_off, chunk, BCRYPT_USE_SYSTEM_PREFERRED_RNG);
        if (st < 0)
            return false;
        out_off += (size_t)chunk;
    }
    return true;
#else
    (void)buf;
    (void)n;
    return false;
#endif
}

static prpl_val_t pv_iso_fmt_uuid(const uint8_t b[16]) {
    static const char HEX[] = "0123456789abcdef";
    char out[37];
    int pos = 0;
    for (int i = 0; i < 16; i++) {
        if (i == 4 || i == 6 || i == 8 || i == 10)
            out[pos++] = '-';
        out[pos++] = HEX[b[i] >> 4];
        out[pos++] = HEX[b[i] & 0x0Fu];
    }
    out[36] = '\0';
    return pv_text(prpl_rt_strdup(out));
}

static prpl_val_t pv_iso_uuid_v7(void) {
    int64_t ms_signed = pv_utc_now_ns() / 1000000LL;
    uint64_t ms = ms_signed > 0 ? (uint64_t)ms_signed : 0u;
    uint8_t r[10], b[16];
    if (!pv_iso_fill_rand(r, sizeof(r)))
        return pv_err("ValidationError", PRPL_MSG_INVALID_UUID);
    b[0] = (uint8_t)((ms >> 40) & 0xFFu);
    b[1] = (uint8_t)((ms >> 32) & 0xFFu);
    b[2] = (uint8_t)((ms >> 24) & 0xFFu);
    b[3] = (uint8_t)((ms >> 16) & 0xFFu);
    b[4] = (uint8_t)((ms >> 8) & 0xFFu);
    b[5] = (uint8_t)(ms & 0xFFu);
    b[6] = (uint8_t)(0x70u | (r[0] & 0x0Fu));
    b[7] = r[1];
    b[8] = (uint8_t)(0x80u | (r[2] & 0x3Fu));
    memcpy(b + 9, r + 3, 7u);
    return pv_iso_fmt_uuid(b);
}

static prpl_val_t pv_iso_uuid_v4(void) {
    uint8_t b[16];
    if (!pv_iso_fill_rand(b, sizeof(b)))
        return pv_err("ValidationError", PRPL_MSG_INVALID_UUID);
    b[6] = (uint8_t)(0x40u | (b[6] & 0x0Fu));
    b[8] = (uint8_t)(0x80u | (b[8] & 0x3Fu));
    return pv_iso_fmt_uuid(b);
}

static prpl_val_t pv_iso_uuid(const char *raw) {
    const char *s;
    size_t n;
    pv_iso_trim(raw, &s, &n);
    if (n != 36 || s[8] != '-' || s[13] != '-' || s[18] != '-' || s[23] != '-')
        return pv_err("ValidationError", PRPL_MSG_INVALID_UUID);
    char buf[40];
    for (size_t i = 0; i < 36; i++) {
        if (i == 8 || i == 13 || i == 18 || i == 23) {
            buf[i] = '-';
            continue;
        }
        if (!pv_iso_is_hex(s[i]))
            return pv_err("ValidationError", PRPL_MSG_INVALID_UUID);
        buf[i] = (s[i] >= 'A' && s[i] <= 'Z') ? (char)(s[i] + 32) : s[i];
    }
    buf[36] = '\0';
    return pv_text(prpl_rt_strdup(buf));
}

static int pv_iso_has_ctrl(const char *s, size_t n) {
    for (size_t i = 0u; i < n; i++) {
        unsigned char c = (unsigned char)s[i];
        if (c <= 0x20u || c == 0x7fu)
            return 1;
    }
    return 0;
}

static prpl_val_t pv_iso_url(const char *raw) {
    const char *s;
    size_t n;
    pv_iso_trim(raw, &s, &n);
    if (pv_iso_has_ctrl(s, n))
        return pv_err("ValidationError", PRPL_MSG_INVALID_URL);
    size_t off = (n >= 8 && memcmp(s, "https://", 8) == 0)
                     ? 8
                     : ((n >= 7 && memcmp(s, "http://", 7) == 0) ? 7 : 0);
    if (off == 0)
        return pv_err("ValidationError", PRPL_MSG_INVALID_URL);
    size_t h_end = off;
    while (h_end < n && s[h_end] != '/' && s[h_end] != '?' && s[h_end] != '#')
        h_end++;
    if (h_end == off || s[off] == '.' || s[h_end - 1] == '.')
        return pv_err("ValidationError", PRPL_MSG_INVALID_URL);
    char *copy = (char *)prpl_rt_alloc(n + 1);
    memcpy(copy, s, n);
    copy[n] = '\0';
    return pv_text(copy);
}

static int pv_iso_parse_ipv4(const char *s, size_t n) {
    int parts = 0, val = 0, digits = 0;
    for (size_t i = 0; i <= n; i++) {
        if (i == n || s[i] == '.') {
            if (digits == 0 || val > 255)
                return 0;
            parts++;
            val = 0;
            digits = 0;
            continue;
        }
        if (s[i] < '0' || s[i] > '9' || (digits > 0 && val == 0) || digits >= 3)
            return 0;
        val = val * 10 + (s[i] - '0');
        digits++;
    }
    return parts == 4;
}

#if !((defined(__unix__) || defined(__APPLE__)) && !defined(PRPL_EMBEDDED_NO_STD) &&               \
      !defined(__wasm__))
static int pv_iso_parse_ipv6_fallback(const char *s, size_t n) {
    int groups = 0, d = 0, dbl = 0;
    for (size_t i = 0u; i <= n; i++) {
        if (i < n && s[i] != ':') {
            if (!pv_iso_is_hex(s[i]) || ++d > 4)
                return 0;
            continue;
        }
        if (i + 1u < n && s[i] == ':' && s[i + 1u] == ':') {
            if (++dbl > 1)
                return 0;
            groups += (d > 0);
            d = 0;
            i++;
            continue;
        }
        if (d == 0 || d > 4)
            return 0;
        groups++;
        d = 0;
    }
    return dbl ? (groups <= 7) : (groups == 8);
}
#endif

static int pv_iso_parse_ipv6(const char *s, size_t n) {
    if (n < 2u || n > 45u)
        return 0;
#if (defined(__unix__) || defined(__APPLE__)) && !defined(PRPL_EMBEDDED_NO_STD) &&                 \
    !defined(__wasm__)
    char buf[48];
    memcpy(buf, s, n);
    buf[n] = '\0';
    unsigned char addr[16];
    return inet_pton(AF_INET6, buf, addr) == 1;
#else
    return pv_iso_parse_ipv6_fallback(s, n);
#endif
}

static prpl_val_t pv_iso_ip_addr(const char *raw) {
    const char *s;
    size_t n;
    pv_iso_trim(raw, &s, &n);
    int ok = pv_iso_parse_ipv4(s, n) || pv_iso_parse_ipv6(s, n);
    if (!ok)
        return pv_err("ValidationError", PRPL_MSG_INVALID_IP_ADDR);
    char *copy = (char *)prpl_rt_alloc(n + 1);
    memcpy(copy, s, n);
    copy[n] = '\0';
    return pv_text(copy);
}

static prpl_val_t pv_iso_semver(const char *raw) {
    const char *s;
    size_t n;
    pv_iso_trim(raw, &s, &n);
    size_t core = 0;
    while (core < n && s[core] != '-' && s[core] != '+')
        core++;
    int parts = 0, digits = 0, leading_zero = 0;
    for (size_t i = 0; i <= core; i++) {
        if (i == core || s[i] == '.') {
            if (digits == 0 || (digits > 1 && leading_zero))
                return pv_err("ValidationError", PRPL_MSG_INVALID_SEMVER);
            parts++;
            digits = 0;
            leading_zero = 0;
            continue;
        }
        if (s[i] < '0' || s[i] > '9')
            return pv_err("ValidationError", PRPL_MSG_INVALID_SEMVER);
        if (digits == 0 && s[i] == '0')
            leading_zero = 1;
        digits++;
    }
    if (parts != 3)
        return pv_err("ValidationError", PRPL_MSG_INVALID_SEMVER);
    char *copy = (char *)prpl_rt_alloc(n + 1);
    memcpy(copy, s, n);
    copy[n] = '\0';
    return pv_text(copy);
}

#ifdef PRPL_REGISTRY_DATA
static prpl_val_t pv_iso_parts(const char *method, const char *raw, const char *other);
#endif
#if !defined(PRPL_EMBEDDED_NO_STD)
static prpl_val_t pv_std_iso_ext(const char *method, int argc, const prpl_val_t *argv);
#endif

static prpl_val_t pv_std_iso_core(const char *method, const char *raw) {
    if (strcmp(method, "email") == 0)
        return pv_iso_email(raw);
    if (strcmp(method, "e164") == 0)
        return pv_iso_e164(raw);
    if (strcmp(method, "country_code") == 0)
        return pv_iso_alpha_code(raw, 2, PRPL_MSG_INVALID_COUNTRY_CODE);
    if (strcmp(method, "currency") == 0)
        return pv_iso_alpha_code(raw, 3, PRPL_MSG_INVALID_CURRENCY);
    if (strcmp(method, "iban") == 0)
        return pv_iso_iban(raw);
    if (strcmp(method, "uuid") == 0)
        return pv_iso_uuid(raw);
    if (strcmp(method, "uuid_v7") == 0)
        return pv_iso_uuid_v7();
    if (strcmp(method, "uuid_v4") == 0)
        return pv_iso_uuid_v4();
    if (strcmp(method, "url") == 0)
        return pv_iso_url(raw);
    if (strcmp(method, "ip_addr") == 0)
        return pv_iso_ip_addr(raw);
    if (strcmp(method, "semver") == 0)
        return pv_iso_semver(raw);
    return pv_null();
}

static prpl_val_t pv_std_iso(const char *method, int argc, const prpl_val_t *argv) {
    const char *raw = argc > 0 ? pv_to_str(argv[0]) : "";
    prpl_val_t core = pv_std_iso_core(method, raw);
    if (core.tag != PV_NULL)
        return core;
#if !defined(PRPL_EMBEDDED_NO_STD)
    prpl_val_t ext = pv_std_iso_ext(method, argc, argv);
    if (ext.tag != PV_NULL)
        return ext;
#endif
#ifdef PRPL_REGISTRY_DATA
    return pv_iso_parts(method, raw, argc > 1 ? pv_to_str(argv[1]) : "");
#else
    return pv_null();
#endif
}
