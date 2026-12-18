// Access original scalar slots. Preserve computed properties and mixed-type comparisons.
PRPL_INLINE int pv_compare_length(prpl_val_t base, prpl_val_t rhs) {
    if (base.tag == PV_LIST && rhs.tag == PV_INT) {
        int64_t n = base.as.list->len;
        return (n > rhs.as.i) - (n < rhs.as.i);
    }
    return pv_cmp_raw(pv_attr(base, "len"), rhs);
}

static bool pv_field_fallback(prpl_val_t a, prpl_val_t b, const char *field, int direction) {
    prpl_val_t left = pv_attr(a, field), right = pv_attr(b, field);
    if (!direction)
        return pv_eq_raw(left, right);
    int order = pv_cmp_raw(left, right);
    return direction > 0 ? order > 0 : order < 0;
}

// The schema supplies an ordinal hint. A spread, optional field or dynamic key
// can change the layout, so check both names before accessing the slots.
PRPL_INLINE const prpl_val_t *pv_field_slot(prpl_val_t v, const char *name, int64_t ordinal) {
    if (v.tag != PV_REC || v.as.rec->len <= ordinal)
        return NULL;
    const prpl_kv_t *entry = &v.as.rec->entries[ordinal];
    return entry->key == name ? &entry->val : NULL;
}

PRPL_INLINE bool pv_compare_fields(prpl_val_t a, prpl_val_t b, const char *field, int direction,
                                   int64_t ordinal) {
    const prpl_val_t *x = pv_field_slot(a, field, ordinal);
    const prpl_val_t *y = pv_field_slot(b, field, ordinal);
    if (x && y && x->tag == y->tag) {
        if (x->tag == PV_FLOAT)
            return direction ? (direction > 0 ? x->as.f > y->as.f : x->as.f < y->as.f)
                             : x->as.f == y->as.f;
        if (x->tag == PV_INT)
            return direction ? (direction > 0 ? x->as.i > y->as.i : x->as.i < y->as.i)
                             : x->as.i == y->as.i;
    }
    return pv_field_fallback(a, b, field, direction);
}
