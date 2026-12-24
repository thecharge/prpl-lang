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

#ifdef PRPL_HAS_APP_ROUTES
static bool prpl_http_selected(prpl_val_t handler, prpl_val_t method, prpl_val_t path,
                               const char **name);
#endif

static bool prpl_http_reader(prpl_val_t handler, prpl_val_t routes, prpl_val_t req) {
    if (routes.tag != PV_LIST)
        return false;
    prpl_val_t method = pv_rec_get_field(req, "method");
    prpl_val_t path = pv_rec_get_field(req, "path");
    if (method.tag != PV_TEXT || path.tag != PV_TEXT)
        return false;
    const char *selected = NULL;
#ifdef PRPL_HAS_APP_ROUTES
    if (prpl_http_selected(handler, method, path, &selected) && !selected)
        return false;
#else
    (void)handler;
#endif
    for (int64_t i = 0; i < routes.as.list->len; ++i) {
        prpl_val_t rule = pv_at(routes.as.list, i);
        if (rule.tag != PV_TEXT)
            continue;
        if (selected ? !strcmp(rule.as.s, selected)
                     : prpl_http_matches(rule.as.s, method.as.s, path.as.s))
            return true;
    }
    return false;
}
#endif
