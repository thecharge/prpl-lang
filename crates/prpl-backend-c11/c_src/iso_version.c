/* Decimal text comparison avoids narrowing very large version numbers. */
#ifdef PRPL_REGISTRY_DATA
struct pv_version {
    char *core[3], *pre, *build;
};

static char *pv_iso_split(char *s, char delimiter) {
    char *tail = strchr(s, delimiter);
    if (!tail)
        return NULL;
    *tail = '\0';
    return tail + 1;
}

static int pv_iso_id_valid(const char *s, size_t n, int pre) {
    if (!n)
        return 0;
    int numeric = 1;
    for (size_t i = 0; i < n; i++) {
        if (!pv_iso_is_alnum(s[i]) && s[i] != '-')
            return 0;
        if (s[i] < '0' || s[i] > '9')
            numeric = 0;
    }
    return !(pre && numeric && n > 1 && s[0] == '0');
}

static int pv_iso_identifiers(const char *s, int pre) {
    if (!s)
        return 1;
    for (;;) {
        size_t n = strcspn(s, ".");
        if (!pv_iso_id_valid(s, n, pre))
            return 0;
        if (!s[n])
            return 1;
        s += n + 1;
    }
}

static int pv_iso_version_parse(const char *raw, struct pv_version *v) {
    prpl_val_t normalized = pv_iso_semver(raw);
    if (normalized.tag != PV_TEXT)
        return 0;
    v->core[0] = prpl_rt_strdup(normalized.as.s);
    v->build = pv_iso_split(v->core[0], '+');
    v->pre = pv_iso_split(v->core[0], '-');
    v->core[1] = pv_iso_split(v->core[0], '.');
    v->core[2] = pv_iso_split(v->core[1], '.');
    return pv_iso_identifiers(v->pre, 1) && pv_iso_identifiers(v->build, 0);
}

static int pv_iso_id_cmp(const char *left, const char *right) {
    size_t a = strlen(left), b = strlen(right);
    int x = strspn(left, "0123456789") == a;
    int y = strspn(right, "0123456789") == b;
    if (x != y)
        return y - x;
    if (x && a != b)
        return (a > b) - (a < b);
    int order = strcmp(left, right);
    return (order > 0) - (order < 0);
}

static int pv_iso_version_cmp(struct pv_version *a, struct pv_version *b) {
    for (int i = 0; i < 3; i++) {
        int order = pv_iso_id_cmp(a->core[i], b->core[i]);
        if (order)
            return order;
    }
    char *left = a->pre, *right = b->pre;
    if (!left || !right)
        return (right != NULL) - (left != NULL);
    while (left && right) {
        char *x = pv_iso_split(left, '.');
        char *y = pv_iso_split(right, '.');
        int order = pv_iso_id_cmp(left, right);
        if (order)
            return order;
        left = x;
        right = y;
    }
    return (left != NULL) - (right != NULL);
}

static prpl_val_t pv_iso_version(const char *raw, const char *other) {
    struct pv_version a, b;
    if (!pv_iso_version_parse(raw, &a))
        return pv_err("ValidationError", PRPL_MSG_INVALID_SEMVER);
    if (other) {
        if (!pv_iso_version_parse(other, &b))
            return pv_err("ValidationError", PRPL_MSG_INVALID_SEMVER);
        return pv_int(pv_iso_version_cmp(&a, &b));
    }
    prpl_val_t out = pv_rec_new();
    pv_rec_set_mut(out.as.rec, "major", pv_text(a.core[0]));
    pv_rec_set_mut(out.as.rec, "minor", pv_text(a.core[1]));
    pv_rec_set_mut(out.as.rec, "patch", pv_text(a.core[2]));
    pv_rec_set_mut(out.as.rec, "prerelease", a.pre ? pv_text(a.pre) : pv_null());
    pv_rec_set_mut(out.as.rec, "build", a.build ? pv_text(a.build) : pv_null());
    return out;
}
#endif
