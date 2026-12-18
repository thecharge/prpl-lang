#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(__wasm__) && !defined(_WIN32)
// A wildcard matches exactly one nonempty path segment. The method is always literal.
static bool prpl_http_matches(const char *route, const char *method, const char *path) {
    size_t n = strlen(method);
    if (strncmp(route, method, n) || route[n] != ' ')
        return false;
    route += n + 1;
    while (*route) {
        if (*route == '*' && route[-1] == '/' && (!route[1] || route[1] == '/')) {
            size_t length = strcspn(path, "/");
            if (!length)
                return false;
            path += length;
            ++route;
        } else if (*route++ != *path++) {
            return false;
        }
    }
    return !*path;
}

static bool prpl_http_reader(prpl_val_t routes, prpl_val_t req) {
    if (routes.tag != PV_LIST)
        return false;
    const char *method = pv_rec_get_field(req, "method").as.s;
    const char *path = pv_rec_get_field(req, "path").as.s;
    for (int64_t i = 0; i < routes.as.list->len; ++i) {
        prpl_val_t rule = pv_at(routes.as.list, i);
        if (rule.tag == PV_TEXT && prpl_http_matches(rule.as.s, method, path))
            return true;
    }
    return false;
}
#endif
