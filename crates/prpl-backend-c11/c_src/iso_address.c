/* Parse network order octets without a socket API, including embedded IPv4 tails. */
#ifdef PRPL_REGISTRY_DATA
static int pv_iso_ipv4_bytes(const char *s, size_t n, unsigned char *bytes) {
    if (!pv_iso_parse_ipv4(s, n))
        return 0;
    unsigned value = 0;
    for (size_t i = 0; i <= n; i++) {
        if (i == n || s[i] == '.') {
            *bytes++ = (unsigned char)value;
            value = 0;
        } else {
            value = value * 10u + (unsigned)(s[i] - '0');
        }
    }
    return 1;
}

static int pv_iso_hextet(const char *s, size_t n, unsigned char *bytes) {
    if (!n || n > 4)
        return 0;
    unsigned value = 0;
    for (size_t i = 0; i < n; i++) {
        if (!pv_iso_is_hex(s[i]))
            return 0;
        unsigned digit = s[i] <= '9' ? (unsigned)(s[i] - '0') : (unsigned)((s[i] | 32) - 'a' + 10);
        value = (value << 4) + digit;
    }
    bytes[0] = (unsigned char)(value >> 8);
    bytes[1] = (unsigned char)value;
    return 1;
}

static int pv_iso_groups(const char *start, const char *end, int tail, unsigned char *bytes) {
    int used = 0;
    while (start < end) {
        const char *stop = start;
        while (stop < end && *stop != ':')
            stop++;
        size_t n = (size_t)(stop - start);
        if (tail && stop == end && used <= 12 && pv_iso_ipv4_bytes(start, n, bytes + used))
            return used + 4;
        if (used > 14 || !pv_iso_hextet(start, n, bytes + used))
            return -1;
        used += 2;
        if (stop == end)
            return used;
        start = stop + 1;
        if (start == end)
            return -1;
    }
    return used;
}

static int pv_iso_ipv6_bytes(const char *s, size_t n, unsigned char *bytes) {
    if (n < 2 || n > 45)
        return 0;
    const char *end = s + n;
    const char *split = s;
    while (split + 1 < end && !(split[0] == ':' && split[1] == ':'))
        split++;
    if (split + 1 == end)
        return pv_iso_find_char(s, n, ':') && pv_iso_groups(s, end, 1, bytes) == 16;
    int before = pv_iso_groups(s, split, 0, bytes);
    unsigned char suffix[16];
    int after = pv_iso_groups(split + 2, end, 1, suffix);
    if (before < 0 || after < 0 || before + after >= 16)
        return 0;
    memcpy(bytes + 16 - after, suffix, (size_t)after);
    return 1;
}

static prpl_val_t pv_iso_address(const char *raw) {
    const char *s;
    size_t n;
    pv_iso_trim(raw, &s, &n);
    unsigned char bytes[16] = {0};
    int v4 = pv_iso_ipv4_bytes(s, n, bytes);
    if (!v4 && !pv_iso_ipv6_bytes(s, n, bytes))
        return pv_err("ValidationError", PRPL_MSG_INVALID_IP_ADDR);
    prpl_val_t out = pv_rec_new(), octets = pv_list_new();
    for (int i = 0; i < (v4 ? 4 : 16); i++)
        pv_list_push_mut(octets.as.list, pv_int(bytes[i]));
    pv_rec_set_mut(out.as.rec, "version", pv_int(v4 ? 4 : 6));
    pv_rec_set_mut(out.as.rec, "bytes", octets);
    return out;
}
#endif
