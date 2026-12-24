// Reject credential-bearing state before creating any file. Redacting it would
// silently change the state seen by a resumed program.
static bool prpl_log_is_secret_key(const char *key, size_t bytes);
static bool prpl_checkpoint_sensitive(prpl_val_t value, unsigned depth) {
    if (depth > 128)
        return true;
    if (value.tag == PV_REC && value.as.rec) {
        for (int64_t i = 0; i < value.as.rec->len; ++i) {
            if (prpl_log_is_secret_key(value.as.rec->entries[i].key,
                                       pv_map_key_size(value.as.rec, (size_t)i)) ||
                prpl_checkpoint_sensitive(value.as.rec->entries[i].val, depth + 1))
                return true;
        }
    }
    if (value.tag == PV_LIST && value.as.list) {
        for (int64_t i = 0; i < value.as.list->len; ++i)
            if (prpl_checkpoint_sensitive(pv_at(value.as.list, i), depth + 1))
                return true;
    }
    return false;
}
