/* Data tables are emitted only for modules importing std/iso. */
#ifdef PRPL_REGISTRY_DATA
static prpl_val_t pv_iso_entry_record(const struct pv_iso_entry *entry) {
    prpl_val_t out = pv_rec_new();
    pv_rec_set_mut(out.as.rec, "code", pv_text(entry->code));
    if (entry->alpha3)
        pv_rec_set_mut(out.as.rec, "alpha3", pv_text(entry->alpha3));
    pv_rec_set_mut(out.as.rec, "numeric", pv_text(entry->numeric));
    pv_rec_set_mut(out.as.rec, "name", pv_text(entry->name));
    if (!entry->alpha3)
        pv_rec_set_mut(out.as.rec, "minor_units",
                       entry->digits < 0 ? pv_null() : pv_int(entry->digits));
    return out;
}

static prpl_val_t pv_iso_periods(const char *code) {
    prpl_val_t out = pv_list_new();
    size_t lo = 0, hi = sizeof(pv_periods) / sizeof(*pv_periods);
    while (lo < hi) {
        size_t mid = lo + (hi - lo) / 2;
        if (strcmp(pv_periods[mid].country, code) < 0)
            lo = mid + 1;
        else
            hi = mid;
    }
    for (size_t i = lo; i < sizeof(pv_periods) / sizeof(*pv_periods); i++) {
        const struct pv_iso_period *p = &pv_periods[i];
        if (strcmp(p->country, code) != 0)
            break;
        prpl_val_t row = pv_rec_new();
        pv_rec_set_mut(row.as.rec, "country", pv_text(code));
        pv_rec_set_mut(row.as.rec, "currency", pv_text(p->currency));
        pv_rec_set_mut(row.as.rec, "from", p->from ? pv_text(p->from) : pv_null());
        pv_rec_set_mut(row.as.rec, "to", p->to ? pv_text(p->to) : pv_null());
        pv_rec_set_mut(row.as.rec, "tender", pv_bool(p->tender));
        pv_list_push_mut(out.as.list, row);
    }
    return out;
}

static prpl_val_t pv_iso_alpha_code(const char *raw, size_t expected, const char *err_msg);

static const struct pv_iso_entry *pv_iso_find(const struct pv_iso_entry *rows, size_t count,
                                              const char *code) {
    size_t lo = 0, hi = count;
    while (lo < hi) {
        size_t mid = lo + (hi - lo) / 2;
        int order = strcmp(rows[mid].code, code);
        if (!order)
            return &rows[mid];
        if (order < 0)
            lo = mid + 1;
        else
            hi = mid;
    }
    return NULL;
}

static prpl_val_t pv_registry(const char *method, const char *raw) {
    int money = !strcmp(method, "currency_info") || !strcmp(method, "currencies");
    const struct pv_iso_entry *rows = money ? pv_currencies : pv_countries;
    size_t count =
        money ? sizeof(pv_currencies) / sizeof(*rows) : sizeof(pv_countries) / sizeof(*rows);
    if (!strcmp(method, "countries") || !strcmp(method, "currencies")) {
        prpl_val_t list = pv_list_new();
        for (size_t i = 0; i < count; i++)
            pv_list_push_mut(list.as.list, pv_iso_entry_record(&rows[i]));
        return list;
    }
    int periods = !strcmp(method, "country_currencies");
    if (!periods && !money && strcmp(method, "country"))
        return pv_null();
    const char *error = money ? PRPL_MSG_INVALID_CURRENCY : PRPL_MSG_INVALID_COUNTRY_CODE;
    prpl_val_t code = pv_iso_alpha_code(raw, money ? 3 : 2, error);
    if (code.tag != PV_TEXT)
        return pv_err_path("ValidationError", error, raw);
    const struct pv_iso_entry *entry = pv_iso_find(rows, count, code.as.s);
    if (!entry)
        return pv_err_path("ValidationError", error, raw);
    return periods ? pv_iso_periods(entry->code) : pv_iso_entry_record(entry);
}
#endif
