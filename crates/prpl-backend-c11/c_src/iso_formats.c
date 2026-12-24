/* ASCII-only format checks. Do not rely on the host locale. */
#ifdef PRPL_REGISTRY_DATA
static char pv_iso_lower(char c) { return c >= 'A' && c <= 'Z' ? (char)(c + 32) : c; }
static char pv_iso_upper(char c) { return c >= 'a' && c <= 'z' ? (char)(c - 32) : c; }

static int pv_iso_letters(const char *s, size_t n) {
    for (size_t i = 0; i < n; i++)
        if (pv_iso_lower(s[i]) < 'a' || pv_iso_lower(s[i]) > 'z')
            return 0;
    return 1;
}

static int pv_iso_region(char *p) {
    size_t n = strlen(p);
    if (n == 3)
        return strspn(p, "0123456789") == n;
    if (n != 2 || !pv_iso_letters(p, n))
        return 0;
    p[0] = pv_iso_upper(p[0]);
    p[1] = pv_iso_upper(p[1]);
    return 1;
}

static int pv_iso_language(char *s) {
    size_t n = strcspn(s, "-");
    if (n < 2 || n > 3 || !pv_iso_letters(s, n))
        return 0;
    if (!s[n])
        return 1;
    char *tail = s + n + 1;
    n = strcspn(tail, "-");
    if (n == 4 && pv_iso_letters(tail, n)) {
        tail[0] = pv_iso_upper(tail[0]);
        if (!tail[n])
            return 1;
        tail += n + 1;
    }
    return pv_iso_region(tail);
}

static int pv_iso_ulid(char *s, size_t n) {
    if (n != 26 || s[0] > '7')
        return 0;
    for (size_t i = 0; i < n; i++) {
        s[i] = pv_iso_upper(s[i]);
        if (!strchr("0123456789ABCDEFGHJKMNPQRSTVWXYZ", s[i]))
            return 0;
    }
    return 1;
}

static int pv_iso_cidr(const char *s) {
    const char *slash = strchr(s, '/');
    if (!slash)
        return 0;
    const char *bits = slash + 1;
    size_t len = strlen(bits);
    if (!len || len > 3 || (len > 1 && bits[0] == '0') || strspn(bits, "0123456789") != len)
        return 0;
    int prefix = 0;
    for (size_t i = 0; i < len; i++)
        prefix = prefix * 10 + (bits[i] - '0');
    size_t n = (size_t)(slash - s);
    unsigned char bytes[16] = {0};
    if (pv_iso_ipv4_bytes(s, n, bytes))
        return prefix <= 32;
    return prefix <= 128 && pv_iso_ipv6_bytes(s, n, bytes);
}

static int pv_iso_mac(char *s, size_t n) {
    if (n != 17 || (s[2] != '-' && s[2] != ':'))
        return 0;
    char separator = s[2];
    for (size_t i = 0; i < n; i++) {
        if (i % 3 == 2) {
            if (s[i] != separator)
                return 0;
            s[i] = ':';
        } else if (!pv_iso_is_hex(s[i])) {
            return 0;
        }
    }
    return 1;
}

static int pv_iso_hostname(const char *s) {
    for (;;) {
        size_t n = strcspn(s, ".");
        if (!n || n > 63 || s[0] == '-' || s[n - 1] == '-')
            return 0;
        for (size_t i = 0; i < n; i++)
            if (!pv_iso_is_alnum(s[i]) && s[i] != '-')
                return 0;
        if (!s[n])
            return 1;
        s += n + 1;
    }
}

static int pv_iso_media_token(const char *s, size_t n) {
    if (!n || n > 127 || !pv_iso_is_alnum(s[0]))
        return 0;
    for (size_t i = 1; i < n; i++)
        if (!pv_iso_is_alnum(s[i]) && !strchr("!#$&-^_.+", s[i]))
            return 0;
    return 1;
}

static int pv_iso_media_type(const char *s) {
    const char *slash = strchr(s, '/');
    return slash && pv_iso_media_token(s, (size_t)(slash - s)) &&
           pv_iso_media_token(slash + 1, strlen(slash + 1));
}

static prpl_val_t pv_iso_formats(const char *method, const char *raw) {
    const char *s;
    size_t n;
    pv_iso_trim(raw, &s, &n);
    char value[256];
    if (n < sizeof(value)) {
        for (size_t i = 0; i < n; i++)
            value[i] = pv_iso_lower(s[i]);
        value[n] = '\0';
    }
    const char *error;
    int ok;
    if (!strcmp(method, "language_tag")) {
        error = PRPL_MSG_INVALID_LANGUAGE_TAG;
        ok = n <= 12 && pv_iso_language(value);
    } else if (!strcmp(method, "ulid")) {
        error = PRPL_MSG_INVALID_ULID;
        ok = pv_iso_ulid(value, n);
    } else if (!strcmp(method, "cidr")) {
        return n <= 49 && pv_iso_cidr(value) ? pv_iso_piece(s, n)
                                             : pv_err("ValidationError", PRPL_MSG_INVALID_CIDR);
    } else if (!strcmp(method, "mac_addr")) {
        error = PRPL_MSG_INVALID_MAC_ADDR;
        ok = pv_iso_mac(value, n);
    } else if (!strcmp(method, "hostname")) {
        error = PRPL_MSG_INVALID_HOSTNAME;
        ok = n <= 253 && pv_iso_hostname(value);
    } else if (!strcmp(method, "mime_type")) {
        error = PRPL_MSG_INVALID_MIME_TYPE;
        ok = n <= 255 && pv_iso_media_type(value);
    } else {
        return pv_null();
    }
    return ok ? pv_iso_piece(value, n) : pv_err("ValidationError", error);
}
#endif
