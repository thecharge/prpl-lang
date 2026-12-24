/* Binary search over UTC transitions shared by aliases in the pinned snapshot. */
#ifdef PRPL_ZONE_DATA
typedef const struct pv_zone *pv_zone_t;
static pv_zone_t pv_zone_find(const char *name) {
    size_t lo = 0, hi = sizeof(pv_zones) / sizeof(*pv_zones);
    while (lo < hi) {
        size_t mid = lo + (hi - lo) / 2;
        int order = strcmp(name, pv_zones[mid].name);
        if (!order)
            return &pv_zones[mid];
        if (order < 0)
            hi = mid;
        else
            lo = mid + 1;
    }
    return NULL;
}
static int64_t pv_zone_start(size_t i) { return (int64_t)pv_zone_rows[i].start * 1000; }
static int64_t pv_zone_east(size_t i) { return (int64_t)pv_zone_rows[i].east * 1000; }
static size_t pv_zone_index(pv_zone_t zone, int64_t ms) {
    size_t lo = zone->first, hi = zone->end;
    while (lo + 1 < hi) {
        size_t mid = lo + (hi - lo) / 2;
        if (pv_zone_start(mid) <= ms)
            lo = mid;
        else
            hi = mid;
    }
    return lo;
}

static int pv_valid_policy(const char *policy) {
    return !strcmp(policy, "reject") || !strcmp(policy, "earlier") || !strcmp(policy, "later");
}
static prpl_val_t pv_zone_choose(int64_t early, int64_t late, const char *policy,
                                 const char *error) {
    if (!strcmp(policy, "earlier"))
        return pv_int(early);
    if (!strcmp(policy, "later"))
        return pv_int(late);
    return pv_time_failure("local_ms", error);
}

/* Scan only transitions within one day of the wall reading. UTC order disambiguates folds. */
static prpl_val_t pv_zone_resolve(int64_t wall, pv_zone_t zone, const char *policy) {
    if (!pv_valid_policy(policy))
        return pv_time_failure("policy", PRPL_MSG_ZONE_POLICY);
    if (wall < -PV_MS_PER_DAY || wall >= PV_ZONE_END + PV_MS_PER_DAY)
        return pv_time_failure("local_ms", PRPL_MSG_ZONE_TIME_RANGE);
    int64_t found = -1;
    for (size_t i = pv_zone_index(zone, wall - PV_MS_PER_DAY); i < zone->end; ++i) {
        int64_t start = pv_zone_start(i);
        if (start > wall + PV_MS_PER_DAY)
            break;
        int64_t end = i + 1 < zone->end ? pv_zone_start(i + 1) : PV_ZONE_END;
        int64_t candidate = wall - pv_zone_east(i);
        if (candidate >= start && candidate < end) {
            if (found >= 0)
                return pv_zone_choose(found, candidate, policy, PRPL_MSG_AMBIGUOUS_LOCAL_TIME);
            found = candidate;
        } else if (candidate < start && i > zone->first) {
            int64_t alternative = wall - pv_zone_east(i - 1);
            if (alternative >= start)
                return pv_zone_choose(candidate, alternative, policy, PRPL_MSG_MISSING_LOCAL_TIME);
        }
    }
    return found >= 0 ? pv_int(found) : pv_time_failure("local_ms", PRPL_MSG_ZONE_TIME_RANGE);
}

static prpl_val_t pv_zone_parse(const char *s, pv_zone_t zone, const char *fmt, const char *policy);
static prpl_val_t pv_zone_format(int64_t wall, int64_t east, const char *fmt);

static prpl_val_t pv_zoned_record(int64_t ms, int64_t east, pv_zone_t zone) {
    prpl_val_t out = pv_civil_fields(ms + east, 1, 1);
    pv_rec_set_mut(out.as.rec, "epoch_ms", pv_int(ms));
    pv_rec_set_mut(out.as.rec, "zone", pv_text(zone->name));
    pv_rec_set_mut(out.as.rec, "offset_seconds", pv_int(east / 1000));
    return out;
}

static prpl_val_t pv_zone_add(pv_zone_t zone, int64_t ms, const prpl_val_t *argv) {
    if (ms < 0 || ms >= PV_ZONE_END)
        return pv_time_failure("local_ms", PRPL_MSG_ZONE_TIME_RANGE);
    int64_t east = pv_zone_east(pv_zone_index(zone, ms));
    prpl_val_t shift = pv_time_add_days(ms + east, argv[1].as.i);
    if (shift.tag == PV_ERR)
        return shift;
    return pv_zone_resolve(shift.as.i, zone, pv_to_str(argv[3]));
}

static prpl_val_t pv_zones_call(const char *method, int argc, const prpl_val_t *argv) {
    int adding = !strcmp(method, "add_calendar_days");
    if (argc < 2 || (adding && argc != 4))
        return pv_null();
    pv_zone_t zone = pv_zone_find(pv_to_str(argv[adding ? 2 : 1]));
    if (!zone)
        return pv_time_failure("zone", PRPL_MSG_UNKNOWN_TIME_ZONE);
    if (argc == 4 && !strcmp(method, "parse"))
        return pv_zone_parse(pv_to_str(argv[0]), zone, pv_to_str(argv[2]), pv_to_str(argv[3]));
    int64_t ms = argv[0].as.i;
    if (argc == 3 && !strcmp(method, "resolve"))
        return pv_zone_resolve(ms, zone, pv_to_str(argv[2]));
    if (adding)
        return pv_zone_add(zone, ms, argv);
    if (ms < 0 || ms >= PV_ZONE_END)
        return pv_time_failure("epoch_ms", PRPL_MSG_ZONE_TIME_RANGE);
    int64_t east = pv_zone_east(pv_zone_index(zone, ms));
    if (argc == 3 && !strcmp(method, "format"))
        return pv_zone_format(ms + east, east, pv_to_str(argv[2]));
    return pv_zoned_record(ms, east, zone);
}
#endif
