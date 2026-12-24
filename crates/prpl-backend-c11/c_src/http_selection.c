/* Return true for a generated app even when there is no match. A missing route
 * must never fall back to a read wildcard from a different handler. */
static bool prpl_http_selected(prpl_val_t handler, prpl_val_t method, prpl_val_t path,
                               const char **name) {
    if (handler.tag != PV_FN || handler.as.cl.fn != prpl_fn___prpl_http_app_dispatch)
        return false;
    const prpl_val_t args[] = {prpl_v___prpl_http_router, method, path};
    size_t count = sizeof(prpl_rule_names) / sizeof(*prpl_rule_names);
    int64_t index = prpl_route_lookup(prpl_routers, count, args).as.i;
    if (index >= 0)
        *name = prpl_rule_names[args[0].as.i][index];
    return true;
}
