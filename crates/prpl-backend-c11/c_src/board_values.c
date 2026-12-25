static prpl_val_t prpl_promote(prpl_val_t v);
// Lay out one immutable Board value in a reusable block. Reads get independent snapshots.
typedef struct {
    unsigned char *base;
    size_t size;
    bool external;
} prpl_layout;

static void *pv_layout_take(prpl_layout *layout, size_t count, size_t width) {
    if (count > (SIZE_MAX - layout->size - 15u) / width) {
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_ALLOCATION_SIZE_OVERFLOW, 0);
        return NULL;
    }
    size_t at = layout->size;
    layout->size += (count * width + 15u) & ~(size_t)15u;
    return layout->base ? layout->base + at : NULL;
}

static const char *pv_layout_string(prpl_layout *layout, const char *s, size_t bytes) {
    size_t len = bytes + 1;
    char *copy = pv_layout_take(layout, len, 1);
    if (copy)
        memcpy(copy, s, len);
    return copy;
}

static prpl_val_t pv_layout_value(prpl_layout *layout, prpl_val_t value);

static bool pv_lossless_singles(const prpl_vlist_t *src) {
    if (src->singles)
        return true;
    if (!src->numbers)
        return false;
    for (int64_t i = 0; i < src->len; ++i) {
        double x = src->numbers[i];
        if (!(x >= -0x1.fffffep127 && x <= 0x1.fffffep127) || (double)(float)x != x)
            return false;
    }
    return true;
}

static prpl_vlist_t *pv_layout_integers(prpl_layout *layout, prpl_vlist_t *list,
                                        const prpl_vlist_t *src) {
    size_t bytes = sizeof(prpl_int_buffer) + (size_t)src->len * sizeof(int64_t);
    prpl_int_buffer *buf = pv_layout_take(layout, bytes, 1);
    if (list) {
        *list = (prpl_vlist_t){.integers = buf, .len = src->len, .cap = src->len, .shared = true};
        buf->len = buf->capacity = src->len;
        if (src->len > 0)
            memcpy(buf->values, src->integers->values, (size_t)src->len * sizeof(int64_t));
    }
    return list;
}

static prpl_vlist_t *pv_layout_list(prpl_layout *layout, const prpl_vlist_t *src) {
    prpl_vlist_t *list = pv_layout_take(layout, 1, sizeof(*list));
    if (pv_lossless_singles(src)) {
        float *data = pv_layout_take(layout, (size_t)src->len, sizeof(*data));
        if (list) {
            *list = (prpl_vlist_t){.singles = data, .len = src->len, .shared = true};
            for (int64_t i = 0; i < src->len; ++i)
                data[i] = src->singles ? src->singles[i] : (float)src->numbers[i];
        }
        return list;
    }
    if (src->numbers) {
        double *numbers = pv_layout_take(layout, (size_t)src->len, sizeof(*numbers));
        if (list) {
            *list = (prpl_vlist_t){.numbers = numbers, .len = src->len, .shared = true};
            memcpy(numbers, src->numbers, (size_t)src->len * sizeof(*numbers));
        }
        return list;
    }
    if (pv_fits_bytes(src)) {
        int8_t *bytes = pv_layout_take(layout, (size_t)src->len, sizeof(*bytes));
        if (list) {
            *list = (prpl_vlist_t){.signed_bytes = bytes, .len = src->len, .shared = true};
            for (int64_t i = 0; i < src->len; ++i)
                bytes[i] = (int8_t)pv_at(src, i).as.i;
        }
        return list;
    }
    if (pv_list_wide(src) && src->integers)
        return pv_layout_integers(layout, list, src);
    prpl_val_t *items = pv_layout_take(layout, (size_t)src->len, sizeof(*items));
    if (list)
        *list = (prpl_vlist_t){.items = items, .len = src->len, .cap = src->len, .shared = true};
    for (int64_t i = 0; i < src->len; ++i) {
        prpl_val_t item = pv_layout_value(layout, pv_at(src, i));
        if (items)
            items[i] = item;
    }
    return list;
}

