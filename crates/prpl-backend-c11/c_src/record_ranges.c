// Check the final field values of record spreads against their declared integer ranges.
typedef struct {
    const char *name;
    size_t target;
    bool allow_absent, optional;
} prpl_range_field;

typedef struct {
    const char *detail;
    int64_t lo, hi;
    const prpl_range_field *fields;
    size_t count;
} prpl_range_rule;

typedef struct prpl_range_visit {
    const struct prpl_range_visit *parent;
    const prpl_range_rule *rule;
    const prpl_vrec_t *record;
} prpl_range_visit;

static bool pv_already_checked(const prpl_range_visit *visit, const prpl_range_rule *rule,
                               const prpl_vrec_t *record) {
    for (; visit; visit = visit->parent)
        if (visit->record == record && visit->rule == rule)
            return true;
    return false;
}

static prpl_val_t pv_merged_range_error(prpl_val_t value, const prpl_range_rule *rules, size_t id,
                                        const prpl_range_visit *parent) {
    const prpl_range_rule *rule = &rules[id];
    if (rule->detail) {
        if (value.tag == PV_INT && prpl_i64_in_range(value.as.i, true, rule->lo, true, rule->hi))
            return pv_null();
        return pv_err("ValidationError", rule->detail);
    }
    if (value.tag != PV_REC || !value.as.rec)
        return pv_err("ValidationError", PRPL_MSG_EXPECTED_RECORD);
    if (pv_already_checked(parent, rule, value.as.rec))
        return pv_null();
    prpl_range_visit visit = {parent, rule, value.as.rec};
    for (size_t i = 0; i < rule->count; ++i) {
        const prpl_range_field *field = &rule->fields[i];
        const prpl_val_t *item = pv_record_lookup(value.as.rec, field->name);
        if ((!item && field->allow_absent) || (item && item->tag == PV_NULL && field->optional))
            continue;
        prpl_val_t error =
            pv_merged_range_error(item ? *item : pv_null(), rules, field->target, &visit);
        if (error.tag == PV_ERR)
            return pv_prefix_error(error, field->name);
    }
    return pv_null();
}

static void pv_check_merged_ranges(prpl_val_t value, const prpl_range_rule *rules, int line) {
    prpl_val_t error = pv_merged_range_error(value, rules, 0, NULL);
    if (error.tag != PV_ERR)
        return;
    prpl_sbuf_t message = {0};
    sb_append(&message, error.as.err->path);
    sb_append(&message, ": ");
    sb_append(&message, error.as.err->msg);
    prpl_fault(PRPL_CODE_F005, message.data, line);
}
