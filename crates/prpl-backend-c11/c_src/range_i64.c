/* Shared by the native validator and its signed 64-bit range proof. */
static bool prpl_i64_in_range(int64_t value, bool has_lo, int64_t lo, bool has_hi, int64_t hi) {
    return (!has_lo || value >= lo) && (!has_hi || value <= hi);
}