static prpl_vrec_t *pv_layout_record(prpl_layout *layout, const prpl_vrec_t *src) {
    prpl_vrec_t *rec = pv_layout_take(layout, 1, sizeof(*rec));
    size_t cap = (size_t)src->len;
    size_t stride = pv_rec_stride(src->len);
    prpl_map_index *map = NULL;
    if (src->map) {
        cap = (size_t)src->cap;
        stride = sizeof(prpl_kv_t) + 3u * sizeof(uint32_t);
        map = pv_layout_take(layout, 1, sizeof(*map));
        if (map)
            *map = (prpl_map_index){.shared = true};
    }
    prpl_kv_t *entries = pv_layout_take(layout, cap, stride);
    if (rec)
        *rec = (prpl_vrec_t){.entries = entries, .len = src->len, .cap = (int64_t)cap, .map = map};
    for (int64_t i = 0; i < src->len; ++i) {
        const char *key =
            pv_layout_string(layout, src->entries[i].key, pv_map_key_size(src, (size_t)i));
        prpl_val_t val = pv_layout_value(layout, src->entries[i].val);
        if (entries)
            entries[i] = (prpl_kv_t){.key = key, .val = val};
    }
    if (rec && src->map && cap) {
        memcpy(pv_map_lengths(rec), pv_map_lengths(src), (size_t)rec->len * sizeof(uint32_t));
        pv_map_reindex(rec);
    } else if (rec && rec->cap >= PRPL_RECORD_INDEX_MIN)
        memcpy(pv_rec_order(rec), pv_rec_order(src), (size_t)rec->len * sizeof(size_t));
    return rec;
}

static prpl_val_t pv_layout_value(prpl_layout *layout, prpl_val_t value) {
    switch (value.tag) {
    case PV_LIST:
        value.as.list = pv_layout_list(layout, value.as.list);
        break;
    case PV_REC:
        value.as.rec = pv_layout_record(layout, value.as.rec);
        break;
    case PV_CSV:
    case PV_TEXT:
        value.as.s = pv_layout_string(layout, value.as.s, pv_text_bytes(value));
        break;
    case PV_DECIMAL:
        value.as.s = pv_layout_string(layout, value.as.s, value.as.s ? strlen(value.as.s) : 0);
        break;
    case PV_NULL:
    case PV_INT:
    case PV_UINT:
    case PV_FLOAT:
    case PV_BOOL:
    case PV_QTY:
        break;
    default:
        layout->external = true;
        if (layout->base)
            value = prpl_promote(value);
        break;
    }
    return value;
}

static prpl_val_t pv_store_owned(prpl_owner *owner, prpl_val_t value) {
    prpl_layout measure = {0};
    pv_layout_value(&measure, value);
    if (!measure.size) {
        prpl_owner_reset(owner);
        return prpl_promote(value);
    }
    prpl_layout output = {.base = prpl_owner_reserve(&owner, measure.size)};
    owner->self_contained = !measure.external;
    return pv_layout_value(&output, value);
}

static void pv_board_owner(prpl_board_slot *slot) {
    if (!slot->owner) {
        slot->owner = prpl_rt_alloc(sizeof(*slot->owner));
        slot->owner->next = prpl_owners;
        prpl_owners = slot->owner;
    }
}

static void pv_board_replace(prpl_board_slot *slot, prpl_val_t value) {
    if (value.tag == PV_REC || value.tag == PV_LIST || value.tag == PV_TEXT ||
        value.tag == PV_CSV || value.tag == PV_DECIMAL)
        pv_board_owner(slot);
    slot->val = pv_store_owned(slot->owner, value);
}

// The child budget has already been released. Charge the parent before transferring
// the allocation. Each arena keeps its own intrusive list of owner handles.
static void pv_board_adopt(prpl_board_slot *target, const prpl_board_slot *source) {
    prpl_owner *from = source->owner;
    if (!from || !from->bytes || !from->self_contained || (target->owner && target->owner->bytes)) {
        pv_board_replace(target, source->val);
        return;
    }
    pv_board_owner(target);
    prpl_charge_raw(from->capacity);
    prpl_owner *next = target->owner->next;
    *target->owner = *from;
    target->owner->next = next;
    target->owner->borrowed = false;
    *from = (prpl_owner){.next = from->next};
    target->val = source->val;
}

static prpl_val_t pv_board_read(const prpl_board_slot *slot, bool outer) {
    // Outer values are pinned until the child transaction finishes. Lists use copy on write.
    if (outer && slot->val.tag == PV_LIST)
        return slot->val;
    if (slot->val.tag == PV_TEXT)
        return prpl_promote(slot->val);
    return slot->owner ? prpl_promote(slot->val) : slot->val;
}
