#if !defined(PRPL_EMBEDDED_NO_STD) && !defined(PRPL_WASM_FREESTANDING)
/* Rows borrow immutable slices of one text block. Each partition owns a separate
 * map. Only the caller allocates storage, merges in input order or raises faults. */
typedef struct {
    const char *key;
    size_t length;
    uint64_t hash, lower;
    int64_t upper, low, high, count;
} pv_fixed_group;

typedef struct {
    pv_fixed_group *groups;
    size_t *index, mask, used;
} pv_fixed_map;

typedef struct {
    const char *begin, *end;
    char separator;
    size_t places, rows;
    bool invalid;
    pv_fixed_map map;
} pv_fixed_part;

static pv_fixed_map pv_fixed_allocate(size_t limit, int line) {
    if (limit > SIZE_MAX / sizeof(pv_fixed_group) / 2)
        prpl_fault(PRPL_CODE_F008, PRPL_MSG_ALLOCATION_SIZE_OVERFLOW, line);
    size_t capacity = 2;
    while (capacity < 2 * limit)
        capacity *= 2;
    return (pv_fixed_map){.groups = prpl_rt_alloc_raw(limit * sizeof(pv_fixed_group)),
                          .index = prpl_rt_alloc_raw(capacity * sizeof(size_t)),
                          .mask = capacity - 1};
}

/* Preserve the caller's arena lifetime and charge. The scanning worker touches
 * the index first and writes group records only when it discovers new keys. */
static void pv_fixed_clear(pv_fixed_map *map) {
    size_t bytes = (map->mask + 1) * sizeof(*map->index);
    memset(map->index, 0, bytes);
#ifdef PRPL_OBSERVE_SCRATCH
    PRPL_OBSERVE_SCRATCH(map->index, bytes);
#endif
}

/* The exact sum of any number of signed 64-bit amounts in an addressable
 * text block fits in two words. Narrow only after the final ordered merge. */
static void pv_fixed_merge(pv_fixed_map *map, const pv_fixed_group *next) {
    size_t slot = next->hash & map->mask;
    while (map->index[slot]) {
        pv_fixed_group *entry = &map->groups[map->index[slot] - 1];
        if (entry->hash == next->hash && entry->length == next->length &&
            !memcmp(entry->key, next->key, next->length)) {
            if (next->low < entry->low)
                entry->low = next->low;
            if (next->high > entry->high)
                entry->high = next->high;
            entry->count += next->count;
            entry->lower += next->lower;
            entry->upper += next->upper + (entry->lower < next->lower);
            return;
        }
        slot = (slot + 1) & map->mask;
    }
    map->groups[map->used] = *next;
    map->index[slot] = ++map->used;
}

static bool pv_fixed_digits(const char *begin, const char *end, uint64_t *value) {
    uint64_t result = *value;
    for (const char *p = begin; p < end; ++p) {
        unsigned digit = (unsigned)(*p - '0');
        if (digit > 9 || result > ((uint64_t)INT64_MAX + 1u - digit) / 10u)
            return false;
        result = result * 10u + digit;
    }
    *value = result;
    return begin != end;
}

static bool pv_fixed_amount(const char *p, const char *end, size_t places, int64_t *value) {
    bool negative = p < end && *p == '-';
    p += negative;
    uint64_t number = 0;
    const char *whole = end;
    if (places) {
        if ((size_t)(end - p) < places + 2)
            return false;
        whole -= places + 1;
        if (*whole != '.')
            return false;
    }
    if (!pv_fixed_digits(p, whole, &number))
        return false;
    if (places && !pv_fixed_digits(whole + 1, end, &number))
        return false;
    if (number > INT64_MAX) {
        *value = INT64_MIN;
        return negative;
    }
    *value = negative ? -(int64_t)number : (int64_t)number;
    return true;
}

static bool pv_fixed_row(pv_fixed_part *part, const char *begin, const char *end) {
    const char *split = begin;
    uint64_t hash = UINT64_C(14695981039346656037);
    while (split < end && *split != part->separator)
        hash = (hash ^ (uint8_t)*split++) * UINT64_C(1099511628211);
    if (split == begin || split == end)
        return false;
    int64_t value;
    if (!pv_fixed_amount(split + 1, end, part->places, &value))
        return false;
    pv_fixed_group next = {.key = begin,
                           .length = (size_t)(split - begin),
                           .hash = hash,
                           .low = value,
                           .high = value,
                           .count = 1,
                           .lower = (uint64_t)value,
                           .upper = value < 0 ? -1 : 0};
    pv_fixed_merge(&part->map, &next);
    return true;
}

static void pv_fixed_scan(void *context, size_t i) {
    pv_fixed_part *part = &((pv_fixed_part *)context)[i];
    pv_fixed_clear(&part->map);
    const char *p = part->begin;
    while (p < part->end) {
        const char *lf = memchr(p, '\n', (size_t)(part->end - p));
        const char *end = lf ? lf : part->end;
        if (lf && end > p && end[-1] == '\r')
            --end;
        ++part->rows;
        if (!pv_fixed_row(part, p, end)) {
            part->invalid = true;
            return;
        }
        p = lf ? lf + 1 : end;
    }
}

