/* Components of validated identifiers. Copy slices when the source has stack lifetime. */
#ifdef PRPL_REGISTRY_DATA
static prpl_val_t pv_iso_address(const char *raw);
static prpl_val_t pv_iso_version(const char *raw, const char *other);
static prpl_val_t pv_iso_formats(const char *method, const char *raw);

static prpl_val_t pv_iso_piece(const char *s, size_t n) {
    if (!s)
        return pv_null();
    char *copy = (char *)prpl_rt_alloc(n + 1);
    memcpy(copy, s, n);
    copy[n] = '\0';
    return pv_text(copy);
}

static prpl_val_t pv_iso_normalized(prpl_val_t normalized) {
    prpl_val_t out = pv_rec_new();
    pv_rec_set_mut(out.as.rec, "normalized", normalized);
    return out;
}

static int pv_iso_assigned(const char *s) {
    char key[3] = {s[0], s[1], 0};
    return pv_iso_find(pv_countries, sizeof(pv_countries) / sizeof(*pv_countries), key) != NULL;
}

static size_t pv_iso_prefix(const char *digits) {
    int code = 0;
    for (size_t i = 0; i < 3; i++) {
        code = code * 10 + (digits[i] - '0');
        for (size_t j = 0; j < sizeof(pv_calling_codes) / sizeof(*pv_calling_codes); j++) {
            if (code < pv_calling_codes[j][0])
                break;
            if (code <= pv_calling_codes[j][1])
                return i + 1;
        }
    }
    return 0;
}

static prpl_val_t pv_iso_phone(const char *raw) {
    prpl_val_t normalized = pv_iso_e164(raw);
    if (normalized.tag != PV_TEXT)
        return normalized;
    const char *digits = normalized.as.s + 1;
    size_t n = pv_iso_prefix(digits);
    if (!n)
        return pv_err("ValidationError", PRPL_MSG_UNKNOWN_CALLING_CODE);
    prpl_val_t out = pv_iso_normalized(normalized);
    pv_rec_set_mut(out.as.rec, "calling_code", pv_iso_piece(digits, n));
    pv_rec_set_mut(out.as.rec, "national", pv_text(digits + n));
    return out;
}

static prpl_val_t pv_iso_iban_info(const char *raw) {
    prpl_val_t normalized = pv_iso_iban(raw);
    if (normalized.tag != PV_TEXT)
        return normalized;
    const char *s = normalized.as.s;
    if (!pv_iso_assigned(s))
        return pv_err("ValidationError", PRPL_MSG_INVALID_COUNTRY_CODE);
    prpl_val_t out = pv_iso_normalized(normalized);
    pv_rec_set_mut(out.as.rec, "country", pv_iso_piece(s, 2));
    pv_rec_set_mut(out.as.rec, "check_digits", pv_iso_piece(s + 2, 2));
    pv_rec_set_mut(out.as.rec, "bban", pv_text(s + 4));
    return out;
}

static prpl_val_t pv_iso_bic(const char *raw, int details) {
    const char *s;
    size_t n;
    pv_iso_trim(raw, &s, &n);
    if (n != 8 && n != 11)
        return pv_err("ValidationError", PRPL_MSG_INVALID_BIC);
    char cleaned[12] = {0};
    for (size_t i = 0; i < n; i++) {
        if (!pv_iso_is_alnum(s[i]))
            return pv_err("ValidationError", PRPL_MSG_INVALID_BIC);
        cleaned[i] = s[i] >= 'a' && s[i] <= 'z' ? (char)(s[i] - 32) : s[i];
    }
    if (!pv_iso_assigned(cleaned + 4))
        return pv_err("ValidationError", PRPL_MSG_INVALID_BIC);
    prpl_val_t code = pv_iso_piece(cleaned, n);
    if (!details)
        return code;
    prpl_val_t out = pv_iso_normalized(code);
    pv_rec_set_mut(out.as.rec, "institution", pv_iso_piece(cleaned, 4));
    pv_rec_set_mut(out.as.rec, "country", pv_iso_piece(cleaned + 4, 2));
    pv_rec_set_mut(out.as.rec, "location", pv_iso_piece(cleaned + 6, 2));
    pv_rec_set_mut(out.as.rec, "branch", n == 11 ? pv_text(code.as.s + 8) : pv_null());
    return out;
}

static prpl_val_t pv_iso_email_info(const char *raw) {
    prpl_val_t normalized = pv_iso_email(raw);
    if (normalized.tag != PV_TEXT)
        return normalized;
    const char *s = normalized.as.s;
    const char *at = strchr(s, '@');
    prpl_val_t out = pv_iso_normalized(normalized);
    pv_rec_set_mut(out.as.rec, "local", pv_iso_piece(s, (size_t)(at - s)));
    pv_rec_set_mut(out.as.rec, "domain", pv_text(at + 1));
    return out;
}

static prpl_val_t pv_iso_uuid_info(const char *raw) {
    prpl_val_t normalized = pv_iso_uuid(raw);
    if (normalized.tag != PV_TEXT)
        return normalized;
    const char *s = normalized.as.s;
    if (s[14] < '1' || s[14] > '8' || !strchr("89ab", s[19]))
        return pv_err("ValidationError", PRPL_MSG_INVALID_UUID_FIELDS);
    prpl_val_t out = pv_iso_normalized(normalized);
    pv_rec_set_mut(out.as.rec, "version", pv_int(s[14] - '0'));
    pv_rec_set_mut(out.as.rec, "variant", pv_text("10"));
    return out;
}

static prpl_val_t pv_iso_url_info(const char *raw) {
    prpl_val_t normalized = pv_iso_url(raw);
    if (normalized.tag != PV_TEXT)
        return normalized;
    const char *s = normalized.as.s;
    const char *authority = strchr(s, ':') + 3;
    const char *path = authority + strcspn(authority, "/?#");
    const char *query = path + strcspn(path, "?#");
    const char *fragment = query + strcspn(query, "#");
    prpl_val_t out = pv_rec_new();
    pv_rec_set_mut(out.as.rec, "scheme", pv_iso_piece(s, (size_t)(authority - s) - 3));
    pv_rec_set_mut(out.as.rec, "authority", pv_iso_piece(authority, (size_t)(path - authority)));
    pv_rec_set_mut(out.as.rec, "path", pv_iso_piece(path, (size_t)(query - path)));
    pv_rec_set_mut(out.as.rec, "query",
                   *query == '?' ? pv_iso_piece(query + 1, (size_t)(fragment - query) - 1)
                                 : pv_null());
    pv_rec_set_mut(out.as.rec, "fragment", *fragment ? pv_text(fragment + 1) : pv_null());
    return out;
}

static prpl_val_t pv_iso_components(const char *method, const char *raw, const char *other) {
    if (!strcmp(method, "phone"))
        return pv_iso_phone(raw);
    if (!strcmp(method, "iban_info"))
        return pv_iso_iban_info(raw);
    if (!strcmp(method, "bic") || !strcmp(method, "bic_info"))
        return pv_iso_bic(raw, !strcmp(method, "bic_info"));
    if (!strcmp(method, "email_info"))
        return pv_iso_email_info(raw);
    if (!strcmp(method, "uuid_info"))
        return pv_iso_uuid_info(raw);
    if (!strcmp(method, "url_info"))
        return pv_iso_url_info(raw);
    if (!strcmp(method, "ip_info"))
        return pv_iso_address(raw);
    if (!strcmp(method, "semver_compare"))
        return pv_iso_version(raw, other);
    if (!strcmp(method, "semver_info"))
        return pv_iso_version(raw, NULL);
    return pv_iso_formats(method, raw);
}

static prpl_val_t pv_iso_parts(const char *method, const char *raw, const char *other) {
    prpl_val_t result = pv_iso_components(method, raw, other);
    if (result.tag == PV_ERR)
        return pv_err_path("ValidationError", result.as.err->msg, method);
    return result.tag == PV_NULL ? pv_registry(method, raw) : result;
}
#endif