static size_t pv_fixed_partition(pv_fixed_part *parts, const char *s, char sep, size_t places,
                                 int line) {
    size_t bytes = strlen(s);
    size_t width = bytes ? (bytes - 1) / 4096u + 1 : 1;
    if (width > PRPL_FRAME_GROUP_LANES)
        width = PRPL_FRAME_GROUP_LANES;
    if (!width)
        width = 1;
    const char *begin = s;
    size_t count = 0;
    while (begin < s + bytes) {
        const char *end = s + bytes;
        if (count + 1 < width && (size_t)(end - begin) > bytes / width) {
            const char *next = begin + bytes / width;
            const char *lf = memchr(next, '\n', (size_t)(end - next));
            if (lf)
                end = lf + 1;
        }
        /* Every accepted row has a key, a separator and at least one digit. */
        size_t minimum = places ? places + 4 : 3;
        size_t limit = (size_t)(end - begin) / (minimum + 1) + 1;
        parts[count++] = (pv_fixed_part){.begin = begin,
                                         .end = end,
                                         .separator = sep,
                                         .places = places,
                                         .map = pv_fixed_allocate(limit, line)};
        begin = end;
    }
    return count;
}

static prpl_val_t pv_fixed_record(const pv_fixed_group *entry, int line) {
    int64_t total;
    if (entry->upper == 0 && entry->lower <= INT64_MAX)
        total = (int64_t)entry->lower;
    else if (entry->upper == -1 && entry->lower > INT64_MAX)
        total = -1 - (int64_t)(UINT64_MAX - entry->lower);
    else {
        prpl_fault(PRPL_CODE_F002, PRPL_MSG_WHOLE_NUMBER_OVERFLOW, line);
        return pv_null();
    }
    char *key = prpl_rt_alloc_raw(entry->length + 1);
    memcpy(key, entry->key, entry->length);
    key[entry->length] = 0;
    prpl_val_t row = pv_rec_new();
    pv_rec_set_mut(row.as.rec, "key", pv_text(key));
    pv_rec_set_mut(row.as.rec, "low", pv_int(entry->low));
    pv_rec_set_mut(row.as.rec, "high", pv_int(entry->high));
    pv_rec_set_mut(row.as.rec, "total", pv_int(total));
    pv_rec_set_mut(row.as.rec, "count", pv_int(entry->count));
    return row;
}

static prpl_val_t pv_fixed_result(pv_fixed_part *parts, size_t count, int line) {
    size_t rows = 0, capacity = 0;
    prpl_val_t out = pv_rec_new();
    for (size_t i = 0; i < count; ++i) {
        rows += parts[i].rows;
        if (parts[i].invalid) {
            pv_rec_set_mut(out.as.rec, "error_row", pv_int((int64_t)rows));
            pv_rec_set_mut(out.as.rec, "groups", pv_list_new());
            return out;
        }
        capacity += parts[i].map.used;
    }
    pv_fixed_map map = pv_fixed_allocate(capacity, line);
    pv_fixed_clear(&map);
    for (size_t i = 0; i < count; ++i)
        for (size_t j = 0; j < parts[i].map.used; ++j)
            pv_fixed_merge(&map, &parts[i].map.groups[j]);
    prpl_val_t groups = pv_frame_list((int64_t)map.used);
    for (size_t i = 0; i < map.used; ++i)
        pv_list_push_mut(groups.as.list, pv_fixed_record(&map.groups[i], line));
    pv_rec_set_mut(out.as.rec, "error_row", pv_int(0));
    pv_rec_set_mut(out.as.rec, "groups", groups);
    return out;
}

static prpl_val_t pv_frame_group_fixed(const prpl_val_t *args, int line) {
    if (args[0].tag != PV_TEXT || args[1].tag != PV_TEXT || args[2].tag != PV_INT)
        return pv_frame_fail(PRPL_MSG_FRAME_FIXED, line);
    const char *sep = args[1].as.s;
    if (!sep[0] || sep[1] || (uint8_t)*sep > 127 || strchr("0123456789-.\r\n", *sep) ||
        args[2].as.i < 0 || args[2].as.i > 18)
        return pv_frame_fail(PRPL_MSG_FRAME_FIXED, line);
    pv_fixed_part parts[PRPL_FRAME_GROUP_LANES];
    size_t count = pv_fixed_partition(parts, args[0].as.s, *sep, (size_t)args[2].as.i, line);
#if (defined(__unix__) || defined(__APPLE__)) && !defined(__wasm__)
    if (count > 1 && prpl_run_lanes)
        prpl_run_chunks(count, pv_fixed_scan, parts);
    else
#endif
        for (size_t i = 0; i < count; ++i)
            pv_fixed_scan(parts, i);
    return pv_fixed_result(parts, count, line);
}
#endif
